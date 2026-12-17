//! Eye positions from the iris centres and the head pose.
//!
//! Each iris centre (landmark 468 = the person's right eye, 473 = the left; Plan 04 T5) is
//! back-projected to a camera ray, and the ray is cut at the depth of that eye's canonical centre
//! under the head pose. The canonical "eye centre" is the midpoint of the eye's two corners (33/133
//! right, 263/362 left) — on the eye's surface, not the eyeball's centre; the viewpoint for
//! head-coupled rendering wants the pupil, which is close to that surface. All in the OpenCV camera
//! frame (`pose.rs`); convert with `frames.rs`.

use nalgebra::{Matrix3, Vector3};

use crate::canonical::Canonical;
use crate::pose::{Intrinsics, Pose};

/// Face-mesh ids of each eye's corners: (outer, inner).
pub const RIGHT_CORNERS: (usize, usize) = (33, 133);
pub const LEFT_CORNERS: (usize, usize) = (263, 362);
/// Iris-centre landmark ids (Face Landmarker v2).
pub const RIGHT_IRIS: usize = 468;
pub const LEFT_IRIS: usize = 473;

/// Both eyes, OpenCV camera frame (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyePair {
    /// The person's right eye.
    pub right: Vector3<f64>,
    /// The person's left eye.
    pub left: Vector3<f64>,
}

impl EyePair {
    pub fn midpoint(&self) -> Vector3<f64> {
        (self.right + self.left) / 2.0
    }
}

/// Eyeball radius used to turn an iris offset into an angle (m); adult mean ≈ 12 mm.
pub const EYEBALL_RADIUS_M: f64 = 0.012;

/// Combined gaze relative to the head, `(yaw, pitch)` in radians — **low accuracy**. Each iris's
/// offset from its eye centre, expressed in head-local axes (+X right ear, +Y up, nose −Z;
/// `frames.rs`), over [`EYEBALL_RADIUS_M`], averaged over both eyes. Signs follow the right-hand
/// rule about the head axes: +yaw = looking toward the user's **left**, +pitch = looking **up**.
pub fn gaze_yaw_pitch(model: &EyeModel, pose: &Pose, eyes: &EyePair) -> [f64; 2] {
    // OpenCV-camera offset → canonical (Rᵀ) → head-local (−x, y, −z).
    let head = |iris: &Vector3<f64>, centre: &Vector3<f64>| {
        let c = pose.r.transpose() * (iris - (pose.r * centre + pose.t));
        Matrix3::new(-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0) * c
    };
    let d = (head(&eyes.right, &model.right) + head(&eyes.left, &model.left)) / 2.0;
    let s = |v: f64| (v / EYEBALL_RADIUS_M).clamp(-1.0, 1.0).asin();
    [s(-d.x), s(d.y)]
}

/// Canonical eye centres, model frame (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeModel {
    pub right: Vector3<f64>,
    pub left: Vector3<f64>,
}

impl EyeModel {
    pub fn new(c: &Canonical) -> Self {
        let mid = |(a, b): (usize, usize)| {
            (Vector3::from(c.vertices[a]) + Vector3::from(c.vertices[b])) / 2.0
        };
        Self {
            right: mid(RIGHT_CORNERS),
            left: mid(LEFT_CORNERS),
        }
    }

    /// Place both eyes: `iris_right` / `iris_left` are the iris centres in pixels.
    pub fn place(
        &self,
        pose: &Pose,
        intr: &Intrinsics,
        iris_right: [f64; 2],
        iris_left: [f64; 2],
    ) -> EyePair {
        let cut = |model: &Vector3<f64>, px: [f64; 2]| {
            let depth = (pose.r * model + pose.t).z;
            let ray = Vector3::new(
                (px[0] - intr.cx) / intr.fx,
                (px[1] - intr.cy) / intr.fy,
                1.0,
            );
            ray * depth
        };
        EyePair {
            right: cut(&self.right, iris_right),
            left: cut(&self.left, iris_left),
        }
    }

    /// Iris pixels from full landmark arrays: (right, left).
    pub fn iris_px(landmarks: &[[f32; 3]]) -> ([f64; 2], [f64; 2]) {
        let p = |i: usize| [landmarks[i][0] as f64, landmarks[i][1] as f64];
        (p(RIGHT_IRIS), p(LEFT_IRIS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::Mount;
    use nalgebra::{Matrix3, Rotation3};

    fn model() -> EyeModel {
        // Canonical corners 33/133 and 263/362 (cm, from canonical_face_model.obj).
        let right = (Vector3::new(-4.445859, 2.663991, 3.173422)
            + Vector3::new(-1.856432, 2.585245, 3.757904))
            / 200.0;
        let left = Vector3::new(-right.x, right.y, right.z);
        EyeModel { right, left }
    }

    #[test]
    fn eyes_land_on_the_canonical_centres_when_the_irises_look_at_them() {
        let intr = Intrinsics::from_hfov(640, 480, 70.0);
        let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
        let pose = Pose {
            r: Rotation3::from_euler_angles(0.1, -0.3, 0.05).matrix() * facing,
            t: Vector3::new(0.04, -0.02, 0.62),
        };
        let m = model();
        let truth_r = pose.r * m.right + pose.t;
        let truth_l = pose.r * m.left + pose.t;
        let e = m.place(&pose, &intr, intr.project(&truth_r), intr.project(&truth_l));
        assert!((e.right - truth_r).norm() < 1e-9);
        assert!((e.left - truth_l).norm() < 1e-9);
        // An iris 3 px right of the eye centre moves that eye along image +x only.
        let mut px = intr.project(&truth_r);
        px[0] += 3.0;
        let e2 = m.place(&pose, &intr, px, intr.project(&truth_l));
        let d = e2.right - truth_r;
        assert!(d.x > 0.0 && d.y.abs() < 1e-12 && d.z.abs() < 1e-12);
    }

    #[test]
    fn eyes_head_5cm_right_moves_viewpoint_plus_x_on_screen() {
        let intr = Intrinsics::from_hfov(640, 480, 70.0);
        let mount = Mount::top_bezel(181.4);
        let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
        let m = model();
        let vp = |t: Vector3<f64>| {
            let pose = Pose { r: facing, t };
            let e = m.place(
                &pose,
                &intr,
                intr.project(&(pose.r * m.right + pose.t)),
                intr.project(&(pose.r * m.left + pose.t)),
            );
            mount.point_to_screen(&e.midpoint())
        };
        let a = vp(Vector3::new(0.0, 0.0, 0.6));
        // The user 5 cm to their right is image-left: OpenCV x −0.05.
        let b = vp(Vector3::new(-0.05, 0.0, 0.6));
        let d = b - a;
        assert!(
            (d.x - 0.05).abs() < 1e-9 && d.y.abs() < 1e-9 && d.z.abs() < 1e-9,
            "{d:?}"
        );
        // The person's right eye is on the user's right: larger screen X than the left eye.
        let pose = Pose {
            r: facing,
            t: Vector3::new(0.0, 0.0, 0.6),
        };
        let e = m.place(
            &pose,
            &intr,
            intr.project(&(pose.r * m.right + pose.t)),
            intr.project(&(pose.r * m.left + pose.t)),
        );
        assert!(mount.point_to_screen(&e.right).x > mount.point_to_screen(&e.left).x);
    }

    #[test]
    fn eyes_gaze_signs_follow_the_head_axes() {
        let intr = Intrinsics::from_hfov(640, 480, 70.0);
        let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
        let pose = Pose {
            r: facing,
            t: Vector3::new(0.0, 0.0, 0.6),
        };
        let m = model();
        let px = |p: Vector3<f64>| intr.project(&(pose.r * p + pose.t));
        let gaze = |dx_img: f64, dy_img: f64| {
            let (mut r, mut l) = (px(m.right), px(m.left));
            r[0] += dx_img;
            l[0] += dx_img;
            r[1] += dy_img;
            l[1] += dy_img;
            gaze_yaw_pitch(&m, &pose, &m.place(&pose, &intr, r, l))
        };
        let g = gaze(0.0, 0.0);
        assert!(g[0].abs() < 1e-12 && g[1].abs() < 1e-12, "{g:?}");
        // Irises toward image-right = toward the user's LEFT (unmirrored camera): +yaw.
        let g = gaze(4.0, 0.0);
        assert!(g[0] > 0.05 && g[1].abs() < 1e-9, "{g:?}");
        // Irises toward image-up: looking up, +pitch.
        let g = gaze(0.0, -4.0);
        assert!(g[1] > 0.05 && g[0].abs() < 1e-9, "{g:?}");
    }
}
