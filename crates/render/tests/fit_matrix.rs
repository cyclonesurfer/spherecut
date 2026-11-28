//! The fit's planted-truth matrix (M3 plan 8.5): the seeded geometries
//! over the whole space, each in two headings and at 1.5 m, and the
//! truths with their expected verdicts. It takes minutes in release, so
//! it runs through `cargo xtask fit-matrix`, never with the suite.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

/// Every geometry and truth of the matrix comes to its expected
/// verdict; the report is printed and written.
#[test]
#[ignore = "fit-matrix: run by cargo xtask fit-matrix"]
fn fit_matrix() {
    todo!()
}
