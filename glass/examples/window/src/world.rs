//! The world (third-person debug) view's model of the room: where the tracker believes the user's
//! head and eyes are. Screen frame throughout (README *Coordinate frames*): origin at the centre of
//! the visible panel, +X right, +Y up, +Z toward the viewer, metres. Head-local: +X right ear,
//! +Y up, +Z out of the back of the head (the nose points along −Z).

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};

use crate::config::CameraGeom;
use crate::eye::Z_DEFAULT;
use crate::mesh::{self, MeshData};
use crate::offaxis::Screen;
use crate::scene::{Material, ROOM_DEPTH};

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

// ---------------------------------------------------------------------------------------------
// Geometry. Everything is placed in the screen frame, then the whole frame is shown reclined by
// [`COSMETIC_LID_RECLINE_DEG`] (the "display" frame, +Y = up on the desk) so the laptop base sits
// flat and the torso hangs down. The recline is a display transform only: it changes no relation
// between tracked things. Constants named `COSMETIC_*` are drawn for context and measure nothing.
// ---------------------------------------------------------------------------------------------

/// Lid tilt back from vertical (deg) — a 110° opening. No IMU: not measured.
pub const COSMETIC_LID_RECLINE_DEG: f32 = 20.0;
/// Lid thickness and bezels around the visible panel (m). M2 Air-like, not measured.
pub const COSMETIC_LID_T: f32 = 0.005;
pub const COSMETIC_BEZEL_SIDE: f32 = 0.007;
pub const COSMETIC_BEZEL_TOP: f32 = 0.012;
pub const COSMETIC_BEZEL_BOTTOM: f32 = 0.018;
/// Base (keyboard deck) width × thickness × depth (m) for a 290 mm-wide panel; scales with it.
pub const COSMETIC_BASE: Vec3 = Vec3::new(0.304, 0.011, 0.215);
/// Head ellipsoid radii (m): 15 × 23 × 19 cm head.
pub const COSMETIC_HEAD_RADII: Vec3 = Vec3::new(0.075, 0.115, 0.095);
/// Head centre relative to the eye midpoint, head-local (m): behind the eyes, slightly below.
pub const COSMETIC_HEAD_FROM_EYES: Vec3 = Vec3::new(0.0, -0.005, 0.08);
/// How far the frustum and webcam cone lines reach.
pub const CONE_LEN_M: f32 = 0.8;
/// Capture aspect for the cone's vertical FOV (640x480 on the dev box; SERIES constraints).
pub const CAPTURE_ASPECT: f32 = 4.0 / 3.0;

/// Meshes the world view draws, indexed by `WorldMesh as usize`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldMesh {
    Sphere = 0,
    Slab = 1,
    Cylinder = 2,
    Quad = 3,
}

pub const WORLD_MESH_COUNT: usize = 4;

pub fn build_world_meshes() -> [MeshData; WORLD_MESH_COUNT] {
    [
        mesh::uv_sphere(1.0, 32, 16),
        mesh::rounded_box(Vec3::ONE, 0.08, 4),
        mesh::cylinder(24),
        mesh::quad(),
    ]
}

/// One lit object of the world view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldInstance {
    pub mesh: WorldMesh,
    pub model: Mat4,
    pub material: Material,
}

/// Which lit objects exist, in [`WorldFrame::instances`] order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Lid = 0,
    Base,
    Keyboard,
    Webcam,
    Head,
    Nose,
    EyeL,
    EyeR,
    PupilL,
    PupilR,
    Neck,
    Torso,
    Desk,
}

pub const PART_COUNT: usize = 13;

/// A line-list vertex (screen-frame lines are already in the display frame).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable, PartialEq)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 3],
}

/// 4 eye → corner + 4 corner → far + far rectangle (4) + screen outline (4) + webcam pyramid (8).
pub const LINE_SEGMENTS: usize = 24;
pub const LINE_VERTS: usize = LINE_SEGMENTS * 2;
/// The webcam pyramid is the last 8 segments, so hiding it is drawing a shorter prefix.
pub const CONE_VERTS: usize = 16;

/// How many of [`WorldFrame::lines`] to draw: all of them, or all but the webcam cone.
pub fn line_verts(show_cone: bool) -> usize {
    if show_cone {
        LINE_VERTS
    } else {
        LINE_VERTS - CONE_VERTS
    }
}

const FRUSTUM_NEAR_RGB: [f32; 3] = [1.0, 0.85, 0.2];
const FRUSTUM_FAR_RGB: [f32; 3] = [0.6, 0.5, 0.15];
const OUTLINE_RGB: [f32; 3] = [0.9, 0.9, 0.9];
const CONE_RGB: [f32; 3] = [0.2, 0.85, 1.0];

/// One frame of the world view. Fixed-size: building it never allocates.
#[derive(Clone, Copy, Debug)]
pub struct WorldFrame {
    pub instances: [WorldInstance; PART_COUNT],
    /// Model matrix of the laptop screen quad (textured with the real view).
    pub screen_model: Mat4,
    pub lines: [LineVertex; LINE_VERTS],
}

const fn material(c: [f32; 3], roughness: f32, metallic: f32) -> Material {
    Material {
        base_color: Vec3::from_array(c),
        roughness,
        metallic,
        emissive: Vec3::ZERO,
    }
}

const ALUMINIUM: Material = material([0.62, 0.64, 0.68], 0.35, 0.9);
const DESK: Material = material([0.28, 0.20, 0.13], 0.75, 0.0);
const KEYS: Material = material([0.06, 0.06, 0.07], 0.7, 0.0);
const LID: Material = material([0.05, 0.05, 0.06], 0.4, 0.2);
const WEBCAM: Material = Material {
    emissive: Vec3::new(0.0, 0.6, 0.2),
    ..material([0.0, 0.0, 0.0], 0.3, 0.0)
};
const SKIN: Material = material([0.82, 0.74, 0.64], 0.6, 0.0);
const NOSE: Material = material([0.92, 0.55, 0.45], 0.5, 0.0);
const EYE_WHITE: Material = material([0.95, 0.95, 0.95], 0.2, 0.0);
const PUPIL: Material = material([0.03, 0.03, 0.05], 0.2, 0.0);
/// Muted: the neck and torso are not tracked.
const UNTRACKED: Material = material([0.30, 0.31, 0.33], 0.9, 0.0);

/// Screen frame → display frame (lid reclined, desk horizontal).
pub fn display_from_screen() -> Mat4 {
    Mat4::from_rotation_x(-COSMETIC_LID_RECLINE_DEG.to_radians())
}

/// Where a ray from `eye` through screen-plane point `c` reaches z = `z`.
fn through(eye: Vec3, c: Vec3, z: f32) -> Vec3 {
    let ez = eye.z.max(crate::offaxis::MIN_EYE_Z);
    let eye = Vec3::new(eye.x, eye.y, ez);
    eye + (c - eye) * ((ez - z) / ez)
}

/// The four screen corners (z = 0), counter-clockwise from bottom-left.
pub fn screen_corners(screen: Screen) -> [Vec3; 4] {
    let (hw, hh) = (screen.w_m * 0.5, screen.h_m * 0.5);
    [
        Vec3::new(-hw, -hh, 0.0),
        Vec3::new(hw, -hh, 0.0),
        Vec3::new(hw, hh, 0.0),
        Vec3::new(-hw, hh, 0.0),
    ]
}

/// The webcam's optical axis and its four FOV-pyramid edge directions, screen frame. Tilt as
/// glass-track's `Mount::rotation`: about screen X, positive tips the axis down.
pub fn webcam_dirs(cam: CameraGeom) -> (Vec3, [Vec3; 4]) {
    let rot = Quat::from_rotation_x(cam.tilt_rad);
    let tx = (cam.hfov_deg.to_radians() * 0.5).tan();
    let ty = tx / CAPTURE_ASPECT;
    let edges = [(-tx, -ty), (tx, -ty), (tx, ty), (-tx, ty)]
        .map(|(x, y)| rot * Vec3::new(x, y, 1.0).normalize());
    (rot * Vec3::Z, edges)
}

/// Yaw (rad, about display +Y) of a head facing along `fwd` (display frame); 0 = facing the screen.
fn yaw_of(fwd: Vec3) -> f32 {
    (-fwd.x).atan2(-fwd.z)
}

/// Fill `out` with this frame's world. `render_eye` is the eye the real view used (predicted,
/// recentered): the frustum shows what is actually rendered; the dummy shows what was tracked.
pub fn build_world(
    out: &mut WorldFrame,
    screen: Screen,
    cam: CameraGeom,
    pose: &DummyPose,
    render_eye: Vec3,
) {
    let d = display_from_screen();
    let dq = Quat::from_rotation_x(-COSMETIC_LID_RECLINE_DEG.to_radians());
    let (hw, hh) = (screen.w_m * 0.5, screen.h_m * 0.5);
    let k = screen.w_m / 0.2903; // base scales with the panel
    let mut set = |part: Part, mesh: WorldMesh, model: Mat4, material: Material| {
        out.instances[part as usize] = WorldInstance {
            mesh,
            model,
            material,
        };
    };

    // Laptop lid (front face at z = 0) and its screen quad just in front.
    let lid_half = Vec3::new(
        hw + COSMETIC_BEZEL_SIDE,
        hh + (COSMETIC_BEZEL_TOP + COSMETIC_BEZEL_BOTTOM) * 0.5,
        COSMETIC_LID_T * 0.5,
    );
    let lid_centre = Vec3::new(
        0.0,
        (COSMETIC_BEZEL_TOP - COSMETIC_BEZEL_BOTTOM) * 0.5,
        -COSMETIC_LID_T * 0.5,
    );
    set(
        Part::Lid,
        WorldMesh::Slab,
        d * Mat4::from_scale_rotation_translation(lid_half, Quat::IDENTITY, lid_centre),
        LID,
    );
    out.screen_model = d * Mat4::from_scale_rotation_translation(
        Vec3::new(hw, hh, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 0.0005),
    );
    set(
        Part::Webcam,
        WorldMesh::Sphere,
        d * Mat4::from_scale_rotation_translation(Vec3::splat(0.003), Quat::IDENTITY, cam.offset_m),
        WEBCAM,
    );

    // Base: flat on the desk (display frame), hinged at the lid's bottom edge, toward the user.
    let hinge = d.transform_point3(Vec3::new(
        0.0,
        -hh - COSMETIC_BEZEL_BOTTOM,
        -COSMETIC_LID_T * 0.5,
    ));
    let base = COSMETIC_BASE * k;
    let base_c = hinge + Vec3::new(0.0, -base.y * 0.5, base.z * 0.5);
    set(
        Part::Base,
        WorldMesh::Slab,
        Mat4::from_scale_rotation_translation(base * 0.5, Quat::IDENTITY, base_c),
        ALUMINIUM,
    );
    let desk_half = Vec3::new(0.60, 0.01, 0.38) * k;
    set(
        Part::Desk,
        WorldMesh::Slab,
        Mat4::from_scale_rotation_translation(
            desk_half,
            Quat::IDENTITY,
            hinge + Vec3::new(0.0, -base.y - desk_half.y, 0.13 * k),
        ),
        DESK,
    );
    let keys_half = Vec3::new(base.x * 0.42, 0.0006, base.z * 0.22);
    set(
        Part::Keyboard,
        WorldMesh::Slab,
        Mat4::from_scale_rotation_translation(
            keys_half,
            Quat::IDENTITY,
            hinge + Vec3::new(0.0, 0.0, base.z * 0.3),
        ),
        KEYS,
    );

    // Dummy: anchored on the eyes (head_pos conventions differ: distilled.md).
    let q = pose.head_quat;
    let qd = dq * q;
    let eye_mid = pose.eye_mid();
    let head_c = eye_mid + q * COSMETIC_HEAD_FROM_EYES;
    set(
        Part::Head,
        WorldMesh::Sphere,
        Mat4::from_scale_rotation_translation(COSMETIC_HEAD_RADII, qd, d.transform_point3(head_c)),
        SKIN,
    );
    set(
        Part::Nose,
        WorldMesh::Slab,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.009, 0.018, 0.018),
            qd,
            d.transform_point3(eye_mid + q * Vec3::new(0.0, -0.03, -0.012)),
        ),
        NOSE,
    );
    for (eye, (ep, pp)) in [pose.eye_l, pose.eye_r]
        .into_iter()
        .zip([(Part::EyeL, Part::PupilL), (Part::EyeR, Part::PupilR)])
    {
        set(
            ep,
            WorldMesh::Sphere,
            Mat4::from_scale_rotation_translation(Vec3::splat(0.012), qd, d.transform_point3(eye)),
            EYE_WHITE,
        );
        set(
            pp,
            WorldMesh::Sphere,
            Mat4::from_scale_rotation_translation(
                Vec3::splat(0.005),
                qd,
                d.transform_point3(eye + q * Vec3::new(0.0, 0.0, -0.0105)),
            ),
            PUPIL,
        );
    }
    // Neck + shoulders hang straight down (display frame) from the head, yawed half as much.
    let head_d = d.transform_point3(head_c);
    let neck_bottom = head_d - Vec3::new(0.0, 0.17, 0.0);
    set(
        Part::Neck,
        WorldMesh::Cylinder,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.05, 0.12, 0.05),
            Quat::IDENTITY,
            neck_bottom,
        ),
        UNTRACKED,
    );
    let yaw = yaw_of(qd * Vec3::NEG_Z);
    set(
        Part::Torso,
        WorldMesh::Slab,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.18, 0.08, 0.09),
            Quat::from_rotation_y(yaw * 0.5),
            neck_bottom + Vec3::new(0.0, -0.06, 0.02),
        ),
        UNTRACKED,
    );

    // Lines, built in the screen frame and shown in the display frame.
    let mut i = 0;
    let mut seg = |a: Vec3, b: Vec3, color: [f32; 3]| {
        out.lines[i] = LineVertex {
            pos: d.transform_point3(a).to_array(),
            color,
        };
        out.lines[i + 1] = LineVertex {
            pos: d.transform_point3(b).to_array(),
            color,
        };
        i += 2;
    };
    let corners = screen_corners(screen);
    let far = corners.map(|c| through(render_eye, c, -ROOM_DEPTH));
    let apex = Vec3::new(
        render_eye.x,
        render_eye.y,
        render_eye.z.max(crate::offaxis::MIN_EYE_Z),
    );
    for j in 0..4 {
        let n = (j + 1) % 4;
        seg(apex, corners[j], FRUSTUM_NEAR_RGB);
        seg(corners[j], far[j], FRUSTUM_FAR_RGB);
        seg(far[j], far[n], FRUSTUM_FAR_RGB);
        seg(corners[j], corners[n], OUTLINE_RGB);
    }
    let (_, edges) = webcam_dirs(cam);
    let tips = edges.map(|e| cam.offset_m + e * CONE_LEN_M);
    for j in 0..4 {
        seg(cam.offset_m, tips[j], CONE_RGB);
        seg(tips[j], tips[(j + 1) % 4], CONE_RGB);
    }
    debug_assert_eq!(i, LINE_VERTS);
}

impl WorldFrame {
    pub fn new() -> Self {
        let blank = WorldInstance {
            mesh: WorldMesh::Sphere,
            model: Mat4::IDENTITY,
            material: UNTRACKED,
        };
        Self {
            instances: [blank; PART_COUNT],
            screen_model: Mat4::IDENTITY,
            lines: [LineVertex::default(); LINE_VERTS],
        }
    }
}

impl Default for WorldFrame {
    fn default() -> Self {
        Self::new()
    }
}

/// The fixed third-person camera: behind-left of and above the user, looking past them at the
/// laptop (display frame). From behind the user, screen +X still reads as "right": no mirroring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observer {
    pub eye: Vec3,
    pub target: Vec3,
    pub fovy_rad: f32,
}

pub const OBSERVER_NEAR: f32 = 0.02;
pub const OBSERVER_FAR: f32 = 10.0;

impl Observer {
    pub fn for_screen(screen: Screen) -> Self {
        let k = screen.w_m / 0.2903;
        Self {
            eye: Vec3::new(-0.85, 0.62, 1.40) * k,
            target: Vec3::new(0.0, -0.02, 0.25) * k,
            fovy_rad: 45f32.to_radians(),
        }
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye, self.target, Vec3::Y)
    }

    /// wgpu clip space (z ∈ [0, 1]).
    pub fn proj(&self, aspect: f32) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(
            self.fovy_rad,
            aspect.max(1e-3),
            OBSERVER_NEAR,
            OBSERVER_FAR,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    fn frame(pose: DummyPose, eye: Vec3) -> (WorldFrame, Screen, CameraGeom) {
        let screen = Screen {
            w_m: 0.2903,
            h_m: 0.1814,
        };
        let cam = CameraGeom::default();
        let mut f = WorldFrame::new();
        build_world(&mut f, screen, cam, &pose, eye);
        (f, screen, cam)
    }

    /// Display-frame point back to the screen frame.
    fn to_screen(p: [f32; 3]) -> Vec3 {
        display_from_screen()
            .inverse()
            .transform_point3(Vec3::from(p))
    }

    fn dist_to_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        (a + ab * t - p).length()
    }

    #[test]
    fn world_frustum_lines_pass_through_the_screen_corners() {
        let eye = Vec3::new(0.07, -0.03, 0.55);
        let (f, screen, _) = frame(DummyPose::facing_screen(eye), eye);
        let corners = screen_corners(screen);
        for (j, c) in corners.iter().enumerate() {
            // Segment 4j: apex → corner j; segment 4j+1: corner j → far point.
            let (a, b) = (
                to_screen(f.lines[8 * j].pos),
                to_screen(f.lines[8 * j + 1].pos),
            );
            assert!((a - eye).length() < 1e-5, "apex at the render eye");
            assert!((b - *c).length() < 1e-5, "corner {j}");
            let far = to_screen(f.lines[8 * j + 3].pos);
            assert!(
                (far.z + ROOM_DEPTH).abs() < 1e-5,
                "far end on the room's back wall"
            );
            // The extended line stays on the eye→corner ray.
            assert!(dist_to_segment(*c, eye, far) < 1e-5);
        }
    }

    #[test]
    fn world_webcam_cone_apex_and_tilt_sign() {
        let (f, _, cam) = frame(
            DummyPose::facing_screen(Vec3::new(0.0, 0.0, 0.6)),
            Vec3::new(0.0, 0.0, 0.6),
        );
        let cone0 = line_verts(false);
        assert_eq!(
            cone0,
            2 * 16,
            "the cone follows the 16 frustum/outline segments"
        );
        assert!(
            f.lines[cone0..].iter().all(|v| v.color == CONE_RGB),
            "every vertex past the hidden prefix is the cone, nothing else"
        );
        assert!(f.lines[..cone0].iter().all(|v| v.color != CONE_RGB));
        assert!((to_screen(f.lines[cone0].pos) - cam.offset_m).length() < 1e-5);
        let (axis, edges) = webcam_dirs(cam);
        assert!(
            (axis - Vec3::Z).length() < 1e-6,
            "untilted: straight at the user"
        );
        // Symmetric pyramid; vertical half-angle from the 4:3 aspect.
        let vfov = 2.0 * (edges[2].y / edges[2].z).atan();
        assert!(
            (vfov.to_degrees() - 55.4).abs() < 0.1,
            "vfov {}",
            vfov.to_degrees()
        );
        let tilted = CameraGeom {
            tilt_rad: 10f32.to_radians(),
            ..cam
        };
        let (axis, _) = webcam_dirs(tilted);
        assert!(
            axis.y < 0.0 && axis.z > 0.0,
            "positive tilt tips the axis down: {axis}"
        );
    }

    #[test]
    fn world_dummy_faces_the_screen_and_turns_the_promised_way() {
        let eye = Vec3::new(0.0, 0.0, 0.6);
        let (f, _, _) = frame(DummyPose::facing_screen(eye), eye);
        let pos = |p: Part| to_screen(f.instances[p as usize].model.w_axis.truncate().to_array());
        assert!(
            pos(Part::Nose).z < pos(Part::Head).z,
            "nose toward the screen"
        );
        assert!(pos(Part::Head).z > eye.z, "head behind the eyes");
        // Head turned toward the user's right (+X): rotation about +Y by a negative angle
        // (RH: +angle turns −Z toward −X). The nose must move to +X.
        let right = Quat::from_rotation_y(-0.4);
        let t = TrackedHead {
            head_pos: (eye - right * EYE_MID_IN_HEAD).to_array(),
            head_quat: right.to_array(),
            eyes: None,
        };
        let (f, _, _) = frame(dummy_pose(PoseInput::Tracked(t), None), eye);
        let nose = to_screen(
            f.instances[Part::Nose as usize]
                .model
                .w_axis
                .truncate()
                .to_array(),
        );
        let head = to_screen(
            f.instances[Part::Head as usize]
                .model
                .w_axis
                .truncate()
                .to_array(),
        );
        assert!(
            nose.x > head.x,
            "turned right: nose at +X of the head ({nose} vs {head})"
        );
        assert!(yaw_of(display_from_screen().transform_vector3(right * Vec3::NEG_Z)) < 0.0);
    }

    #[test]
    fn world_eyeballs_sit_exactly_on_the_tracked_eyes() {
        let t = TrackedHead {
            head_pos: [0.02, 0.01, 0.6],
            head_quat: Quat::from_rotation_x(0.2).to_array(),
            eyes: Some(([-0.01, 0.03, 0.57], [0.05, 0.035, 0.575])),
        };
        let pose = dummy_pose(PoseInput::Tracked(t), None);
        let (f, _, _) = frame(pose, pose.eye_mid());
        let at = |p: Part| to_screen(f.instances[p as usize].model.w_axis.truncate().to_array());
        assert!((at(Part::EyeL) - pose.eye_l).length() < 1e-5);
        assert!((at(Part::EyeR) - pose.eye_r).length() < 1e-5);
    }

    #[test]
    fn world_observer_sees_the_laptop_and_the_head() {
        let screen = Screen {
            w_m: 0.2903,
            h_m: 0.1814,
        };
        let o = Observer::for_screen(screen);
        let vp = o.proj(16.0 / 10.0) * o.view();
        let d = display_from_screen();
        let mut pts: Vec<Vec3> = screen_corners(screen).to_vec();
        pts.push(Vec3::new(0.0, 0.0, 0.6)); // a head
        pts.push(Vec3::new(0.0, 0.0, -ROOM_DEPTH)); // the frustum's far end
        for p in pts {
            let c = vp * d.transform_point3(p).extend(1.0);
            let n = c.truncate() / c.w;
            assert!(c.w > 0.0, "{p} in front of the observer");
            assert!(
                n.x.abs() < 1.0 && n.y.abs() < 1.0 && (0.0..1.0).contains(&n.z),
                "{p} → ndc {n}"
            );
        }
        // From behind the user: screen +X still appears to the right (no mirroring).
        let ndc = |p: Vec3| {
            let c = vp * d.transform_point3(p).extend(1.0);
            c.x / c.w
        };
        assert!(ndc(Vec3::new(0.1, 0.0, 0.6)) > ndc(Vec3::new(-0.1, 0.0, 0.6)));
    }

    #[test]
    fn world_base_lies_flat_at_the_hinge() {
        let (f, screen, _) = frame(
            DummyPose::facing_screen(Vec3::new(0.0, 0.0, 0.6)),
            Vec3::new(0.0, 0.0, 0.6),
        );
        let base = f.instances[Part::Base as usize].model;
        // Base's local +Y stays display-up (flat), and it reaches toward the user (+Z).
        assert!((base.y_axis.truncate().normalize() - Vec3::Y).length() < 1e-5);
        let c = base.w_axis.truncate();
        let hinge = display_from_screen().transform_point3(Vec3::new(
            0.0,
            -screen.h_m / 2.0 - COSMETIC_BEZEL_BOTTOM,
            0.0,
        ));
        assert!(c.z > hinge.z && c.y < hinge.y);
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
