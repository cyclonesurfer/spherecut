//! `Stabilize`'s own checks (M4.7, design 3.4 and 6.1): the source's
//! rule and the five bounds, held to motion's `Settings::check` where
//! motion bounds the same setting. Pure: no file, no `Media` field (that
//! is schema 4's, after M3.11).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;
use std::time::Instant;

use spherecut_core::Time;
use spherecut_core::project::{Code, MediaId, Problem, Stabilize, StabilizeMode};
use spherecut_motion::{Mode, Settings};
use spherecut_testkit::control::must_fail;

/// A test's clock, which prints its time as the test ends.
struct Timed(&'static str, Instant);

fn timed(name: &'static str) -> Timed {
    Timed(name, Instant::now())
}

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!("{}: {:.4} s", self.0, self.1.elapsed().as_secs_f64());
    }
}

/// The media the tests name.
const ID: MediaId = MediaId(12);

/// The media's duration: 90.5 s.
fn duration() -> Time {
    Time::seconds(spherecut_core::Rational::new(181, 2).unwrap())
}

/// `field` of the default block set to `v` (`max_correction_deg` as
/// `Some(v)`).
fn with(field: &str, v: f64) -> Stabilize {
    let mut s = Stabilize::default();
    match field {
        "smoothing_s" => s.smoothing_s = v,
        "heading_offset_deg" => s.heading_offset_deg = v,
        "max_correction_deg" => s.max_correction_deg = Some(v),
        "reference_s" => s.reference_s = v,
        "sync_offset_ms" => s.sync_offset_ms = v,
        _ => panic!("no field {field}"),
    }
    s
}

/// Core's check of `s` on a dual-fisheye media, so the source's rule never
/// decides.
fn check(s: &Stabilize) -> Result<(), Problem> {
    s.problems(ID, true, duration()).map_or(Ok(()), Err)
}

/// Every mode: the bounds hold in each (design 3.4), not only in Off.
const MODES: [StabilizeMode; 4] = [
    StabilizeMode::Off,
    StabilizeMode::Lock,
    StabilizeMode::Follow,
    StabilizeMode::Free,
];

/// `check` of `s` with its mode set to `mode`.
fn check_in(mode: StabilizeMode, s: &Stabilize) -> Result<(), Problem> {
    check(&Stabilize { mode, ..s.clone() })
}

/// Each field's bounds as design 3.4's table writes them, and its unit in
/// the words.
const FIELDS: [(&str, f64, f64, &str); 5] = [
    ("smoothing_s", 0.0, 10.0, " s"),
    ("heading_offset_deg", -180.0, 180.0, "°"),
    ("max_correction_deg", 0.0, 180.0, "°"),
    ("reference_s", 0.0, 90.5, " s"),
    ("sync_offset_ms", -3_600_000.0, 3_600_000.0, " ms"),
];

/// Whether core refuses `v` in `field` as out of range, with the words
/// naming the media, the field, the value and the range.
fn refused_in_words(
    mode: StabilizeMode,
    field: &str,
    v: f64,
    lo: f64,
    hi: f64,
    unit: &str,
) -> Result<(), String> {
    let p = match check_in(mode, &with(field, v)) {
        Ok(()) => return Err(format!("{mode:?}: {field} = {v} passed")),
        Err(p) => p,
    };
    let words =
        format!("media 12's stabilize.{field} of {v}{unit} is outside {lo}{unit} to {hi}{unit}");
    if p.code != Code::OutOfRange || p.message != words {
        return Err(format!(
            "{mode:?}: {field} = {v}: {:?} {:?}",
            p.code, p.message
        ));
    }
    Ok(())
}

#[test]
fn stabilize_bounds_are_held_at_each_edge() {
    let _t = timed("stabilize_bounds_are_held_at_each_edge");
    assert_eq!(check(&Stabilize::default()), Ok(()));
    assert_eq!(check(&with("smoothing_s", 1.0)), Ok(()));
    let none = Stabilize {
        max_correction_deg: None,
        ..Stabilize::default()
    };
    assert_eq!(check(&none), Ok(()), "null max_correction_deg is none");

    // Each mode on a dual-fisheye pair: the bounds hold whatever the mode.
    for mode in MODES {
        for (field, lo, hi, unit) in FIELDS {
            for edge in [lo, hi] {
                let got = check_in(mode, &with(field, edge));
                assert_eq!(got, Ok(()), "{mode:?}: {field} at {edge}");
            }
            for past in [lo.next_down(), hi.next_up()] {
                refused_in_words(mode, field, past, lo, hi, unit).unwrap();
            }
            for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                refused_in_words(mode, field, bad, lo, hi, unit).unwrap();
            }
            // Control: one ULP inside each edge is taken for refused.
            must_fail(
                &format!("{mode:?}: {field} one ULP inside its low edge taken as refused"),
                refused_in_words(mode, field, lo.next_up(), lo, hi, unit),
            );
            must_fail(
                &format!("{mode:?}: {field} one ULP inside its high edge taken as refused"),
                refused_in_words(mode, field, hi.next_down(), lo, hi, unit),
            );
        }
    }

    // reference_s follows the duration given, not a constant.
    let short = Time::seconds(spherecut_core::Rational::new(1, 2).unwrap());
    let s = with("reference_s", 0.75);
    assert_eq!(s.problems(ID, true, short).unwrap().code, Code::OutOfRange);
    must_fail(
        "0.75 s past a 0.5 s media's end taken as within it",
        s.problems(ID, true, short).is_none(),
    );
    assert_eq!(s.problems(ID, true, duration()), None);

    // The first field out of range, in the block's field order, is the
    // one named: every field out of range, then each put right in turn.
    let mut all = Stabilize {
        smoothing_s: 11.0,
        heading_offset_deg: 181.0,
        max_correction_deg: Some(f64::NAN),
        reference_s: -1.0,
        sync_offset_ms: f64::INFINITY,
        ..Stabilize::default()
    };
    let named = |s: &Stabilize, field: &str| {
        let p = check(s).unwrap_err();
        p.message
            .starts_with(&format!("media 12's stabilize.{field} of "))
    };
    let order = [
        "smoothing_s",
        "heading_offset_deg",
        "max_correction_deg",
        "reference_s",
        "sync_offset_ms",
    ];
    for (i, field) in order.into_iter().enumerate() {
        assert!(named(&all, field), "{field} named first");
        // Control: the next field in order is not the one named yet.
        if let Some(next) = order.get(i + 1) {
            must_fail(&format!("{next} named before {field}"), named(&all, next));
        }
        let fixed = Stabilize::default();
        match field {
            "smoothing_s" => all.smoothing_s = fixed.smoothing_s,
            "heading_offset_deg" => all.heading_offset_deg = fixed.heading_offset_deg,
            "max_correction_deg" => all.max_correction_deg = fixed.max_correction_deg,
            "reference_s" => all.reference_s = fixed.reference_s,
            _ => all.sync_offset_ms = fixed.sync_offset_ms,
        }
    }
    assert_eq!(check(&all), Ok(()));
}

/// Motion's check of core's block, in motion's radians.
fn motions(s: &Stabilize) -> bool {
    Settings {
        mode: Mode::Off,
        smoothing_s: s.smoothing_s,
        heading_offset: s.heading_offset_deg.to_radians(),
        max_correction: s.max_correction_deg.map(f64::to_radians),
    }
    .check()
    .is_ok()
}

/// The values probed in motion's own units (seconds, or radians for
/// `max_correction_deg`): each of motion's edges, one ULP past each, and
/// NaN.
fn probes((lo, hi): (f64, f64)) -> [f64; 5] {
    [lo.next_down(), lo, hi, hi.next_up(), f64::NAN]
}

/// Where `core` and motion disagree on `field` at each of `probes`, given
/// in motion's units and taken to core's by `to_core`; none when they
/// agree throughout. The probes are in motion's units since degrees to
/// radians shrinks: one ULP below 0° (about −5e-324) rounds to −0 rad,
/// which motion takes, while one ULP below 0 rad is about −3e-322°.
fn disagreement(
    field: &str,
    probes: [f64; 5],
    to_core: fn(f64) -> f64,
    core: impl Fn(&Stabilize) -> bool,
) -> Result<(), String> {
    for v in probes {
        let s = with(field, to_core(v));
        if core(&s) != motions(&s) {
            return Err(format!(
                "{field} at motion's {v}: core {}, motion {}",
                core(&s),
                motions(&s)
            ));
        }
    }
    Ok(())
}

/// A field motion bounds: its name, the probes in motion's units, and
/// how they become core's.
type Probed = (&'static str, [f64; 5], fn(f64) -> f64);

#[test]
fn stabilize_bounds_are_motions() {
    let _t = timed("stabilize_bounds_are_motions");
    let core = |s: &Stabilize| check(s).is_ok();
    // The two fields motion bounds: equal at each edge and one ULP past.
    let smoothing = probes((0.0, spherecut_motion::stabilize::MAX_SMOOTHING_S));
    let correction = probes((0.0, PI));
    // Core's edges in degrees are motion's exactly, so the edges probed
    // are core's own as well as motion's.
    assert_eq!(180f64.to_radians(), PI);
    assert_eq!(PI.to_degrees(), 180.0);
    assert!(PI.next_up().to_degrees() > 180.0);
    let fields: [Probed; 2] = [
        ("smoothing_s", smoothing, |v| v),
        ("max_correction_deg", correction, f64::to_degrees),
    ];
    for (field, probes, to_core) in fields {
        disagreement(field, probes, to_core, core).unwrap();
        // Control: core's bound moved by 1e-9 disagrees, at each end.
        for shift in [1e-9, -1e-9] {
            let moved = |s: &Stabilize| {
                let mut s = s.clone();
                if field == "smoothing_s" {
                    s.smoothing_s -= shift;
                } else {
                    s.max_correction_deg = s.max_correction_deg.map(|d| d - shift);
                }
                check(&s).is_ok()
            };
            must_fail(
                &format!("{field}'s bounds moved by {shift} taken as motion's"),
                disagreement(field, probes, to_core, moved),
            );
        }
    }
    // Degrees one ULP below 0 round to −0 rad, which motion takes and core
    // refuses: core is the stricter there, and what motion is given is
    // only ever what core passed.
    let below = with("max_correction_deg", 0f64.next_down());
    assert!(motions(&below) && !core(&below));

    // heading_offset_deg: core's ±180 lies inside motion's finite range.
    for v in [-180.0, 180.0, 0.0] {
        let s = with("heading_offset_deg", v);
        assert!(core(&s) && motions(&s), "{v}° passes both");
    }
    let beyond = with("heading_offset_deg", 181.0);
    assert!(motions(&beyond), "181° passes motion");
    assert!(!core(&beyond), "181° fails core");
    must_fail("181° heading taken as within core's range", core(&beyond));
    // reference_s and sync_offset_ms are core's own: not motion settings.
}

#[test]
fn stabilize_is_refused_on_a_non_camera_source() {
    let _t = timed("stabilize_is_refused_on_a_non_camera_source");
    let words = |mode: &str| {
        format!(
            "media 12's stabilize.mode of {mode}: M4 stabilises a camera's dual-fisheye pair \
             only; an equirect or EAC picture's frame isn't known to be the rig's (it may be \
             another tool's stitch, or levelled already); set the mode to off first"
        )
    };
    // `dual_fisheye` false is an equirect or an EAC pair alike.
    for (mode, name) in [
        (StabilizeMode::Lock, "lock"),
        (StabilizeMode::Follow, "follow"),
        (StabilizeMode::Free, "free"),
    ] {
        let s = Stabilize {
            mode,
            ..Stabilize::default()
        };
        let p = s.problems(ID, false, duration()).unwrap();
        assert_eq!(p, Problem::new(Code::Invalid, words(name)));
        // Control: the same mode on a dual-fisheye pair passes.
        must_fail(
            &format!("{name} on a dual-fisheye pair taken as refused"),
            s.problems(ID, true, duration()).is_some(),
        );
    }
    // Off passes on either.
    assert_eq!(Stabilize::default().problems(ID, false, duration()), None);
    assert_eq!(Stabilize::default().problems(ID, true, duration()), None);
    // The source's rule comes before the bounds.
    let mut both = with("smoothing_s", 11.0);
    both.mode = StabilizeMode::Lock;
    assert_eq!(
        both.problems(ID, false, duration()).unwrap().code,
        Code::Invalid
    );
}

#[test]
fn stabilize_modes_are_named_as_motions() {
    let _t = timed("stabilize_modes_are_named_as_motions");
    let pairs = [
        (StabilizeMode::Off, Mode::Off),
        (StabilizeMode::Lock, Mode::Lock),
        (StabilizeMode::Follow, Mode::Follow),
        (StabilizeMode::Free, Mode::Free),
    ];
    for (core, motion) in pairs {
        let c = serde_json::to_value(core).unwrap();
        assert_eq!(c, serde_json::to_value(motion).unwrap());
        assert_eq!(serde_json::from_value::<Mode>(c.clone()).unwrap(), motion);
        assert_eq!(serde_json::from_value::<StabilizeMode>(c).unwrap(), core);
    }
    assert_eq!(StabilizeMode::default(), StabilizeMode::Off);
    assert_eq!(Mode::default(), Mode::Off);
    // Control: two different modes' names differ.
    must_fail(
        "lock's name taken for follow's",
        serde_json::to_value(StabilizeMode::Lock).unwrap()
            == serde_json::to_value(Mode::Follow).unwrap(),
    );
}
