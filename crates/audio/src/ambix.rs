//! First-order ambiX turned by the picture's stabilisation rotation
//! (m4-plan section 9, DECISIONS D106).
//!
//! A 360 clip's sound field is recorded in the rig frame, as its picture
//! is. When M4 turns the picture by the stabilisation rotation `S(t)`
//! (display from rig, m4-plan section 4), the sound must turn with it, or
//! a voice heard from the left stays on the left while its speaker
//! swings to the front. This module builds that turn only; decoding to
//! stereo or binaural, and FuMa on input, are M6's.
//!
//! # Format
//!
//! First order ambiX: ACN channel order **(W, Y, Z, X)**, SN3D
//! normalisation, which SA3D describes and YouTube expects. A plane wave
//! of gain `g` from the unit direction `(x, y, z)` (ambiX axes) is
//! `(g, g·y, g·z, g·x)`: W carries the pressure, and X, Y, Z the
//! direction, with `X² + Y² + Z² = W²`.
//!
//! # Axes
//!
//! ambiX's axes are **X front, Y left, Z up**; D33's are +X right, +Y up,
//! −Z forward. So front (D33 −Z) is ambiX +X, left (D33 −X) is ambiX +Y,
//! and up (D33 +Y) is ambiX +Z, and a D33 direction `d` is `P · d` in
//! ambiX with
//!
//! ```text
//!     ⎡ 0  0 −1⎤
//! P = ⎢−1  0  0⎥        (a proper rotation: det P = +1, P⁻¹ = Pᵀ)
//!     ⎣ 0  1  0⎦
//! ```
//!
//! ([`AMBIX_FROM_D33`]). The tests check it by the three named directions,
//! with a mirrored `P` (left and right swapped, det −1) as the control
//! that must fail (D32).
//!
//! # The rotation
//!
//! A direction `d` in the rig is `S · d` in the display, so the field's
//! (X, Y, Z) turn by `R_a = P · S · Pᵀ` ([`rotation_matrix`]) and W, which
//! has no direction, is left alone: a plane wave from `d` comes out as
//! the plane wave from `S · d`, so a sound in the picture stays on its
//! source.
//!
//! # Over time
//!
//! `S` is known once per video frame, and audio runs at 48 kHz, so a
//! block of samples between two frames must not take one matrix (a fast
//! turn would step at each frame and zipper). [`rotate_block`] turns
//! sample `i` of an `n`-sample block by the rotation a fraction `i / n`
//! of the way from `S_start` to `S_end` along the great arc between them
//! (slerp): `S_start` holds at the block's first sample and `S_end` at the
//! first sample of the next block, so consecutive blocks join with no
//! repeated or skipped step.
//!
//! The plan (m4-plan section 9) slerps only the block's ends and
//! crossfades the two 3 × 3 matrices linearly inside. Slerping at every
//! sample is used instead because it is both simpler and exact: every
//! sample's matrix is a true rotation, so the field's energy is kept
//! exactly at every sample (a crossfade of two rotations is not a
//! rotation: mid-block it shrinks the field by `1 − cos(θ/2)`, 0.1 % for
//! a 5° step), and no limit on the block's length is needed for its
//! accuracy. Its cost, a sine, a cosine and a 3 × 3 matrix per sample, is
//! small beside a decoder's.
//!
//! The maths is `f64` (`glam::DQuat`, as `spherecut-sphere`'s), the
//! samples `f32`; each sample is widened, turned and rounded once.

use glam::{DMat3, DQuat, DVec3};

/// ACN channel index of W (order 0).
pub const W: usize = 0;
/// ACN channel index of Y (left).
pub const Y: usize = 1;
/// ACN channel index of Z (up).
pub const Z: usize = 2;
/// ACN channel index of X (front).
pub const X: usize = 3;

/// `P`: a D33 direction (+X right, +Y up, −Z forward) in ambiX's axes
/// (X front, Y left, Z up). Rows `[[0,0,−1],[−1,0,0],[0,1,0]]`, given
/// here by columns (see the module docs).
pub const AMBIX_FROM_D33: DMat3 = DMat3::from_cols(
    DVec3::new(0.0, -1.0, 0.0),
    DVec3::new(0.0, 0.0, 1.0),
    DVec3::new(-1.0, 0.0, 0.0),
);

/// The first-order ambiX (ACN, SN3D) frame of a plane wave of `gain`
/// arriving from `dir`, a unit vector in D33's frame: `(W, Y, Z, X)`.
///
/// For the tests and for M6's encoders; `dir` is taken as unit length.
pub fn encode_plane_wave(dir: DVec3, gain: f32) -> [f32; 4] {
    encode_with(AMBIX_FROM_D33, dir, gain)
}

/// [`encode_plane_wave`] with the axis map `p` given, so the tests can
/// run it with a wrong one.
fn encode_with(p: DMat3, dir: DVec3, gain: f32) -> [f32; 4] {
    let a = p * dir;
    let g = f64::from(gain);
    let mut frame = [0.0; 4];
    frame[W] = gain;
    frame[Y] = (g * a.y) as f32;
    frame[Z] = (g * a.z) as f32;
    frame[X] = (g * a.x) as f32;
    frame
}

/// The 3 × 3 rotation `P · S · Pᵀ` that turns a field's `(X, Y, Z)`
/// (as a column vector in ambiX's axes, X first) by `s`, the
/// stabilisation rotation (display from rig, m4-plan section 4), a unit
/// quaternion.
///
/// A quaternion that is not unit length is normalised first, so the
/// matrix is always a rotation and the field's energy is kept; one that
/// is zero or not finite turns nothing.
pub fn rotation_matrix(s: DQuat) -> DMat3 {
    conjugated(AMBIX_FROM_D33, unit(s))
}

/// `s` at unit length; the identity when it is zero or not finite, which
/// no rotation is.
fn unit(s: DQuat) -> DQuat {
    let len = s.length();
    if len.is_finite() && len > 0.0 {
        s / len
    } else {
        DQuat::IDENTITY
    }
}

fn conjugated(p: DMat3, s: DQuat) -> DMat3 {
    p * DMat3::from_quat(s) * p.transpose()
}

/// One frame `(W, Y, Z, X)` turned by `m`, a matrix from
/// [`rotation_matrix`]; W is passed through untouched.
pub fn rotate_frame(m: &DMat3, frame: [f32; 4]) -> [f32; 4] {
    let v = DVec3::new(
        f64::from(frame[X]),
        f64::from(frame[Y]),
        f64::from(frame[Z]),
    );
    let r = *m * v;
    let mut out = frame;
    out[Y] = r.y as f32;
    out[Z] = r.z as f32;
    out[X] = r.x as f32;
    out
}

/// Turns a block of interleaved ambiX frames `(W, Y, Z, X)` in place,
/// frame `i` of `n` by the rotation `i / n` of the way along the short
/// arc from `s_start` to `s_end` (see the module docs: `s_start` holds at
/// the block's first frame, `s_end` at the next block's first).
///
/// `s_start` and `s_end` are the stabilisation rotations (display from
/// rig) at those two instants, normalised here (as [`rotation_matrix`]
/// does), so a quaternion a little off unit length never scales the
/// field. They are taken to differ by less than a half turn, as two
/// video frames' rotations do (180° in 1/30 s is 5400 °/s); the short arc
/// is the one turned.
///
/// The caller (M6's mixer) takes `S` at each block's edges from motion's
/// `StabilizedTrack::at`, which gives it at any time (the camera's own
/// orientation there, against the mode's target between frames), so a
/// block's edges need not fall on video frames; a mixer that has `S` only
/// at the frames splits blocks at the sample nearest each frame's time
/// (48 000 / 29.97 is 1601.6 samples a frame), off by at most half a
/// sample's turn, about 10 µs of it, far below anything audible.
pub fn rotate_block(frames: &mut [[f32; 4]], s_start: DQuat, s_end: DQuat) {
    let n = frames.len();
    if n == 0 {
        return;
    }
    let arc = ShortArc::new(unit(s_start), unit(s_end));
    for (i, frame) in frames.iter_mut().enumerate() {
        let s = arc.at(i as f64 / n as f64);
        *frame = rotate_frame(&rotation_matrix(s), *frame);
    }
}

/// The short great arc from one rotation to another, as an axis and an
/// angle of the turn between them (in the frame `a` is in).
#[derive(Debug, Clone, Copy)]
struct ShortArc {
    from: DQuat,
    axis: DVec3,
    angle: f64,
}

impl ShortArc {
    fn new(from: DQuat, to: DQuat) -> Self {
        // The turn that takes `from` to `to`, applied after it.
        let mut rel = to * from.conjugate();
        if rel.w < 0.0 {
            // q and −q are one rotation; this sign is the short way.
            rel = -rel;
        }
        let v = DVec3::new(rel.x, rel.y, rel.z);
        let s = v.length();
        // atan2 keeps tiny angles accurate, where acos(w) does not.
        let angle = 2.0 * s.atan2(rel.w);
        let axis = if s > 1e-300 { v / s } else { DVec3::X };
        Self { from, axis, angle }
    }

    /// The rotation a fraction `t` of the way along.
    fn at(&self, t: f64) -> DQuat {
        if t == 0.0 {
            return self.from;
        }
        DQuat::from_axis_angle(self.axis, self.angle * t) * self.from
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use spherecut_testkit::control::{at_most, must_fail};
    use std::f64::consts::{PI, TAU};

    /// Uniformly distributed unit vectors.
    fn unit_dir() -> impl Strategy<Value = DVec3> {
        (-1.0f64..=1.0, 0.0f64..TAU).prop_map(|(z, phi)| {
            let r = (1.0 - z * z).max(0.0).sqrt();
            DVec3::new(r * phi.cos(), r * phi.sin(), z)
        })
    }

    fn unit_quat() -> impl Strategy<Value = DQuat> {
        (unit_dir(), -PI..PI).prop_map(|(axis, angle)| DQuat::from_axis_angle(axis, angle))
    }

    /// Any first-order frame, plane wave or not (a diffuse field's X, Y,
    /// Z need not match W).
    fn any_frame() -> impl Strategy<Value = [f32; 4]> {
        proptest::array::uniform4(-1.0f32..=1.0)
    }

    fn max_diff(a: [f32; 4], b: [f32; 4]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (f64::from(*x) - f64::from(y)).abs())
            .fold(0.0, f64::max)
    }

    fn directional_energy(f: [f32; 4]) -> f64 {
        [f[X], f[Y], f[Z]]
            .iter()
            .map(|c| f64::from(*c).powi(2))
            .sum()
    }

    /// How far the axis map `p` sends the three named D33 directions
    /// from where ambiX puts them (front → X, left → Y, up → Z), as the
    /// largest component error of the encoded plane waves.
    fn axis_map_error(p: DMat3) -> f64 {
        let named = [
            (DVec3::NEG_Z, X, "front"),
            (DVec3::NEG_X, Y, "left"),
            (DVec3::Y, Z, "up"),
        ];
        named
            .iter()
            .map(|&(dir, channel, _)| {
                let mut want = [0.0f32; 4];
                want[W] = 1.0;
                want[channel] = 1.0;
                max_diff(encode_with(p, dir, 1.0), want)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn the_axis_map_sends_front_left_and_up_to_x_y_and_z() {
        assert!(at_most(axis_map_error(AMBIX_FROM_D33), 0.0).passes() == Some(true));
        // P is a proper rotation, so it turns the field and never mirrors it.
        assert!((AMBIX_FROM_D33.determinant() - 1.0).abs() < 1e-15);
        let pp = AMBIX_FROM_D33 * AMBIX_FROM_D33.transpose();
        assert!(pp.abs_diff_eq(DMat3::IDENTITY, 1e-15));
        // Right and back and down too, for good measure.
        let e = encode_plane_wave(DVec3::X, 1.0);
        assert_eq!(e, [1.0, -1.0, 0.0, 0.0]);
        let e = encode_plane_wave(DVec3::Z, 1.0);
        assert_eq!(e, [1.0, 0.0, 0.0, -1.0]);
        let e = encode_plane_wave(DVec3::NEG_Y, 0.5);
        assert_eq!(e, [0.5, 0.0, -0.5, 0.0]);
    }

    #[test]
    fn control_a_mirrored_axis_map_fails_the_named_directions() {
        // Left and right swapped: ambiX Y = +d.x. A mirror (det −1), the
        // likeliest slip in writing P down.
        let mirrored = DMat3::from_cols(
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
            DVec3::new(-1.0, 0.0, 0.0),
        );
        assert!((mirrored.determinant() + 1.0).abs() < 1e-15);
        let err = must_fail("a mirrored P", at_most(axis_map_error(mirrored), 0.0));
        // It fails because left lands on −Y, by the whole of 2.
        assert_eq!(err, 2.0);
    }

    #[test]
    fn named_turns_move_sounds_where_the_picture_moves_them() {
        // S yaws the display 90° left about up (+Y): a sound in front of
        // the rig is heard on the left of the display.
        let s = DQuat::from_axis_angle(DVec3::Y, PI / 2.0);
        assert!((s * DVec3::NEG_Z).abs_diff_eq(DVec3::NEG_X, 1e-15));
        let front = encode_plane_wave(DVec3::NEG_Z, 1.0);
        let turned = rotate_frame(&rotation_matrix(s), front);
        assert!(max_diff(turned, [1.0, 1.0, 0.0, 0.0]) < 1e-7);
        // A pitch up about the right axis (+X) lifts the front to above.
        let s = DQuat::from_axis_angle(DVec3::X, PI / 2.0);
        let turned = rotate_frame(&rotation_matrix(s), front);
        assert!(max_diff(turned, [1.0, 0.0, 1.0, 0.0]) < 1e-7);
    }

    /// The plane-wave check's control: the field turned in the wrong
    /// frame (`Pᵀ · S · P`, the map written backwards) must miss the
    /// turned direction.
    #[test]
    fn control_the_turn_conjugated_the_wrong_way_misses() {
        let s = DQuat::from_axis_angle(DVec3::new(1.0, 2.0, -0.5).normalize(), 1.1);
        let wrong = conjugated(AMBIX_FROM_D33.transpose(), s);
        let d = DVec3::new(0.2, -0.4, -0.8).normalize();
        let turned = rotate_frame(&wrong, encode_plane_wave(d, 1.0));
        let err = max_diff(turned, encode_plane_wave(s * d, 1.0));
        let miss = must_fail("Pᵀ S P", at_most(err, 1e-6));
        assert!(miss > 0.1, "{miss}");
    }

    #[test]
    fn composition_is_the_product() {
        let a = DQuat::from_axis_angle(DVec3::new(1.0, 2.0, 3.0).normalize(), 0.7);
        let b = DQuat::from_axis_angle(DVec3::new(-2.0, 0.5, 1.0).normalize(), 2.9);
        let ab = rotation_matrix(a * b);
        assert!(ab.abs_diff_eq(rotation_matrix(a) * rotation_matrix(b), 1e-14));
    }

    #[test]
    fn a_block_runs_from_its_start_to_the_next_blocks_start() {
        let s0 = DQuat::from_axis_angle(DVec3::Y, 0.2);
        let s1 = DQuat::from_axis_angle(DVec3::new(0.3, 1.0, -0.2).normalize(), 0.3);
        let front = encode_plane_wave(DVec3::NEG_Z, 1.0);
        let n = 800;
        let mut block = vec![front; n];
        rotate_block(&mut block, s0, s1);
        // The first frame is S_start's exactly.
        assert_eq!(block[0], rotate_frame(&rotation_matrix(s0), front));
        // Every frame is the slerp i / n of the way (glam's own slerp, an
        // independent formula), so frame n would be S_end's: the next
        // block, starting at S_end, follows on with no repeated or
        // skipped step.
        for (i, f) in block.iter().enumerate() {
            let s = s0.slerp(s1, i as f64 / n as f64);
            let want = rotate_frame(&rotation_matrix(s), front);
            assert!(max_diff(*f, want) <= 1e-6, "{i}: {f:?} vs {want:?}");
        }
        // And every step, the join to the next block's first frame among
        // them, turns the source by the same angle: no zipper. The source
        // d circles the turn's axis a, so each step of total / n moves it
        // by 2·asin(sin(total / 2n)·sin α), α the angle from a to d.
        let rel = s1 * s0.conjugate();
        let (axis, total) = rel.to_axis_angle();
        let alpha = axis.angle_between(s0 * DVec3::NEG_Z);
        let even = 2.0 * ((total / (2.0 * n as f64)).sin() * alpha.sin()).asin();
        let dir = |f: [f32; 4]| DVec3::new(f64::from(f[X]), f64::from(f[Y]), f64::from(f[Z]));
        let mut next = [front];
        rotate_block(&mut next, s1, s1);
        let mut frames = block.clone();
        frames.push(next[0]);
        let steps: Vec<f64> = frames
            .windows(2)
            .map(|w| dir(w[0]).angle_between(dir(w[1])))
            .collect();
        assert_eq!(steps.len(), n);
        for (i, step) in steps.iter().enumerate() {
            assert!((step - even).abs() <= 1e-6, "{i}: {step} vs {even}");
        }
        let lo = steps.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = steps.iter().copied().fold(0.0, f64::max);
        assert!(hi - lo < 1e-6, "steps from {lo} to {hi}");
    }

    /// A rotation a little off unit length (the finding AP9: 1 % long,
    /// which in a release build scaled the field by 2 %) turns the block
    /// as the unit one does and keeps its energy; a zero or NaN one turns
    /// nothing.
    #[test]
    fn a_non_unit_rotation_is_normalised() {
        let front = encode_plane_wave(DVec3::NEG_Z, 1.0);
        let s = DQuat::from_rotation_y(0.1);
        let mut unit = [front; 4];
        let mut long = [front; 4];
        rotate_block(&mut unit, DQuat::IDENTITY, s);
        rotate_block(&mut long, DQuat::IDENTITY * 0.98, s * 1.01);
        for (u, l) in unit.iter().zip(&long) {
            assert!(max_diff(*u, *l) < 1e-7, "{u:?} {l:?}");
            assert!((directional_energy(*l) - directional_energy(front)).abs() < 1e-6);
        }
        let m = rotation_matrix(s * 1.01);
        assert!(m.abs_diff_eq(rotation_matrix(s), 1e-12));
        for bad in [DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0), DQuat::NAN] {
            assert_eq!(rotation_matrix(bad), DMat3::IDENTITY);
            let mut block = [front; 4];
            rotate_block(&mut block, bad, bad);
            assert_eq!(block, [front; 4]);
        }
    }

    #[test]
    fn a_block_takes_the_short_way_whatever_the_quaternions_sign() {
        let s0 = DQuat::from_axis_angle(DVec3::Y, 0.1);
        let s1 = DQuat::from_axis_angle(DVec3::Y, 0.2);
        let front = encode_plane_wave(DVec3::NEG_Z, 1.0);
        let mut a = vec![front; 64];
        let mut b = a.clone();
        rotate_block(&mut a, s0, s1);
        rotate_block(&mut b, s0, -s1);
        for (x, y) in a.iter().zip(&b) {
            assert!(max_diff(*x, *y) < 1e-7);
        }
    }

    #[test]
    fn an_empty_block_is_fine() {
        rotate_block(&mut [], DQuat::IDENTITY, DQuat::from_rotation_y(1.0));
    }

    proptest! {
        /// m4-plan section 9: a plane wave from d, rotated by S, is the
        /// plane wave from S · d.
        #[test]
        fn a_turned_plane_wave_is_the_plane_wave_from_the_turned_direction(
            d in unit_dir(), s in unit_quat(), gain in -1.0f32..=1.0,
        ) {
            let turned = rotate_frame(&rotation_matrix(s), encode_plane_wave(d, gain));
            let want = encode_plane_wave(s * d, gain);
            prop_assert!(max_diff(turned, want) <= 1e-6, "{turned:?} vs {want:?}");
        }

        /// The same through rotate_block, at every sample of a block.
        #[test]
        fn a_block_turns_each_sample_by_its_own_rotation(
            d in unit_dir(), s0 in unit_quat(), axis in unit_dir(),
            step in -0.2f64..0.2, n in 1usize..64,
        ) {
            let s1 = DQuat::from_axis_angle(axis, step) * s0;
            let mut block = vec![encode_plane_wave(d, 1.0); n];
            rotate_block(&mut block, s0, s1);
            for (i, f) in block.iter().enumerate() {
                let s = DQuat::from_axis_angle(axis, step * i as f64 / n as f64) * s0;
                let want = encode_plane_wave(s * d, 1.0);
                prop_assert!(max_diff(*f, want) <= 1e-6, "{i}: {f:?} vs {want:?}");
            }
        }

        #[test]
        fn w_is_untouched(f in any_frame(), s0 in unit_quat(), s1 in unit_quat()) {
            let mut block = vec![f; 16];
            rotate_block(&mut block, s0, s1);
            for g in &block {
                prop_assert_eq!(g[W].to_bits(), f[W].to_bits());
            }
        }

        /// X² + Y² + Z² is kept (to f32's rounding, a relative 2⁻²³ at
        /// most), so W² against it is too.
        #[test]
        fn energy_is_preserved(f in any_frame(), s0 in unit_quat(), s1 in unit_quat()) {
            let e0 = directional_energy(f);
            let mut block = vec![f; 16];
            rotate_block(&mut block, s0, s1);
            for g in &block {
                let e = directional_energy(*g);
                prop_assert!((e - e0).abs() <= 1e-6 * e0 + 1e-40, "{e} vs {e0}");
            }
        }

        /// Turning by S and then by S⁻¹ gives the field back.
        #[test]
        fn the_inverse_undoes_the_turn(
            f in any_frame(), s0 in unit_quat(), s1 in unit_quat(),
        ) {
            let mut block = vec![f; 16];
            rotate_block(&mut block, s0, s1);
            rotate_block(&mut block, s0.conjugate(), s1.conjugate());
            for g in &block {
                prop_assert!(max_diff(*g, f) <= 1e-6, "{g:?} vs {f:?}");
            }
        }

        #[test]
        fn composition_is_the_product_everywhere(a in unit_quat(), b in unit_quat()) {
            let ab = rotation_matrix(a * b);
            prop_assert!(ab.abs_diff_eq(rotation_matrix(a) * rotation_matrix(b), 1e-14));
        }
    }
}
