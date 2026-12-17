//! Kooima generalized perspective for a screen at the origin.
//!
//! Screen frame (the glass protocol's): origin at the screen centre, +X right, +Y up, +Z toward
//! the viewer, metres. The physical screen is the rectangle `|x| ≤ w/2, |y| ≤ h/2` in the z = 0
//! plane. Because the screen is axis-aligned in this frame, Kooima's general form (slop
//! `context/algo.md`) reduces to: view = translate(−eye), and an asymmetric frustum whose
//! near-plane extents are the screen edges relative to the eye, scaled by `near / eye.z`.
//!
//! The result: any point on the screen plane projects to the same pixel from every eye
//! position — the monitor behaves like a pane of glass.

use glam::{Mat4, Vec3, Vec4};

/// Physical screen size in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub w_m: f32,
    pub h_m: f32,
}

/// Closest the eye may get to the glass (metres); keeps the frustum finite.
pub const MIN_EYE_Z: f32 = 0.05;

/// Frustum extents on the near plane: (left, right, bottom, top).
pub fn extents(screen: Screen, eye: Vec3, near: f32) -> (f32, f32, f32, f32) {
    let ez = eye.z.max(MIN_EYE_Z);
    let k = near / ez;
    let (hw, hh) = (screen.w_m * 0.5, screen.h_m * 0.5);
    (
        (-hw - eye.x) * k,
        (hw - eye.x) * k,
        (-hh - eye.y) * k,
        (hh - eye.y) * k,
    )
}

/// Right-handed off-axis projection with wgpu clip depth (view −near → 0, −far → 1).
pub fn frustum(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(2.0 * n / (r - l), 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 * n / (t - b), 0.0, 0.0),
        Vec4::new((r + l) / (r - l), (t + b) / (t - b), f / (n - f), -1.0),
        Vec4::new(0.0, 0.0, n * f / (n - f), 0.0),
    )
}

/// `(projection, view)` for an eye at `eye` (screen frame, metres).
pub fn off_axis(screen: Screen, eye: Vec3, near: f32, far: f32) -> (Mat4, Mat4) {
    let eye = Vec3::new(eye.x, eye.y, eye.z.max(MIN_EYE_Z));
    let (l, r, b, t) = extents(screen, eye, near);
    (frustum(l, r, b, t, near, far), Mat4::from_translation(-eye))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Screen = Screen {
        w_m: 0.30,
        h_m: 0.19,
    };
    const N: f32 = 0.01;
    const F: f32 = 10.0;

    fn ndc(eye: Vec3, p: Vec3) -> Vec3 {
        let (proj, view) = off_axis(S, eye, N, F);
        let c = proj * view * p.extend(1.0);
        c.truncate() / c.w
    }

    #[test]
    fn centred_eye_is_symmetric() {
        let (l, r, b, t) = extents(S, Vec3::new(0.0, 0.0, 0.6), N);
        assert!((l + r).abs() < 1e-7 && (b + t).abs() < 1e-7);
    }

    #[test]
    fn eye_right_skews_left() {
        let (l, r, _, _) = extents(S, Vec3::new(0.1, 0.0, 0.6), N);
        assert!(l.abs() > r.abs());
    }

    #[test]
    fn window_invariant_screen_plane_points_are_fixed() {
        let eyes = [
            Vec3::new(0.0, 0.0, 0.6),
            Vec3::new(0.2, 0.1, 0.5),
            Vec3::new(-0.15, 0.0, 0.9),
        ];
        let (hw, hh) = (S.w_m / 2.0, S.h_m / 2.0);
        let corners = [
            (Vec3::new(-hw, -hh, 0.0), (-1.0, -1.0)),
            (Vec3::new(hw, -hh, 0.0), (1.0, -1.0)),
            (Vec3::new(hw, hh, 0.0), (1.0, 1.0)),
            (Vec3::new(-hw, hh, 0.0), (-1.0, 1.0)),
        ];
        for eye in eyes {
            for (p, (x, y)) in corners {
                let q = ndc(eye, p);
                assert!(
                    (q.x - x).abs() < 1e-4 && (q.y - y).abs() < 1e-4,
                    "{eye} {p} → {q}"
                );
            }
        }
        let inner = Vec3::new(0.03, -0.07, 0.0);
        let q0 = ndc(eyes[0], inner);
        for eye in &eyes[1..] {
            let q = ndc(*eye, inner);
            assert!(
                (q.x - q0.x).abs() < 1e-4 && (q.y - q0.y).abs() < 1e-4,
                "{eye}: {q} vs {q0}"
            );
        }
        // and it lands where the screen rect says it should
        assert!((q0.x - 0.03 / hw).abs() < 1e-4 && (q0.y + 0.07 / hh).abs() < 1e-4);
    }

    #[test]
    fn parallax_signs() {
        let (a, b) = (Vec3::new(0.0, 0.0, 0.6), Vec3::new(0.1, 0.0, 0.6));
        let behind = Vec3::new(0.0, 0.0, -0.3);
        let front = Vec3::new(0.0, 0.0, 0.1);
        // eye moves +X: things behind the glass follow (+X), things in front go the other way.
        assert!(ndc(b, behind).x > ndc(a, behind).x);
        assert!(ndc(b, front).x < ndc(a, front).x);
    }

    #[test]
    fn depth_maps_near_to_0_far_to_1() {
        let eye = Vec3::new(0.05, -0.02, 0.6);
        let z = |d: f32| ndc(eye, eye - Vec3::new(0.0, 0.0, d)).z;
        assert!(z(N).abs() < 1e-5, "{}", z(N));
        assert!((z(F) - 1.0).abs() < 1e-4, "{}", z(F));
        assert!(z(1.0) > z(0.5), "depth increases away from the eye");
    }

    /// Our hand-written matrix equals glam's wgpu-convention (DirectX: z ∈ [0,1], Y up) frustum.
    #[test]
    fn frustum_matches_glam_directx() {
        let (l, r, b, t) = extents(S, Vec3::new(0.07, -0.03, 0.55), N);
        let ours = frustum(l, r, b, t, N, F);
        let glams = glam::camera::rh::proj::directx::frustum(l, r, b, t, N, F);
        assert!(ours.abs_diff_eq(glams, 1e-4), "{ours}\n{glams}");
    }

    #[test]
    fn eye_z_is_clamped() {
        let (p, v) = off_axis(S, Vec3::new(0.0, 0.0, -1.0), N, F);
        assert!(p.is_finite() && v.is_finite());
        assert_eq!(v.w_axis.z, -MIN_EYE_Z);
    }
}
