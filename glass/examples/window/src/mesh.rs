//! Procedural meshes with normals. Triangles are counter-clockwise seen from the side the normal
//! points to (wgpu `FrontFace::Ccw`). Everything is generated once at start-up.

use std::f32::consts::{PI, TAU};

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
}

#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    fn push(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.vertices.push(Vertex {
            pos: p.to_array(),
            normal: n.normalize_or_zero().to_array(),
        });
        self.vertices.len() as u32 - 1
    }

    /// Index a (rows+1)×(cols+1) vertex grid starting at `base` into triangles that are CCW
    /// around `u × v`, where `u` is the column (j) direction and `v` the row (i) direction.
    /// `flip` reverses the winding (CCW around `v × u`).
    fn grid(&mut self, base: u32, rows: u32, cols: u32, flip: bool) {
        let w = cols + 1;
        for i in 0..rows {
            for j in 0..cols {
                let a = base + i * w + j;
                let (b, c, d) = (a + 1, a + w, a + w + 1);
                if flip {
                    self.indices.extend_from_slice(&[a, c, b, b, c, d]);
                } else {
                    self.indices.extend_from_slice(&[a, b, c, b, d, c]);
                }
            }
        }
    }
}

/// UV sphere of `radius` centred at the origin.
pub fn uv_sphere(radius: f32, segments: u32, rings: u32) -> MeshData {
    let mut m = MeshData::default();
    for i in 0..=rings {
        let phi = PI * i as f32 / rings as f32; // 0 = top
        for j in 0..=segments {
            let th = TAU * j as f32 / segments as f32;
            let n = Vec3::new(phi.sin() * th.cos(), phi.cos(), -phi.sin() * th.sin());
            m.push(n * radius, n);
        }
    }
    m.grid(0, rings, segments, true); // u = θ, v = φ (downward): outward = v × u
    m
}

/// Box with rounded edges: half extents `half`, edge radius `r` (≤ min half extent). Built from
/// a subdivided cube whose points are pushed out from the inner box (classic rounded-box trick).
pub fn rounded_box(half: Vec3, r: f32, n: u32) -> MeshData {
    let mut m = MeshData::default();
    let inner = half - Vec3::splat(r);
    // (face normal, u axis, v axis) with u × v = normal so the grid comes out CCW.
    let faces = [
        (Vec3::X, Vec3::NEG_Z, Vec3::Y),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        (Vec3::Y, Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
    ];
    for (normal, u, v) in faces {
        let base = m.vertices.len() as u32;
        for i in 0..=n {
            for j in 0..=n {
                let (s, t) = (
                    2.0 * j as f32 / n as f32 - 1.0,
                    2.0 * i as f32 / n as f32 - 1.0,
                );
                let p = (normal + u * s + v * t) * half; // on the box surface
                let q = p.clamp(-inner, inner); // nearest point of the inner box
                let dir = (p - q).normalize_or(normal);
                m.push(q + dir * r, dir);
            }
        }
        m.grid(base, n, n, false);
    }
    m
}

/// (p, q) torus knot: centre-line radius `big_r` (+ `big_r/2` swing), tube radius `tube`.
pub fn torus_knot(p: f32, q: f32, big_r: f32, tube: f32, segments: u32, sides: u32) -> MeshData {
    let curve = |t: f32| {
        let rr = big_r * (1.0 + 0.5 * (q * t).cos());
        Vec3::new(
            rr * (p * t).cos(),
            rr * (p * t).sin(),
            big_r * 0.5 * (q * t).sin(),
        )
    };
    let mut m = MeshData::default();
    for i in 0..=segments {
        let t = TAU * i as f32 / segments as f32;
        let c = curve(t);
        let tangent = (curve(t + 1e-3) - curve(t - 1e-3)).normalize();
        // A frame that rotates smoothly with the curve: normal ≈ towards the knot's axis.
        let bin = tangent.cross(c).normalize();
        let nrm = bin.cross(tangent);
        for j in 0..=sides {
            let a = TAU * j as f32 / sides as f32;
            let dir = nrm * a.cos() + bin * a.sin();
            m.push(c + dir * tube, dir);
        }
    }
    m.grid(0, segments, sides, false); // u = around the tube (bin at a=0), v = tangent: bin × tangent = outward
    m
}

/// Closed cylinder: radius 1, y ∈ [0, 1] (scale with the model matrix; normals are fixed up by
/// the per-instance normal matrix).
pub fn cylinder(segments: u32) -> MeshData {
    let mut m = MeshData::default();
    for i in 0..=1 {
        for j in 0..=segments {
            let th = TAU * j as f32 / segments as f32;
            let n = Vec3::new(th.cos(), 0.0, -th.sin());
            m.push(n + Vec3::Y * i as f32, n);
        }
    }
    m.grid(0, 1, segments, false); // u = dθ = (0,0,-1) at θ=0, v = up: u × v = +X = outward
    for (y, up) in [(0.0, -1.0), (1.0, 1.0)] {
        let n = Vec3::Y * up;
        let centre = m.push(Vec3::Y * y, n);
        let first = m.vertices.len() as u32;
        for j in 0..=segments {
            let th = TAU * j as f32 / segments as f32;
            m.push(Vec3::new(th.cos(), y, -th.sin()), n);
        }
        for j in 0..segments {
            let (a, b) = (first + j, first + j + 1);
            if up > 0.0 {
                m.indices.extend_from_slice(&[centre, a, b]);
            } else {
                m.indices.extend_from_slice(&[centre, b, a]);
            }
        }
    }
    m
}

/// Unit quad `[-1, 1]²` in the z = 0 plane, facing +Z (the world view's laptop screen; its
/// shader derives UVs from the position).
pub fn quad() -> MeshData {
    let mut m = MeshData::default();
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        m.push(Vec3::new(x, y, 0.0), Vec3::Z);
    }
    m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]); // CCW seen from +Z
    m
}

/// The room behind the glass: floor, ceiling, back wall and side walls of a `w × h` opening at
/// z = 0 receding to z = −`depth`. Faces point inward. Subdivided so per-vertex fog/lighting
/// varies smoothly.
pub fn room(w: f32, h: f32, depth: f32, n: u32) -> MeshData {
    let mut m = MeshData::default();
    let (hw, hh) = (w * 0.5, h * 0.5);
    // (origin corner, u edge, v edge, inward normal) with u × v = normal.
    let quads = [
        (
            Vec3::new(-hw, -hh, 0.0),
            Vec3::new(w, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -depth),
            Vec3::Y,
        ),
        (
            Vec3::new(-hw, hh, -depth),
            Vec3::new(w, 0.0, 0.0),
            Vec3::new(0.0, 0.0, depth),
            Vec3::NEG_Y,
        ),
        (
            Vec3::new(-hw, -hh, -depth),
            Vec3::new(w, 0.0, 0.0),
            Vec3::new(0.0, h, 0.0),
            Vec3::Z,
        ),
        (
            Vec3::new(-hw, -hh, -depth),
            Vec3::new(0.0, h, 0.0),
            Vec3::new(0.0, 0.0, depth),
            Vec3::X, // Y × Z = +X
        ),
        (
            Vec3::new(hw, -hh, 0.0),
            Vec3::new(0.0, h, 0.0),
            Vec3::new(0.0, 0.0, -depth),
            Vec3::NEG_X, // Y × −Z = −X
        ),
    ];
    for (o, u, v, normal) in quads {
        let base = m.vertices.len() as u32;
        for i in 0..=n {
            for j in 0..=n {
                let p = o + u * (j as f32 / n as f32) + v * (i as f32 / n as f32);
                m.push(p, normal);
            }
        }
        m.grid(base, n, n, false);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(&'static str, MeshData)> {
        vec![
            ("sphere", uv_sphere(1.0, 32, 16)),
            (
                "rounded_box",
                rounded_box(Vec3::new(1.0, 0.6, 0.8), 0.25, 12),
            ),
            ("knot", torus_knot(2.0, 3.0, 1.0, 0.3, 256, 24)),
            ("cylinder", cylinder(32)),
            ("room", room(0.3, 0.19, 0.5, 8)),
            ("quad", quad()),
        ]
    }

    #[test]
    fn mesh_normals_are_unit_and_indices_valid() {
        for (name, m) in all() {
            assert!(!m.indices.is_empty() && m.indices.len() % 3 == 0, "{name}");
            for v in &m.vertices {
                let n = Vec3::from(v.normal);
                assert!(
                    (n.length() - 1.0).abs() < 1e-4,
                    "{name}: |n| = {}",
                    n.length()
                );
            }
            assert!(
                m.indices.iter().all(|&i| (i as usize) < m.vertices.len()),
                "{name}"
            );
        }
    }

    /// CCW winding agrees with the vertex normals (so back-face culling keeps the outside).
    #[test]
    fn mesh_winding_matches_normals() {
        for (name, m) in all() {
            let (mut agree, mut total) = (0usize, 0usize);
            for t in m.indices.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.vertices[i as usize]);
                let (pa, pb, pc) = (Vec3::from(a.pos), Vec3::from(b.pos), Vec3::from(c.pos));
                let geo = (pb - pa).cross(pc - pa);
                if geo.length() < 1e-6 {
                    continue; // degenerate: sphere poles (sin(PI) = -8.7e-8, so not exactly 0)
                }
                let vn = Vec3::from(a.normal) + Vec3::from(b.normal) + Vec3::from(c.normal);
                total += 1;
                agree += (geo.dot(vn) > 0.0) as usize;
            }
            assert_eq!(
                agree, total,
                "{name}: {agree}/{total} triangles wound with their normals"
            );
        }
    }

    #[test]
    fn mesh_room_front_edges_are_the_screen_rect() {
        let (w, h) = (0.3, 0.19);
        let m = room(w, h, 0.5, 4);
        let front: Vec<Vec3> = m
            .vertices
            .iter()
            .map(|v| Vec3::from(v.pos))
            .filter(|p| p.z.abs() < 1e-6)
            .collect();
        assert!(!front.is_empty());
        for p in &front {
            let on_x_edge = (p.x.abs() - w / 2.0).abs() < 1e-6 && p.y.abs() <= h / 2.0 + 1e-6;
            let on_y_edge = (p.y.abs() - h / 2.0).abs() < 1e-6 && p.x.abs() <= w / 2.0 + 1e-6;
            assert!(on_x_edge || on_y_edge, "{p} not on the screen rect edge");
        }
        let (minx, maxx) = front
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        let (miny, maxy) = front
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        assert!((minx + w / 2.0).abs() < 1e-6 && (maxx - w / 2.0).abs() < 1e-6);
        assert!((miny + h / 2.0).abs() < 1e-6 && (maxy - h / 2.0).abs() < 1e-6);
        let minz = m.vertices.iter().map(|v| v.pos[2]).fold(f32::MAX, f32::min);
        assert!((minz + 0.5).abs() < 1e-6);
    }

    #[test]
    fn mesh_rounded_box_stays_inside_half_extents() {
        let half = Vec3::new(1.0, 0.6, 0.8);
        let m = rounded_box(half, 0.25, 12);
        for v in &m.vertices {
            let p = Vec3::from(v.pos);
            assert!(p.abs().cmple(half + Vec3::splat(1e-5)).all(), "{p}");
        }
    }
}
