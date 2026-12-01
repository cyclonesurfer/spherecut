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

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use spherecut_audio::ambix::rotate_block;
use spherecut_core::cancel::StopToken;
use spherecut_core::project::{AudioChoice, Orientation, Output, Range};
use spherecut_core::time::{Rational, Rounding, Time};
use spherecut_media::audio::FfmpegAudio;
use spherecut_media::backend::{AudioChunk, AudioDecode, AudioOutFormat, AudioRequest, NextAudio};
use spherecut_media::copy::{AudioCopy, CopyError, NextCopied};
use spherecut_media::encode::{AudioSettings, AudioTrack, EncodeError, Mp4Writer};
use spherecut_media::motion::Stabilizer;
use spherecut_media::probe::{self, StreamKind};
use spherecut_sphere::DQuat;

use crate::error::{ExportError, Stage};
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
/// design 5.5). The app's export window keeps this call until it moves
/// over (M3.13 owns that window), so until then only a stabilised clip's
/// Copy is offered when the export will encode.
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
    let Some(stream) = audio.iter().find(is_ambix).or(audio.first()) else {
        warnings.push(Warning::new(codes::NO_AUDIO, "the clip has no audio"));
        return Ok((None, warnings));
    };
    let ambix_source = is_ambix(&stream);
    let ambix = ambix_source && matches!(output, Output::Equirect { .. });
    let mut copy = None;
    if choice == AudioChoice::Copy {
        // Never interrupted: it reads only the file's header.
        let opened = AudioCopy::open(path, stream.index, Arc::new(AtomicBool::new(false)));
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
            stream: stream.index,
            ambix,
            copy,
        }),
        warnings,
    ))
}

/// The sample `t` falls on, at `rate`.
fn sample(t: Time, rate: u32) -> Result<i64, ExportError> {
    t.as_rational()
        .checked_mul(Rational::from_integer(i64::from(rate)))
        .map(|r| r.round(Rounding::Nearest))
        .map_err(|e| ExportError::Invalid(format!("the trim's audio: {e}")))
}

/// The trim's audio, handed to the writer as far as each video frame
/// needs: decoded for the encoder, or copied.
#[derive(Debug)]
pub(crate) enum Feed {
    Decode(Decoded),
    Copy(Copying),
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

    /// The writer's audio track.
    pub fn track(&self) -> AudioTrack<'_> {
        match self {
            Feed::Decode(d) => AudioTrack::Encode(&d.settings),
            Feed::Copy(c) => AudioTrack::Copy(&c.copy),
        }
    }

    pub fn rate(&self) -> u32 {
        match self {
            Feed::Decode(_) => RATE,
            Feed::Copy(c) => c.copy.rate(),
        }
    }

    /// Samples in all: the trim's length at the rate, to within a sample.
    pub fn total(&self) -> u64 {
        match self {
            Feed::Decode(d) => d.total,
            Feed::Copy(c) => c.total,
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
                let mut frames: Vec<[f32; 4]> = d
                    .chunks_exact(4)
                    .map(|f| [f[0], f[1], f[2], f[3]])
                    .collect();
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
