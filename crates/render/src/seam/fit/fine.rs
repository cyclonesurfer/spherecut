//! Stage F, fine (M3 plan 8.4): on the frames at rest, the relative
//! rotation, a common focal scale and the relative centre fitted to the
//! strips' shifts by Levenberg–Marquardt with a Huber loss, with the
//! depth as the clip's kind has it (the ground under a tripod, or a q
//! for each 15° sector profiled out in closed form). It returns its
//! information matrix, each parameter's standard error and the spread
//! over the disjoint frame sets.
//!
//! Unit (a) of M3.6 writes it; `super::fit` is its only caller.
