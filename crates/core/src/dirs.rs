//! Where the user's folders are (M3 plan 17), from the environment alone.
//!
//! Each folder follows the XDG Base Directory rule that the CLI's
//! `install-skill` already keeps for its data folder (`Places::from_env`,
//! "as the XDG spec has it"): a variable's value is taken only when it is
//! an absolute path, a relative or empty value counting as unset; else the
//! default under an absolute `HOME`; else none. Nothing here does I/O or
//! calls [`crate::may_block`]: it reads the environment and nothing else.
//!
//! Each function is a thin wrapper over a pure `_from` form that takes the
//! environment as a getter, since a test can't set a variable: this crate
//! forbids unsafe code, as camera and the app do, and `std::env::set_var`
//! is unsafe in edition 2024. The app's `has_display` takes its getter the
//! same way.
//!
//! M3.16 unit (a) builds it: every body is a `todo!()` until then.

use std::ffi::OsString;
use std::path::PathBuf;

/// The user's home folder: `HOME` when it is an absolute path, else none.
/// M3 plan 17 names the two folders below; this third is for the CLI's
/// `install-skill`, whose two links are made under it.
pub fn home() -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

/// The user's configuration folder (M3 plan 17): an absolute
/// `XDG_CONFIG_HOME`, else an absolute `HOME` joined with `.config`, else
/// none. The stitch profiles live under it.
pub fn config_home() -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

/// The user's data folder (M3 plan 17): an absolute `XDG_DATA_HOME`, else
/// an absolute `HOME` joined with `.local/share`, else none. The CLI's
/// `install-skill` writes the skill under it.
pub fn data_home() -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

/// [`home`]'s rule over `var`, which gives a variable's value by its name,
/// or none when it is unset: `HOME` when it is absolute, else none.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

/// [`config_home`]'s rule over `var`, which gives a variable's value by its
/// name, or none when it is unset: an absolute `XDG_CONFIG_HOME`, else an
/// absolute `HOME` joined with `.config`, else none.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn config_home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

/// [`data_home`]'s rule over `var`, which gives a variable's value by its
/// name, or none when it is unset: an absolute `XDG_DATA_HOME`, else an
/// absolute `HOME` joined with `.local/share`, else none.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn data_home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.16 unit (a)"]
    fn config_home_is_an_absolute_xdg_config_home_else_home_dot_config() {
        todo!()
    }

    #[test]
    #[ignore = "M3.16 unit (a)"]
    fn data_home_is_an_absolute_xdg_data_home_else_home_dot_local_share() {
        todo!()
    }

    #[test]
    #[ignore = "M3.16 unit (a)"]
    fn home_is_an_absolute_home_or_none() {
        todo!()
    }
}
