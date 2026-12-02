//! The Stitch pane's Profile line (M3 plan 13.3, 17): its jobs, their
//! guard and the tests' hold, on `camera::profile`.
//!
//! The window keeps its stitch profiles under [`root_for`]'s root, none
//! under `--smoke`.

use std::ffi::OsString;
use std::path::PathBuf;

/// Where the window keeps its stitch profiles (M3 plan 17):
/// `camera::profile::root` of the config home that
/// `spherecut_core::dirs::config_home_from(var)` gives, so
/// `$XDG_CONFIG_HOME/spherecut/stitch` for an absolute `XDG_CONFIG_HOME`,
/// else `$HOME/.config/spherecut/stitch` for an absolute `HOME`, else
/// none; and none when `smoke` is true, since a `--smoke` run reads and
/// writes no profile. `var` gives a variable's value by its name, as
/// `run` passes `std::env::var_os`. Pure: no I/O and no `may_block`.
pub fn root_for(var: impl Fn(&str) -> Option<OsString>, smoke: bool) -> Option<PathBuf> {
    if smoke {
        return None;
    }
    let home = spherecut_core::dirs::config_home_from(var)?;
    Some(spherecut_camera::profile::root(&home))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use spherecut_testkit::control::must_fail;

    use super::*;

    /// A getter of the variables `pairs` sets, by name, as `run` passes
    /// `std::env::var_os`: no test sets the process's own.
    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    #[ignore = "M3.16 unit (b)"]
    fn a_profile_jobs_answer_is_taken_only_for_its_project_and_media() {
        todo!()
    }

    #[test]
    #[ignore = "M3.16 unit (b)"]
    fn the_current_profile_is_the_last_saved_or_applied_else_the_medias() {
        todo!()
    }

    #[test]
    #[ignore = "M3.16 unit (b)"]
    fn a_pending_profile_job_keeps_the_idle_window_repainting() {
        todo!()
    }

    #[test]
    #[ignore = "M3.16 unit (b)"]
    fn a_new_projects_default_is_one_undo_step_and_leaves_it_clean() {
        todo!()
    }

    /// Section 17's place, `$XDG_CONFIG_HOME/spherecut/stitch` or
    /// `$HOME/.config/spherecut/stitch`, through `camera::profile::root`;
    /// none under `--smoke` and none with no absolute home. `run` calls
    /// [`root_for`] as it is, so this holds the window's root.
    #[test]
    fn the_profile_root_is_the_config_homes_stitch_folder_and_none_under_smoke() {
        let both = [("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/home/p")];
        let root = root_for(vars(&both), false);
        assert_eq!(
            root,
            Some(spherecut_camera::profile::root(Path::new("/cfg"))),
            "an absolute XDG_CONFIG_HOME: camera::profile::root of it"
        );
        assert_eq!(
            root,
            Some(PathBuf::from("/cfg/spherecut/stitch")),
            "an absolute XDG_CONFIG_HOME: section 17's place"
        );
        let home = Some(PathBuf::from("/home/p/.config/spherecut/stitch"));
        let relative = [("XDG_CONFIG_HOME", "cfg"), ("HOME", "/home/p")];
        assert_eq!(
            root_for(vars(&relative), false),
            home,
            "a relative XDG_CONFIG_HOME counts as unset"
        );
        assert_eq!(
            root_for(vars(&[("HOME", "/home/p")]), false),
            home,
            "no XDG_CONFIG_HOME: HOME's .config"
        );
        assert_eq!(
            root_for(vars(&[("HOME", "home/p")]), false),
            None,
            "a relative HOME and no XDG_CONFIG_HOME: no root"
        );
        // The check that a run keeps profiles somewhere, which holds with
        // an absolute HOME and must fail under --smoke with the same.
        let kept = |root: &Option<PathBuf>| root.is_some();
        assert!(
            kept(&root_for(vars(&[("HOME", "/home/p")]), false)),
            "an absolute HOME: a root"
        );
        let smoke = root_for(vars(&both), true);
        assert_eq!(smoke, None, "--smoke: no root");
        let root = root_for(vars(&[("HOME", "/home/p")]), true);
        must_fail("the profile root under --smoke", kept(&root));
    }

    #[test]
    #[ignore = "M3.16 unit (b)"]
    fn an_applied_profile_of_another_calibration_warns_naming_both_hashes() {
        todo!()
    }
}
