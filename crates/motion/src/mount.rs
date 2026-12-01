//! How the IMU sits in the camera: rig from body (m4-plan sections 3.4
//! and 4, D101).
//!
//! `M = R_rb` turns a direction in the IMU's body frame into the rig frame
//! (D33's: +X right, +Y up, −Z forward, lens 0 forward): `d_rig = M ·
//! d_body`. It is a constant per camera model, so the world-from-body
//! orientation integration gives and the camera's orientation `C` (world
//! from rig) are tied by `R_wb = C · M`.
//!
//! A camera model's own `M` is data with its evidence and lives in the
//! camera crate (D107's X5 permutation, m4-plan section 10), not here:
//! this crate doesn't depend on camera, and whoever uses both joins them
//! (D100).

use glam::{DMat3, DQuat, DVec3};

/// Rig from body, as a unit quaternion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mount {
    /// `M = R_rb`: `d_rig = rig_from_body · d_body`.
    pub rig_from_body: DQuat,
}

/// Why axes or a matrix are not a rotation.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum MountError {
    /// The columns are not unit length and orthogonal within 1e-9.
    #[error("not orthonormal (off by {0:e})")]
    NotOrthonormal(f64),
    /// The determinant is −1: a mirror, not a rotation.
    #[error("a reflection (determinant {0}), not a rotation")]
    Reflection(f64),
}

/// How far from orthonormal a rotation matrix may be.
const ORTHO_TOL: f64 = 1e-9;

impl Mount {
    /// The IMU's axes are the rig's.
    pub const IDENTITY: Mount = Mount {
        rig_from_body: DQuat::IDENTITY,
    };

    /// From rig from body as a quaternion, normalised. It must be finite
    /// and non-zero (checked in debug builds), or the mount is NaN.
    pub fn new(rig_from_body: DQuat) -> Mount {
        debug_assert!(
            rig_from_body.is_finite() && rig_from_body.length_squared() > 0.0,
            "mount not a rotation: {rig_from_body}"
        );
        Mount {
            rig_from_body: rig_from_body.normalize(),
        }
    }

    /// From the matrix `M` with `d_rig = M · d_body`, which must be a
    /// rotation (orthonormal within 1e-9, determinant +1).
    pub fn from_matrix(m: DMat3) -> Result<Mount, MountError> {
        let off = (m.transpose() * m - DMat3::IDENTITY)
            .to_cols_array()
            .iter()
            .fold(0.0_f64, |a, v| a.max(v.abs()));
        if !m.is_finite() {
            return Err(MountError::NotOrthonormal(f64::NAN));
        }
        if off > ORTHO_TOL {
            return Err(MountError::NotOrthonormal(off));
        }
        let det = m.determinant();
        if det < 0.0 {
            return Err(MountError::Reflection(det));
        }
        Ok(Mount::new(DQuat::from_mat3(&m)))
    }

    /// From where the rig's +X (right) and +Y (up) point, written in the
    /// body frame; the rig's +Z is their cross product. D107's X5 is
    /// `from_rig_axes(DVec3::Z, DVec3::NEG_X)`: rig +X = body +Z, rig +Y =
    /// body −X, so rig −Z = body +Y.
    pub fn from_rig_axes(rig_x_in_body: DVec3, rig_y_in_body: DVec3) -> Result<Mount, MountError> {
        let z = rig_x_in_body.cross(rig_y_in_body);
        // The rows of M are the rig's axes in the body frame.
        Mount::from_matrix(DMat3::from_cols(rig_x_in_body, rig_y_in_body, z).transpose())
    }

    /// `M` as a matrix.
    pub fn matrix(&self) -> DMat3 {
        DMat3::from_quat(self.rig_from_body)
    }

    /// A direction (or rate) in the body frame, in the rig frame.
    pub fn body_to_rig(&self, v: DVec3) -> DVec3 {
        self.rig_from_body * v
    }

    /// A direction (or rate) in the rig frame, in the body frame.
    pub fn rig_to_body(&self, v: DVec3) -> DVec3 {
        self.rig_from_body.inverse() * v
    }

    /// The camera's orientation `C = R_wb · M⁻¹` from the IMU's.
    pub fn world_from_rig(&self, world_from_body: DQuat) -> DQuat {
        (world_from_body * self.rig_from_body.inverse()).normalize()
    }

    /// The IMU's orientation `R_wb = C · M` from the camera's.
    pub fn world_from_body(&self, world_from_rig: DQuat) -> DQuat {
        (world_from_rig * self.rig_from_body).normalize()
    }
}

impl Default for Mount {
    fn default() -> Mount {
        Mount::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D107's X5 permutation, which belongs to the camera crate; here only
    /// as a test case.
    fn x5() -> Mount {
        Mount::from_rig_axes(DVec3::Z, DVec3::NEG_X).unwrap()
    }

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-12
    }

    #[test]
    fn x5_permutation_maps_the_axes_m4_plan_3_4_names() {
        let m = x5();
        assert!(close(m.body_to_rig(DVec3::Z), DVec3::X));
        assert!(close(m.body_to_rig(DVec3::NEG_X), DVec3::Y));
        assert!(close(m.body_to_rig(DVec3::Y), DVec3::NEG_Z));
        // The plan's matrix, row by row: [[0,0,1],[-1,0,0],[0,-1,0]].
        let want = DMat3::from_cols_array(&[0., -1., 0., 0., 0., -1., 1., 0., 0.]);
        assert!(m.matrix().abs_diff_eq(want, 1e-12));
        assert_eq!(Mount::from_matrix(want).unwrap().matrix(), m.matrix());
    }

    #[test]
    fn rig_and_body_round_trip() {
        let m = x5();
        let v = DVec3::new(0.3, -1.2, 2.5);
        assert!(close(m.rig_to_body(m.body_to_rig(v)), v));
        let c = DQuat::from_axis_angle(DVec3::new(1., 2., 3.).normalize(), 0.7);
        let back = m.world_from_rig(m.world_from_body(c));
        assert!(back.angle_between(c) < 1e-12);
    }

    #[test]
    fn rejects_mirrors_and_non_rotations() {
        assert!(matches!(
            Mount::from_rig_axes(DVec3::X, DVec3::X),
            Err(MountError::NotOrthonormal(_))
        ));
        let mirror = DMat3::from_diagonal(DVec3::new(1., 1., -1.));
        assert!(matches!(
            Mount::from_matrix(mirror),
            Err(MountError::Reflection(_))
        ));
        let nan = DMat3::from_diagonal(DVec3::new(f64::NAN, 1., 1.));
        assert!(Mount::from_matrix(nan).is_err());
    }
}
