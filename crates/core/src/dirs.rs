//! Where the user's folders are (M3 plan 17), from the environment alone.
//!
//! Each folder follows the XDG Base Directory rule that the CLI's
//! `install-skill` kept by hand for its data folder before it moved here
//! (`Places::from_env`, "as the XDG spec has it"): a variable's value is
//! taken only when it is an absolute path, a relative or empty value
//! counting as unset; else the default under an absolute `HOME`; else
//! none. Nothing here does I/O or calls [`crate::may_block`]: it reads the
//! environment and nothing else.
//!
//! Each function is a thin wrapper over a pure `_from` form that takes the
//! environment as a getter, since a test can't set a variable: this crate
//! forbids unsafe code, as camera and the app do, and `std::env::set_var`
//! is unsafe in edition 2024. The app's `has_display` takes its getter the
//! same way.

use std::ffi::OsString;
use std::path::PathBuf;

/// The user's home folder: `HOME` when it is an absolute path, else none.
/// M3 plan 17 names the two folders below; this third is for the CLI's
/// `install-skill`, whose two links are made under it.
pub fn home() -> Option<PathBuf> {
    home_from(|name| std::env::var_os(name))
}

/// The user's configuration folder (M3 plan 17): an absolute
/// `XDG_CONFIG_HOME`, else an absolute `HOME` joined with `.config`, else
/// none. The stitch profiles live under it.
pub fn config_home() -> Option<PathBuf> {
    config_home_from(|name| std::env::var_os(name))
}

/// The user's data folder (M3 plan 17): an absolute `XDG_DATA_HOME`, else
/// an absolute `HOME` joined with `.local/share`, else none. The CLI's
/// `install-skill` writes the skill under it.
pub fn data_home() -> Option<PathBuf> {
    data_home_from(|name| std::env::var_os(name))
}

/// [`home`]'s rule over `var`, which gives a variable's value by its name,
/// or none when it is unset: `HOME` when it is absolute, else none.
pub fn home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    absolute(&var, "HOME")
}

/// [`config_home`]'s rule over `var`, which gives a variable's value by its
/// name, or none when it is unset: an absolute `XDG_CONFIG_HOME`, else an
/// absolute `HOME` joined with `.config`, else none.
pub fn config_home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    absolute(&var, "XDG_CONFIG_HOME").or_else(|| Some(home_from(&var)?.join(".config")))
}

/// [`data_home`]'s rule over `var`, which gives a variable's value by its
/// name, or none when it is unset: an absolute `XDG_DATA_HOME`, else an
/// absolute `HOME` joined with `.local/share`, else none.
pub fn data_home_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    absolute(&var, "XDG_DATA_HOME").or_else(|| Some(home_from(&var)?.join(".local/share")))
}

/// The variable `name`'s value as a path, when it is absolute: an empty
/// or relative value counts as unset.
fn absolute(var: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    var(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// A rule of this module's: an answer from a getter.
    type Rule<'a> = &'a dyn Fn(&dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf>;

    /// A case: each variable's value, `None` for unset, and the answer a
    /// rule must give.
    type Case = (
        Vec<(&'static str, Option<&'static str>)>,
        Option<&'static str>,
    );

    /// The first case `rule` gives another answer for, as the error,
    /// naming its variables and what it gave.
    fn check(rule: Rule, cases: &[Case]) -> Result<(), String> {
        for (vars, want) in cases {
            let var = |name: &str| {
                vars.iter()
                    .find(|(n, _)| *n == name)
                    .and_then(|(_, v)| v.map(OsString::from))
            };
            let got = rule(&var);
            if got.as_deref() != want.map(std::path::Path::new) {
                return Err(format!("{vars:?} gave {got:?}, not {want:?}"));
            }
        }
        Ok(())
    }

    /// The table for `xdg` over `HOME`, its default `fallback` under a
    /// `HOME` of "/h": an absolute value as it is, whatever `HOME` is; a
    /// relative, empty or unset one the default under an absolute `HOME`,
    /// and none without one. The absolute cases come first, so that a
    /// rule that keeps any value fails first on the relative one.
    fn xdg_cases(xdg: &'static str, fallback: &'static str) -> Vec<Case> {
        let mut cases = Vec::new();
        for home in [Some("/h"), Some("h"), Some(""), None] {
            cases.push((vec![(xdg, Some("/x/cfg")), ("HOME", home)], Some("/x/cfg")));
        }
        for value in [Some("cfg"), Some(""), None] {
            cases.push((vec![(xdg, value), ("HOME", Some("/h"))], Some(fallback)));
            for home in [Some("h"), Some(""), None] {
                cases.push((vec![(xdg, value), ("HOME", home)], None));
            }
        }
        cases
    }

    /// An absolute `XDG_CONFIG_HOME` as it is; else `HOME/.config` under
    /// an absolute `HOME`; else none: a relative or empty value counts
    /// as unset, as the XDG Base Directory rule has it. Control: a rule
    /// that takes the value as it is fails on the relative case, naming
    /// what it gave back.
    #[test]
    fn config_home_is_an_absolute_xdg_config_home_else_home_dot_config() {
        let table = xdg_cases("XDG_CONFIG_HOME", "/h/.config");
        check(&|var| config_home_from(var), &table).unwrap();
        let naive = |var: &dyn Fn(&str) -> Option<OsString>| {
            var("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".config")))
        };
        let e = must_fail("XDG_CONFIG_HOME taken as it is", check(&naive, &table));
        assert!(e.contains("gave Some(\"cfg\")"), "{e}");
    }

    /// The same table for `XDG_DATA_HOME` and `HOME/.local/share`.
    /// Control: a rule that takes the value as it is fails on the
    /// relative case.
    #[test]
    fn data_home_is_an_absolute_xdg_data_home_else_home_dot_local_share() {
        let table = xdg_cases("XDG_DATA_HOME", "/h/.local/share");
        check(&|var| data_home_from(var), &table).unwrap();
        let naive = |var: &dyn Fn(&str) -> Option<OsString>| {
            var("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        };
        let e = must_fail("XDG_DATA_HOME taken as it is", check(&naive, &table));
        assert!(e.contains("gave Some(\"cfg\")"), "{e}");
    }

    /// An absolute `HOME` as it is; a relative, empty or unset one none.
    /// Control: a rule that takes `HOME` as it is fails on "h".
    #[test]
    fn home_is_an_absolute_home_or_none() {
        let table: Vec<Case> = vec![
            (vec![("HOME", Some("/h"))], Some("/h")),
            (vec![("HOME", Some("h"))], None),
            (vec![("HOME", Some(""))], None),
            (vec![("HOME", None)], None),
        ];
        check(&|var| home_from(var), &table).unwrap();
        let naive = |var: &dyn Fn(&str) -> Option<OsString>| var("HOME").map(PathBuf::from);
        let e = must_fail("HOME taken as it is", check(&naive, &table));
        assert!(e.contains("gave Some(\"h\")"), "{e}");
    }
}
