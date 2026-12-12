//! A media's stabilisation as every renderer takes it (M4.8, design 4.2,
//! 4.3 and 4.6): the media's [`Stabilizer`] from its block, or, where it
//! can't be applied, none and the `not_stabilized` warning's words. The
//! export, `frame --project`, `render` and agents' project renderers all
//! take it from here, so that they apply the same `S` and refuse it in
//! the same words.

use std::fmt::Display;
use std::sync::Arc;

use spherecut_core::project::{Media, MediaId};
use spherecut_media::motion::{self, Stabilizer};

/// What a renderer turns a media's frames by.
#[derive(Debug, Clone, Default)]
pub struct Applied {
    /// The stabiliser, `None` at Off or where it can't be applied.
    pub stab: Option<Arc<Stabilizer>>,
    /// The `not_stabilized` warning's message where the block asks for
    /// stabilisation and it can't be applied: the frames render as at
    /// Off.
    pub warning: Option<String>,
}

/// `media`'s stabilisation (`motion::stabilizer`), or none with the
/// warning's words when its file has no motion M4 can use, or when its
/// frames fall outside the IMU's span (the clock is wrong: Sync it),
/// rather than a plausible-looking wrong `S`. Off is `Applied::default()`.
/// `may_block`: the first call on a file reads and analyses its IMU.
pub fn applied(media: &Media) -> Applied {
    match motion::stabilizer(media) {
        Ok(None) => Applied::default(),
        Ok(Some(s)) => match outside(media.id, &s) {
            None => Applied {
                stab: Some(s),
                warning: None,
            },
            Some(w) => Applied {
                stab: None,
                warning: Some(w),
            },
        },
        Err(e) => Applied {
            stab: None,
            warning: Some(not_stabilized(media.id, e)),
        },
    }
}

/// The warning's message for media `id`: "media {id} is not stabilised:
/// {why}".
pub fn not_stabilized(id: MediaId, why: impl Display) -> String {
    format!("media {id} is not stabilised: {why}")
}

/// The warning for a stabiliser some of whose frames fall outside the
/// IMU's span, or `None` when every frame is inside it.
pub fn outside(id: MediaId, s: &Stabilizer) -> Option<String> {
    outside_why(s).map(|why| not_stabilized(id, why))
}

/// Why a stabiliser some of whose frames fall outside the IMU's span
/// can't be applied, the warning's "{why}": "the frames fall outside the
/// IMU's span ({n} of {N}): Sync it". `None` when every frame is inside
/// it.
pub fn outside_why(s: &Stabilizer) -> Option<String> {
    let n = s.frames_outside();
    (n > 0).then(|| {
        format!(
            "the frames fall outside the IMU's span ({n} of {}): Sync it",
            s.motion().clock.shown_count()
        )
    })
}
