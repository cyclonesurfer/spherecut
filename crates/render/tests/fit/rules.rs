//! 8.6's rules as `fit::verdict` applies them to reports (M3 plan 8.6,
//! 22.3).

use super::timed;

/// Whatever the reports hold, NaN and empty parts included, `verdict`
/// returns an entry, at `fit::VERSION`, and never panics. A property:
/// its unit writes it in `proptest!`, where a stub's `todo!()` leaves
/// the macro's own code unreachable.
#[test]
#[ignore = "M3.6 unit (b)"]
fn verdict_always_returns_an_entry() {
    let _time = timed("verdict_always_returns_an_entry");
    todo!()
}

/// Each of 8.6's rows settles on a report that meets its "settled
/// when", redirects on one that meets its "redirect when", and stays
/// open on neither.
#[test]
#[ignore = "M3.6 unit (b)"]
fn each_rule_settles_or_redirects_as_8_6_says() {
    let _time = timed("each_rule_settles_or_redirects_as_8_6_says");
    todo!()
}

/// Reports as clips 8 and 10 give them make the provisional entry: the
/// binding, the V6 reading and the gross class where decisive, the fine
/// class open, and the scale C.
#[test]
#[ignore = "M3.6 unit (b)"]
fn clips_8_and_10_give_the_provisional_entry() {
    let _time = timed("clips_8_and_10_give_the_provisional_entry");
    todo!()
}

/// Where the gross rule fails, the entry is the report's base as given,
/// the placeholder, with `stitchable` false.
#[test]
#[ignore = "M3.6 unit (b)"]
fn a_failed_gross_rule_keeps_the_placeholder_unstitchable() {
    let _time = timed("a_failed_gross_rule_keeps_the_placeholder_unstitchable");
    todo!()
}

/// A wall 1.5 m off under scale A, fitted at C, is flagged as a suspect
/// scale by the sectors' q; the same truth at C isn't (the review's
/// F017).
#[test]
#[ignore = "M3.6 unit (d)"]
fn a_wall_fitted_at_the_wrong_scale_is_flagged() {
    let _time = timed("a_wall_fitted_at_the_wrong_scale_is_flagged");
    todo!()
}
