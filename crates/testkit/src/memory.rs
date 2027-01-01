//! How much memory a test's code takes: how far the process's peak
//! resident set rises while it runs (M3 plan 4.3's K3).
//!
//! Linux keeps the peak as `VmHWM` in `/proc/self/status`, and sets it
//! back to the present resident set when "5" is written to
//! `/proc/self/clear_refs`. The peak is the whole process's, so tests
//! running beside the one measured count too, and memory an earlier run
//! freed but the allocator kept hides the growth of the run after it. A
//! run measured on its own is measured in a child process of its own.
//!
//! And the machine's memory as a run found it (F094, M3 plan amendment
//! 7): the memory available and the page cache (`/proc/meminfo`), the
//! kernel's compaction stalls and transparent huge pages it couldn't
//! give (`/proc/vmstat`), and the huge pages' settings, read by one
//! reader ([`read`]) before and after a run and noted beside its
//! numbers, so that a bench that slowed under memory pressure says so.
//! hw-test's report, the playback benches' notes and the export
//! benches' notes all write them as [`MemoryRecord`] and
//! [`MemoryDeltas`] print.

use std::fmt;
use std::path::Path;

/// The file through which this process's peak resident set is reset.
pub const CLEAR_REFS: &str = "/proc/self/clear_refs";

/// The machine's memory counters, "Name: N kB" a line.
pub const MEMINFO: &str = "/proc/meminfo";

/// The kernel's event counters, "name N" a line.
pub const VMSTAT: &str = "/proc/vmstat";

/// When the kernel gives transparent huge pages: its choices, the one
/// in force bracketed.
pub const THP_ENABLED: &str = "/sys/kernel/mm/transparent_hugepage/enabled";

/// How hard it works to make them: its choices, the one in force
/// bracketed.
pub const THP_DEFRAG: &str = "/sys/kernel/mm/transparent_hugepage/defrag";

/// The machine's memory at one moment, each field `None` where its file
/// couldn't be read or doesn't hold it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryRecord {
    /// `MemAvailable`, in KiB: what can be had without swapping.
    pub mem_available_kib: Option<u64>,
    /// `Cached`, in KiB: the page cache.
    pub cached_kib: Option<u64>,
    /// `compact_stall`: times an allocation waited for the kernel to
    /// compact memory, since boot.
    pub compact_stall: Option<u64>,
    /// `thp_fault_fallback`: times a fault asked for a huge page and got
    /// small ones, since boot.
    pub thp_fault_fallback: Option<u64>,
    /// Transparent huge pages' setting, such as `madvise`.
    pub thp_enabled: Option<String>,
    /// Their defrag's, such as `madvise`.
    pub thp_defrag: Option<String>,
}

/// How a [`MemoryRecord`] changed over a run, each `None` where either
/// record lacks the field or a counter went down (the kernel was
/// restarted between them).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryDeltas {
    /// `MemAvailable`'s change, in KiB: negative where less was left.
    pub mem_available_kib: Option<i64>,
    /// `Cached`'s change, in KiB.
    pub cached_kib: Option<i64>,
    /// Compaction stalls over the run.
    pub compact_stall: Option<u64>,
    /// Huge pages asked for and not given over the run.
    pub thp_fault_fallback: Option<u64>,
}

impl MemoryRecord {
    /// The record the four files' texts hold: `meminfo`'s
    /// `MemAvailable` and `Cached` lines, by their whole names (never
    /// `MemFree` or `SwapCached`), `vmstat`'s `compact_stall` and
    /// `thp_fault_fallback` lines, by their whole names (never
    /// `thp_fault_fallback_charge`), and each huge page file's bracketed
    /// choice.
    pub fn parse(meminfo: &str, vmstat: &str, thp_enabled: &str, thp_defrag: &str) -> MemoryRecord {
        MemoryRecord {
            mem_available_kib: kib(meminfo, "MemAvailable"),
            cached_kib: kib(meminfo, "Cached"),
            compact_stall: count(vmstat, "compact_stall"),
            thp_fault_fallback: count(vmstat, "thp_fault_fallback"),
            thp_enabled: chosen(thp_enabled),
            thp_defrag: chosen(thp_defrag),
        }
    }

    /// How the machine's memory changed from `before` to this record.
    pub fn since(&self, before: &MemoryRecord) -> MemoryDeltas {
        let change = |after: Option<u64>, before: Option<u64>| {
            Some(i64::try_from(after?).ok()? - i64::try_from(before?).ok()?)
        };
        let rise = |after: Option<u64>, before: Option<u64>| after?.checked_sub(before?);
        MemoryDeltas {
            mem_available_kib: change(self.mem_available_kib, before.mem_available_kib),
            cached_kib: change(self.cached_kib, before.cached_kib),
            compact_stall: rise(self.compact_stall, before.compact_stall),
            thp_fault_fallback: rise(self.thp_fault_fallback, before.thp_fault_fallback),
        }
    }
}

/// The KiB of `meminfo`'s line named `name` exactly ("Name: N kB").
fn kib(meminfo: &str, name: &str) -> Option<u64> {
    meminfo.lines().find_map(|l| {
        let (key, value) = l.split_once(':')?;
        if key.trim() != name {
            return None;
        }
        value.trim().trim_end_matches("kB").trim().parse().ok()
    })
}

/// The count of `vmstat`'s line named `name` exactly ("name N").
fn count(vmstat: &str, name: &str) -> Option<u64> {
    vmstat.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        if words.next()? != name {
            return None;
        }
        words.next()?.parse().ok()
    })
}

/// The bracketed choice of a huge page file ("always [madvise] never"
/// reads "madvise").
fn chosen(text: &str) -> Option<String> {
    let (_, rest) = text.split_once('[')?;
    let (choice, _) = rest.split_once(']')?;
    Some(choice.to_owned())
}

/// The machine's memory now: [`MEMINFO`], [`VMSTAT`], [`THP_ENABLED`]
/// and [`THP_DEFRAG`] read, a file that can't be read leaving its
/// fields `None`. Never panics.
pub fn read() -> MemoryRecord {
    let text = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    MemoryRecord::parse(
        &text(MEMINFO),
        &text(VMSTAT),
        &text(THP_ENABLED),
        &text(THP_DEFRAG),
    )
}

/// `value` as `shown` writes it, or "not read".
fn or_not_read<T>(value: Option<T>, shown: impl FnOnce(T) -> String) -> String {
    value.map_or_else(|| "not read".to_owned(), shown)
}

/// KiB as MiB, rounded to a whole one.
fn mib(kib: u64) -> String {
    format!("{:.0} MiB", kib as f64 / 1024.0)
}

/// A change in KiB as MiB, signed, to a tenth.
fn mib_change(kib: i64) -> String {
    format!("{:+.1} MiB", kib as f64 / 1024.0)
}

/// One line: "MemAvailable 14208 MiB, Cached 9667 MiB, compact_stall
/// 1710, thp_fault_fallback 0, THP enabled madvise, defrag madvise",
/// "not read" for a field that is `None`.
impl fmt::Display for MemoryRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MemAvailable {}, Cached {}, compact_stall {}, thp_fault_fallback {}, THP enabled {}, \
             defrag {}",
            or_not_read(self.mem_available_kib, mib),
            or_not_read(self.cached_kib, mib),
            or_not_read(self.compact_stall, |n| n.to_string()),
            or_not_read(self.thp_fault_fallback, |n| n.to_string()),
            or_not_read(self.thp_enabled.as_deref(), str::to_owned),
            or_not_read(self.thp_defrag.as_deref(), str::to_owned),
        )
    }
}

/// One line: "MemAvailable -108.0 MiB, Cached +3.5 MiB, compact_stall
/// +2, thp_fault_fallback +0", "not read" for a change that is `None`.
impl fmt::Display for MemoryDeltas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MemAvailable {}, Cached {}, compact_stall {}, thp_fault_fallback {}",
            or_not_read(self.mem_available_kib, mib_change),
            or_not_read(self.cached_kib, mib_change),
            or_not_read(self.compact_stall, |n| format!("+{n}")),
            or_not_read(self.thp_fault_fallback, |n| format!("+{n}")),
        )
    }
}

/// Reset this process's peak resident memory through `clear_refs`
/// ([`CLEAR_REFS`]), run `f`, and return how far the peak rose above the
/// starting level, in KiB. `f` runs in any case; the result is None where
/// the peak cannot be reset or read.
pub fn peak_rss_growth_kib(clear_refs: &Path, f: impl FnOnce()) -> Option<u64> {
    let before = std::fs::write(clear_refs, "5")
        .ok()
        .and_then(|()| peak_rss_kib());
    f();
    Some(peak_rss_kib()?.saturating_sub(before?))
}

/// This process's peak resident set since it started or was last reset,
/// `VmHWM`, in KiB; None where `/proc/self/status` can't be read.
pub fn peak_rss_kib() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{at_least, must_fail};

    #[test]
    fn memory_growth_runs_its_closure_when_the_peak_cannot_be_reset() {
        let mut ran = false;
        let grew = peak_rss_growth_kib(Path::new("/nonexistent/clear_refs"), || ran = true);
        assert!(ran);
        assert_eq!(grew, None);
    }

    /// 64 MiB, written to so that every page is resident.
    fn touch_64_mib() {
        let v = vec![1u8; 64 << 20];
        assert_eq!(std::hint::black_box(&v)[v.len() - 1], 1);
    }

    #[test]
    fn memory_a_closure_touches_raises_the_peak() {
        let grew = peak_rss_growth_kib(Path::new(CLEAR_REFS), touch_64_mib);
        let Some(kib) = grew else {
            // A kernel without clear_refs, or a /proc that hides it:
            // nothing here can be measured, as the closure's run says.
            crate::not_run_here(format!("the peak's rise: {CLEAR_REFS} isn't writable"));
            return;
        };
        let held = at_least(kib, 60 << 10);
        assert_eq!(held.passes(), Some(true), "{held} KiB");
        // The control: a closure that touches nothing doesn't look like
        // one that does. The tests beside this one allocate far less.
        let idle = peak_rss_growth_kib(Path::new(CLEAR_REFS), || {}).unwrap();
        must_fail("a closure that touches nothing", at_least(idle, 60 << 10));
    }

    /// A meminfo, a vmstat and the two huge page files as the kernel
    /// writes them, each field's neighbours beside it.
    const MEMINFO_TEXT: &str = "MemTotal:       32768000 kB\n\
                                MemFree:         1000000 kB\n\
                                MemAvailable:    2000000 kB\n\
                                Buffers:           50000 kB\n\
                                Cached:          3000000 kB\n\
                                SwapCached:         4000 kB\n";
    const VMSTAT_TEXT: &str = "nr_free_pages 250000\n\
                               compact_stall 7\n\
                               compact_fail 1\n\
                               thp_fault_fallback 8\n\
                               thp_fault_fallback_charge 9\n";
    const ENABLED_TEXT: &str = "always [madvise] never\n";
    const DEFRAG_TEXT: &str = "always defer defer+madvise [madvise] never\n";

    /// Whether `r` holds the fields of the texts above.
    fn the_fields(r: &MemoryRecord) -> Result<(), String> {
        let want = MemoryRecord {
            mem_available_kib: Some(2_000_000),
            cached_kib: Some(3_000_000),
            compact_stall: Some(7),
            thp_fault_fallback: Some(8),
            thp_enabled: Some("madvise".into()),
            thp_defrag: Some("madvise".into()),
        };
        if *r == want {
            Ok(())
        } else {
            Err(format!("{r:?}"))
        }
    }

    /// Whether `d` has each of its four changes.
    fn every_change(d: &MemoryDeltas) -> Result<(), String> {
        let all = d.mem_available_kib.is_some()
            && d.cached_kib.is_some()
            && d.compact_stall.is_some()
            && d.thp_fault_fallback.is_some();
        if all { Ok(()) } else { Err(format!("{d:?}")) }
    }

    /// The memory reader (F094): fixed texts as the kernel writes them
    /// give each field, by its whole name; two records give each change;
    /// empty texts give none; and `read` on this machine gives
    /// MemAvailable and Cached (the record is printed). Controls: a
    /// reader of the test's own that takes the first "Mem" line after
    /// MemTotal, so MemFree for MemAvailable, given to the field check;
    /// and a record whose counter went down, given to the change check.
    #[test]
    fn meminfo_vmstat_and_thp_read_the_fields_hw_test_records() {
        let r = MemoryRecord::parse(MEMINFO_TEXT, VMSTAT_TEXT, ENABLED_TEXT, DEFRAG_TEXT);
        the_fields(&r).unwrap();
        assert_eq!(
            r.to_string(),
            "MemAvailable 1953 MiB, Cached 2930 MiB, compact_stall 7, thp_fault_fallback 8, \
             THP enabled madvise, defrag madvise"
        );

        let after = MemoryRecord {
            mem_available_kib: Some(1_000_000),
            cached_kib: Some(3_500_000),
            compact_stall: Some(10),
            thp_fault_fallback: Some(8),
            ..r.clone()
        };
        let d = after.since(&r);
        assert_eq!(
            d,
            MemoryDeltas {
                mem_available_kib: Some(-1_000_000),
                cached_kib: Some(500_000),
                compact_stall: Some(3),
                thp_fault_fallback: Some(0),
            }
        );
        every_change(&d).unwrap();
        assert_eq!(
            d.to_string(),
            "MemAvailable -976.6 MiB, Cached +488.3 MiB, compact_stall +3, thp_fault_fallback +0"
        );

        let none = MemoryRecord::parse("", "", "", "");
        assert_eq!(none, MemoryRecord::default());
        assert_eq!(none.since(&r), MemoryDeltas::default());
        assert_eq!(
            none.to_string(),
            "MemAvailable not read, Cached not read, compact_stall not read, thp_fault_fallback \
             not read, THP enabled not read, defrag not read"
        );

        let here = read();
        eprintln!("this machine: {here}");
        assert!(
            here.mem_available_kib.is_some() && here.cached_kib.is_some(),
            "{here:?}"
        );

        // Controls.
        let first_mem = |meminfo: &str| MemoryRecord {
            mem_available_kib: meminfo
                .lines()
                .filter(|l| l.starts_with("Mem") && !l.starts_with("MemTotal"))
                .find_map(|l| l.split_whitespace().nth(1)?.parse().ok()),
            ..r.clone()
        };
        must_fail(
            "MemFree read for MemAvailable",
            the_fields(&first_mem(MEMINFO_TEXT)),
        );
        let dropped = MemoryRecord {
            compact_stall: Some(6),
            ..r.clone()
        };
        must_fail("a counter that went down", every_change(&dropped.since(&r)));
    }
}
