//! The LRV proxy's window tests on lavapipe (M3 plan 15, 4.2's rung 6):
//! an export with proxies on reads the master; the viewer's proxy is the
//! master downscaled; the toggle reopens at the same time and edits
//! nothing; the proxy's steps, marks and media are the master's; an LRV
//! opened alone is shown flat and offers its master; and the lookup finds
//! an LRV missing, paired by name only, unfit or verified, the one test
//! here that writes its synth files in this binary rather than in the
//! library's tests.
//!
//! `an_export_with_proxies_on_decodes_the_master` comes first, so that it
//! can join the heavy set by its name if Pat agrees: xtask/src/heavy.rs's
//! `at_top` takes a `#[test]` fn at the top level of its file with no
//! ignore.
//!
//! M3.14 unit (b) builds it; at this commit it holds only its tests'
//! names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.14 unit (b)"]
fn an_export_with_proxies_on_decodes_the_master() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (b)"]
fn rung6_the_viewers_proxy_is_the_master_downscaled() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (b)"]
fn the_proxy_toggle_reopens_at_the_same_time_and_edits_nothing() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (b)"]
fn the_proxys_steps_marks_and_media_are_the_masters() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (b)"]
fn an_lrv_opened_alone_is_flat_and_offers_its_master() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (b)"]
fn look_finds_missing_name_only_unfit_and_verified() {
    todo!()
}
