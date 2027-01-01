//! The wgpu instance, adapter, device and queue (M1 plan, section 4.1).
//!
//! Every device Spherecut renders on is made here, from one instance
//! descriptor (Vulkan only), one adapter rule and one device descriptor,
//! so that `spherecut frame`, the tests and the GUI agree on features
//! and limits. The GUI (slice 7) opens its device here too and hands it
//! to eframe through egui-wgpu's `WgpuSetup::Existing`;
//! `WgpuSetup::CreateNew` would have egui-wgpu make its own. Slice 5b
//! creates the Vulkan device itself, through wgpu-hal's
//! `Adapter::open_with_callback`, then wraps it with
//! `wgpu::Adapter::create_device_from_hal` (DECISIONS D31). Every device
//! but path B's is made in `open_device`, by `vkshare::open_plain`, which
//! adds only `VK_EXT_queue_family_foreign`, for path A's acquire of an
//! import ([`crate::dmabuf`]); path B's ([`Gpu::headless_shared`]) is
//! [`vkshare::open_shared`]'s, which adds the video-decode extensions
//! and queues FFmpeg's Vulkan Video needs too.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use spherecut_core::gate::SubmitGate;

use crate::error::RenderError;
use crate::vkshare::{self, SharedVideo};

/// How often [`Gpu::wait_for_submitted`] polls the device while it
/// waits.
pub const POLL_EVERY: Duration = Duration::from_micros(500);

/// Which adapter to render on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterChoice {
    /// The best there is: a discrete GPU, then an integrated one, then a
    /// virtual one, then a CPU (lavapipe), so that a box without a GPU
    /// still renders.
    Auto,
    /// A CPU adapter (lavapipe): what the Tier 1 tests and goldens use.
    Cpu,
    /// The adapter whose name contains this (case-insensitively), or
    /// whose PCI bus id is this.
    Named(String),
}

impl AdapterChoice {
    /// The environment variable [`AdapterChoice::from_env`] reads: `auto`,
    /// `cpu`, or a name or bus id. egui-wgpu ignores wgpu's own
    /// `WGPU_ADAPTER_NAME`, so Spherecut has its own.
    pub const ENV: &'static str = "SPHERECUT_ADAPTER";

    /// `auto`, `cpu` or a name.
    pub fn parse(s: &str) -> AdapterChoice {
        match s.trim() {
            t if t.eq_ignore_ascii_case("auto") || t.is_empty() => AdapterChoice::Auto,
            t if t.eq_ignore_ascii_case("cpu") => AdapterChoice::Cpu,
            t => AdapterChoice::Named(t.to_string()),
        }
    }

    /// [`AdapterChoice::ENV`]'s choice, `None` when it isn't set. Callers
    /// that honour it (the CLI and the GUI) read it once; tests pass their
    /// choice instead, so nothing changes the environment in-process.
    pub fn from_env() -> Option<AdapterChoice> {
        std::env::var(Self::ENV).ok().map(|v| Self::parse(&v))
    }
}

impl fmt::Display for AdapterChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdapterChoice::Auto => f.write_str("auto"),
            AdapterChoice::Cpu => f.write_str("cpu"),
            AdapterChoice::Named(n) => f.write_str(n),
        }
    }
}

/// What the device can do, as far as the renderer cares.
#[derive(Debug, Clone)]
pub struct GpuCaps {
    pub info: wgpu::AdapterInfo,
    /// A CPU adapter (lavapipe): correct but slow. The GUI warns.
    pub is_cpu: bool,
    /// `TIMESTAMP_QUERY`: timestamps at the start and end of passes.
    pub timestamps: bool,
    /// `TIMESTAMP_QUERY_INSIDE_ENCODERS`: timestamps between passes, which
    /// [`crate::GpuTimers`] uses.
    pub timestamps_in_encoders: bool,
    /// `DownlevelFlags::ANISOTROPIC_FILTERING`. Without it wgpu makes
    /// every sampler isotropic, so [`crate::Filter::Anisotropic`] is the
    /// same as [`crate::Filter::Isotropic`] and the GUI greys it out.
    pub anisotropy: bool,
    /// The largest 2D texture the device was asked for (the adapter's,
    /// capped at 16384).
    pub max_texture_2d: u32,
    /// Nanoseconds per timestamp tick.
    pub timestamp_period_ns: f32,
    /// `VULKAN_EXTERNAL_MEMORY_DMA_BUF`: DMA-BUF planes can be imported
    /// ([`crate::dmabuf`], slice 5b), which needs
    /// `VK_EXT_external_memory_dma_buf` and
    /// `VK_EXT_image_drm_format_modifier`.
    pub dmabuf_import: bool,
}

/// One device and its queue, with the instance and adapter it came from.
/// Cloning shares them (wgpu's handles are reference counted), and what
/// the device has said ([`Gpu::check`]).
#[derive(Debug, Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub caps: GpuCaps,
    health: Arc<Health>,
    video: SharedState,
    /// Where submissions from threads other than the UI's wait while it
    /// presents (D41): the shared device's, which FFmpeg's queue locks
    /// and the copier wait at too, or the device's own.
    gate: Arc<SubmitGate>,
}

/// Whether the device is shared with FFmpeg's Vulkan Video (slice 5b's
/// path B), and if not, why.
#[derive(Debug, Clone)]
enum SharedState {
    NotAsked,
    Shared(Arc<SharedVideo>),
    Refused(String),
}

/// What a device has said since [`Gpu::from_parts`] wrapped it: whether
/// it is lost and why, and the first error no error scope caught since
/// the last [`Gpu::check`].
#[derive(Debug, Default)]
struct Health {
    lost: AtomicBool,
    why: Mutex<Option<String>>,
    uncaught: Mutex<Option<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The cap on texture size asked of any adapter. RADV and lavapipe report
/// 16384; wgpu's default, 8192, is too small for 11K sources.
pub const MAX_TEXTURE_2D: u32 = 16384;

impl Gpu {
    /// A device for rendering without a window: `spherecut frame`, the
    /// tests and the benchmarks.
    pub fn headless(choice: &AdapterChoice) -> Result<Gpu, RenderError> {
        Self::open(choice, "rendering headless")
    }

    /// The GUI's device, made before its window, which eframe then takes
    /// through egui-wgpu's `WgpuSetup::Existing` (D31). On Vulkan wgpu
    /// needs no display handle for that; egui-wgpu checks that the
    /// window's surface can present from the adapter when it makes the
    /// surface, and fails the window if it can't.
    pub fn for_window(choice: &AdapterChoice) -> Result<Gpu, RenderError> {
        Self::open(choice, "rendering for the window")
    }

    /// [`Gpu::headless`]'s device, made to be shared with FFmpeg's Vulkan
    /// Video where the adapter can be ([`vkshare::open_shared`]); where it
    /// can't, the usual device, and [`Gpu::shared_video`] says why.
    pub fn headless_shared(choice: &AdapterChoice) -> Result<Gpu, RenderError> {
        Self::open_shared(choice, "rendering headless")
    }

    /// [`Gpu::for_window`]'s device, shared as [`Gpu::headless_shared`]'s.
    pub fn for_window_shared(choice: &AdapterChoice) -> Result<Gpu, RenderError> {
        Self::open_shared(choice, "rendering for the window")
    }

    fn open(choice: &AdapterChoice, what: &str) -> Result<Gpu, RenderError> {
        spherecut_core::may_block("opening a GPU device");
        let (instance, adapter) = Self::adapter(choice)?;
        let (device, queue) = open_device(&adapter)?;
        tracing::info!(adapter = %describe(&adapter.get_info()), %choice, "{what}");
        Ok(Self::from_parts(instance, adapter, device, queue))
    }

    /// A second device on this one's adapter, sharing nothing with it but
    /// the GPU: wgpu's locks, the queue and the submit gate are its own.
    /// The app's export renders on one (D56), so that nothing it does
    /// waits for the window's present or holds it up.
    pub fn beside(&self, what: &str) -> Result<Gpu, RenderError> {
        spherecut_core::may_block("opening a GPU device");
        let (device, queue) = open_device(&self.adapter)?;
        tracing::info!(adapter = %describe(&self.caps.info), "{what}, on a device of its own");
        Ok(Self::from_parts(
            self.instance.clone(),
            self.adapter.clone(),
            device,
            queue,
        ))
    }

    fn open_shared(choice: &AdapterChoice, what: &str) -> Result<Gpu, RenderError> {
        spherecut_core::may_block("opening a GPU device");
        let (instance, adapter) = Self::adapter(choice)?;
        let adapter_name = describe(&adapter.get_info());
        match vkshare::open_shared(&adapter, &Self::device_descriptor(&adapter)) {
            Ok((device, queue, shared)) => {
                tracing::info!(
                    adapter = %adapter_name, %choice, plan = ?shared.plan,
                    "{what}, on a device shared with FFmpeg's Vulkan Video"
                );
                Ok(Self::from_parts(instance, adapter, device, queue).with_shared(shared))
            }
            Err(why) => {
                tracing::info!(adapter = %adapter_name, %choice, "{what}; not shared: {why}");
                let (device, queue) = open_device(&adapter)?;
                let mut gpu = Self::from_parts(instance, adapter, device, queue);
                gpu.video = SharedState::Refused(why);
                Ok(gpu)
            }
        }
    }

    /// The device a test of path B on a one-queue GPU (lavapipe) uses:
    /// [`vkshare::open_single_queue`]'s, whose safety rules the caller
    /// keeps.
    #[doc(hidden)]
    pub fn single_queue_parts(
        choice: &AdapterChoice,
    ) -> Result<
        (
            wgpu::Instance,
            wgpu::Adapter,
            wgpu::DeviceDescriptor<'static>,
        ),
        RenderError,
    > {
        let (instance, adapter) = Self::adapter(choice)?;
        let desc = Self::device_descriptor(&adapter);
        Ok((instance, adapter, desc))
    }

    /// This device, shared as `shared` says.
    pub(crate) fn with_shared(mut self, shared: SharedVideo) -> Gpu {
        self.gate = shared.handles.gate.clone();
        self.video = SharedState::Shared(Arc::new(shared));
        self
    }

    /// The device's submit gate (D41): the viewer closes it around its
    /// present, and every other thread that submits to the device waits
    /// at it first.
    pub fn submit_gate(&self) -> &Arc<SubmitGate> {
        &self.gate
    }

    fn adapter(choice: &AdapterChoice) -> Result<(wgpu::Instance, wgpu::Adapter), RenderError> {
        let instance = Self::instance();
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
        let adapter = Self::select_adapter(&adapters, choice)?;
        Ok((instance, adapter))
    }

    /// The device's share with FFmpeg's Vulkan Video, or why it has none:
    /// it was made by [`Gpu::headless`] or [`Gpu::for_window`], or the
    /// adapter can't share (the reason [`vkshare::open_shared`] gave).
    pub fn shared_video(&self) -> Result<&Arc<SharedVideo>, String> {
        match &self.video {
            SharedState::Shared(s) => Ok(s),
            SharedState::Refused(why) => Err(why.clone()),
            SharedState::NotAsked => {
                Err("the device wasn't made to be shared with the decoder".into())
            }
        }
    }

    /// Wraps a device, and takes over its error handling: wgpu's default
    /// handler panics on any error no error scope catches, which a lost
    /// device (a driver reset, the GPU removed) makes of every later call.
    /// Here a loss is remembered and every entry point then returns
    /// `gpu_failed`; any other uncaught error is logged and returned by
    /// the next [`Gpu::check`]. Call it once per device, since a device
    /// has one handler. [`Gpu::headless`] wraps its own device with it.
    pub fn from_parts(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Gpu {
        let health = Arc::new(Health::default());
        let h = health.clone();
        device.set_device_lost_callback(move |reason, message| {
            tracing::error!(?reason, %message, "the GPU device is lost");
            *lock(&h.why) = Some(if message.is_empty() {
                format!("{reason:?}")
            } else {
                format!("{reason:?}: {message}")
            });
            h.lost.store(true, Ordering::Release);
        });
        let h = health.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            if h.lost.load(Ordering::Acquire) {
                // Whatever touches a lost device's resources fails.
                tracing::debug!(error = %e, "a GPU error after the device was lost");
                return;
            }
            tracing::error!(error = %e, "a GPU error no error scope caught");
            let mut first = lock(&h.uncaught);
            if first.is_none() {
                *first = Some(e.to_string());
            }
        }));
        let info = adapter.get_info();
        let features = device.features();
        let caps = GpuCaps {
            is_cpu: info.device_type == wgpu::DeviceType::Cpu,
            info,
            timestamps: features.contains(wgpu::Features::TIMESTAMP_QUERY),
            timestamps_in_encoders: features.contains(
                wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            ),
            anisotropy: adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING),
            max_texture_2d: device.limits().max_texture_dimension_2d,
            timestamp_period_ns: queue.get_timestamp_period(),
            dmabuf_import: features.contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF),
        };
        Gpu {
            instance,
            adapter,
            device,
            queue,
            caps,
            health,
            video: SharedState::NotAsked,
            gate: Arc::new(SubmitGate::default()),
        }
    }

    /// Whether the device is lost. Polls it first: wgpu reports a
    /// `Device::destroy` only once the device is polled.
    pub fn is_lost(&self) -> bool {
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.health.lost.load(Ordering::Acquire)
    }

    /// `Device` when the device is lost, or when wgpu reported an error
    /// that no error scope caught since the last check (which this one
    /// then clears). Every entry point that touches the device calls it
    /// first; the viewer can call it once a frame.
    pub fn check(&self) -> Result<(), RenderError> {
        if self.is_lost() {
            let why = lock(&self.health.why).clone().unwrap_or_default();
            return Err(RenderError::Device(format!(
                "the device was lost ({why}); it has to be made again"
            )));
        }
        if let Some(e) = lock(&self.health.uncaught).take() {
            return Err(RenderError::Device(format!(
                "an error no error scope caught: {e}"
            )));
        }
        Ok(())
    }

    /// Waits for the GPU to finish the work submitted so far, from any
    /// thread, without wgpu's own wait: it polls the device every
    /// [`POLL_EVERY`] and sleeps between, woken by wgpu's callback for the
    /// work done. wgpu holds the device's resource lock through its own
    /// wait, and a window's present takes that lock to write, so a wait
    /// off the UI thread held the present as long (odin's M2 run, M2 plan
    /// item 22); and wgpu's wait with a timeout, timing out while another
    /// thread polls, trips an assertion in wgpu-core 30's `maintain`.
    /// Never on the UI thread.
    pub fn wait_for_submitted(&self) -> Result<(), RenderError> {
        self.wait_for_submitted_until(None).map(|_| ())
    }

    /// [`Self::wait_for_submitted`], giving up at `until`: false then.
    pub fn wait_for_submitted_until(&self, until: Option<Instant>) -> Result<bool, RenderError> {
        spherecut_core::may_block("waiting for the GPU");
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let d = done.clone();
        self.queue.on_submitted_work_done(move || {
            *lock(&d.0) = true;
            d.1.notify_all();
        });
        loop {
            // Fires the callback once the work is done.
            let _ = self.device.poll(wgpu::PollType::Poll);
            if self.health.lost.load(Ordering::Acquire) {
                let why = lock(&self.health.why).clone().unwrap_or_default();
                return Err(RenderError::Device(format!(
                    "the device was lost ({why}); it has to be made again"
                )));
            }
            let finished = lock(&done.0);
            if *finished {
                return Ok(true);
            }
            let now = Instant::now();
            let slice = match until {
                Some(u) if u <= now => return Ok(false),
                Some(u) => (u - now).min(POLL_EVERY),
                None => POLL_EVERY,
            };
            drop(
                done.1
                    .wait_timeout(finished, slice)
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
        }
    }

    /// The Vulkan backend only, with wgpu's default flags (debugging and
    /// validation in debug builds, when the layers are installed) and then
    /// wgpu's `WGPU_*` variables. [`Gpu::instance`] makes ours from it.
    pub fn instance_descriptor() -> wgpu::InstanceDescriptor {
        wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            flags: wgpu::InstanceFlags::from_build_config().with_env(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        }
    }

    /// The instance every device of ours comes from:
    /// [`Gpu::instance_descriptor`]'s, made by `vkshare::instance`
    /// without `VK_EXT_debug_utils` unless `WGPU_DEBUG=1` asks for it
    /// ([`Gpu::names_objects`], D83). With that extension wgpu names every
    /// object it makes through `vkSetDebugUtilsObjectNameEXT`, whose loader
    /// trampoline looks the object's device up among every instance's
    /// devices; on odin (vulkan-loader 1.4.341) that lookup crashed when
    /// another thread made or dropped a device at the same time, as the
    /// tests do. The flags stay wgpu's own, so shaders keep their debug
    /// information: taking [`wgpu::InstanceFlags::DEBUG`] away instead
    /// also stopped the crash, but odin's lavapipe then took about 550 ms
    /// more over a first stitched frame.
    pub fn instance() -> wgpu::Instance {
        vkshare::instance(Self::instance_descriptor(), Self::names_objects())
    }

    /// Whether our instances let wgpu name objects: only when `WGPU_DEBUG`
    /// asks for it, for a capture tool (D83).
    pub fn names_objects() -> bool {
        wgpu::InstanceFlags::empty()
            .with_env()
            .contains(wgpu::InstanceFlags::DEBUG)
    }

    /// The adapter `choice` names among `adapters`.
    pub fn select_adapter(
        adapters: &[wgpu::Adapter],
        choice: &AdapterChoice,
    ) -> Result<wgpu::Adapter, RenderError> {
        let infos: Vec<wgpu::AdapterInfo> = adapters.iter().map(wgpu::Adapter::get_info).collect();
        let index = pick(&infos, choice);
        match index.and_then(|i| adapters.get(i)) {
            Some(a) => Ok(a.clone()),
            None if adapters.is_empty() => Err(RenderError::NoAdapter {
                tried: vec!["Vulkan".into()],
            }),
            None => Err(RenderError::AdapterNotFound {
                wanted: choice.to_string(),
                available: infos.iter().map(describe).collect(),
            }),
        }
    }

    /// What every device is asked for:
    /// - the adapter's timestamp features, when it has them;
    /// - DMA-BUF import, when it has it (slice 5b);
    /// - wgpu's default limits, with 2D textures raised to the adapter's
    ///   own limit, capped at [`MAX_TEXTURE_2D`];
    /// - no texture format features: every format the renderer uses is
    ///   guaranteed without them (DECISIONS D31);
    /// - memory hints for performance.
    pub fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
        let wanted = wgpu::Features::TIMESTAMP_QUERY
            | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
            | wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF;
        let limits = adapter.limits();
        wgpu::DeviceDescriptor {
            label: Some("spherecut"),
            required_features: adapter.features() & wanted,
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: limits.max_texture_dimension_2d.min(MAX_TEXTURE_2D),
                ..wgpu::Limits::default()
            },
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }
    }

    /// `TooLarge` when a `w` × `h` texture doesn't fit this device.
    pub fn check_size(&self, (w, h): (u32, u32)) -> Result<(), RenderError> {
        let max = self.caps.max_texture_2d;
        if w > max || h > max {
            return Err(RenderError::TooLarge { w, h, max });
        }
        Ok(())
    }
}

/// The device and queue for `adapter`: on Vulkan [`vkshare::open_plain`]'s,
/// with the foreign queue family's extension (module docs), elsewhere
/// wgpu's own.
fn open_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), RenderError> {
    let info = adapter.get_info();
    let desc = Gpu::device_descriptor(adapter);
    match info.backend {
        wgpu::Backend::Vulkan => vkshare::open_plain(adapter, &desc),
        _ => pollster::block_on(adapter.request_device(&desc)).map_err(|e| e.to_string()),
    }
    .map_err(|e| RenderError::Device(format!("{} refused a device: {e}", info.name)))
}

/// An adapter as the errors list it: its name, kind and driver.
pub fn describe(info: &wgpu::AdapterInfo) -> String {
    let kind = match info.device_type {
        wgpu::DeviceType::DiscreteGpu => "discrete",
        wgpu::DeviceType::IntegratedGpu => "integrated",
        wgpu::DeviceType::VirtualGpu => "virtual",
        wgpu::DeviceType::Cpu => "CPU",
        wgpu::DeviceType::Other => "other",
    };
    let bus = if info.device_pci_bus_id.is_empty() {
        String::new()
    } else {
        format!(", PCI {}", info.device_pci_bus_id)
    };
    format!(
        "{} ({kind}, {} {}{bus})",
        info.name, info.driver, info.driver_info
    )
}

/// The index of the adapter `choice` names, by [`AdapterChoice`]'s rules.
fn pick(infos: &[wgpu::AdapterInfo], choice: &AdapterChoice) -> Option<usize> {
    let rank = |t: wgpu::DeviceType| match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Cpu => 3,
        wgpu::DeviceType::Other => 4,
    };
    match choice {
        // The first of the best kind, in the order Vulkan lists them.
        AdapterChoice::Auto => (0..infos.len()).min_by_key(|&i| (rank(infos[i].device_type), i)),
        AdapterChoice::Cpu => infos
            .iter()
            .position(|i| i.device_type == wgpu::DeviceType::Cpu),
        AdapterChoice::Named(want) => {
            let want_lower = want.to_lowercase();
            infos
                .iter()
                .position(|i| i.device_pci_bus_id == *want)
                .or_else(|| {
                    infos
                        .iter()
                        .position(|i| i.name.to_lowercase().contains(&want_lower))
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D83: no instance of ours enables `VK_EXT_debug_utils`, so wgpu
    /// never names an object through the Vulkan loader, whose lookup of
    /// the object's device raced other threads' devices on odin
    /// (vulkan-loader 1.4.341); the flags stay wgpu's own, so shaders keep
    /// their debug information in debug builds. Control: wgpu's own
    /// instance from the same descriptor enables the extension, so the
    /// check can fail.
    #[test]
    fn our_instances_name_no_objects() {
        use wgpu::InstanceFlags as F;
        let debug_utils = ash::ext::debug_utils::NAME;
        if std::env::var_os("WGPU_DEBUG").is_some() || std::env::var_os("WGPU_VALIDATION").is_some()
        {
            spherecut_testkit::not_run_here("all of it: WGPU_DEBUG or WGPU_VALIDATION is set");
            return;
        }
        assert!(!Gpu::names_objects());
        let flags = Gpu::instance_descriptor().flags;
        assert_eq!(flags, F::from_build_config(), "the flags are wgpu's own");
        assert_eq!(
            flags.contains(F::DEBUG),
            cfg!(debug_assertions),
            "{flags:?}"
        );
        let extensions = vkshare::instance_extensions;
        let ours = extensions(&Gpu::instance());
        assert!(ours.contains(&ash::khr::surface::NAME), "{ours:?}");
        assert!(!ours.contains(&debug_utils), "{ours:?}");
        let theirs = extensions(&wgpu::Instance::new(Gpu::instance_descriptor()));
        assert_eq!(
            theirs.contains(&debug_utils),
            cfg!(debug_assertions),
            "the control: wgpu's own instance names objects in debug builds: {theirs:?}"
        );
    }

    /// Opening a device blocks on the driver, so the UI thread may not
    /// (M1 plan section 8.6): it panics before asking Vulkan for anything.
    #[test]
    fn the_ui_thread_may_not_open_a_device() {
        let e = std::thread::spawn(|| {
            spherecut_core::blocking::mark_ui_thread_with(spherecut_core::blocking::OnBlock::Panic);
            drop(Gpu::headless(&AdapterChoice::Cpu));
        })
        .join()
        .unwrap_err();
        let message = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(
            message.starts_with("opening a GPU device would block the UI thread"),
            "{message}"
        );
    }

    fn info(name: &str, t: wgpu::DeviceType, bus: &str) -> wgpu::AdapterInfo {
        wgpu::AdapterInfo {
            name: name.into(),
            device_type: t,
            device_pci_bus_id: bus.into(),
            ..wgpu::AdapterInfo::new(wgpu::DeviceType::Other, wgpu::Backend::Vulkan)
        }
    }

    #[test]
    fn adapters_are_picked_by_kind_name_and_bus() {
        use wgpu::DeviceType::*;
        let infos = [
            info("llvmpipe (LLVM 20.1.2, 256 bits)", Cpu, ""),
            info(
                "AMD Radeon 8060S Graphics (RADV GFX1151)",
                IntegratedGpu,
                "0000:c5:00.0",
            ),
            info(
                "AMD Radeon RX 7600 (RADV NAVI33)",
                DiscreteGpu,
                "0000:03:00.0",
            ),
        ];
        assert_eq!(pick(&infos, &AdapterChoice::Auto), Some(2));
        assert_eq!(pick(&infos[..2], &AdapterChoice::Auto), Some(1));
        assert_eq!(pick(&infos[..1], &AdapterChoice::Auto), Some(0));
        assert_eq!(pick(&infos, &AdapterChoice::Cpu), Some(0));
        assert_eq!(pick(&infos[1..], &AdapterChoice::Cpu), None);
        assert_eq!(pick(&infos, &AdapterChoice::parse("8060s")), Some(1));
        assert_eq!(pick(&infos, &AdapterChoice::parse("0000:03:00.0")), Some(2));
        assert_eq!(pick(&infos, &AdapterChoice::parse("intel")), None);
        assert_eq!(pick(&[], &AdapterChoice::Auto), None);
    }

    #[test]
    fn choices_parse_and_print() {
        assert_eq!(AdapterChoice::parse(" Auto "), AdapterChoice::Auto);
        assert_eq!(AdapterChoice::parse(""), AdapterChoice::Auto);
        assert_eq!(AdapterChoice::parse("CPU"), AdapterChoice::Cpu);
        assert_eq!(
            AdapterChoice::parse("RX 7600"),
            AdapterChoice::Named("RX 7600".into())
        );
        assert_eq!(
            AdapterChoice::Named("RX 7600".into()).to_string(),
            "RX 7600"
        );
    }

    #[test]
    fn errors_list_what_there_is() {
        let e = Gpu::select_adapter(&[], &AdapterChoice::Auto).unwrap_err();
        assert_eq!(e.code(), "no_gpu");
        let d = describe(&info("llvmpipe", wgpu::DeviceType::Cpu, ""));
        assert!(d.starts_with("llvmpipe (CPU"), "{d}");
    }
}
