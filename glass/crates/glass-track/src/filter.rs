//! One Euro filter (Casiez, Roussel, Vogel 2012; slop `context/algo.md`) for 3-vectors, and the
//! smoother that applies it to the viewpoint and the head pose.
//!
//! Vector form: each axis is low-passed, but the adaptive cutoff comes from the **speed** (norm of
//! the filtered derivative), so all axes share one alpha and a diagonal move is treated like an
//! axis-aligned one. The derivative is taken from the raw previous sample (not the filtered one,
//! as in the paper's reference code): that makes the filtered derivative an unbiased velocity —
//! it is published as `viewpoint_vel`. The head quaternion slerps toward each new value with the
//! head position's alpha.
//!
//! Units are metres and seconds, so `beta` is per (m/s). The defaults are chosen for that scale:
//! a 5 cm step at 60 Hz passes half-way in 1 frame, and 2 mm RMS jitter at rest comes out below
//! 1 mm (see the tests). Live tuning is Plan 04 T9.

use nalgebra::{UnitQuaternion, Vector3};

/// One Euro parameters (`[filter]` in `glass.toml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OneEuroParams {
    /// Cutoff at rest (Hz). Lower = less jitter when still.
    pub min_cutoff: f64,
    /// Cutoff increase per m/s of speed. Higher = less lag when moving.
    pub beta: f64,
    /// Cutoff of the derivative's own low-pass (Hz).
    pub d_cutoff: f64,
}

impl Default for OneEuroParams {
    fn default() -> Self {
        Self {
            min_cutoff: 0.5,
            beta: 50.0,
            d_cutoff: 1.0,
        }
    }
}

fn alpha(cutoff_hz: f64, dt: f64) -> f64 {
    let tau = 1.0 / (2.0 * std::f64::consts::PI * cutoff_hz);
    1.0 / (1.0 + tau / dt)
}

/// One Euro over a 3-vector.
#[derive(Debug, Clone)]
pub struct OneEuro3 {
    pub params: OneEuroParams,
    last: Option<(f64, Vector3<f64>)>,
    x_hat: Vector3<f64>,
    dx_hat: Vector3<f64>,
}

/// One filter step's output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Filtered {
    pub value: Vector3<f64>,
    /// Filtered derivative (units per second).
    pub velocity: Vector3<f64>,
    /// The smoothing factor used this step (1 = passed straight through).
    pub alpha: f64,
}

impl OneEuro3 {
    pub fn new(params: OneEuroParams) -> Self {
        Self {
            params,
            last: None,
            x_hat: Vector3::zeros(),
            dx_hat: Vector3::zeros(),
        }
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.dx_hat = Vector3::zeros();
    }

    /// Feed a sample at time `t` (s). The first sample (and any with a non-increasing time) is
    /// passed through unchanged.
    pub fn update(&mut self, t: f64, x: Vector3<f64>) -> Filtered {
        let Some((t_prev, x_prev)) = self.last else {
            self.last = Some((t, x));
            self.x_hat = x;
            self.dx_hat = Vector3::zeros();
            return Filtered {
                value: x,
                velocity: self.dx_hat,
                alpha: 1.0,
            };
        };
        let dt = t - t_prev;
        if dt <= 0.0 {
            return Filtered {
                value: self.x_hat,
                velocity: self.dx_hat,
                alpha: 0.0,
            };
        }
        let p = self.params;
        let a_d = alpha(p.d_cutoff, dt);
        self.dx_hat += a_d * ((x - x_prev) / dt - self.dx_hat);
        let a = alpha(p.min_cutoff + p.beta * self.dx_hat.norm(), dt);
        self.x_hat += a * (x - self.x_hat);
        self.last = Some((t, x));
        Filtered {
            value: self.x_hat,
            velocity: self.dx_hat,
            alpha: a,
        }
    }
}

/// Smoothed tracking output, in whatever frame the inputs were given (glassd feeds screen frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Smoothed {
    pub viewpoint: Vector3<f64>,
    pub viewpoint_vel: Vector3<f64>,
    pub head_pos: Vector3<f64>,
    pub head_quat: UnitQuaternion<f64>,
}

/// One Euro on the viewpoint and on the head position; the head orientation follows with the
/// head position's alpha.
#[derive(Debug, Clone)]
pub struct Smoother {
    viewpoint: OneEuro3,
    head: OneEuro3,
    quat: Option<UnitQuaternion<f64>>,
}

impl Smoother {
    pub fn new(params: OneEuroParams) -> Self {
        Self {
            viewpoint: OneEuro3::new(params),
            head: OneEuro3::new(params),
            quat: None,
        }
    }

    /// Forget the history (on loss of track), so the next sample is taken as-is.
    pub fn reset(&mut self) {
        self.viewpoint.reset();
        self.head.reset();
        self.quat = None;
    }

    pub fn update(
        &mut self,
        t: f64,
        viewpoint: Vector3<f64>,
        head_pos: Vector3<f64>,
        head_quat: UnitQuaternion<f64>,
    ) -> Smoothed {
        let v = self.viewpoint.update(t, viewpoint);
        let h = self.head.update(t, head_pos);
        let q = match self.quat {
            None => head_quat,
            Some(prev) => {
                // Same rotation, nearer sign: keeps the slerp on the short arc.
                let target = if prev.coords.dot(&head_quat.coords) < 0.0 {
                    UnitQuaternion::new_unchecked(-head_quat.into_inner())
                } else {
                    head_quat
                };
                prev.try_slerp(&target, h.alpha, 1e-12).unwrap_or(target)
            }
        };
        self.quat = Some(q);
        Smoothed {
            viewpoint: v.value,
            viewpoint_vel: v.velocity,
            head_pos: h.value,
            head_quat: q,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    #[test]
    fn filter_still_input_converges() {
        let mut f = OneEuro3::new(OneEuroParams::default());
        let target = Vector3::new(0.01, -0.02, 0.6);
        f.update(0.0, Vector3::new(0.1, 0.1, 0.5));
        let mut out = Vector3::zeros();
        for i in 1..=300 {
            out = f.update(i as f64 * DT, target).value;
        }
        assert!((out - target).norm() < 1e-6, "{out:?}");
    }

    #[test]
    fn filter_step_lag_under_2_frames_at_default_beta() {
        let mut f = OneEuro3::new(OneEuroParams::default());
        let a = Vector3::new(0.0, 0.0, 0.6);
        let b = a + Vector3::new(0.05, 0.0, 0.0);
        for i in 0..120 {
            f.update(i as f64 * DT, a);
        }
        // Frames after the step until the output passes half-way.
        let lag = (0..10)
            .position(|k| f.update((120 + k) as f64 * DT, b).value.x >= 0.025)
            .expect("never passed half-way")
            + 1;
        println!("5 cm step: half-way after {lag} frame(s)");
        assert!(lag < 2, "lag {lag} frames");
    }

    #[test]
    fn filter_ramp_velocity_matches_slope() {
        let mut f = OneEuro3::new(OneEuroParams::default());
        let slope = Vector3::new(0.3, -0.1, 0.05);
        let mut v = Vector3::zeros();
        for i in 0..240 {
            let t = i as f64 * DT;
            v = f
                .update(t, Vector3::new(0.0, 0.0, 0.6) + slope * t)
                .velocity;
        }
        assert!(
            (v - slope).norm() < 0.02 * slope.norm(),
            "{v:?} vs {slope:?}"
        );
    }

    #[test]
    fn filter_rest_jitter_2mm_comes_out_under_1mm() {
        let mut f = OneEuro3::new(OneEuroParams::default());
        let mut s = 0x9e37_79b9_u32;
        let mut gauss = move || {
            // Sum of 12 uniforms − 6: unit variance, near-normal.
            (0..12)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    s as f64 / u32::MAX as f64
                })
                .sum::<f64>()
                - 6.0
        };
        let centre = Vector3::new(0.0, 0.0, 0.6);
        let (mut sum_in, mut sum_out, mut n) = (0.0, 0.0, 0);
        for i in 0..3000 {
            let noise = Vector3::new(gauss(), gauss(), gauss()) * 0.002;
            let out = f.update(i as f64 * DT, centre + noise).value;
            if i >= 300 {
                sum_in += noise.norm_squared() / 3.0;
                sum_out += (out - centre).norm_squared() / 3.0;
                n += 1;
            }
        }
        let (rin, rout) = ((sum_in / n as f64).sqrt(), (sum_out / n as f64).sqrt());
        println!(
            "rest jitter per axis: in {:.2} mm RMS, out {:.2} mm RMS",
            rin * 1e3,
            rout * 1e3
        );
        assert!(rout < 0.001, "out {rout}");
    }

    #[test]
    fn filter_head_quat_follows_with_the_position_alpha_on_the_short_arc() {
        let mut s = Smoother::new(OneEuroParams::default());
        let p = Vector3::new(0.0, 0.0, 0.6);
        let q0 = UnitQuaternion::identity();
        let q1 = UnitQuaternion::from_euler_angles(0.0, 0.4, 0.0);
        s.update(0.0, p, p, q0);
        // Same rotation written with the opposite sign must not take the long way round.
        let out = s.update(DT, p, p, UnitQuaternion::new_unchecked(-q1.into_inner()));
        assert!(out.head_quat.angle_to(&q0) < 0.4 + 1e-9);
        let mut last = out.head_quat;
        for i in 2..600 {
            last = s.update(i as f64 * DT, p, p, q1).head_quat;
        }
        assert!(last.angle_to(&q1) < 1e-6);
        s.reset();
        let out = s.update(100.0, p + Vector3::x(), p, q0);
        assert_eq!(out.viewpoint, p + Vector3::x());
        assert_eq!(out.head_quat, q0);
    }
}
