//! Frame conversions: the pose solver's OpenCV camera frame → README's camera frame → README's
//! screen frame, and the canonical face's axes → README's head-local axes.
//!
//! - **OpenCV camera** (solver, `pose.rs`): x image-right, y image-down, z forward into the scene.
//! - **README camera**: +X the user's right, +Y up, +Z toward the user. apple-isp frames are the
//!   camera's own (unmirrored) view (Plan 04 T2), so the user's right is image-left: README camera =
//!   OpenCV camera turned 180° about z, i.e. `(−x, −y, z)`. A camera that delivers **mirrored**
//!   frames is handled before this step: [`unmirror_pose`] turns the pose solved on the mirrored
//!   image into the real one, and the pipeline swaps and reflects the eyes the same way.
//! - **Screen**: origin at the visible area's centre, +X right, +Y up, +Z toward the viewer. The
//!   camera sits at [`Mount::offset`] in it, with its optical axis tipped by [`Mount::tilt`].
//! - **Head-local**: +X the user's right ear, +Y up, +Z out of the **back** of the head (the nose
//!   looks along −Z, like an OpenGL camera); identity = upright, facing the screen. The canonical
//!   face's axes are +x the person's left, +y up, +z out of the face: head-local = canonical turned
//!   180° about y.

use nalgebra::{Matrix3, Rotation3, UnitQuaternion, Vector3};

/// Where the camera sits relative to the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mount {
    /// Camera optical centre in the screen frame (m).
    pub offset: Vector3<f64>,
    /// Rotation of the camera about the screen's X axis (rad). Positive tips the optical axis
    /// **down** (toward the keyboard): the camera's +Z becomes `(0, −sin, cos)` in screen axes.
    pub tilt: f64,
}

/// Bezel gap assumed between the top of the visible area and the camera (mm).
pub const DEFAULT_BEZEL_MM: f64 = 6.0;

impl Mount {
    /// A laptop camera centred on the top bezel: `(0, height/2 + 6 mm, 0)`, untilted.
    pub fn top_bezel(screen_height_mm: f64) -> Self {
        Self {
            offset: Vector3::new(
                0.0,
                (screen_height_mm / 2.0 + DEFAULT_BEZEL_MM) / 1000.0,
                0.0,
            ),
            tilt: 0.0,
        }
    }

    /// README camera axes → screen axes.
    pub fn rotation(&self) -> Rotation3<f64> {
        Rotation3::from_axis_angle(&Vector3::x_axis(), self.tilt)
    }

    /// A point in the OpenCV camera frame → the screen frame.
    pub fn point_to_screen(&self, p_cv: &Vector3<f64>) -> Vector3<f64> {
        self.rotation() * cv_to_camera(p_cv) + self.offset
    }

    /// A direction (or velocity) in the OpenCV camera frame → screen axes.
    pub fn vector_to_screen(&self, v_cv: &Vector3<f64>) -> Vector3<f64> {
        self.rotation() * cv_to_camera(v_cv)
    }

    /// Head orientation in the screen frame from the solver's canonical→OpenCV rotation.
    pub fn head_to_screen(&self, r_cv_from_canonical: &Matrix3<f64>) -> UnitQuaternion<f64> {
        let cam_from_cv = Matrix3::new(-1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0);
        let canonical_from_head = Matrix3::new(-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0);
        let m = self.rotation().matrix() * cam_from_cv * r_cv_from_canonical * canonical_from_head;
        UnitQuaternion::from_rotation_matrix(&Rotation3::from_matrix(&m))
    }
}

/// Reflection of the OpenCV camera frame across its x = 0 plane: what a horizontally mirrored
/// image does to the world.
pub fn mirror_point(p: &Vector3<f64>) -> Vector3<f64> {
    Vector3::new(-p.x, p.y, p.z)
}

/// The real head pose from one solved on a mirrored image (and vice versa: an involution).
///
/// A mirrored image of the face at `(R, t)` looks like an unmirrored image of a face at
/// `X' = M·X`, M = diag(−1, 1, 1). The face is left/right symmetric, so the landmark model labels
/// the reflected face like a normal one: its point i sits where the real face's mirror-twin of i
/// is, `p_twin(i) = M_c·p_i` with M_c = diag(−1, 1, 1) in canonical axes. Hence the solved pose is
/// `(M·R·M_c, M·t)`, and applying the same map again recovers `(R, t)`.
pub fn unmirror_pose(r: &Matrix3<f64>, t: &Vector3<f64>) -> (Matrix3<f64>, Vector3<f64>) {
    let m = Matrix3::new(-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);
    (m * r * m, mirror_point(t))
}

/// OpenCV camera → README camera: `(−x, −y, z)`.
pub fn cv_to_camera(p: &Vector3<f64>) -> Vector3<f64> {
    Vector3::new(-p.x, -p.y, p.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vector3<f64>, b: Vector3<f64>) -> bool {
        (a - b).norm() < 1e-9
    }

    #[test]
    fn frames_head_right_of_camera_is_plus_x_on_screen() {
        // README's laptop default for the M2 Air: camera 96.7 mm above the screen centre.
        let m = Mount::top_bezel(181.4);
        assert!(close(m.offset, Vector3::new(0.0, 0.0967, 0.0)));
        // The user 5 cm to their right appears on the image LEFT: OpenCV x = −0.05.
        let head = m.point_to_screen(&Vector3::new(-0.05, 0.0, 0.6));
        assert!(close(head, Vector3::new(0.05, 0.0967, 0.6)), "{head:?}");
        // Image-up (OpenCV −y) is screen +Y; forward from the camera is toward the user (+Z).
        let up = m.point_to_screen(&Vector3::new(0.0, -0.02, 0.6));
        assert!((up.y - (0.0967 + 0.02)).abs() < 1e-9);
    }

    #[test]
    fn frames_tilt_rotates_y_and_z_as_documented() {
        let m = Mount {
            offset: Vector3::zeros(),
            tilt: 10f64.to_radians(),
        };
        // The optical axis (camera +Z) tips down: (0, −sin 10°, cos 10°).
        let axis = m.vector_to_screen(&Vector3::new(0.0, 0.0, 1.0));
        assert!(close(
            axis,
            Vector3::new(0.0, -10f64.to_radians().sin(), 10f64.to_radians().cos())
        ));
        // So a user on the optical axis at 0.6 m sits below the camera in screen Y.
        let p = m.point_to_screen(&Vector3::new(0.0, 0.0, 0.6));
        assert!(p.y < 0.0 && p.z < 0.6 && (p.norm() - 0.6).abs() < 1e-9);
        // X is untouched.
        assert!(close(
            m.vector_to_screen(&Vector3::new(-1.0, 0.0, 0.0)),
            Vector3::x()
        ));
    }

    #[test]
    fn frames_facing_the_camera_is_identity_and_turns_keep_their_sense() {
        let m = Mount::top_bezel(181.4);
        // Canonical face looking into the camera: 180° about OpenCV x (pose.rs tests).
        let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
        let q = m.head_to_screen(&facing);
        assert!(q.angle() < 1e-9, "{q:?}");
        // Turning the head toward the user's right (nose toward screen +X): in OpenCV terms the
        // nose (canonical +z) swings toward image-left, −x.
        let turn = Rotation3::from_axis_angle(&Vector3::y_axis(), 0.3).matrix() * facing;
        let nose_cv = turn * Vector3::z();
        assert!(nose_cv.x < 0.0);
        let q = m.head_to_screen(&turn);
        let nose_screen = q * Vector3::new(0.0, 0.0, -1.0);
        assert!(
            nose_screen.x > 0.0 && nose_screen.z < 0.0,
            "{nose_screen:?}"
        );
        let right_ear = q * Vector3::x();
        assert!(
            right_ear.z > 0.0,
            "right ear swings toward the user: {right_ear:?}"
        );
    }

    #[test]
    fn frames_unmirror_recovers_the_real_pose_from_a_mirrored_image() {
        // A real face 8 cm toward image-right (OpenCV +x), turned 0.4 rad, at 0.6 m.
        let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
        let r = Rotation3::from_euler_angles(0.1, 0.4, -0.05).matrix() * facing;
        let t = Vector3::new(0.08, -0.02, 0.6);
        // Canonical points and their mirror twins (symmetric face).
        let p = Vector3::new(0.03, 0.02, 0.04);
        let twin = Vector3::new(-p.x, p.y, p.z);
        // What the mirrored image shows at label p: the reflection of the real twin point.
        let seen = mirror_point(&(r * twin + t));
        // The solver finds a proper rotation explaining it; unmirror_pose maps it back.
        let (rv, tv) = unmirror_pose(&r, &t);
        assert!((rv.determinant() - 1.0).abs() < 1e-12);
        assert!(
            (rv * p + tv - seen).norm() < 1e-12,
            "virtual pose explains the mirrored view"
        );
        let (rr, tr) = unmirror_pose(&rv, &tv);
        assert!((rr - r).norm() < 1e-12 && (tr - t).norm() < 1e-12);
        // The real face at image-right (OpenCV +x) appears at image-left in the mirrored view.
        assert!(tv.x < 0.0);
    }
}
