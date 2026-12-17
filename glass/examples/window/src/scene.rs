//! The demo scene: a cool, gridded box room behind the glass with warm, glossy objects at
//! several depths, and a couple floating in front of the screen. Positions scale with the
//! physical screen so the composition holds on any monitor.

use glam::{Mat3, Mat4, Quat, Vec3};

use crate::mesh::{self, MeshData};
use crate::offaxis::Screen;

/// Room depth behind the glass (metres).
pub const ROOM_DEPTH: f32 = 0.5;

/// Which shared mesh an instance draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeshId {
    Room = 0,
    Sphere = 1,
    RoundedBox = 2,
    Knot = 3,
    Pillar = 4,
}

pub const MESH_COUNT: usize = 5;

/// Build the shared meshes, indexed by `MeshId as usize`. Unit-sized except the room.
pub fn build_meshes(screen: Screen) -> [MeshData; MESH_COUNT] {
    [
        mesh::room(screen.w_m, screen.h_m, ROOM_DEPTH, 24),
        mesh::uv_sphere(1.0, 48, 24),
        mesh::rounded_box(Vec3::ONE, 0.22, 10),
        mesh::torus_knot(2.0, 3.0, 1.0, 0.28, 384, 32),
        mesh::cylinder(40),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub base_color: Vec3,
    pub roughness: f32,
    pub metallic: f32,
    pub emissive: Vec3,
}

const fn mat(c: [f32; 3], roughness: f32, metallic: f32) -> Material {
    Material {
        base_color: Vec3::from_array(c),
        roughness,
        metallic,
        emissive: Vec3::ZERO,
    }
}

#[derive(Clone, Copy, Debug)]
enum Motion {
    Still,
    /// Spin about `axis` at `rad_s`.
    Spin {
        axis: Vec3,
        rad_s: f32,
    },
    /// Bob vertically with `amp` metres at `hz`, with a slow spin.
    Bob {
        amp: f32,
        hz: f32,
        phase: f32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Instance {
    pub mesh: MeshId,
    pub material: Material,
    /// Current model matrix (updated by [`Scene::animate`]).
    pub model: Mat4,
    base_pos: Vec3,
    base_rot: Quat,
    scale: Vec3,
    motion: Motion,
}

impl Instance {
    fn new(mesh: MeshId, pos: Vec3, scale: Vec3, material: Material, motion: Motion) -> Self {
        let mut i = Self {
            mesh,
            material,
            model: Mat4::IDENTITY,
            base_pos: pos,
            base_rot: Quat::IDENTITY,
            scale,
            motion,
        };
        i.update(0.0);
        i
    }

    fn rotated(mut self, q: Quat) -> Self {
        self.base_rot = q;
        self.update(0.0);
        self
    }

    fn update(&mut self, t: f32) {
        let (pos, rot) = match self.motion {
            Motion::Still => (self.base_pos, self.base_rot),
            Motion::Spin { axis, rad_s } => (
                self.base_pos,
                Quat::from_axis_angle(axis, rad_s * t) * self.base_rot,
            ),
            Motion::Bob { amp, hz, phase } => (
                self.base_pos + Vec3::Y * amp * (std::f32::consts::TAU * hz * t + phase).sin(),
                Quat::from_rotation_y(0.4 * t) * self.base_rot,
            ),
        };
        self.model = Mat4::from_scale_rotation_translation(self.scale, rot, pos);
    }

    /// Inverse-transpose of the model's 3×3 (correct normals under non-uniform scale).
    pub fn normal_matrix(&self) -> Mat3 {
        Mat3::from_mat4(self.model).inverse().transpose()
    }
}

#[derive(Debug)]
pub struct Scene {
    pub screen: Screen,
    pub instances: Vec<Instance>,
}

impl Scene {
    pub fn new(screen: Screen) -> Self {
        let (w, h) = (screen.w_m, screen.h_m);
        let floor = -h * 0.5;
        // Palette: cool slate room, warm key objects, one teal accent.
        let room = mat([0.34, 0.40, 0.50], 0.85, 0.0);
        let gold = mat([1.00, 0.71, 0.29], 0.28, 1.0);
        let coral = mat([0.95, 0.36, 0.30], 0.35, 0.0);
        let cream = mat([0.92, 0.86, 0.74], 0.55, 0.0);
        let orange = mat([0.98, 0.55, 0.18], 0.40, 0.0);
        let navy = mat([0.16, 0.24, 0.55], 0.20, 0.6);
        let slate = mat([0.55, 0.60, 0.68], 0.50, 0.3);
        let teal = Material {
            emissive: Vec3::new(0.05, 0.35, 0.32),
            ..mat([0.20, 0.80, 0.74], 0.25, 0.0)
        };
        let magenta = mat([0.85, 0.25, 0.62], 0.30, 0.0);
        let s = Vec3::splat;

        let r_big = 0.040_f32.min(h * 0.22);
        let r_mid = 0.028_f32.min(h * 0.15);
        let instances = vec![
            Instance::new(MeshId::Room, Vec3::ZERO, Vec3::ONE, room, Motion::Still),
            // Centre piece: slowly spinning gold knot, mid-depth.
            Instance::new(
                MeshId::Knot,
                Vec3::new(0.0, 0.02 * h, -0.17),
                s(0.034),
                gold,
                Motion::Spin {
                    axis: Vec3::new(0.3, 1.0, 0.2).normalize(),
                    rad_s: 0.35,
                },
            ),
            // Big navy sphere resting on the floor at the back.
            Instance::new(
                MeshId::Sphere,
                Vec3::new(-0.08 * w, floor + r_big, -0.42),
                s(r_big),
                navy,
                Motion::Still,
            ),
            // Coral sphere on the floor, left, mid-depth.
            Instance::new(
                MeshId::Sphere,
                Vec3::new(-0.30 * w, floor + r_mid, -0.28),
                s(r_mid),
                coral,
                Motion::Still,
            ),
            // Cream block on the floor, right back.
            Instance::new(
                MeshId::RoundedBox,
                Vec3::new(0.26 * w, floor + 0.035, -0.40),
                s(0.035),
                cream,
                Motion::Still,
            )
            .rotated(Quat::from_rotation_y(0.5)),
            // Small orange block, front-left near the glass.
            Instance::new(
                MeshId::RoundedBox,
                Vec3::new(-0.12 * w, floor + 0.016, -0.08),
                s(0.016),
                orange,
                Motion::Still,
            )
            .rotated(Quat::from_rotation_y(-0.3)),
            // Pillars at the back corners, floor to ceiling.
            Instance::new(
                MeshId::Pillar,
                Vec3::new(-0.40 * w, floor, -0.46),
                Vec3::new(0.012, h, 0.012),
                slate,
                Motion::Still,
            ),
            Instance::new(
                MeshId::Pillar,
                Vec3::new(0.40 * w, floor, -0.46),
                Vec3::new(0.012, h, 0.012),
                slate,
                Motion::Still,
            ),
            // Bobbing coral sphere just behind the glass, right.
            Instance::new(
                MeshId::Sphere,
                Vec3::new(0.28 * w, 0.12 * h, -0.05),
                s(0.020),
                coral,
                Motion::Bob {
                    amp: 0.012,
                    hz: 0.25,
                    phase: 0.0,
                },
            ),
            // Pop-outs: in front of the glass.
            Instance::new(
                MeshId::Sphere,
                Vec3::new(0.22 * w, -0.22 * h, 0.08),
                s(0.014),
                teal,
                Motion::Bob {
                    amp: 0.008,
                    hz: 0.33,
                    phase: 1.7,
                },
            ),
            Instance::new(
                MeshId::RoundedBox,
                Vec3::new(-0.26 * w, 0.20 * h, 0.08),
                s(0.012),
                magenta,
                Motion::Spin {
                    axis: Vec3::new(1.0, 1.0, 0.0).normalize(),
                    rad_s: 0.6,
                },
            ),
        ];
        Self { screen, instances }
    }

    /// Update every model matrix for time `t` seconds. No allocation.
    pub fn animate(&mut self, t: f32) {
        for i in &mut self.instances {
            i.update(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Screen = Screen {
        w_m: 0.2857,
        h_m: 0.1786,
    };

    #[test]
    fn mesh_scene_objects_stay_inside_the_room_or_just_in_front() {
        let mut sc = Scene::new(S);
        for t in [0.0, 1.3, 7.9] {
            sc.animate(t);
            for i in sc.instances.iter().filter(|i| i.mesh != MeshId::Room) {
                let c = i.model.w_axis.truncate();
                assert!(
                    c.x.abs() < S.w_m / 2.0 && c.y.abs() <= S.h_m / 2.0 + 1e-6,
                    "{c}"
                );
                assert!(c.z > -ROOM_DEPTH && c.z < 0.12, "{c}");
            }
        }
        let depths: Vec<f32> = sc.instances.iter().map(|i| i.model.w_axis.z).collect();
        assert!(
            depths.iter().any(|&z| z > 0.0),
            "something pops out of the glass"
        );
        assert!(
            depths.iter().any(|&z| z < -0.35),
            "something sits deep in the room"
        );
    }

    #[test]
    fn mesh_scene_animation_moves_and_normal_matrix_is_sane() {
        let mut sc = Scene::new(S);
        let before: Vec<Mat4> = sc.instances.iter().map(|i| i.model).collect();
        sc.animate(2.0);
        let moved = sc
            .instances
            .iter()
            .zip(&before)
            .filter(|(i, b)| i.model != **b)
            .count();
        assert!(
            moved >= 3,
            "knot, bobbing spheres and the spinning cube animate"
        );
        for i in &sc.instances {
            assert!(i.normal_matrix().is_finite());
        }
    }
}
