//! The world (third-person debug) view's model of the room: where the tracker believes the user's
//! head and eyes are. Screen frame throughout (README *Coordinate frames*): origin at the centre of
//! the visible panel, +X right, +Y up, +Z toward the viewer, metres. Head-local: +X right ear,
//! +Y up, +Z out of the back of the head (the nose points along −Z).

use glam::{Quat, Vec3};

use crate::eye::Z_DEFAULT;

/// Half the interpupillary distance used when the packet carries no eyes (m). Same value as
/// `glassd --fake` and the canonical face's eye centres (±3.15 cm).
pub const HALF_IPD_M: f32 = 0.0315;

/// Midpoint of the eyes in head-local metres, relative to `head_pos`. `head_pos` is the MediaPipe
/// canonical face's origin (`glass-track/src/pipeline.rs:171`, `pose.t`); its eye-corner vertices
/// 33/133/263/362 average to (±3.15, 2.62, 3.47) cm in canonical axes (+x person's left, +z out of
/// the face — `context/distilled.md`), i.e. (0, +0.026, −0.035) m head-local.
/// [REPO `models/canonical_face_model.obj`, 2026-12-17]
pub const EYE_MID_IN_HEAD: Vec3 = Vec3::new(0.0, 0.026, -0.035);

/// The dummy's pose for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DummyPose {
    /// `head_pos` (packet semantics: canonical-face origin).
    pub head_pos: Vec3,
    /// Head-local → screen rotation; identity = upright, facing the screen.
    pub head_quat: Quat,
    /// The user's left / right eye centre.
    pub eye_l: Vec3,
    pub eye_r: Vec3,
    /// True when this frame's pose came from a fresh FACE packet; false when frozen or derived
    /// from the mouse / fixed eye.
    pub tracked: bool,
}

impl DummyPose {
    /// An untracked dummy with its eyes centred on `eye_mid`, upright and facing the screen.
    pub fn facing_screen(eye_mid: Vec3) -> Self {
        Self {
            head_pos: eye_mid - EYE_MID_IN_HEAD,
            head_quat: Quat::IDENTITY,
            eye_l: eye_mid - Vec3::X * HALF_IPD_M,
            eye_r: eye_mid + Vec3::X * HALF_IPD_M,
            tracked: false,
        }
    }

    pub fn eye_mid(&self) -> Vec3 {
        (self.eye_l + self.eye_r) * 0.5
    }
}

/// The head fields of one packet, as glass-window reads them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackedHead {
    pub head_pos: [f32; 3],
    /// `x, y, z, w`.
    pub head_quat: [f32; 4],
    /// `(eye_l, eye_r)` when the packet's EYES flag is set.
    pub eyes: Option<([f32; 3], [f32; 3])>,
}

/// What this frame knows about the user.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoseInput {
    /// A fresh FACE packet: draw exactly what the tracker reported (raw, unpredicted,
    /// un-recentered).
    Tracked(TrackedHead),
    /// The tracker is connected but has no fresh face (no-face or stale): freeze.
    Hold,
    /// No tracker in charge (mouse, `--eye`, glassd absent): the dummy's eyes sit at this render
    /// eye, facing the screen.
    Eye(Vec3),
}

/// A packet quaternion as a unit `Quat`; identity if it is zero or not finite.
fn unit_quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    let len = q.length();
    if len.is_finite() && len > 1e-6 {
        q / len
    } else {
        Quat::IDENTITY
    }
}

/// This frame's dummy pose. `last` is the previous frame's answer (for [`PoseInput::Hold`]).
pub fn dummy_pose(input: PoseInput, last: Option<DummyPose>) -> DummyPose {
    match input {
        PoseInput::Tracked(t) => {
            let head_pos = Vec3::from(t.head_pos);
            let head_quat = unit_quat(t.head_quat);
            let (eye_l, eye_r) = match t.eyes {
                Some((l, r)) => (Vec3::from(l), Vec3::from(r)),
                None => {
                    let mid = head_pos + head_quat * EYE_MID_IN_HEAD;
                    let half = head_quat * (Vec3::X * HALF_IPD_M);
                    (mid - half, mid + half)
                }
            };
            DummyPose {
                head_pos,
                head_quat,
                eye_l,
                eye_r,
                tracked: true,
            }
        }
        PoseInput::Hold => match last {
            Some(p) => DummyPose {
                tracked: false,
                ..p
            },
            None => DummyPose::facing_screen(Vec3::new(0.0, 0.0, Z_DEFAULT)),
        },
        PoseInput::Eye(e) => DummyPose::facing_screen(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    #[test]
    fn world_pose_tracked_is_copied_verbatim() {
        let yaw = Quat::from_rotation_y(0.3);
        let t = TrackedHead {
            head_pos: [0.01, -0.02, 0.55],
            head_quat: yaw.to_array(),
            eyes: Some(([-0.02, 0.0, 0.52], [0.04, 0.0, 0.51])),
        };
        let p = dummy_pose(PoseInput::Tracked(t), None);
        assert!(p.tracked);
        assert_eq!(p.head_pos, Vec3::new(0.01, -0.02, 0.55));
        assert!(p.head_quat.abs_diff_eq(yaw, 1e-6));
        assert_eq!(p.eye_l, Vec3::new(-0.02, 0.0, 0.52));
        assert_eq!(p.eye_r, Vec3::new(0.04, 0.0, 0.51));
    }

    #[test]
    fn world_pose_tracked_without_eyes_derives_them_from_the_head() {
        let t = TrackedHead {
            head_pos: [0.0, 0.0, 0.6],
            head_quat: [0.0, 0.0, 0.0, 2.0], // not unit: normalised
            eyes: None,
        };
        let p = dummy_pose(PoseInput::Tracked(t), None);
        assert_eq!(p.head_quat, Quat::IDENTITY);
        // Facing the screen: eyes in front of (toward −Z, nearer the screen) and above head_pos.
        assert!(close(p.eye_mid(), Vec3::new(0.0, 0.026, 0.565)));
        assert!(p.eye_r.x > p.eye_l.x, "the user's right eye is at +X");
        assert!((p.eye_r.x - p.eye_l.x - 2.0 * HALF_IPD_M).abs() < 1e-6);
        let bad = TrackedHead {
            head_quat: [f32::NAN, 0.0, 0.0, 1.0],
            ..t
        };
        assert_eq!(
            dummy_pose(PoseInput::Tracked(bad), None).head_quat,
            Quat::IDENTITY
        );
    }

    #[test]
    fn world_pose_hold_freezes_the_last_pose_not_the_mouse() {
        let t = TrackedHead {
            head_pos: [0.05, 0.01, 0.7],
            head_quat: Quat::from_rotation_x(-0.2).to_array(),
            eyes: Some(([0.02, 0.04, 0.66], [0.08, 0.04, 0.66])),
        };
        let live = dummy_pose(PoseInput::Tracked(t), None);
        let held = dummy_pose(PoseInput::Hold, Some(live));
        assert!(!held.tracked);
        assert_eq!(
            DummyPose {
                tracked: true,
                ..held
            },
            live
        );
        let held_again = dummy_pose(PoseInput::Hold, Some(held));
        assert_eq!(held_again, held);
        // Nothing to hold yet: straight ahead at the default distance.
        let first = dummy_pose(PoseInput::Hold, None);
        assert!(close(first.eye_mid(), Vec3::new(0.0, 0.0, Z_DEFAULT)));
    }

    #[test]
    fn world_pose_mouse_eye_faces_the_screen() {
        let e = Vec3::new(-0.1, 0.05, 0.8);
        let p = dummy_pose(PoseInput::Eye(e), None);
        assert!(!p.tracked);
        assert_eq!(p.head_quat, Quat::IDENTITY);
        assert!(close(p.eye_mid(), e));
        assert!(close(p.head_pos, e - EYE_MID_IN_HEAD));
        assert!(
            p.head_pos.z > e.z,
            "the head is behind the eyes (farther from the screen)"
        );
    }
}
