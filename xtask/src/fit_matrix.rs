//! `cargo xtask fit-matrix`: the fit's planted-truth matrix (M3 plan
//! 8.5). It runs render's `fit_matrix` test, which fits each seeded
//! geometry and each planted truth and holds the verdict to the one
//! expected, prints the report and writes it; a slice that touches
//! `render::seam`, `sphere::rig` or `synth::lens` runs it before a push
//! (4.1 rule 6).

use anyhow::Result;

#[derive(clap::Args)]
pub struct Args {
    /// Run one truth, one geometry or the push subset alone, by the
    /// name the matrix gives it.
    #[arg(long, value_name = "NAME")]
    only: Option<String>,
    /// Build in the dev profile: slower fits, no release build.
    #[arg(long)]
    dev: bool,
}

#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn run(a: Args) -> Result<()> {
    todo!()
}

#[cfg(test)]
mod tests {
    /// The command fails, naming the truth, when a truth's verdict isn't
    /// the one expected, and passes when every one is.
    #[test]
    #[ignore = "M3.6 unit (c)"]
    fn fit_matrix_fails_when_a_truth_fails() {
        todo!()
    }
}
