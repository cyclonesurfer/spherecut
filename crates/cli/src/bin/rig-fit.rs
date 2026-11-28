//! `rig-fit`, a developer tool behind the `fit` feature (M3 plan 8.9):
//! everything it does is `spherecut_cli::fit`'s.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    spherecut_cli::fit::main()
}
