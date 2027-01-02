//! The heavy set: Tier 1 tests too slow for every `cargo xtask check`,
//! which run before every push to main instead (Pat's choices of
//! 2026-12-01, DECISIONS D60's note of that day). M3.6's fit recovery
//! and its `rig-fit` end to end are in it, some 81 to 91 s and 25 to 34 s
//! in the dev profile on four cores, where the fit's row in the M3
//! plan's 19.6 allows 15 s, and `cargo xtask fit-matrix` runs them too;
//! so are M3.11's rung 4 export comparisons, export's `stitched` binary
//! and the window's, the CLI's and agents' rung 4 end to end tests, some
//! three minutes in all against M3.11's 15 s, and M3.14's W4, the
//! window's export under the proxy, about 26 s against the LRV row's 5 s
//! (Pat's choice of 2026-12-04); and so are M4.8's
//! stabilised end to end tests, export's `stabilize` suite but its
//! SHA-256 vector, the CLI's `frame --stabilize` and `frame --project`
//! against `render` under Lock, and agents' locked `look`, some 21 s
//! against M4.8's 13 s (m4-plan amendment 3 item 71: Pat chose this on 2026-12-02,
//! the M3.6/M3.11 precedent taken); and so are six of M4.9's window tests
//! of the Stabilize pane and export's Lock ambiX test, some 21 s alone
//! against M4.9's 7 s for the kittests and 3 s for the export (m4-plan
//! amendment 4, the same precedent).
//! Since D84 (Tier 1 by cost, Pat's choice
//! of 2026-12-10, D82) every Tier 1 test that takes 10 s or more on four
//! cores is in it too, a `Why::Cost` line, so that the everyday check
//! stays under its total (`xtask/src/cost.rs`); no test was deleted.
//!
//! A heavy test is an ordinary `#[test]`, so plain `cargo test` runs it
//! as it runs any other, and a Tier 2 run (`--ignored`, as `cargo xtask
//! hw-test` lists and runs its tests) never lists or runs it. The
//! check's Tier 1 run leaves the set out ([`skip_args`],
//! `check::tier1_args`) and says so ([`left_out`]): a whole binary of the
//! set by naming every other test target of the workspace, so that it
//! isn't built or run, and a test of a binary by its name. `cargo xtask
//! check --merge`, `cargo xtask fit-matrix` (the fit's lines) and `cargo
//! xtask heavy` run it ([`run_set`]): one cargo command a line, `cargo
//! test -p <package> --test <target>`, with libtest's threads and its
//! output captured as in the Tier 1 run, and the run fails unless each
//! test it holds passed. A heavy test that fails, skips (it needs nothing
//! to skip for) or doesn't run, renamed or filtered out, fails the run,
//! named.
//!
//! A line's `-p` builds its package against the features that package
//! and its dependencies turn on, not the whole workspace's as the Tier 1
//! run does: spherecut-media without the `fault-injection` feature that
//! app's, playback's and synth's tests turn on, wgpu without dx12 and
//! gles, and so on. So every line but app's builds its own copies of the
//! workspace's crates beside the Tier 1 build's, some 183 more files and
//! 1.3 GB in the target directory, which `check --merge` rebuilds after
//! a change: about 67 s more after a change to spherecut-core, measured
//! on 4 shared cores in M3.11's fix round.
//!
//! [`HEAVY`] is the set, a line a test binary: a binary joins it with a
//! line, and a test of a binary listed by its tests joins it with its
//! name in that line's list. xtask's own tests take whatever lines it
//! holds, so the line is the one change.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::fit_matrix::{cargo_teed_in, last_lines};
use crate::hw_test::{self, Outcome};
use crate::workspace_root;

#[derive(clap::Args)]
pub struct Args {
    /// Build in release instead of the dev profile.
    #[arg(long)]
    release: bool,
}

/// Why a line is in the heavy set, which says what else runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// M3.6's fit, which `cargo xtask fit-matrix` runs too.
    Fit,
    /// M3.11's rung 4 export comparisons, and M3.14's W4, which holds an
    /// export under the proxy to rung 4's flat floor.
    Rung4,
    /// M4.8's stabilised end to end tests, and M4.9's slow window tests
    /// of the Stabilize pane and its Lock ambiX export.
    Stabilize,
    /// Tier 1 suites too slow for the everyday check's total
    /// (`xtask/src/cost.rs`, D84): Tier 1 by cost, Pat's choice of
    /// 2026-12-10 (D82).
    Cost,
}

/// Which of a test binary's tests are in the set.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Tests {
    /// All of them: the check builds and runs none of the binary.
    All,
    /// These, each at the top of the binary, so that the name libtest
    /// gives it is its function's.
    Named(&'static [&'static str]),
}

/// A test binary with tests in the heavy set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Heavy {
    pub(crate) why: Why,
    /// Its package.
    pub(crate) package: &'static str,
    /// Its test target: the file, or the folder, under the package's
    /// `tests/`.
    pub(crate) target: &'static str,
    pub(crate) tests: Tests,
}

/// A line of [`HEAVY`]: `package`'s test target `target`, whole.
pub(crate) const fn whole(why: Why, package: &'static str, target: &'static str) -> Heavy {
    Heavy {
        why,
        package,
        target,
        tests: Tests::All,
    }
}

/// A line of [`HEAVY`]: `package`'s test target `target`, and the tests
/// of it in the set.
pub(crate) const fn named(
    why: Why,
    package: &'static str,
    target: &'static str,
    tests: &'static [&'static str],
) -> Heavy {
    Heavy {
        why,
        package,
        target,
        tests: Tests::Named(tests),
    }
}

/// The heavy set, a line a test binary: render's fit recovery and cli's
/// `rig-fit` end to end (M3.6), whole; export's rung 4 suite (M3.11),
/// whole; the rung 4 end to end tests of the window, the CLI and agents
/// (M3.11), by their names; M3.14's W4, the window's export under the
/// proxy held to rung 4's flat floor, by its name (Pat's choice of
/// 2026-12-04); and M4.8's stabilised end to end tests by their names:
/// export's `stabilize` (whose name render's Tier 1 binary shares, so it
/// can't go whole) but its SHA-256 vector, which stays in Tier 1, the
/// CLI's `frame` and `render` tests and agents' `look`; and M4.9's slow
/// window tests of the Stabilize pane and export's Lock ambiX test, by
/// their names;
/// and D84's cost lines, each Tier 1 test of 10 s or more
/// on four cores at 8891d3e, and those that took 10 s or more in a
/// quiet hour of the slower four-core box at e060e3d (2026-12-12, D84's
/// note), by its name, or its binary whole where
/// nearly all of the binary is that slow and no other package has a test
/// target of its name. Three such tests stay in the everyday run because
/// a line can't name them: export's lib test
/// `pipeline::tests::a_pair_export_ends_where_its_shorter_lens_ends` and
/// two inside modules of their binaries, render fit's
/// `engine::a_search_follows_passes_that_end_on_a_class_that_doesnt_fit`
/// and goldens' `dfish_seam::dfish_seam_rows` (D84).
#[rustfmt::skip]
pub(crate) const HEAVY: &[Heavy] = &[
    whole(Why::Fit, "spherecut-render", "fit_recovery"),
    whole(Why::Fit, "spherecut-cli", "rig_fit_e2e"),
    whole(Why::Rung4, "spherecut-export", "stitched"),
    named(Why::Rung4, "spherecut-app", "stitch", &["rung4_from_the_window_matches_the_library_export"]),
    named(Why::Rung4, "spherecut-cli", "render", &["rung4_from_spherecut_render_matches_the_library_export"]),
    named(Why::Rung4, "spherecut-agent", "render", &["rung4_from_an_agents_render_matches_the_library_export"]),
    named(Why::Rung4, "spherecut-app", "proxy", &["an_export_with_proxies_on_decodes_the_master"]),
    // D84: Tier 1 by cost (Pat's choice of 2026-12-10, D82). Each test
    // here took 10 s or more on four cores at 8891d3e, or on the slower
    // box at e060e3d (2026-12-12); a binary goes whole where nearly all
    // of it is that slow and its name is its own.
    named(Why::Cost, "spherecut-agent", "analyze", &["a_call_short_of_time_returns_the_buckets_it_finished"]),
    named(Why::Cost, "spherecut-agent", "compare", &[
        "a_render_matches_its_project_frame_for_frame_and_one_frame_off_does_not",
    ]),
    named(Why::Cost, "spherecut-agent", "recipes", &[
        "recipe_reframes_a_clip_into_a_flat_video",
        "recipe_fine_tunes_a_cameras_stitch",
        "recipe_finds_a_moving_subject",
    ]),
    named(Why::Cost, "spherecut-agent", "render", &[
        "one_call_waits_at_a_time_with_progress",
        "an_agents_render_of_a_sequence_is_the_librarys_export",
        "an_agents_cut_renders_as_the_library_exports_it",
    ]),
    whole(Why::Cost, "spherecut-app", "behind"),
    whole(Why::Cost, "spherecut-app", "estimate_pace"),
    named(Why::Cost, "spherecut-app", "exposure", &[
        "a_new_camera_project_starts_its_analysis_once_asked",
        "a_stale_track_is_used_until_a_quiet_second_reruns_it",
    ]),
    whole(Why::Cost, "spherecut-app", "exposure_pace"),
    whole(Why::Cost, "spherecut-app", "overlay"),
    named(Why::Cost, "spherecut-app", "proto", &["the_script_zooms_drags_trims_and_pans_then_the_run_writes"]),
    named(Why::Cost, "spherecut-app", "smoke", &[
        "the_smoke_run_exports_while_it_plays_then_stops_and_waits_for_the_export",
        "the_smoke_run_exports_a_camera_file_stitched",
        "the_smoke_run_names_the_drain_and_reports_the_gate_probe",
        "the_smoke_run_plays_a_cameras_lenses_together",
        "the_smoke_run_plays_a_camera_file_stitched_and_as_raw_lenses",
        "the_watchdog_leaves_a_finished_runs_document",
        "the_watchdog_tells_a_hidden_window_from_a_stuck_one",
        "the_smoke_run_plays_measures_shoots_and_writes",
    ]),
    named(Why::Cost, "spherecut-app", "stitch", &[
        "a_lens_short_pairs_export_ends_on_the_players_last_pair_in_its_words",
        "the_export_yields_while_a_locked_pairs_lens_lags",
        "a_stitched_pairs_export_starts_and_is_checked",
        "each_lock_refusal_says_why_and_shows_the_lenses",
    ]),
    named(Why::Cost, "spherecut-app", "stitch_pane", &[
        "an_alt_drag_keeps_a_zoom_under_way_and_holds_the_view",
        "a_late_estimate_keeps_the_users_distance_and_a_let_go_ends_it",
        "the_pane_fits_a_960_by_600_window",
        "estimate_distance_pressed_again_from_its_own_answer",
        "a_lens_number_edits_only_its_lens_in_one_undo_step",
        "measure_seam_waits_for_the_viewer_to_pause",
    ]),
    // M5.5's window tests of the timeline, each a window on lavapipe
    // playing a sequence of two files: the tools driven through the pane
    // (3.6 s alone), and with its review (D125) the picture's clip, the
    // strip and the menu in a sequence, and a sequence's changed and
    // undrawable media. The binary took 5.7 s, against the 2.5 s the
    // review gives M5.5's everyday additions; never_blocks_timeline and
    // the unit tests stay.
    whole(Why::Cost, "spherecut-app", "timeline"),
    // M5.6's window tests (the bin, the source view, insert and
    // overwrite, Open Recent), each a window on lavapipe waiting on
    // probes and decodes of files written for it: four tests, about 12 s
    // after the review's fixes, against the 2 s the review gives M5.6's
    // everyday additions; never_blocks_bin (1.7 s) and the unit tests
    // stay.
    whole(Why::Cost, "spherecut-app", "bin"),
    // M5.7's window tests of J, K and L and of the loops, each a window
    // on lavapipe decoding files written for it: the one clip shuttled
    // both ways, stepped and crept at ¼, and a sequence played back
    // across its cut and looped over In to Out, then the source view's
    // player driven and looped over its own marks, with the review's
    // checks (the hold's repaint, J then Space in one pass, Up with a
    // widget focused). About 6 s, which with never_blocks_keys (2.9 s)
    // would pass the 5 s that M5.7's everyday additions may take;
    // never_blocks_keys and the unit tests stay.
    whole(Why::Cost, "spherecut-app", "keys"),
    // M5.8's autosave, recovery and relinking window tests, seven
    // windows on lavapipe opening small clips' projects: a project's
    // changes copied after the moved interval and on focus loss, removed
    // by Save and a clean exit, an untitled project's copy and a failed
    // write; a long name, a save under way and an exit not asked; a
    // crash's copy offered, recovered or discarded, and one that isn't
    // the project's kept aside and opened as untitled; untitled copies
    // listed at start; an offline clip relinked and played, one clip and
    // a sequence's two; and the relink's probe and folder search (its
    // review's findings 4 to 9). About 7 s, which with
    // never_blocks_autosave (1.9 s) would pass the 3 s M5.8's everyday
    // additions may take; never_blocks_autosave and the unit tests stay.
    whole(Why::Cost, "spherecut-app", "autosave"),
    // M5.9's audio tracks, links, J and L cuts and sequence markers in
    // the window, lavapipe windows on a small clip's project of three
    // linked pairs: every tool on an audio clip as core plans it, linked
    // selection and Alt, links made, broken and refused, a pair out of
    // sync and moved back, tracks added and removed from the header. Each
    // test a window of some 3 to 6 s, against the 3 s M5.9's everyday
    // additions may take; the unit tests stay.
    whole(Why::Cost, "spherecut-app", "tracks"),
    // M5.9's compare and look of a project from its saved In (the M5.9
    // review's third finding): a render waited for, three compares and a
    // look on lavapipe, about 4 s alone and 2.2 s of agents' `render`
    // binary, against the 2.5 s the review gives all of M5.9's everyday
    // additions. The saved range's renders, their warnings and compare's
    // `from` as render's answer gives it stay, in
    // a_render_without_a_range_takes_the_saved_in_and_out.
    named(Why::Cost, "spherecut-agent", "render", &["compare_and_look_of_a_project_start_at_its_saved_in"]),
    named(Why::Cost, "spherecut-app", "viewer", &["a_drag_puts_the_marker_under_the_pointer"]),
    named(Why::Cost, "spherecut-cli", "contract", &["sigint_during_a_seek_cancels_with_exit_4"]),
    named(Why::Cost, "spherecut-cli", "frame", &[
        "a_frame_lost_to_a_cut_is_never_shown_in_its_place",
        "every_failure_leaves_nothing_behind",
        "what_frame_renders_differently_it_warns_about",
    ]),
    named(Why::Cost, "spherecut-cli", "render", &[
        "a_disk_that_fills_during_the_render_fails_it_and_leaves_nothing",
        "ctrl_c_cancels_the_render_and_leaves_nothing",
        "frame_project_is_the_exports_frame_before_its_encode",
        "a_project_that_does_not_load_or_whose_clip_is_offline_says_why",
        "frame_of_a_pair_project_stitches_with_the_projects_numbers",
        "a_render_is_a_start_line_progress_lines_and_its_result",
        "a_sequences_render_is_frame_projects_stills_and_the_librarys_file",
    ]),
    whole(Why::Cost, "spherecut-export", "analysis_pace"),
    named(Why::Cost, "spherecut-export", "audio", &[
        "aac_copy_keeps_the_sources_packets_and_cuts_them_to_the_sample",
        "copy_encodes_again_or_refuses_what_it_cant_cut_exactly",
        "no_audio_asked_for_or_none_there_makes_no_track",
        "ambix_in_a_360_export_stays_four_channels_in_order",
        "ambix_copied_into_a_360_export_keeps_its_four_channels_in_order",
        "pcm_copy_cuts_at_the_exact_samples",
        "ambix_in_a_flat_export_is_heard_as_stereo",
    ]),
    named(Why::Cost, "spherecut-export", "export", &[
        "libx264_and_libx265_run_under_the_cap_and_within_the_estimate",
        "auto_without_va_api_exports_in_software_and_says_why",
        "a_29_97_export_from_mid_gop_shows_the_source_at_each_frames_time",
        "a_cancelled_export_ends_soon_and_leaves_nothing",
    ]),
    whole(Why::Cost, "spherecut-export", "files"),
    named(Why::Cost, "spherecut-export", "sequence", &[
        "a_cut_to_later_in_the_same_file_decodes_on_to_the_right_frame",
    ]),
    whole(Why::Cost, "spherecut-export", "mp4"),
    whole(Why::Cost, "spherecut-export", "parity"),
    named(Why::Cost, "spherecut-export", "tier2_export", &[
        "the_preview_judge_reads_a_turning_pair_a_stretch_at_a_time",
        "the_rule_across_drivers_fails_on_each_of_its_arms",
    ]),
    named(Why::Cost, "spherecut-render", "fine_tune", &[
        "estimate_distance_gives_the_truth_or_refuses",
        "estimate_distance_never_answers_past_its_reach",
    ]),
    named(Why::Cost, "spherecut-render", "goldens", &["goldens"]),
    named(Why::Cost, "spherecut-playback", "tier2_playback", &["the_bench_harness_plays_a_locked_pair"]),
    named(Why::Cost, "spherecut-render", "instrument", &[
        "rung1_common_mode_control",
        "rung1_x5_like_rig_meets_the_thresholds",
        "rung1_kb_rig_meets_the_thresholds",
    ]),
    named(Why::Cost, "spherecut-synth", "audio", &["sync_flash_beep_beeps_on_its_white_frames"]),
    named(Why::Cost, "spherecut-synth", "seek", &[
        "h264_recovery_points_that_count_frames_seek_exactly",
        "h264_keyframes_without_recovery_points_seek_exactly",
        "a_cut_at_an_i_frame_decodes_from_its_start_as_it_opens",
        "h264_i_frames_listed_as_sync_samples_seek_exactly",
    ]),
    named(Why::Stabilize, "spherecut-export", "stabilize", STABILIZE_EXPORT),
    named(Why::Stabilize, "spherecut-cli", "frame", &["frame_stabilize_lock_prints_its_object", "frame_stabilize_on_a_file_without_imu_is_no_imu"]),
    named(Why::Stabilize, "spherecut-cli", "render", &["frame_project_and_render_agree_under_lock"]),
    named(Why::Stabilize, "spherecut-agent", "look", &["look_of_a_locked_project_is_stabilised"]),
    named(Why::Stabilize, "spherecut-app", "stabilize", STABILIZE_PANE),
    named(Why::Stabilize, "spherecut-export", "audio", &["ambix_turns_with_the_stabilised_picture"]),
];

/// The Stabilize pane's window tests in the heavy set (M4.9, m4-plan
/// amendment 4): all but `the_pane_sets_lock_in_one_undo_step`,
/// `a_file_without_imu_turns_the_pane_off_with_words` and
/// `an_old_layout_gains_the_pane`, which stay in Tier 1 with
/// `never_blocks_stabilize` within the kittests' 7 s.
const STABILIZE_PANE: &[&str] = &[
    "the_smoothing_drag_is_one_gesture_and_previews",
    "the_viewer_draws_through_s",
    "lock_here_sets_the_reference_to_the_playhead",
    "an_equirect_media_turns_the_pane_off_with_validates_words",
    "sync_stands_aside_while_playing_and_ends_in_one_edit",
    "sync_finds_the_offset_written_into_the_imu",
];

/// Export's `stabilize` tests in the heavy set (M4.8): every one but
/// `sha256_is_fips_180_4s`, a vector check that takes no time.
const STABILIZE_EXPORT: &[&str] = &[
    "an_off_project_exports_the_same_bytes_as_m3",
    "a_locked_export_of_the_moving_twin_holds_still",
    "s_follows_the_shown_frame_not_the_output_time",
    "a_locked_export_under_an_orientation_holds_still",
    "a_late_frame_takes_the_held_pairs_s",
    "an_export_without_imu_warns_not_stabilized",
    "an_export_outside_the_imus_span_warns_not_stabilized",
    "visual_pairs_measure_the_twins_turn",
];

/// The lines of [`HEAVY`] for `why`.
pub(crate) fn of(why: Why) -> Vec<Heavy> {
    HEAVY.iter().filter(|h| h.why == why).copied().collect()
}

/// The function a heavy run's steps take: [`run_set`], or a control's
/// stand-in for it.
pub(crate) type Runner = fn(&Path, &[Heavy], bool, &[(&str, &OsStr)], bool) -> Result<(), String>;

/// Each line of `set` as a run names it: `<package>'s <target>` for a
/// whole binary, and `<package>'s <target>::<test>` a test for the rest.
pub(crate) fn names(set: &[Heavy]) -> Vec<String> {
    set.iter()
        .flat_map(|h| match h.tests {
            Tests::All => vec![format!("{}'s {}", h.package, h.target)],
            Tests::Named(tests) => tests
                .iter()
                .map(|t| format!("{}'s {}::{t}", h.package, h.target))
                .collect(),
        })
        .collect()
}

/// libtest's arguments that leave `set`'s named tests out of a run of
/// the workspace's tests: `--exact`, so that a `--skip` takes the test of
/// its name alone and not every test whose name holds it, then a `--skip`
/// a test; none where no line names its tests.
pub(crate) fn skip_args(set: &[Heavy]) -> Vec<&'static str> {
    let mut args = Vec::new();
    for h in set {
        if let Tests::Named(tests) = h.tests {
            for test in tests {
                args.extend(["--skip", test]);
            }
        }
    }
    if !args.is_empty() {
        args.insert(0, "--exact");
    }
    args
}

/// A test target of a workspace (kind `test`), as `cargo metadata`
/// gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TestTarget {
    pub(crate) package: String,
    pub(crate) name: String,
}

/// The test targets in `metadata`, the JSON of `cargo metadata
/// --no-deps --format-version 1`.
fn targets_in(metadata: &str) -> Result<Vec<TestTarget>> {
    let json: serde_json::Value =
        serde_json::from_str(metadata).context("`cargo metadata` printed no JSON")?;
    let mut out = Vec::new();
    for package in json["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        for target in package["targets"].as_array().into_iter().flatten() {
            let test = target["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|k| k == "test"));
            if test && let Some(target) = target["name"].as_str() {
                out.push(TestTarget {
                    package: name.to_string(),
                    name: target.to_string(),
                });
            }
        }
    }
    Ok(out)
}

/// The test targets of the cargo workspace at `dir`, from `cargo
/// metadata --no-deps` with `env` added to cargo's environment.
pub(crate) fn test_targets(dir: &Path, env: &[(&str, &OsStr)]) -> Result<Vec<TestTarget>> {
    let out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .envs(env.iter().copied())
        .current_dir(dir)
        .output()
        .context("could not run `cargo metadata`")?;
    if !out.status.success() {
        bail!(
            "`cargo metadata` failed in {}:\n{}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    targets_in(&String::from_utf8_lossy(&out.stdout))
}

/// The test targets a run of the workspace's tests names with `--test`
/// to leave `set`'s whole binaries out: every one of `targets` but those,
/// each name once. Cargo picks a test target by its name in every
/// package, so a whole binary whose name another package's target shares
/// is refused, as is one the workspace hasn't.
pub(crate) fn kept_targets(targets: &[TestTarget], set: &[Heavy]) -> Result<Vec<String>> {
    let whole: Vec<&Heavy> = set
        .iter()
        .filter(|h| matches!(h.tests, Tests::All))
        .collect();
    for h in &whole {
        let named: Vec<&TestTarget> = targets.iter().filter(|t| t.name == h.target).collect();
        if !named.iter().any(|t| t.package == h.package) {
            bail!(
                "the heavy set names {}'s test target `{}`, which the workspace hasn't",
                h.package,
                h.target
            );
        }
        if let Some(other) = named.iter().find(|t| t.package != h.package) {
            bail!(
                "the heavy set leaves {}'s test binary `{}` out whole, but cargo picks test \
                 targets by their names and {}'s has that name too: name its tests instead",
                h.package,
                h.target,
                other.package
            );
        }
    }
    let mut kept: Vec<String> = Vec::new();
    for t in targets {
        if !whole.iter().any(|h| h.target == t.name) && !kept.contains(&t.name) {
            kept.push(t.name.clone());
        }
    }
    Ok(kept)
}

/// What a run that leaves `set` out says of it.
pub(crate) fn left_out(set: &[Heavy]) -> String {
    format!(
        "the heavy set is left out of the Tier 1 run ({}): `cargo xtask check --merge` runs it, \
         as before every push to main, and `cargo xtask heavy` alone",
        names(set).join(", ")
    )
}

/// The cargo command line that runs `h`'s line of the set, in the dev
/// profile or with `release` in release: the binary with libtest's
/// threads and its output captured, as the check's Tier 1 run runs its
/// binaries, and for a line of named tests those alone, exactly. `-p`
/// builds it against its package's own features, not the workspace's
/// as the Tier 1 run does (the module's doc says what that costs).
pub(crate) fn cargo_args(h: &Heavy, release: bool) -> Vec<&'static str> {
    let mut args = vec!["test"];
    if release {
        args.push("--release");
    }
    args.extend([
        "-p", h.package, "--test", h.target, "--color", "never", "--", "--format", "pretty",
    ]);
    if let Tests::Named(tests) = h.tests {
        args.push("--exact");
        args.extend(tests.iter().copied());
    }
    args
}

/// Runs `set` in the cargo workspace at `dir` ([`cargo_args`] a line,
/// with `env` added to cargo's environment), every line whatever came of
/// the one before. With `echo` what cargo prints goes to stderr as it
/// comes, with each line's time after it. The error names each test that
/// failed, skipped or didn't run, and why.
pub(crate) fn run_set(
    dir: &Path,
    set: &[Heavy],
    release: bool,
    env: &[(&str, &OsStr)],
    echo: bool,
) -> Result<(), String> {
    let mut why = Vec::new();
    for h in set {
        let args = cargo_args(h, release);
        if echo {
            eprintln!("==> cargo {}", args.join(" "));
        }
        let ran = cargo_teed_in(dir, &args, env, &[], echo);
        let verdict = verdict(h, ran.ok, &ran.text);
        if echo {
            eprintln!(
                "==> {}'s {}: {} in {:.1} s",
                h.package,
                h.target,
                if verdict.is_ok() { "passed" } else { "FAILED" },
                ran.elapsed.as_secs_f64()
            );
        }
        if let Err(e) = verdict {
            why.push(e);
        }
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("\n"))
    }
}

/// What a test of `h`'s that didn't pass came to, `outcome` (none where
/// it has no result), in a run that printed `output`.
fn not_passed(h: &Heavy, test: &str, outcome: Option<&Outcome>, output: &str) -> Option<String> {
    let name = format!("{}::{test}", h.target);
    match outcome {
        Some(Outcome::Passed) => None,
        Some(Outcome::Skipped(reason)) => Some(format!(
            "{name} skipped ({reason}), and a heavy test, a Tier 1 one, needs nothing to skip for"
        )),
        Some(Outcome::Failed(text)) => {
            let message = panic_of(text, test).unwrap_or_else(|| {
                last_lines(if text.trim().is_empty() { output } else { text }, 20)
            });
            Some(format!("{name} failed:\n{message}"))
        }
        Some(Outcome::LeftOut(_) | Outcome::DidNotRun) | None => Some(format!(
            "{name} didn't run: its binary has no test of that name at its top, renamed or moved"
        )),
    }
}

/// Whether one line's run, `output` with cargo's exit status `cargo_ok`,
/// passed each of `h`'s tests in the set; the error names each that
/// didn't and why.
fn verdict(h: &Heavy, cargo_ok: bool, output: &str) -> Result<(), String> {
    let binaries: Vec<hw_test::BinaryRun> = hw_test::split_by_binary(output)
        .iter()
        .map(|(_, text)| hw_test::parse_run(text))
        .collect();
    let binary = match binaries.as_slice() {
        [one] => one,
        [] => {
            // Cargo's own refusal: a build that failed, or no such target.
            return Err(format!(
                "`{}` ran no test binary:\n{}",
                h.target,
                last_lines(output, 20)
            ));
        }
        more => {
            return Err(format!(
                "`{}` ran {} test binaries, not its own alone",
                h.target,
                more.len()
            ));
        }
    };
    let mut why: Vec<String> = match h.tests {
        Tests::Named(tests) => tests
            .iter()
            .filter_map(|test| not_passed(h, test, binary.results.get(*test), output))
            .collect(),
        Tests::All if binary.results.is_empty() => vec![format!(
            "`{}` ran no test: a whole binary of the heavy set holds tests that run",
            h.target
        )],
        Tests::All => {
            let mut why: Vec<String> = binary
                .results
                .iter()
                .filter_map(|(test, outcome)| not_passed(h, test, Some(outcome), output))
                .collect();
            match filtered_out(output) {
                Some(0) => {}
                Some(n) => why.push(format!(
                    "`{}` left {n} of its tests out, filtered, and a whole binary of the heavy \
                     set runs every one",
                    h.target
                )),
                None => why.push(format!("`{}` printed no result line", h.target)),
            }
            why
        }
    };
    if let Some(problem) = binary.problem() {
        why.push(format!("`{}`'s binary {problem}", h.target));
    }
    if why.is_empty() && !cargo_ok {
        why.push(format!(
            "cargo failed though `{}`'s tests passed:\n{}",
            h.target,
            last_lines(output, 20)
        ));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("\n"))
    }
}

/// How many tests libtest's result line in `output` says it filtered
/// out.
fn filtered_out(output: &str) -> Option<usize> {
    let line = output.lines().find(|l| l.starts_with("test result:"))?;
    let (before, _) = line.split_once(" filtered out")?;
    before.rsplit(' ').next()?.parse().ok()
}

/// The panic of test `test` in `output`, its part of a run: the lines
/// after libtest's `thread '<test>' (<id>) panicked at file:line:col:`,
/// up to a blank line, its note on backtraces, the backtrace or
/// libtest's result.
fn panic_of(output: &str, test: &str) -> Option<String> {
    let thread = format!("thread '{test}'");
    let mut lines = output
        .lines()
        .skip_while(|l| !(l.contains(&thread) && l.contains(" panicked at ")));
    lines.next()?;
    let message: Vec<&str> = lines
        .take_while(|l| {
            !l.trim().is_empty()
                && !l.starts_with("note: ")
                && !l.starts_with("stack backtrace:")
                && !matches!(*l, "FAILED" | "ok")
        })
        .collect();
    (!message.is_empty()).then(|| message.join("\n"))
}

/// `set`, lines of the heavy set, in the workspace, in the dev profile or
/// with `release` in release: `cargo xtask heavy`, the heavy step of
/// `cargo xtask check --merge`, and `cargo xtask fit-matrix`'s with the
/// fit's lines. It fails when [`run_set`] does.
pub(crate) fn run_all(set: &[Heavy], release: bool) -> Result<()> {
    let began = Instant::now();
    eprintln!("==> the heavy set: {}", names(set).join(", "));
    if let Err(why) = run_set(&workspace_root(), set, release, &[], true) {
        bail!("the heavy set failed:\n{why}");
    }
    eprintln!(
        "==> the heavy set passed in {:.0} s",
        began.elapsed().as_secs_f64()
    );
    Ok(())
}

/// `cargo xtask heavy`: the heavy set alone, as `check --merge` runs it.
/// It refuses to start while a variable that blesses is on, as the
/// check does.
pub fn run(a: Args) -> Result<()> {
    crate::refuse_blessing(&|name: &str| std::env::var_os(name))?;
    run_all(HEAVY, a.release)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use spherecut_testkit::control::must_fail;

    use super::*;

    /// The source of `h`'s target in the workspace: `crates/<package
    /// without its spherecut- prefix>/tests/<target>.rs`, or the folder's
    /// `main.rs`.
    fn source(h: &Heavy) -> PathBuf {
        let package = h.package.strip_prefix("spherecut-").unwrap_or(h.package);
        let tests = workspace_root().join("crates").join(package).join("tests");
        let file = tests.join(format!("{}.rs", h.target));
        if file.exists() {
            file
        } else {
            tests.join(h.target).join("main.rs")
        }
    }

    /// The `.rs` files under `dir`, target directories left out.
    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.ends_with("target") {
                    rust_files(&path, out);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Whether `src`, `h`'s target, holds `test` as libtest names it and
    /// as Tier 1 runs it: a `#[test]` function at the top of the file,
    /// its attributes the lines right above it, none of them an
    /// `#[ignore]` (which would make it a Tier 2 test, listed and run by
    /// `--ignored`).
    fn at_top(src: &str, test: &str) -> Result<(), String> {
        let lines: Vec<&str> = src.lines().collect();
        let head = format!("fn {test}(");
        let at = lines
            .iter()
            .position(|l| l.starts_with(&head))
            .ok_or_else(|| format!("no `fn {test}(` at the top of its file"))?;
        let attrs: Vec<&str> = lines[..at]
            .iter()
            .rev()
            .take_while(|l| l.starts_with("#["))
            .copied()
            .collect();
        if !attrs.contains(&"#[test]") {
            return Err(format!("`fn {test}` isn't a #[test]"));
        }
        if attrs.iter().any(|a| a.starts_with("#[ignore")) {
            return Err(format!("`fn {test}` is #[ignore]d, so `--ignored` runs it"));
        }
        Ok(())
    }

    /// The files of `files` other than `own` that define a function
    /// named `test`, at any depth: the check's `--exact --skip` would
    /// leave a test of that name out too.
    fn namesakes(files: &[(PathBuf, String)], own: &Path, test: &str) -> Vec<PathBuf> {
        let head = format!("fn {test}(");
        files
            .iter()
            .filter(|(path, src)| {
                path != own && src.lines().any(|l| l.trim_start().starts_with(&head))
            })
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// Each named heavy test is a `#[test]` at the top of the file the
    /// set names, not ignored, so that the check skips it by its name and
    /// no Tier 2 run lists it, and no other function of the workspace
    /// shares its name, which the check's `--exact --skip` would leave
    /// out with it; each whole binary's file is there. The controls: the
    /// file with the test renamed, the test marked `#[ignore]`, and a
    /// namesake planted in another file.
    #[test]
    fn the_heavy_set_names_tests_at_the_top_of_their_files_once() {
        let mut paths = Vec::new();
        rust_files(&workspace_root().join("crates"), &mut paths);
        rust_files(&workspace_root().join("xtask"), &mut paths);
        let files: Vec<(PathBuf, String)> = paths
            .into_iter()
            .map(|p| {
                let src = std::fs::read_to_string(&p).unwrap();
                (p, src)
            })
            .collect();
        assert!(files.len() > 100, "{} files", files.len());
        for h in HEAVY {
            let own = source(h);
            let src =
                std::fs::read_to_string(&own).unwrap_or_else(|e| panic!("{}: {e}", own.display()));
            let Tests::Named(tests) = h.tests else {
                continue;
            };
            for test in tests {
                at_top(&src, test).unwrap_or_else(|e| panic!("{}: {e}", own.display()));
                assert_eq!(
                    namesakes(&files, &own, test),
                    Vec::<PathBuf>::new(),
                    "{test}"
                );
            }
        }
        let h = HEAVY
            .iter()
            .find(|h| h.target == "stitch")
            .expect("the window's rung 4 line");
        let Tests::Named([test]) = h.tests else {
            panic!("{h:?}");
        };
        let own = source(h);
        let src = std::fs::read_to_string(&own).unwrap();
        let renamed = src.replace(&format!("fn {test}("), &format!("fn {test}_renamed("));
        let why = must_fail(
            "stitch.rs with its rung 4 test renamed",
            at_top(&renamed, test),
        );
        assert_eq!(why, format!("no `fn {test}(` at the top of its file"));
        let ignored = src.replace(
            &format!("#[test]\nfn {test}("),
            &format!("#[test]\n#[ignore = \"heavy\"]\nfn {test}("),
        );
        let why = must_fail(
            "stitch.rs with its rung 4 test ignored",
            at_top(&ignored, test),
        );
        assert_eq!(
            why,
            format!("`fn {test}` is #[ignore]d, so `--ignored` runs it")
        );
        let mut planted = files.clone();
        planted.push((
            PathBuf::from("crates/app/tests/viewer.rs"),
            format!("mod m {{\n    #[test]\n    fn {test}() {{}}\n}}\n"),
        ));
        let found = namesakes(&planted, &own, test);
        must_fail(
            "a namesake of the window's rung 4 test in viewer.rs",
            found.is_empty(),
        );
        assert_eq!(found, [PathBuf::from("crates/app/tests/viewer.rs")]);
    }

    /// The lines Pat's choices of 2026-12-01 and 2026-12-04 put in the
    /// set: the fit's two binaries whole, which `fit-matrix` runs too,
    /// export's rung 4 suite whole, the window's, the CLI's and agents'
    /// rung 4 end to end tests by their names, and M3.14's W4 by its
    /// name; and M4.8's stabilised end to end tests by their names (the
    /// orchestrator's choice on the M3.6/M3.11 precedent, Pat chose this
    /// on 2026-12-02). [`HEAVY`] holds each of them and may hold more: a
    /// line added to it needs nothing here.
    const CHOSEN: &[Heavy] = &[
        whole(Why::Fit, "spherecut-render", "fit_recovery"),
        whole(Why::Fit, "spherecut-cli", "rig_fit_e2e"),
        whole(Why::Rung4, "spherecut-export", "stitched"),
        named(
            Why::Rung4,
            "spherecut-app",
            "stitch",
            &["rung4_from_the_window_matches_the_library_export"],
        ),
        named(
            Why::Rung4,
            "spherecut-cli",
            "render",
            &["rung4_from_spherecut_render_matches_the_library_export"],
        ),
        named(
            Why::Rung4,
            "spherecut-agent",
            "render",
            &["rung4_from_an_agents_render_matches_the_library_export"],
        ),
        // Pat's choice of 2026-12-04: M3.14's W4, the window's export
        // under the proxy held to rung 4's flat floor, before merges only.
        named(
            Why::Rung4,
            "spherecut-app",
            "proxy",
            &["an_export_with_proxies_on_decodes_the_master"],
        ),
        named(
            Why::Stabilize,
            "spherecut-export",
            "stabilize",
            STABILIZE_EXPORT,
        ),
        named(
            Why::Stabilize,
            "spherecut-cli",
            "frame",
            &[
                "frame_stabilize_lock_prints_its_object",
                "frame_stabilize_on_a_file_without_imu_is_no_imu",
            ],
        ),
        named(
            Why::Stabilize,
            "spherecut-cli",
            "render",
            &["frame_project_and_render_agree_under_lock"],
        ),
        named(
            Why::Stabilize,
            "spherecut-agent",
            "look",
            &["look_of_a_locked_project_is_stabilised"],
        ),
    ];

    /// Whether `names` and `skip`, [`names`] and [`skip_args`] of `set`,
    /// are what its lines make, whatever lines it holds: a name a whole
    /// binary and one a named test, in the set's order, and the skips
    /// `--exact` then a `--skip` a named test, in that order, and nothing
    /// else (none where no line names its tests). The error is the first
    /// thing that isn't so.
    fn shape(set: &[Heavy], names: &[String], skip: &[&str]) -> Result<(), String> {
        let mut want = Vec::new();
        let mut tests = Vec::new();
        for h in set {
            match h.tests {
                Tests::All => want.push(format!("{}'s {}", h.package, h.target)),
                Tests::Named(named) => {
                    for &test in named {
                        want.push(format!("{}'s {}::{test}", h.package, h.target));
                        tests.push(test);
                    }
                }
            }
        }
        if names != want {
            return Err(format!("the names are {names:?}, not {want:?}"));
        }
        if tests.is_empty() {
            return match skip {
                [] => Ok(()),
                _ => Err(format!("skips {skip:?} where no line names its tests")),
            };
        }
        let Some((&"--exact", pairs)) = skip.split_first() else {
            return Err(format!("skips {skip:?} that don't start with `--exact`"));
        };
        let mut skipped = Vec::new();
        for pair in pairs.chunks(2) {
            match pair {
                ["--skip", test] => skipped.push(*test),
                _ => return Err(format!("`{}` in the skips, not a `--skip`", pair.join(" "))),
            }
        }
        if skipped != tests {
            return Err(format!("the skips take {skipped:?}, not {tests:?}"));
        }
        Ok(())
    }

    /// Whether `set` holds each line of `chosen` as it is chosen: whole or
    /// its tests by name, for its reason (the fit's lines are the ones
    /// `fit-matrix` runs). The error names the first it hasn't.
    fn holds(set: &[Heavy], chosen: &[Heavy]) -> Result<(), String> {
        for c in chosen {
            let same: Vec<Heavy> = set.iter().filter(|h| h.why == c.why).copied().collect();
            let have = names(&same);
            for name in names(&[*c]) {
                if !have.contains(&name) {
                    return Err(format!("the set hasn't {name} as a {:?} line", c.why));
                }
            }
        }
        Ok(())
    }

    /// Whether each of `set`'s [`names`] is there once. The error names
    /// the first that isn't.
    fn once(set: &[Heavy]) -> Result<(), String> {
        let all = names(set);
        for (i, name) in all.iter().enumerate() {
            if all[..i].contains(name) {
                return Err(format!("{name} is in the heavy set twice"));
            }
        }
        Ok(())
    }

    /// The commands of a heavy run: a line's binary, its named tests by
    /// their names exactly, in the profile asked for. The set's names and
    /// the check's arguments that leave its named tests out are what its
    /// lines make, whatever lines it holds, so that a line added to
    /// [`HEAVY`] is the one change it takes; the set holds the lines Pat
    /// chose, and `fit-matrix` runs the fit's; no test is in it twice. The
    /// controls: skips without `--exact`, skips short of a named test,
    /// names short of a line, sets without one of the lines chosen or with
    /// a fit line moved to rung 4's, and a test in the set twice.
    #[test]
    fn the_heavy_set_runs_each_line_as_its_own_command() {
        let [recovery, e2e, _, window, ..] = CHOSEN else {
            panic!("{CHOSEN:?}");
        };
        assert_eq!(
            cargo_args(recovery, false).join(" "),
            "test -p spherecut-render --test fit_recovery --color never -- --format pretty"
        );
        assert_eq!(
            cargo_args(window, true).join(" "),
            "test --release -p spherecut-app --test stitch --color never -- --format pretty \
             --exact rung4_from_the_window_matches_the_library_export"
        );
        shape(HEAVY, &names(HEAVY), &skip_args(HEAVY)).unwrap();
        holds(HEAVY, CHOSEN).unwrap();
        // `fit-matrix` runs each fit line and no other.
        holds(&of(Why::Fit), &CHOSEN[..2]).unwrap();
        assert!(of(Why::Fit).iter().all(|h| h.why == Why::Fit));
        assert_eq!(
            of(Why::Fit).len()
                + of(Why::Rung4).len()
                + of(Why::Stabilize).len()
                + of(Why::Cost).len(),
            HEAVY.len()
        );
        // Export's SHA-256 vector stays in Tier 1: no line names it.
        assert!(
            !names(HEAVY)
                .iter()
                .any(|n| n.ends_with("::sha256_is_fips_180_4s")),
            "{:?}",
            names(HEAVY)
        );
        // A set of whole binaries alone skips nothing by name.
        shape(&CHOSEN[..3], &names(&CHOSEN[..3]), &skip_args(&CHOSEN[..3])).unwrap();
        assert_eq!(skip_args(&CHOSEN[..3]), Vec::<&str>::new());
        // A line more, a test of export's `teardown`, takes nothing else:
        // the names and skips follow it.
        let mut more = HEAVY.to_vec();
        more.push(named(
            Why::Rung4,
            "spherecut-export",
            "teardown",
            &["repeated_exports_leave_nothing_behind"],
        ));
        shape(&more, &names(&more), &skip_args(&more)).unwrap();
        holds(&more, CHOSEN).unwrap();
        // No test or binary is in the set twice, which would run it twice
        // before a merge; the control: a cost line that names the
        // window's rung 4 test again.
        once(HEAVY).unwrap();
        let mut twice = HEAVY.to_vec();
        twice.push(named(
            Why::Cost,
            "spherecut-app",
            "stitch",
            &["rung4_from_the_window_matches_the_library_export"],
        ));
        let why = must_fail("a test in the set twice", once(&twice));
        assert_eq!(
            why,
            "spherecut-app's stitch::rung4_from_the_window_matches_the_library_export is in the \
             heavy set twice"
        );
        let said = left_out(HEAVY);
        for name in names(HEAVY) {
            assert!(said.contains(&name), "{said}");
        }
        assert!(said.contains("cargo xtask check --merge"), "{said}");

        let skip = skip_args(HEAVY);
        let why = must_fail(
            "skips without --exact",
            shape(HEAVY, &names(HEAVY), &skip[1..]),
        );
        assert!(why.contains("don't start with `--exact`"), "{why}");
        let why = must_fail(
            "skips short of a named test",
            shape(HEAVY, &names(HEAVY), &skip[..skip.len() - 2]),
        );
        assert!(why.starts_with("the skips take"), "{why}");
        let why = must_fail(
            "names short of a line",
            shape(HEAVY, &names(&HEAVY[1..]), &skip),
        );
        assert!(why.starts_with("the names are"), "{why}");
        let without: Vec<Heavy> = HEAVY
            .iter()
            .filter(|h| h.target != e2e.target)
            .copied()
            .collect();
        let why = must_fail("the set without rig_fit_e2e", holds(&without, CHOSEN));
        assert_eq!(
            why,
            "the set hasn't spherecut-cli's rig_fit_e2e as a Fit line"
        );
        let moved: Vec<Heavy> = HEAVY
            .iter()
            .map(|h| match h.target {
                "fit_recovery" => whole(Why::Rung4, h.package, h.target),
                _ => *h,
            })
            .collect();
        let why = must_fail("fit_recovery as a rung 4 line", holds(&moved, CHOSEN));
        assert_eq!(
            why,
            "the set hasn't spherecut-render's fit_recovery as a Fit line"
        );
    }

    /// A test target, for the canned workspaces.
    fn target(package: &str, name: &str) -> TestTarget {
        TestTarget {
            package: package.into(),
            name: name.into(),
        }
    }

    /// `cargo metadata`'s test targets, and the targets a run keeps to
    /// leave the set's whole binaries out: all but those, each name once.
    /// It refuses a whole binary the workspace hasn't, and one whose name
    /// another package's target shares, which cargo would leave out with
    /// it. The control: a set that leaves out cli's `render` whole, which
    /// agent's `render` shares.
    #[test]
    fn a_whole_binary_is_left_out_by_keeping_every_other_target() {
        let metadata = r#"{"packages":[
            {"name":"a","targets":[{"kind":["lib"],"name":"a"},{"kind":["test"],"name":"slow"},
                {"kind":["test"],"name":"render"}]},
            {"name":"b","targets":[{"kind":["bin"],"name":"b"},{"kind":["test"],"name":"render"},
                {"kind":["custom-build"],"name":"build-script-build"}]}]}"#;
        let targets = targets_in(metadata).unwrap();
        assert_eq!(
            targets,
            [
                target("a", "slow"),
                target("a", "render"),
                target("b", "render")
            ]
        );
        let slow = whole(Why::Fit, "a", "slow");
        assert_eq!(kept_targets(&targets, &[slow]).unwrap(), ["render"]);
        assert_eq!(kept_targets(&targets, &[]).unwrap(), ["slow", "render"]);
        let named_render = named(Why::Rung4, "b", "render", &["t"]);
        assert_eq!(
            kept_targets(&targets, &[slow, named_render]).unwrap(),
            ["render"]
        );
        let why = kept_targets(&targets, &[whole(Why::Fit, "a", "gone")]).unwrap_err();
        assert_eq!(
            why.to_string(),
            "the heavy set names a's test target `gone`, which the workspace hasn't"
        );
        let why = must_fail(
            "b's render left out whole, a name a's render shares",
            kept_targets(&targets, &[whole(Why::Rung4, "b", "render")]),
        );
        assert!(why.to_string().contains("a's has that name too"), "{why}");
    }

    /// Cargo's line for a heavy binary, as it runs it.
    const RUNNING: &str = "     Running tests/slow.rs (target/debug/deps/slow-0123456789abcdef)\n";

    /// The planted line of named tests the canned runs are of.
    const SLOW: Heavy = named(
        Why::Fit,
        "heavy-control",
        "slow",
        &["planted_passes", "planted_fails"],
    );

    /// The planted whole binary, the same canned runs.
    const WHOLE: Heavy = whole(Why::Rung4, "heavy-control", "slow");

    /// A run of [`SLOW`], output captured: `planted_passes` passes, and
    /// `planted_fails` passes where `fails` is empty, skips where it is
    /// "skip", and else fails with it as its panic's message.
    fn canned(fails: &str) -> String {
        let panic = match fails {
            "" => None,
            "skip" => Some("TIER2-SKIP: nothing here".to_string()),
            message => Some(message.to_string()),
        };
        let Some(panic) = panic else {
            return format!(
                "{RUNNING}\nrunning 2 tests\ntest planted_fails ... ok\ntest planted_passes ... \
                 ok\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered \
                 out; finished in 0.01s\n\n"
            );
        };
        format!(
            "{RUNNING}\nrunning 2 tests\ntest planted_fails ... FAILED\ntest planted_passes ... \
             ok\n\nfailures:\n\n---- planted_fails stdout ----\nwhat the test printed\n\n\
             thread 'planted_fails' (7) panicked at tests/slow.rs:6:5:\n{panic}\nnote: run with \
             `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n\nfailures:\n    \
             planted_fails\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 \
             filtered out; finished in 0.01s\n\nerror: test failed, to rerun pass `-p \
             heavy-control --test slow`\n"
        )
    }

    /// The runs whose verdict must fail although cargo exited 0, by name:
    /// they ran less than the set.
    fn silent() -> [(&'static str, String); 2] {
        [
            (
                "a test filtered out",
                format!(
                    "{RUNNING}\nrunning 1 test\ntest planted_passes ... ok\n\n\
                     test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered \
                     out; finished in 0.00s\n\n"
                ),
            ),
            (
                "no test run",
                format!(
                    "{RUNNING}\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 \
                     ignored; 0 measured; 3 filtered out; finished in 0.00s\n\n"
                ),
            ),
        ]
    }

    /// Whether `verdict` fails each of [`silent`]'s runs, of [`SLOW`] and
    /// of [`WHOLE`] alike: the first it passes, if any.
    fn refuses_silent_runs(
        verdict: fn(&Heavy, bool, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        for (name, output) in silent() {
            for h in [&SLOW, &WHOLE] {
                if verdict(h, true, &output).is_ok() {
                    return Err(format!("{name} passes"));
                }
            }
        }
        Ok(())
    }

    /// A heavy line's verdict on canned cargo and libtest output: a pass
    /// passes, and a failure, a skip, a test that didn't run, a missing
    /// target and a binary that died after its tests each fail, naming
    /// what went wrong, for a line of named tests and a whole binary
    /// alike. The control: a verdict by cargo's exit status alone, which
    /// passes the runs that ran less than the set.
    #[test]
    fn a_heavy_line_passes_only_when_each_test_it_holds_passed() {
        for h in [&SLOW, &WHOLE] {
            verdict(h, true, &canned("")).unwrap();
            let why = verdict(h, false, &canned("a planted heavy failure")).unwrap_err();
            assert_eq!(why, "slow::planted_fails failed:\na planted heavy failure");
            let why = verdict(h, false, &canned("skip")).unwrap_err();
            assert_eq!(
                why,
                "slow::planted_fails skipped (nothing here), and a heavy test, a Tier 1 one, \
                 needs nothing to skip for"
            );
            let missing = "error: no test target named `slow` in `heavy-control` package\n";
            let why = verdict(h, false, missing).unwrap_err();
            assert!(
                why.contains("ran no test binary") && why.contains(missing.trim()),
                "{why}"
            );
            let died = format!(
                "{}error: test failed, to rerun pass `-p heavy-control --test slow`\n\nCaused \
                 by:\n  process didn't exit successfully: \
                 `target/debug/deps/slow-0123456789abcdef` (signal: 11, SIGSEGV: invalid memory \
                 reference)\n",
                canned("")
            );
            let why = verdict(h, false, &died).unwrap_err();
            assert!(why.contains("SIGSEGV"), "{why}");
        }
        refuses_silent_runs(verdict).unwrap();
        let (_, filtered) = &silent()[0];
        let why = verdict(&SLOW, true, filtered).unwrap_err();
        assert!(why.contains("slow::planted_fails didn't run"), "{why}");
        let why = verdict(&WHOLE, true, filtered).unwrap_err();
        assert_eq!(
            why,
            "`slow` left 2 of its tests out, filtered, and a whole binary of the heavy set runs \
             every one"
        );
        let (_, none) = &silent()[1];
        let why = verdict(&WHOLE, true, none).unwrap_err();
        assert_eq!(
            why,
            "`slow` ran no test: a whole binary of the heavy set holds tests that run"
        );

        fn by_status(_h: &Heavy, cargo_ok: bool, _output: &str) -> Result<(), String> {
            if cargo_ok {
                Ok(())
            } else {
                Err("cargo failed".into())
            }
        }
        by_status(&SLOW, true, &canned("")).unwrap();
        by_status(&SLOW, false, &canned("a planted heavy failure")).unwrap_err();
        let why = must_fail(
            "a verdict by cargo's exit status alone",
            refuses_silent_runs(by_status),
        );
        assert_eq!(why, "a test filtered out passes");
    }
}
