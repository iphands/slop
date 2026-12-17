//! 6DoF head pose: fit the canonical face's stable landmarks ([`crate::canonical::STABLE`]) to
//! their 2D image positions. EPnP (Lepetit et al. 2009; slop `context/algo.md`) gives a closed-form
//! start, Levenberg–Marquardt on the 6 pose parameters refines it (weighted reprojection error),
//! and the previous frame's pose warm-starts the next solve. f64, fixed-size matrices: no
//! allocation per solve.
//!
//! Frames: the pose maps canonical-model metres into the **OpenCV camera frame** (x along image
//! +u, y along image +v i.e. down, z forward into the scene); `X_cam = r · p_model + t`. Converting
//! to README's camera/screen frames is `frames.rs` (T7).

use nalgebra::{Matrix3, Matrix6, Rotation3, SMatrix, SymmetricEigen, Vector3, Vector6};

use crate::canonical::{Canonical, STABLE};

/// Number of fitted points.
pub const N: usize = STABLE.len();

/// Pinhole intrinsics in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Intrinsics {
    pub fx: f64,
    pub fy: f64,
    pub cx: f64,
    pub cy: f64,
}

impl Intrinsics {
    /// Square pixels, principal point at the centre, from the horizontal field of view.
    pub fn from_hfov(width: usize, height: usize, hfov_deg: f64) -> Self {
        let f = (width as f64 / 2.0) / (hfov_deg.to_radians() / 2.0).tan();
        Self {
            fx: f,
            fy: f,
            cx: width as f64 / 2.0,
            cy: height as f64 / 2.0,
        }
    }

    pub fn project(&self, x: &Vector3<f64>) -> [f64; 2] {
        [self.fx * x.x / x.z + self.cx, self.fy * x.y / x.z + self.cy]
    }
}

/// Rigid transform from model to camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub r: Matrix3<f64>,
    pub t: Vector3<f64>,
}

/// Result of a solve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solution {
    pub pose: Pose,
    /// Unweighted RMS reprojection error over the fitted points (pixels).
    pub rms_px: f64,
    /// LM iterations used.
    pub iters: usize,
    /// EPnP was (re)run for this solution (no usable warm start).
    pub from_epnp: bool,
}

fn skew(a: &Vector3<f64>) -> Matrix3<f64> {
    Matrix3::new(0.0, -a.z, a.y, a.z, 0.0, -a.x, -a.y, a.x, 0.0)
}

/// The pose solver for a fixed model and camera.
#[derive(Debug, Clone)]
pub struct PoseSolver {
    intr: Intrinsics,
    model: [Vector3<f64>; N],
    w: [f64; N],
    ctrl: [Vector3<f64>; 4],
    alphas: [[f64; 4]; N],
    /// LM iteration cap.
    pub max_iters: usize,
    /// A warm-started solve with an RMS above this (px) is redone from EPnP.
    pub restart_rms_px: f64,
}

impl PoseSolver {
    /// Solver over MediaPipe's stable landmark subset of `canonical`.
    pub fn new(canonical: &Canonical, intr: Intrinsics) -> Self {
        let pts: [Vector3<f64>; N] =
            std::array::from_fn(|i| Vector3::from(canonical.vertices[STABLE[i].0]));
        let w: [f64; N] = std::array::from_fn(|i| STABLE[i].1);
        Self::from_points(pts, w, intr)
    }

    /// Solver over arbitrary model points (metres) and weights.
    pub fn from_points(model: [Vector3<f64>; N], w: [f64; N], intr: Intrinsics) -> Self {
        // Normalise weights to mean 1 so LM's damping is scale-free.
        let mean = w.iter().sum::<f64>() / N as f64;
        let w = w.map(|x| x / mean);
        // EPnP control points: centroid + principal axes scaled by the spread along each.
        let c0 = model.iter().sum::<Vector3<f64>>() / N as f64;
        let mut cov = Matrix3::zeros();
        for p in &model {
            let d = p - c0;
            cov += d * d.transpose();
        }
        let eig = SymmetricEigen::new(cov / N as f64);
        let mut ctrl = [c0; 4];
        for k in 0..3 {
            ctrl[k + 1] = c0 + eig.eigenvectors.column(k) * eig.eigenvalues[k].max(1e-12).sqrt();
        }
        // Barycentric coordinates of every model point w.r.t. the control points.
        let basis = Matrix3::from_columns(&[ctrl[1] - c0, ctrl[2] - c0, ctrl[3] - c0]);
        let inv = basis.try_inverse().expect("degenerate model points");
        let alphas = model.map(|p| {
            let a = inv * (p - c0);
            [1.0 - a.x - a.y - a.z, a.x, a.y, a.z]
        });
        Self {
            intr,
            model,
            w,
            ctrl,
            alphas,
            max_iters: 15,
            restart_rms_px: 6.0,
        }
    }

    pub fn intrinsics(&self) -> Intrinsics {
        self.intr
    }

    /// Solve from the 2D positions of the fitted points (`uv[i]` ↔ `STABLE[i]`, pixels).
    /// `prev` warm-starts LM; EPnP runs when there is none or the warm solve fits badly.
    pub fn solve(&self, uv: &[[f64; 2]; N], prev: Option<&Pose>) -> Option<Solution> {
        if let Some(p) = prev {
            let s = self.refine(uv, *p);
            if s.rms_px <= self.restart_rms_px && s.pose.t.z > 0.0 {
                return Some(s);
            }
        }
        let start = self.epnp(uv)?;
        let mut s = self.refine(uv, start);
        s.from_epnp = true;
        (s.pose.t.z > 0.0).then_some(s)
    }

    /// Gather the fitted points from full landmark arrays (frame pixels).
    pub fn gather(landmarks: &[[f32; 3]]) -> [[f64; 2]; N] {
        std::array::from_fn(|i| {
            let p = landmarks[STABLE[i].0];
            [p[0] as f64, p[1] as f64]
        })
    }

    /// Closed-form EPnP (single null-space vector), then Kabsch for R, t.
    fn epnp(&self, uv: &[[f64; 2]; N]) -> Option<Pose> {
        let Intrinsics { fx, fy, cx, cy } = self.intr;
        let mut mtm = SMatrix::<f64, 12, 12>::zeros();
        for ((&[u, v], al), &w) in uv.iter().zip(&self.alphas).zip(&self.w) {
            let mut r1 = SMatrix::<f64, 12, 1>::zeros();
            let mut r2 = SMatrix::<f64, 12, 1>::zeros();
            for j in 0..4 {
                let a = al[j];
                r1[3 * j] = a * fx;
                r1[3 * j + 2] = a * (cx - u);
                r2[3 * j + 1] = a * fy;
                r2[3 * j + 2] = a * (cy - v);
            }
            mtm += w * (r1 * r1.transpose() + r2 * r2.transpose());
        }
        let eig = SymmetricEigen::new(mtm);
        let (k, _) = eig
            .eigenvalues
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))?;
        let v = eig.eigenvectors.column(k);
        let cc: [Vector3<f64>; 4] =
            std::array::from_fn(|j| Vector3::new(v[3 * j], v[3 * j + 1], v[3 * j + 2]));
        // Scale from preserved inter-control-point distances.
        let (mut num, mut den) = (0.0, 0.0);
        for a in 0..4 {
            for b in a + 1..4 {
                let dc = (cc[a] - cc[b]).norm();
                num += dc * (self.ctrl[a] - self.ctrl[b]).norm();
                den += dc * dc;
            }
        }
        if den <= 0.0 {
            return None;
        }
        let mut beta = num / den;
        let cam = |beta: f64, i: usize| {
            (0..4)
                .map(|j| cc[j] * self.alphas[i][j])
                .sum::<Vector3<f64>>()
                * beta
        };
        if (0..N).map(|i| cam(beta, i).z).sum::<f64>() < 0.0 {
            beta = -beta;
        }
        // Kabsch: X_i ≈ R p_i + t.
        let xs: [Vector3<f64>; N] = std::array::from_fn(|i| cam(beta, i));
        let (pc, xc) = (
            self.model.iter().sum::<Vector3<f64>>() / N as f64,
            xs.iter().sum::<Vector3<f64>>() / N as f64,
        );
        let mut h = Matrix3::zeros();
        for (p, x) in self.model.iter().zip(&xs) {
            h += (p - pc) * (x - xc).transpose();
        }
        let svd = h.svd(true, true);
        let (u, vt) = (svd.u?, svd.v_t?);
        let mut r = vt.transpose() * u.transpose();
        if r.determinant() < 0.0 {
            let mut v = vt.transpose();
            v.column_mut(2).neg_mut();
            r = v * u.transpose();
        }
        Some(Pose { r, t: xc - r * pc })
    }

    /// Weighted squared reprojection cost.
    fn cost(&self, uv: &[[f64; 2]; N], p: &Pose) -> f64 {
        (0..N)
            .map(|i| {
                let x = p.r * self.model[i] + p.t;
                if x.z <= 1e-6 {
                    return 1e12;
                }
                let q = self.intr.project(&x);
                self.w[i] * ((q[0] - uv[i][0]).powi(2) + (q[1] - uv[i][1]).powi(2))
            })
            .sum()
    }

    fn rms(&self, uv: &[[f64; 2]; N], p: &Pose) -> f64 {
        let s: f64 = (0..N)
            .map(|i| {
                let q = self.intr.project(&(p.r * self.model[i] + p.t));
                (q[0] - uv[i][0]).powi(2) + (q[1] - uv[i][1]).powi(2)
            })
            .sum();
        (s / N as f64).sqrt()
    }

    /// Levenberg–Marquardt on (ω, Δt) with the left-multiplied update R ← exp(ω)·R.
    fn refine(&self, uv: &[[f64; 2]; N], start: Pose) -> Solution {
        let Intrinsics { fx, fy, .. } = self.intr;
        let mut p = start;
        let mut cost = self.cost(uv, &p);
        let mut lambda = 1e-3;
        let mut iters = 0;
        for _ in 0..self.max_iters {
            iters += 1;
            let mut h = Matrix6::<f64>::zeros();
            let mut g = Vector6::<f64>::zeros();
            for ((m, &[tu, tv]), &w) in self.model.iter().zip(uv).zip(&self.w) {
                let a = p.r * m;
                let x = a + p.t;
                if x.z <= 1e-6 {
                    continue;
                }
                let q = self.intr.project(&x);
                let (iz, iz2) = (1.0 / x.z, 1.0 / (x.z * x.z));
                // d(u, v)/dX
                let du = Vector3::new(fx * iz, 0.0, -fx * x.x * iz2);
                let dv = Vector3::new(0.0, fy * iz, -fy * x.y * iz2);
                // dX/dω = −[a]×, dX/dt = I
                let ns = -skew(&a);
                let ju_w = ns.transpose() * du;
                let jv_w = ns.transpose() * dv;
                let ju = Vector6::new(ju_w.x, ju_w.y, ju_w.z, du.x, du.y, du.z);
                let jv = Vector6::new(jv_w.x, jv_w.y, jv_w.z, dv.x, dv.y, dv.z);
                let (ru, rv) = (q[0] - tu, q[1] - tv);
                h += w * (ju * ju.transpose() + jv * jv.transpose());
                g += w * (ju * ru + jv * rv);
            }
            let mut accepted = false;
            for _ in 0..8 {
                let mut a = h;
                for k in 0..6 {
                    a[(k, k)] += lambda * h[(k, k)].max(1e-9);
                }
                let Some(chol) = a.cholesky() else {
                    lambda *= 10.0;
                    continue;
                };
                let d = chol.solve(&(-g));
                let rot = Rotation3::new(Vector3::new(d[0], d[1], d[2]));
                let cand = Pose {
                    r: rot.matrix() * p.r,
                    t: p.t + Vector3::new(d[3], d[4], d[5]),
                };
                let c = self.cost(uv, &cand);
                if c < cost {
                    let small = d.norm() < 1e-9;
                    (p, cost) = (cand, c);
                    lambda = (lambda * 0.1).max(1e-9);
                    accepted = true;
                    if small {
                        return Solution {
                            pose: p,
                            rms_px: self.rms(uv, &p),
                            iters,
                            from_epnp: false,
                        };
                    }
                    break;
                }
                lambda *= 10.0;
            }
            if !accepted {
                break;
            }
        }
        Solution {
            pose: p,
            rms_px: self.rms(uv, &p),
            iters,
            from_epnp: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canonical model's vertices at [`STABLE`]'s ids (cm, copied from
    /// `canonical_face_model.obj`, sha256 8bac8044…; models/ is not in the repo).
    const STABLE_CM: [[f64; 3]; N] = [
        [0.000000, -0.463170, 7.586580],
        [0.000000, 2.473255, 5.788627],
        [0.000000, 8.261778, 4.481535],
        [-4.445859, 2.663991, 3.173422],
        [-6.279331, 6.615427, 1.425850],
        [-3.523964, 8.005976, 3.729163],
        [-5.258659, 0.945811, 2.974312],
        [-3.300681, 0.861641, 3.872784],
        [-1.820731, 1.467954, 4.224124],
        [-7.743095, 2.364999, -2.005167],
        [-1.785794, -0.978284, 4.850470],
        [-7.270895, -2.890917, -2.252455],
        [-1.856432, 2.585245, 3.757904],
        [-5.085276, -7.178590, 0.714711],
        [-6.407571, 2.236021, 1.560843],
        [-6.234883, -1.944430, 1.663542],
        [-1.246815, 0.230297, 5.681036],
        [-3.832928, -1.537326, 4.137731],
        [4.445859, 2.663991, 3.173422],
        [6.279331, 6.615427, 1.425850],
        [3.523964, 8.005976, 3.729163],
        [5.258659, 0.945811, 2.974312],
        [3.300681, 0.861641, 3.872784],
        [1.820731, 1.467954, 4.224124],
        [7.743095, 2.364999, -2.005167],
        [1.785794, -0.978284, 4.850470],
        [7.270895, -2.890917, -2.252455],
        [1.856432, 2.585245, 3.757904],
        [5.085276, -7.178590, 0.714711],
        [6.407571, 2.236021, 1.560843],
        [6.234883, -1.944430, 1.663542],
        [1.246815, 0.230297, 5.681036],
        [3.832928, -1.537326, 4.137731],
    ];

    fn model() -> [Vector3<f64>; N] {
        STABLE_CM.map(|v| Vector3::new(v[0], v[1], v[2]) / 100.0)
    }

    fn solver() -> PoseSolver {
        PoseSolver::from_points(
            model(),
            STABLE.map(|s| s.1),
            Intrinsics::from_hfov(640, 480, 66.0),
        )
    }

    /// Face toward the camera: canonical (+x person's left, +y up, +z out of the face) →
    /// OpenCV camera (x right in the image, y down, z into the scene) is a 180° turn about x;
    /// then yaw (about camera y), pitch (about camera x), roll (about camera z).
    fn rot(yaw: f64, pitch: f64, roll: f64) -> Matrix3<f64> {
        let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
        (Rotation3::from_axis_angle(&Vector3::z_axis(), roll)
            * Rotation3::from_axis_angle(&Vector3::x_axis(), pitch)
            * Rotation3::from_axis_angle(&Vector3::y_axis(), yaw))
        .matrix()
            * facing
    }

    fn angle_between(a: &Matrix3<f64>, b: &Matrix3<f64>) -> f64 {
        let c = ((a.transpose() * b).trace() - 1.0) / 2.0;
        c.clamp(-1.0, 1.0).acos()
    }

    fn project_all(
        s: &PoseSolver,
        m: &[Vector3<f64>; N],
        p: &Pose,
        noise_px: f64,
        seed: u32,
    ) -> [[f64; 2]; N] {
        let mut st = seed | 1;
        let mut r = move || {
            st ^= st << 13;
            st ^= st >> 17;
            st ^= st << 5;
            st as f64 / u32::MAX as f64 * 2.0 - 1.0
        };
        std::array::from_fn(|i| {
            let q = s.intrinsics().project(&(p.r * m[i] + p.t));
            [q[0] + noise_px * r(), q[1] + noise_px * r()]
        })
    }

    #[test]
    fn recovers_poses_over_the_tracking_range() {
        let m = model();
        let s = solver();
        let mut n = 0;
        for &yaw in &[-35.0f64, 0.0, 35.0] {
            for &pitch in &[-25.0f64, 0.0, 25.0] {
                for &(x, y, z) in &[(0.0, 0.0, 0.35), (0.08, -0.05, 0.6), (-0.15, 0.1, 1.2)] {
                    let truth = Pose {
                        r: rot(yaw.to_radians(), pitch.to_radians(), 0.1),
                        t: Vector3::new(x, y, z),
                    };
                    let uv = project_all(&s, &m, &truth, 0.5, n + 7);
                    let sol = s.solve(&uv, None).expect("solve");
                    let dt = (sol.pose.t - truth.t).norm();
                    let da = angle_between(&sol.pose.r, &truth.r).to_degrees();
                    assert!(
                        dt < 0.01 * z,
                        "yaw {yaw} pitch {pitch} z {z}: |Δt| {dt:.4} m"
                    );
                    assert!(da < 1.0, "yaw {yaw} pitch {pitch} z {z}: Δrot {da:.3}°");
                    assert!(sol.rms_px < 1.0, "rms {}", sol.rms_px);
                    n += 1;
                }
            }
        }
        assert_eq!(n, 27);
    }

    #[test]
    fn warm_start_converges_without_epnp() {
        let m = model();
        let s = solver();
        let truth = Pose {
            r: rot(0.2, -0.1, 0.05),
            t: Vector3::new(0.03, 0.02, 0.55),
        };
        let uv = project_all(&s, &m, &truth, 0.0, 3);
        let prev = Pose {
            r: rot(0.15, -0.05, 0.0),
            t: Vector3::new(0.0, 0.0, 0.6),
        };
        let sol = s.solve(&uv, Some(&prev)).unwrap();
        assert!(!sol.from_epnp);
        assert!((sol.pose.t - truth.t).norm() < 1e-6, "{:?}", sol.pose.t);
        assert!(sol.rms_px < 1e-3);
    }

    #[test]
    fn degenerate_input_never_yields_a_pose_behind_the_camera() {
        let s = solver();
        // All points collapsed onto one pixel: no valid pose in front of the camera with sane fit.
        let uv = [[320.0, 240.0]; N];
        if let Some(sol) = s.solve(&uv, None) {
            assert!(sol.pose.t.z > 0.0);
        }
    }

    /// Solve cost, cold (EPnP + LM) and warm (LM from the previous pose). Release build:
    /// `cargo test --release -p glass-track pose_timing -- --nocapture`.
    #[test]
    fn pose_timing() {
        let m = model();
        let s = solver();
        let truth = Pose {
            r: rot(0.3, -0.2, 0.05),
            t: Vector3::new(0.05, -0.03, 0.6),
        };
        let uv = project_all(&s, &m, &truth, 0.5, 11);
        let prev = s.solve(&uv, None).unwrap().pose;
        let uv2 = project_all(&s, &m, &truth, 0.5, 12);
        let time = |f: &dyn Fn() -> Solution| {
            let mut v: Vec<f64> = (0..400)
                .map(|_| {
                    let t0 = std::time::Instant::now();
                    std::hint::black_box(f());
                    t0.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            v.sort_by(f64::total_cmp);
            (v[200], v[396])
        };
        let cold = time(&|| s.solve(&uv, None).unwrap());
        let warm = time(&|| s.solve(&uv2, Some(&prev)).unwrap());
        let it = s.solve(&uv2, Some(&prev)).unwrap();
        println!(
            "solve cold p50 {:.1} us p99 {:.1} us; warm p50 {:.1} us p99 {:.1} us ({} iters, epnp {})",
            cold.0, cold.1, warm.0, warm.1, it.iters, it.from_epnp
        );
    }
}
