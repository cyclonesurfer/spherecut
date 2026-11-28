//! `cargo xtask props`: the property tests of the crates a slice
//! touched, and of the crates that depend on them, at 100,000 cases (M3
//! plan 4.1 rule 6; the review's F060).

use anyhow::Result;

#[derive(clap::Args)]
pub struct Args {}

#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn run(a: Args) -> Result<()> {
    todo!()
}

#[cfg(test)]
mod tests {
    /// The run covers each touched crate and every crate that depends
    /// on one, and no other (F060).
    #[test]
    #[ignore = "M3.6 unit (c)"]
    fn props_runs_the_touched_crates_and_their_dependents() {
        todo!()
    }
}
