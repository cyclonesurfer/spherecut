//! The export's audio (M2 plan section 8.5): the clip's first audio
//! stream, or its ambiX one when it has one, from the trim's start to its
//! end, handed to the writer on the encode stage's thread between video
//! frames, so that the muxer interleaves the two as it goes.
//!
//! Copy takes the source's packets as they are, at its own rate and
//! channels, cut exactly (media's [`AudioCopy`]): AAC and PCM. Anything
//! else, ambiX in a flat export, and a stream whose ticks aren't its
//! samples are encoded again instead, with a warning; PCM ambiX in a 360
//! export is refused, as YouTube takes it only in a MOV.
//!
//! AAC decodes the stream at 48 kHz and encodes it again. A 360 export
//! keeps first-order ambiX as four channels, labelled `4.0` (FFmpeg's AAC
//! encoder refuses an ambisonic layout) and without intensity stereo or
//! noise substitution, which would smear the components; the file says
//! ambiX in an `SA3D` box. A flat export hears ambiX as media's stereo
//! decode does (two cardioids at ±90°), and any other layout as stereo.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use spherecut_audio::ambix::rotate_block;
use spherecut_core::cancel::StopToken;
use spherecut_core::project::{AudioChoice, ClipId, MediaId, Orientation, Output, Project, Range};
use spherecut_core::time::{Rational, Rounding, Time};
use spherecut_media::audio::FfmpegAudio;
use spherecut_media::backend::{AudioChunk, AudioDecode, AudioOutFormat, AudioRequest, NextAudio};
use spherecut_media::copy::{AudioCopy, CopyError, NextCopied};
use spherecut_media::encode::{AudioSettings, AudioTrack, EncodeError, Mp4Writer};
use spherecut_media::motion::Stabilizer;
use spherecut_media::probe::{self, StreamKind};
use spherecut_sphere::DQuat;

use crate::error::{ExportError, Stage};
use crate::plan::{self, SequencePlan};
use crate::warning::{Warning, codes};

/// The sample rate the export encodes at, and then its movie timescale,
/// so that an edit can end on a sample (amendment 2 item 7). A copy keeps
/// the source's rate, and the movie's timescale is that.
pub(crate) const RATE: u32 = 48_000;

/// AAC's bitrate for stereo and for four channels of ambiX.
const STEREO_BITS: usize = 256_000;
const AMBIX_BITS: usize = 384_000;

/// The source stream an export's audio comes from, and what it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub stream: usize,
    /// Four channels of first-order ambiX, kept as they are.
    pub ambix: bool,
    /// The packets copied, rather than the samples encoded again.
    pub copy: Option<CopyPlan>,
}

/// How a turning feed turns its ambiX field with the picture (M4.9,
/// design 5.5): `R(clip_s) = O⁻¹ · S(clip_s)`, the output's orientation
/// `O` and the media's stabilisation `S`, if any. Kept beside the
/// [`Plan`], not in it: a `DQuat` has no `Eq`, nor a [`Stabilizer`]
/// `PartialEq`.
#[derive(Clone)]
pub(crate) struct Turn {
    /// The media's stabiliser, or none.
    pub stab: Option<Arc<Stabilizer>>,
    /// The output's orientation `O`, the sequence's `Orientation` as a
    /// quaternion.
    pub output: DQuat,
}

impl std::fmt::Debug for Turn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Turn")
            .field("stab", &self.stab.as_ref().map(|s| s.info()))
            .field("output", &self.output)
            .finish()
    }
}

impl Turn {
    /// The turn of an ambiX field kept in `output` (a 360 export) whose
    /// picture is turned by `stab`: `None` for a flat output, and where
    /// nothing turns (no stabiliser and the identity orientation), so
    /// that such a feed is the one it was before M4.9.
    pub fn of(stab: Option<&Arc<Stabilizer>>, output: &Output) -> Option<Turn> {
        let Output::Equirect { orientation, .. } = output else {
            return None;
        };
        (stab.is_some() || *orientation != Orientation::IDENTITY).then(|| Turn {
            stab: stab.cloned(),
            output: orientation.quat(),
        })
    }

    /// `R` at clip time `clip_s`: `O⁻¹ · S(clip_s)`, `S` the identity
    /// with no stabiliser. A source direction `d` in the rig is drawn at
    /// `S · d` in the display (D109's `S⁻¹ · q` view), and the equirect
    /// output's view `O` shows display direction `e` at `O⁻¹ · e`: so the
    /// field turns by `O⁻¹ · S` to stay on its source in the picture.
    pub fn at(&self, clip_s: f64) -> DQuat {
        let s = self
            .stab
            .as_ref()
            .map_or(DQuat::IDENTITY, |st| st.at_clip(clip_s));
        (self.output.inverse() * s).normalize()
    }
}

/// Whether the picture of a 360 export into `output` turns, so that an
/// ambiX field kept in it must turn too (`choose`'s `turns`, design 5.5):
/// an equirect output whose orientation isn't the identity, or a media
/// with a stabiliser (`stabilised`, asked only when the orientation
/// doesn't already say). Never for a flat output, which hears ambiX as
/// stereo. The run, `needed_bytes` and `planned` all ask it, so that they
/// agree on copy or encode.
pub(crate) fn turns(output: &Output, stabilised: impl FnOnce() -> bool) -> bool {
    match output {
        Output::Equirect { orientation, .. } => {
            *orientation != Orientation::IDENTITY || stabilised()
        }
        Output::Flat { .. } => false,
    }
}

/// What a copied stream is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopyPlan {
    /// FFmpeg's name for its codec.
    pub codec: String,
    pub rate: u32,
    pub channels: u16,
    /// Bits a second ([`AudioCopy::bit_rate`]).
    pub bits: u64,
}

impl Plan {
    pub fn channels(&self) -> u16 {
        match &self.copy {
            Some(c) => c.channels,
            None if self.ambix => 4,
            None => 2,
        }
    }

    /// What the report calls the writer's audio: `copy`, or the encoder.
    pub fn encoder(&self) -> &'static str {
        if self.copy.is_some() { "copy" } else { "aac" }
    }

    /// FFmpeg's name for the codec the file's audio is in.
    pub fn codec(&self) -> &str {
        self.copy.as_ref().map_or("aac", |c| c.codec.as_str())
    }

    /// The file's sample rate.
    pub fn rate(&self) -> u32 {
        self.copy.as_ref().map_or(RATE, |c| c.rate)
    }

    /// Bits a second, for an estimate of the file's size.
    pub fn bits(&self) -> u64 {
        match &self.copy {
            Some(c) => c.bits,
            None => self.settings().bit_rate as u64,
        }
    }

    pub fn settings(&self) -> AudioSettings {
        let mut options = vec![("aac_pns".to_string(), "0".to_string())];
        if self.ambix {
            options.push(("aac_is".into(), "0".into()));
        }
        AudioSettings {
            encoder: "aac".into(),
            sample_rate: RATE,
            channels: u32::from(self.channels()),
            bit_rate: if self.ambix { AMBIX_BITS } else { STEREO_BITS },
            options,
        }
    }
}

/// Why `path`'s audio can't be copied into `output` as it is, or `None`
/// when it can: what the export window says beside a greyed Copy (M2
/// plan section 10.6). It reads the file's header, so never on the UI
/// thread.
///
/// It counts `output`'s orientation (an oriented 360 export turns the
/// picture, so its ambiX is encoded again) but assumes the media has no
/// stabiliser; [`copy_refusal_turning`] is the same answer told the whole
/// of `turns`, so the window agrees with `planned` and the run (M4.9
/// design 5.5), and the app's export window asks that one.
pub fn copy_refusal(path: &Path, output: &Output) -> Option<String> {
    copy_refusal_turning(path, output, turns(output, || false))
}

/// [`copy_refusal`], told whether the picture turns: the media has a
/// stabiliser, or `output` is equirect with an orientation other than the
/// identity (`turns` as `choose` takes it; M4.9 design 5.5). ambiX that
/// turns is encoded again, so its Copy is refused in `AUDIO_ENCODED`'s
/// words.
pub fn copy_refusal_turning(path: &Path, output: &Output, turns: bool) -> Option<String> {
    match choose(path, AudioChoice::Copy, output, turns) {
        Ok((Some(plan), _)) if plan.copy.is_some() => None,
        Ok((_, warnings)) => Some(
            warnings
                .into_iter()
                .find(|w| w.code == codes::AUDIO_ENCODED || w.code == codes::NO_AUDIO)
                .map_or_else(|| "the audio is encoded again".to_owned(), |w| w.message),
        ),
        Err(e) => Some(e.to_string()),
    }
}

/// What the export does with `path`'s audio for `choice` into `output`:
/// the plan, `None` for no audio, and what it did that wasn't asked.
/// `turns` says the picture turns (the media has a stabiliser, or the
/// output is equirect with an orientation other than the identity:
/// [`turns`]), so that an ambiX field kept in a 360 export is turned with
/// it (M4.9 design 5.5, D111): its copy is refused, as a copy can't be
/// turned, and it is encoded again with an `AUDIO_ENCODED` warning.
/// `AMBIX_NOT_TURNED` is no longer raised (its code stays listed, D27).
pub(crate) fn choose(
    path: &Path,
    choice: AudioChoice,
    output: &Output,
    turns: bool,
) -> Result<(Option<Plan>, Vec<Warning>), ExportError> {
    let mut warnings = Vec::new();
    if choice == AudioChoice::None {
        return Ok((None, warnings));
    }
    let Some((stream, ambix_source)) = stream_of(path)? else {
        warnings.push(Warning::new(codes::NO_AUDIO, "the clip has no audio"));
        return Ok((None, warnings));
    };
    let ambix = ambix_source && matches!(output, Output::Equirect { .. });
    let mut copy = None;
    if choice == AudioChoice::Copy {
        // Never interrupted: it reads only the file's header.
        let opened = AudioCopy::open(path, stream, Arc::new(AtomicBool::new(false)));
        match opened {
            Ok(_) if ambix_source && !ambix => warnings.push(Warning::new(
                codes::AUDIO_ENCODED,
                "the ambiX audio is encoded again as stereo AAC: a flat export can't carry ambiX",
            )),
            Ok(c) if c.is_pcm() && ambix => {
                return Err(ExportError::Invalid(format!(
                    "the clip's ambiX audio is {}, which can't be copied into a 360 MP4: YouTube \
                     takes PCM spatial audio only in a MOV. Choose AAC",
                    c.codec()
                )));
            }
            Ok(_) if ambix && turns => warnings.push(Warning::new(
                codes::AUDIO_ENCODED,
                "the ambiX audio is encoded again to turn it with the picture",
            )),
            Ok(c) => {
                copy = Some(CopyPlan {
                    codec: c.codec().to_owned(),
                    rate: c.rate(),
                    channels: c.channels(),
                    bits: c.bit_rate(),
                });
            }
            Err(CopyError::Refused(why)) => {
                warnings.push(Warning::new(
                    codes::AUDIO_ENCODED,
                    format!("the audio is encoded again as AAC: {why}"),
                ));
            }
            Err(CopyError::Media(e)) => {
                return Err(ExportError::failed(
                    Stage::Decode,
                    None,
                    format!("the audio: {e}"),
                ));
            }
        }
    }
    Ok((
        Some(Plan {
            stream,
            ambix,
            copy,
        }),
        warnings,
    ))
}

/// The audio stream of `path` an export takes, by its index, and whether
/// it is first-order ambiX: its first-order ambiX stream where it has
/// one, else its first audio stream; `None` for a file with no audio.
fn stream_of(path: &Path) -> Result<Option<(usize, bool)>, ExportError> {
    let report = probe::probe(path)
        .map_err(|e| ExportError::failed(Stage::Decode, None, format!("reading the audio: {e}")))?;
    let audio: Vec<_> = report
        .streams
        .iter()
        .filter(|s| s.kind == StreamKind::Audio)
        .collect();
    let is_ambix = |s: &&&probe::StreamInfo| {
        s.audio.as_ref().is_some_and(|a| a.channels == 4)
            && s.spherical
                .spatial_audio
                .as_ref()
                .is_some_and(|sa| sa.is_ambix() && sa.ambisonic_order == 1)
    };
    Ok(audio
        .iter()
        .find(is_ambix)
        .or(audio.first())
        .map(|s| (s.index, is_ambix(&s))))
}

/// A clip a sequence's export hears (m5-plan 4, D122): a clip on an
/// unmuted audio track, or a clip on an unmuted video track with no link
/// (a linked video clip is heard through its audio clip), over its span
/// within the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heard {
    pub clip: ClipId,
    pub media: MediaId,
    pub path: PathBuf,
    /// Its media's audio stream, by index ([`stream_of`]).
    pub stream: usize,
    /// That stream is first-order ambiX.
    pub ambix: bool,
    /// The clip's media times heard.
    pub source: Range,
    /// The export's samples at [`RATE`] it fills: from `first`, `count`
    /// of them, each end rounded once from its exact time in the export
    /// (never from the clip before it), so that no cut drifts.
    pub first: u64,
    pub count: u64,
}

/// The sample at [`RATE`] that export time `t` falls on.
fn export_sample(t: Time) -> Result<u64, ExportError> {
    Ok(u64::try_from(sample(t, RATE)?).unwrap_or(0))
}

/// The samples at [`RATE`] in `length`, rounded once.
pub(crate) fn samples_in(length: Time) -> Result<u64, ExportError> {
    export_sample(length)
}

/// A sequence's mixed audio: its plan and the clips it hears, or `None`
/// for none, with the warnings.
pub(crate) type Mix = (Option<(Plan, Vec<Heard>)>, Vec<Warning>);

/// What the export of a sequence that isn't M2's one clip at 0 does with
/// its audio for `choice` into `output` (m5-plan 4, D122): `None` for no
/// audio, else AAC at 48 kHz, the sum of every clip it hears
/// ([`Heard`]), silence elsewhere, a media without audio adding
/// nothing; first-order ambiX (four channels) only when every clip it
/// hears is ambiX and the output is 360, else stereo, with a
/// [`codes::STEREO_MIX`] warning where some of them are ambiX in a 360
/// output. Copy can't join clips, so it is AAC with an
/// [`codes::AUDIO_MIXED`] warning. The plan's `stream` is the first
/// clip's.
pub(crate) fn choose_mix(
    project: &Project,
    plan: &SequencePlan,
    choice: AudioChoice,
    output: &Output,
) -> Result<Mix, ExportError> {
    let mut warnings = Vec::new();
    if choice == AudioChoice::None {
        return Ok((None, warnings));
    }
    if choice == AudioChoice::Copy {
        warnings.push(Warning::new(
            codes::AUDIO_MIXED,
            "the sequence's audio is mixed from its clips and encoded as AAC: a copy can't \
             join clips",
        ));
    }
    let span = plan.span();
    let sequence = project.the_sequence();
    let mut streams: Vec<(MediaId, Option<(usize, bool)>)> = Vec::new();
    let mut heard = Vec::new();
    let in_export = |t: Time| -> Result<u64, ExportError> {
        let t = t.clamp(span.start, span.end);
        export_sample(
            t.checked_sub(span.start)
                .map_err(|e| ExportError::Invalid(format!("the sequence's audio: {e}")))?,
        )
    };
    // The clips heard: on unmuted tracks, but a video clip linked to an
    // audio clip (core's rule, which playback's mix reads too).
    for c in plan::heard(sequence) {
        let (from, to) = (c.at.max(span.start), c.end().min(span.end));
        if from >= to {
            continue;
        }
        let Some(media) = project.media_by_id(c.media) else {
            return Err(ExportError::Invalid(format!(
                "clip {}'s media {} isn't in the project",
                c.id, c.media
            )));
        };
        let stream = match streams.iter().find(|(m, _)| *m == c.media) {
            Some((_, s)) => *s,
            None => {
                let s = stream_of(&media.path)?;
                streams.push((c.media, s));
                s
            }
        };
        let Some((stream, ambix)) = stream else {
            continue;
        };
        let (first, last) = (in_export(from)?, in_export(to)?);
        if last <= first {
            continue;
        }
        heard.push(Heard {
            clip: c.id,
            media: c.media,
            path: media.path.clone(),
            stream,
            ambix,
            source: Range {
                start: c.source_time(from),
                end: c.source_time(to),
            },
            first,
            count: last - first,
        });
    }
    heard.sort_by_key(|h| (h.first, h.clip));
    let Some(lead) = heard.first() else {
        warnings.push(Warning::new(
            codes::NO_AUDIO,
            "no clip the sequence plays has audio",
        ));
        return Ok((None, warnings));
    };
    let sphere = matches!(output, Output::Equirect { .. });
    let ambix = sphere && heard.iter().all(|h| h.ambix);
    if sphere
        && !ambix
        && heard.iter().any(|h| h.ambix)
        && let Some(h) = heard.iter().find(|h| !h.ambix)
    {
        warnings.push(Warning::new(
            codes::STEREO_MIX,
            format!(
                "the sequence's audio is mixed to stereo: clip {}'s media has no first-order \
                 ambiX, and ambiX is kept only when every clip heard has it",
                h.clip
            ),
        ));
    }
    let plan = Plan {
        stream: lead.stream,
        ambix,
        copy: None,
    };
    Ok((Some((plan, heard)), warnings))
}

/// The sample `t` falls on, at `rate`.
fn sample(t: Time, rate: u32) -> Result<i64, ExportError> {
    t.as_rational()
        .checked_mul(Rational::from_integer(i64::from(rate)))
        .map(|r| r.round(Rounding::Nearest))
        .map_err(|e| ExportError::Invalid(format!("the trim's audio: {e}")))
}

/// The trim's audio, handed to the writer as far as each video frame
/// needs: decoded for the encoder, or copied; or a sequence's clips
/// mixed for the encoder.
#[derive(Debug)]
pub(crate) enum Feed {
    Decode(Decoded),
    Copy(Copying),
    Mix(Mixed),
}

impl Feed {
    /// `path`'s audio for `plan`, from `trim`'s start on the clip's axis,
    /// whose 0 is the video's first frame, at `origin` in the file;
    /// turned by `turn` when it is one (only a decoded feed: `choose`
    /// refuses copy where the field turns).
    pub fn open(
        path: &Path,
        plan: &Plan,
        turn: Option<Turn>,
        trim: Range,
        origin: Time,
        interrupt: Arc<AtomicBool>,
        token: &StopToken,
    ) -> Result<Feed, ExportError> {
        match plan.copy {
            None => {
                Decoded::open(path, plan, turn, trim, origin, interrupt, token).map(Feed::Decode)
            }
            Some(_) => Copying::open(path, plan, trim, origin, interrupt).map(Feed::Copy),
        }
    }

    /// A sequence's `heard` clips mixed for `plan` (which encodes), over
    /// `total` samples at [`RATE`] (m5-plan 4, D122): each clip's decoder
    /// opens as the mix reaches its first sample.
    pub fn mix(plan: &Plan, parts: Vec<Part>, total: u64, interrupt: Arc<AtomicBool>) -> Feed {
        let mut parts = parts;
        parts.sort_by_key(|p| (p.heard.first, p.heard.clip));
        Feed::Mix(Mixed {
            settings: plan.settings(),
            channels: usize::from(plan.channels()),
            ambix: plan.ambix,
            total,
            pushed: 0,
            parts,
            next: 0,
            open: Vec::new(),
            interrupt,
            ended_at: None,
        })
    }

    /// The writer's audio track.
    pub fn track(&self) -> AudioTrack<'_> {
        match self {
            Feed::Decode(d) => AudioTrack::Encode(&d.settings),
            Feed::Copy(c) => AudioTrack::Copy(&c.copy),
            Feed::Mix(m) => AudioTrack::Encode(&m.settings),
        }
    }

    pub fn rate(&self) -> u32 {
        match self {
            Feed::Decode(_) | Feed::Mix(_) => RATE,
            Feed::Copy(c) => c.copy.rate(),
        }
    }

    /// Samples in all: the trim's length at the rate, to within a sample.
    pub fn total(&self) -> u64 {
        match self {
            Feed::Decode(d) => d.total,
            Feed::Copy(c) => c.total,
            Feed::Mix(m) => m.total,
        }
    }

    /// What to say when the source's audio ran out before the trim's end.
    pub fn ended_early(&self) -> Option<Warning> {
        let at = |samples: u64| samples as f64 / f64::from(self.rate());
        match self {
            Feed::Decode(d) => d.ended_at.map(|s| {
                format!(
                    "the clip's audio ends {:.3} s into the export: silence after",
                    at(s)
                )
            }),
            Feed::Copy(c) => c.ended_at.map(|s| {
                format!(
                    "the clip's audio ends {:.3} s into the export, and so does the copy",
                    at(s)
                )
            }),
            Feed::Mix(m) => m.ended_at.map(|(clip, s)| {
                format!(
                    "clip {clip}'s audio ends {:.3} s into the export: silence after",
                    at(s)
                )
            }),
        }
        .map(|m| Warning::new(codes::AUDIO_ENDS_EARLY, m))
    }

    /// Hand the writer the samples up to export time `upto`, or all of
    /// them. `false` when stopped.
    pub fn feed(
        &mut self,
        writer: &mut Mp4Writer,
        upto: Option<Time>,
        token: &StopToken,
    ) -> Result<bool, ExportError> {
        let upto = match upto {
            Some(t) => u64::try_from(sample(t, self.rate())?).unwrap_or(0),
            None => u64::MAX,
        };
        match self {
            Feed::Decode(d) => d.feed(writer, upto, token),
            Feed::Copy(c) => c.feed(writer, upto, token),
            Feed::Mix(m) => m.feed(writer, upto, token),
        }
    }
}

/// The trim's packets, copied.
#[derive(Debug)]
pub(crate) struct Copying {
    copy: AudioCopy,
    /// Samples in all.
    total: u64,
    /// A packet read but not yet due.
    held: Option<spherecut_media::copy::Copied>,
    /// Where the last packet written ends.
    written: u64,
    done: bool,
    /// Where the stream ended, before the trim's end.
    ended_at: Option<u64>,
}

impl Copying {
    fn open(
        path: &Path,
        plan: &Plan,
        trim: Range,
        origin: Time,
        interrupt: Arc<AtomicBool>,
    ) -> Result<Copying, ExportError> {
        let failed = |e: &dyn std::fmt::Display| {
            ExportError::failed(Stage::Decode, None, format!("the audio: {e}"))
        };
        let mut copy = AudioCopy::open(path, plan.stream, interrupt).map_err(|e| failed(&e))?;
        let rate = copy.rate();
        // The trim on the stream's own axis, where the video's first frame
        // is at `origin`.
        let in_file = |t: Time| {
            origin
                .checked_add(t)
                .map_err(|e| ExportError::Invalid(format!("the trim's audio: {e}")))
                .and_then(|t| sample(t, rate))
        };
        let (start, end) = (in_file(trim.start)?, in_file(trim.end)?);
        copy.cut(start, end).map_err(|e| failed(&e))?;
        Ok(Copying {
            copy,
            total: u64::try_from(end - start).unwrap_or(0),
            held: None,
            written: 0,
            done: false,
            ended_at: None,
        })
    }

    /// Write the packets that start before sample `upto`.
    fn feed(
        &mut self,
        writer: &mut Mp4Writer,
        upto: u64,
        token: &StopToken,
    ) -> Result<bool, ExportError> {
        loop {
            let c = match self.held.take() {
                Some(c) => c,
                None if self.done => return Ok(true),
                None => match self.copy.next_packet() {
                    Ok(NextCopied::Packet(c)) => c,
                    Ok(NextCopied::End) => {
                        self.done = true;
                        if self.written < self.total {
                            self.ended_at = Some(self.written);
                        }
                        return Ok(true);
                    }
                    Ok(NextCopied::Stopped) => return Ok(false),
                    Err(_) if token.is_stopped() => return Ok(false),
                    Err(e) => return Err(self.failed(Stage::Decode, e.to_string())),
                },
            };
            if u64::try_from(c.pts()).is_ok_and(|p| p >= upto) {
                self.held = Some(c);
                return Ok(true);
            }
            self.written = u64::try_from(c.pts() + c.duration()).unwrap_or(0);
            writer.push_copied(c).map_err(|e| {
                let stage = if matches!(e, EncodeError::Write(_)) {
                    Stage::File
                } else {
                    Stage::Mux
                };
                self.failed(stage, e.to_string())
            })?;
        }
    }

    fn failed(&self, stage: Stage, message: String) -> ExportError {
        let at = Rational::new(self.written as i64, i64::from(self.copy.rate()))
            .map_or(Time::ZERO, Time::seconds);
        ExportError::failed(stage, Some(at), format!("the audio: {message}"))
    }
}

/// The trim's audio, decoded at [`RATE`] for the encoder.
#[derive(Debug)]
pub(crate) struct Decoded {
    settings: AudioSettings,
    dec: FfmpegAudio,
    channels: usize,
    /// Output samples in all: the trim's length at [`RATE`], to within a
    /// sample.
    total: u64,
    /// Output samples pushed so far.
    pushed: u64,
    /// What is left of the last chunk, and where in it.
    held: Option<(AudioChunk, usize)>,
    /// The output sample the next one decoded is, on the clip's axis.
    next: i64,
    /// Where the stream ended, before the trim's end.
    ended_at: Option<u64>,
    /// The trim's first output sample on the clip's axis: the block
    /// pushed after `pushed` samples starts at clip time `(first +
    /// pushed) / RATE`.
    first: i64,
    /// How the ambiX field turns with the picture, if it does: only a
    /// four-channel ambiX feed keeps one.
    turn: Option<Turn>,
}

impl Decoded {
    fn open(
        path: &Path,
        plan: &Plan,
        turn: Option<Turn>,
        trim: Range,
        origin: Time,
        interrupt: Arc<AtomicBool>,
        token: &StopToken,
    ) -> Result<Decoded, ExportError> {
        let req = AudioRequest {
            stream: Some(plan.stream),
            out: AudioOutFormat {
                rate: RATE,
                channels: plan.channels(),
            },
            origin: Some(origin),
            interrupt,
        };
        let open = if plan.ambix {
            FfmpegAudio::open_unmixed(path, &req)
        } else {
            FfmpegAudio::open(path, &req)
        };
        let decode_err = |e: &dyn std::fmt::Display| {
            ExportError::failed(Stage::Decode, None, format!("the audio: {e}"))
        };
        let mut dec = open.map_err(|e| decode_err(&e))?;
        let channels = usize::from(dec.info().channels);
        if plan.ambix && channels != 4 {
            return Err(decode_err(&format!(
                "an ambiX stream decodes {channels} channels"
            )));
        }
        let (first, end) = (sample(trim.start, RATE)?, sample(trim.end, RATE)?);
        dec.seek(trim.start, token).map_err(|e| decode_err(&e))?;
        Ok(Decoded {
            settings: plan.settings(),
            dec,
            channels: usize::from(plan.channels()),
            total: u64::try_from(end - first).unwrap_or(0),
            pushed: 0,
            held: None,
            next: first,
            ended_at: None,
            first,
            turn: turn.filter(|_| plan.ambix),
        })
    }

    /// Push the samples up to output sample `upto` (at most the total).
    /// `false` when stopped.
    fn feed(
        &mut self,
        writer: &mut Mp4Writer,
        upto: u64,
        token: &StopToken,
    ) -> Result<bool, ExportError> {
        let upto = upto.min(self.total);
        while self.pushed < upto {
            let want = (upto - self.pushed) as usize;
            let (chunk, at) = match self.held.take() {
                Some(h) => h,
                None if self.ended_at.is_some() => {
                    self.push(writer, None, want)?;
                    continue;
                }
                None => match self.dec.next_chunk(token) {
                    Ok(NextAudio::Chunk(c)) => {
                        if c.start != self.next {
                            return Err(self.failed(format!(
                                "a chunk at sample {} where {} should be",
                                c.start, self.next
                            )));
                        }
                        self.next += (c.data.len() / self.channels.max(1)) as i64;
                        (c, 0)
                    }
                    Ok(NextAudio::End) => {
                        self.ended_at = Some(self.pushed);
                        continue;
                    }
                    Ok(NextAudio::Stopped) => return Ok(false),
                    Err(_) if token.is_stopped() => return Ok(false),
                    Err(e) => return Err(self.failed(e.to_string())),
                },
            };
            let frames = chunk.data.len() / self.channels.max(1);
            let n = (frames - at).min(want);
            let interleaved = &chunk.data[at * self.channels..(at + n) * self.channels];
            self.push(writer, Some(interleaved), n)?;
            if at + n < frames {
                self.held = Some((chunk, at + n));
            }
        }
        Ok(true)
    }

    /// Push `n` frames of `interleaved`, or of silence; a turning feed's
    /// frames turned first by `R` from this block's first sample's clip
    /// time to the next block's, slerped at every sample
    /// ([`spherecut_audio::ambix::rotate_block`]).
    fn push(
        &mut self,
        writer: &mut Mp4Writer,
        interleaved: Option<&[f32]>,
        n: usize,
    ) -> Result<(), ExportError> {
        let turned = match (&self.turn, interleaved) {
            (Some(turn), Some(d)) if self.channels == 4 => {
                let at = |k: u64| (self.first as f64 + k as f64) / f64::from(RATE);
                let (from, to) = (at(self.pushed), at(self.pushed + n as u64));
                let mut frames: Vec<[f32; 4]> = d.as_chunks::<4>().0.to_vec();
                rotate_block(&mut frames, turn.at(from), turn.at(to));
                Some(frames.concat())
            }
            _ => None,
        };
        let interleaved = turned.as_deref().or(interleaved);
        let planar: Vec<Vec<f32>> = (0..self.channels)
            .map(|c| match interleaved {
                Some(d) => d.iter().skip(c).step_by(self.channels).copied().collect(),
                None => vec![0.0; n],
            })
            .collect();
        writer.push_audio(&planar).map_err(|e| {
            let stage = if matches!(e, EncodeError::Write(_)) {
                Stage::File
            } else {
                Stage::Encode
            };
            ExportError::failed(stage, Some(self.time()), format!("the audio: {e}"))
        })?;
        self.pushed += n as u64;
        Ok(())
    }

    /// The export's time at the next sample.
    fn time(&self) -> Time {
        Rational::new(self.pushed as i64, i64::from(RATE)).map_or(Time::ZERO, Time::seconds)
    }

    fn failed(&self, message: String) -> ExportError {
        ExportError::failed(
            Stage::Decode,
            Some(self.time()),
            format!("the audio: {message}"),
        )
    }
}

/// A heard clip as the mix reads it: where its file's clip axis starts
/// (the video's first frame, as its media's decoder opened), and how its
/// ambiX field turns with the picture, when the mix keeps ambiX.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub heard: Heard,
    pub origin: Time,
    pub turn: Option<Turn>,
}

/// The samples the mix sums at a time.
const MIX_BLOCK: u64 = 4096;

/// A sequence's clips mixed at [`RATE`] for the encoder (m5-plan 4, D122).
#[derive(Debug)]
pub(crate) struct Mixed {
    settings: AudioSettings,
    channels: usize,
    /// Four channels of first-order ambiX, each clip's read unmixed.
    ambix: bool,
    /// Output samples in all: the export's span at [`RATE`].
    total: u64,
    /// Output samples pushed so far.
    pushed: u64,
    /// By first sample: those before `next` are open or done.
    parts: Vec<Part>,
    next: usize,
    open: Vec<Reading>,
    interrupt: Arc<AtomicBool>,
    /// The first clip whose audio ended before its span, and where in the
    /// export.
    ended_at: Option<(ClipId, u64)>,
}

/// One heard clip's audio as the mix reads it.
#[derive(Debug)]
struct Reading {
    part: Part,
    dec: FfmpegAudio,
    channels: usize,
    /// What is left of the last chunk, and where in it.
    held: Option<(AudioChunk, usize)>,
    /// The sample the next chunk starts at, on the clip's axis.
    next: i64,
    /// The clip's first sample heard, on the clip's axis.
    first: i64,
    /// Samples given to the mix so far.
    given: u64,
    /// The stream ended, after this many samples given.
    ended: Option<u64>,
}

impl Reading {
    fn open(
        part: &Part,
        channels: usize,
        ambix: bool,
        interrupt: Arc<AtomicBool>,
        token: &StopToken,
    ) -> Result<Reading, ExportError> {
        let h = &part.heard;
        let failed = |e: &dyn std::fmt::Display| {
            ExportError::failed(Stage::Decode, None, format!("clip {}'s audio: {e}", h.clip))
        };
        let req = AudioRequest {
            stream: Some(h.stream),
            out: AudioOutFormat {
                rate: RATE,
                channels: channels as u16,
            },
            origin: Some(part.origin),
            interrupt,
        };
        let open = if ambix {
            FfmpegAudio::open_unmixed(&h.path, &req)
        } else {
            FfmpegAudio::open(&h.path, &req)
        };
        let mut dec = open.map_err(|e| failed(&e))?;
        // The mixed opener gives `channels` whatever the stream holds; an
        // unmixed one gives the stream's own, which must be ambiX's four.
        let got = usize::from(dec.info().channels);
        if ambix && got != channels {
            return Err(failed(&format!(
                "it decodes {got} channels, not {channels}"
            )));
        }
        let first = sample(h.source.start, RATE)?;
        dec.seek(h.source.start, token).map_err(|e| failed(&e))?;
        Ok(Reading {
            part: part.clone(),
            dec,
            channels,
            held: None,
            next: first,
            first,
            given: 0,
            ended: None,
        })
    }

    /// The export's sample after the clip's last.
    fn end(&self) -> u64 {
        self.part.heard.first + self.part.heard.count
    }

    /// The clip's next `n` samples added into `out` (`n` frames of the
    /// mix's channels), silence once its stream has ended; turned first
    /// by its `turn` from the first sample's clip time to the next
    /// block's, as a turning feed's are. `false` when stopped.
    fn add(&mut self, out: &mut [f32], n: usize, token: &StopToken) -> Result<bool, ExportError> {
        let ch = self.channels;
        let mut got: Vec<f32> = Vec::with_capacity(n * ch);
        while got.len() < n * ch {
            let want = n - got.len() / ch;
            let (chunk, at) = match self.held.take() {
                Some(h) => h,
                None if self.ended.is_some() => {
                    got.resize(n * ch, 0.0);
                    break;
                }
                None => match self.dec.next_chunk(token) {
                    Ok(NextAudio::Chunk(c)) => {
                        if c.start != self.next {
                            return Err(self.failed(format!(
                                "a chunk at sample {} where {} should be",
                                c.start, self.next
                            )));
                        }
                        self.next += (c.data.len() / ch.max(1)) as i64;
                        (c, 0)
                    }
                    Ok(NextAudio::End) => {
                        self.ended = Some(self.given + (got.len() / ch) as u64);
                        continue;
                    }
                    Ok(NextAudio::Stopped) => return Ok(false),
                    Err(_) if token.is_stopped() => return Ok(false),
                    Err(e) => return Err(self.failed(e.to_string())),
                },
            };
            let frames = chunk.data.len() / ch.max(1);
            let k = (frames - at).min(want);
            got.extend_from_slice(&chunk.data[at * ch..(at + k) * ch]);
            if at + k < frames {
                self.held = Some((chunk, at + k));
            }
        }
        if let Some(turn) = &self.part.turn
            && ch == 4
        {
            let time = |k: u64| (self.first as f64 + k as f64) / f64::from(RATE);
            let (from, to) = (time(self.given), time(self.given + n as u64));
            let mut frames: Vec<[f32; 4]> = got.as_chunks::<4>().0.to_vec();
            rotate_block(&mut frames, turn.at(from), turn.at(to));
            got = frames.concat();
        }
        for (o, g) in out.iter_mut().zip(&got) {
            *o += g;
        }
        self.given += n as u64;
        Ok(true)
    }

    fn failed(&self, message: String) -> ExportError {
        let at = Rational::new((self.part.heard.first + self.given) as i64, i64::from(RATE))
            .map_or(Time::ZERO, Time::seconds);
        ExportError::failed(
            Stage::Decode,
            Some(at),
            format!("clip {}'s audio: {message}", self.part.heard.clip),
        )
    }
}

impl Mixed {
    /// Push the mix up to output sample `upto` (at most the total).
    /// `false` when stopped.
    fn feed(
        &mut self,
        writer: &mut Mp4Writer,
        upto: u64,
        token: &StopToken,
    ) -> Result<bool, ExportError> {
        let upto = upto.min(self.total);
        while self.pushed < upto {
            let n = (upto - self.pushed).min(MIX_BLOCK);
            let end = self.pushed + n;
            while let Some(p) = self.parts.get(self.next)
                && p.heard.first < end
            {
                let r = Reading::open(p, self.channels, self.ambix, self.interrupt.clone(), token)?;
                self.open.push(r);
                self.next += 1;
            }
            let ch = self.channels;
            let mut mix = vec![0.0f32; n as usize * ch];
            for r in &mut self.open {
                let (a, b) = (r.part.heard.first.max(self.pushed), r.end().min(end));
                if a >= b {
                    continue;
                }
                let off = (a - self.pushed) as usize;
                let len = (b - a) as usize;
                if !r.add(&mut mix[off * ch..(off + len) * ch], len, token)? {
                    return Ok(false);
                }
            }
            for r in &self.open {
                if let Some(given) = r.ended
                    && given < r.part.heard.count
                    && self.ended_at.is_none()
                {
                    self.ended_at = Some((r.part.heard.clip, r.part.heard.first + given));
                }
            }
            self.open.retain(|r| r.end() > end);
            let planar: Vec<Vec<f32>> = (0..ch)
                .map(|c| mix.iter().skip(c).step_by(ch).copied().collect())
                .collect();
            writer.push_audio(&planar).map_err(|e| {
                let stage = if matches!(e, EncodeError::Write(_)) {
                    Stage::File
                } else {
                    Stage::Encode
                };
                let at = Rational::new(self.pushed as i64, i64::from(RATE))
                    .map_or(Time::ZERO, Time::seconds);
                ExportError::failed(stage, Some(at), format!("the audio: {e}"))
            })?;
            self.pushed = end;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use spherecut_core::FrameRate;
    use spherecut_core::project::{
        Caps, ClipId, Edit, Fingerprint, INITIAL_VIEW, Media, MediaVideo, Source, Stabilize,
        timeline,
    };

    use super::*;

    /// Each heard clip's samples start where its cut falls in the
    /// export, rounded once from the cut's exact time, and end where the
    /// next begins (the M5.2 review's eighth finding: the export's test of
    /// the mix at cuts can't tell this from rounding each clip's length):
    /// a 29.97 fps file with sound, cut by the razor at each of its first
    /// 20 frames into 21 clips, whose frames last 1,601.6 samples at 48
    /// kHz. Control: the starts found by adding each clip's length rounded
    /// alone, given to the same check, drift from the 2nd cut on (8
    /// samples by the 20th).
    /// A stereo file of `frames` at `rate` named `name` in `dir`, as a
    /// media.
    fn stereo(dir: &std::path::Path, name: &str, rate: FrameRate, frames: u32) -> Media {
        let path = spherecut_synth::media::write(
            &spherecut_synth::media::Spec {
                name: name.into(),
                rate,
                frames,
                audio: spherecut_synth::media::Audio::Stereo,
                ..spherecut_synth::media::Spec::default()
            },
            dir,
        )
        .unwrap();
        Media {
            id: MediaId::NEW,
            path: path.clone(),
            fingerprint: Fingerprint {
                bytes: std::fs::metadata(&path).unwrap().len(),
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 256,
                height: 128,
                rate,
                duration: rate.frame_to_time(i64::from(frames)).unwrap(),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        }
    }

    #[test]
    fn each_clips_sound_starts_at_its_cut_rounded_once() {
        let dir = std::env::temp_dir().join(format!("sc-mix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rate = FrameRate::FPS_29_97;
        let frame = |n: i64| rate.frame_to_time(n).unwrap();
        let media = stereo(&dir, "cuts", rate, 30);
        let mut p = Project::untitled(media, INITIAL_VIEW).unwrap();
        let track = p.the_sequence().tracks[0].id;
        for n in 1..=20 {
            let cut = timeline::razor(&p, frame(n), &[track]).unwrap();
            p.apply(&cut.edits).unwrap();
        }
        assert_eq!(p.the_sequence().tracks[0].clips.len(), 21);
        let plan = SequencePlan::new(p.the_sequence(), None, &|_| None).unwrap();
        let (mix, _) = choose_mix(&p, &plan, AudioChoice::Aac, &Output::DEFAULT).unwrap();
        let (_, heard) = mix.unwrap();
        assert_eq!(heard.len(), 21);
        let exact = |n: i64| u64::try_from(sample(frame(n), RATE).unwrap()).unwrap();
        let starts_at_cuts = |starts: &[u64]| -> Result<(), String> {
            for (n, &s) in starts.iter().enumerate() {
                if s != exact(n as i64) {
                    return Err(format!(
                        "clip {n} starts at sample {s}, its cut at {}",
                        exact(n as i64)
                    ));
                }
            }
            Ok(())
        };
        let starts: Vec<u64> = heard.iter().map(|h| h.first).collect();
        starts_at_cuts(&starts).unwrap();
        for w in heard.windows(2) {
            assert_eq!(w[0].first + w[0].count, w[1].first, "{:?}", w[0].clip);
        }
        let last = heard.last().unwrap();
        assert_eq!(
            last.first + last.count,
            samples_in(plan.duration()).unwrap()
        );

        // Control: each clip's length rounded alone, the starts added up.
        let one = samples_in(frame(1)).unwrap();
        let added: Vec<u64> = (0..21).map(|n| n * one).collect();
        let drift = spherecut_testkit::control::must_fail(
            "the starts of lengths rounded alone",
            starts_at_cuts(&added),
        );
        eprintln!("control: {drift}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The mix hears a picture by its own sound's flag, not its link (the
    /// M5.9 review's first finding): a cut laid with its sound on an
    /// audio track is heard once, from the audio clip, and still once
    /// after an unlink or a link to another sound, and not at all once
    /// the sound alone is deleted; a schema 5 file of such a cut loads
    /// heard the same. Control: the rule by the link heard the unlinked
    /// picture too, doubled (the reviewer's export at twice the RMS).
    #[test]
    fn the_mix_hears_a_picture_by_its_own_sound_not_its_link() {
        let dir = std::env::temp_dir().join(format!("sc-mix-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rate = FrameRate::FPS_30;
        let frame = |n: i64| rate.frame_to_time(n).unwrap();
        let mut p = Project::untitled(stereo(&dir, "own", rate, 12), INITIAL_VIEW).unwrap();
        let sequence = p.the_sequence().id;
        p.apply(&[Edit::AddTrack {
            sequence,
            track: spherecut_core::project::Track {
                id: spherecut_core::project::TrackId::NEW,
                kind: spherecut_core::project::TrackKind::Audio,
                clips: Vec::new(),
                name: String::new(),
                muted: false,
                locked: false,
            },
            index: None,
        }])
        .unwrap();
        let (v1, a1) = (p.the_sequence().tracks[0].id, p.the_sequence().tracks[1].id);
        let cut = timeline::Cut {
            clip: p.the_clip().clone(),
            audio: Some(a1),
        };
        let first = p.the_clip().id;
        let laid = timeline::insert(&p, v1, frame(12), &cut).unwrap();
        p.apply(&laid.edits).unwrap();
        let picture = p.the_sequence().tracks[0].clips[1].id;
        let sound = p.the_sequence().tracks[1].clips[0].id;
        let heard = |p: &Project| -> Vec<ClipId> {
            let plan = SequencePlan::new(p.the_sequence(), None, &|_| None).unwrap();
            let (mix, _) = choose_mix(p, &plan, AudioChoice::Aac, &Output::DEFAULT).unwrap();
            mix.map(|(_, h)| h.iter().map(|h| h.clip).collect())
                .unwrap_or_default()
        };
        assert_eq!(heard(&p), [first, sound]);
        let after = |edits: &[Edit]| {
            let mut q = p.clone();
            q.apply(edits).unwrap();
            q
        };
        let unlinked = after(&[Edit::SetLink {
            clip: picture,
            link: None,
        }]);
        assert_eq!(heard(&unlinked), [first, sound], "unlinked");
        let relinked = after(&[
            Edit::SetLink {
                clip: picture,
                link: None,
            },
            Edit::SetLink {
                clip: picture,
                link: Some(sound),
            },
        ]);
        assert_eq!(heard(&relinked), [first, sound], "linked again");
        let deleted = after(&[Edit::RemoveClip { clip: sound }]);
        assert_eq!(heard(&deleted), [first], "the sound deleted");

        // The same cut as schema 5 wrote it: no "audio", marked 5.
        let mut v: serde_json::Value =
            serde_json::from_str(&spherecut_core::project::file::to_json(&p, &dir).unwrap())
                .unwrap();
        v["schema"] = 5.into();
        v["project"]["sequences"][0]["tracks"][0]["clips"][1]
            .as_object_mut()
            .unwrap()
            .remove("audio");
        let text = serde_json::to_string(&v).unwrap();
        let five = spherecut_core::project::file::from_json(&text, &dir).unwrap();
        assert_eq!(heard(&five), [first, sound], "schema 5's file");

        // Control: the rule by the link.
        let mut by_link = unlinked.clone();
        by_link
            .apply(&[Edit::SetClip {
                clip: picture,
                at: None,
                start: None,
                end: None,
                track: None,
                audio: Some(spherecut_core::project::ClipAudio::ON),
            }])
            .unwrap();
        spherecut_testkit::control::must_fail(
            "the unlinked picture heard as the rule by the link heard it",
            heard(&by_link) == [first, sound],
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
