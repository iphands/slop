//! Synthetic head path for developing clients without a camera (`glassd --fake`).
//!
//! The true eye traces a slow 3D Lissajous figure around a seated position 60 cm in front of the
//! screen centre, and the head turns a little as it moves sideways. The packet carries the same
//! corrections as a tracked face does (`glass_track::tuning`), and the raw block the true eye.
//! There is no noise and no filter, so the velocities are exact and client-side prediction can be
//! checked.

use glass_proto::{Full, flags};
use glass_track::pipeline::Vec3;
use glass_track::tuning::ViewTuning;
use std::f64::consts::TAU;

use crate::camera::{f3, fill_settings};

/// Half the typical adult interpupillary distance (63 mm).
pub const HALF_IPD_M: f32 = 0.0315;

/// Axis amplitudes (m), frequencies (Hz) and centre of the Lissajous path.
const AMP: [f64; 3] = [0.12, 0.06, 0.08];
const FREQ: [f64; 3] = [0.23, 0.31, 0.11];
const CENTER: [f64; 3] = [0.0, 0.0, 0.60];

/// The true eye and its velocity at `t_s`.
fn path(t_s: f64) -> (Vec3, Vec3) {
    let at = |i: usize| {
        let (w, phase) = (TAU * FREQ[i], (TAU * FREQ[i] * t_s) % TAU);
        (CENTER[i] + AMP[i] * phase.sin(), AMP[i] * w * phase.cos())
    };
    let (x, y, z) = (at(0), at(1), at(2));
    (Vec3::new(x.0, y.0, z.0), Vec3::new(x.1, y.1, z.1))
}

/// The head turns slightly toward the screen centre as it moves sideways (yaw about +Y).
fn yaw(eye: &Vec3) -> f64 {
    -0.5 * eye.x.atan2(eye.z)
}

/// Fill the spatial fields of a packet and its raw block for time `t_s` seconds since start.
/// Leaves `seq` and the timestamps to the caller.
pub fn fill(out: &mut Full, t_s: f64, tuning: &ViewTuning) {
    let quat =
        |t: f64| glass_track::pipeline::Quat::from_axis_angle(&Vec3::y_axis(), yaw(&path(t).0));
    let damped = |t: f64| tuning.damp_turn(path(t).0, &quat(t));
    let (eye, vel) = path(t_s);
    const H: f64 = 1e-4;
    let damped_vel = if tuning.turn_gain == 1.0 {
        vel
    } else {
        (damped(t_s + H) - damped(t_s - H)) / (2.0 * H)
    };
    let [view, view_vel] = tuning.scale_z(damped(t_s), damped_vel);
    let (q, head) = (quat(t_s).coords, eye + Vec3::new(0.0, 0.0, 0.09)); // ~9 cm behind the eyes
    let (head_pos, head_quat) = (f3(&head), [q.x as f32, q.y as f32, q.z as f32, q.w as f32]);
    let eyes = |v: [f32; 3]| {
        (
            [v[0] - HALF_IPD_M, v[1], v[2]],
            [v[0] + HALF_IPD_M, v[1], v[2]],
        )
    };

    let p = &mut out.packet;
    p.flags = flags::FACE | flags::EYES;
    p.viewpoint = f3(&view);
    p.viewpoint_vel = f3(&view_vel);
    (p.eye_l, p.eye_r) = eyes(p.viewpoint);
    p.head_pos = head_pos;
    p.head_quat = head_quat;
    p.gaze_yaw_pitch = [0.0, 0.0];
    p.confidence = 1.0;

    let r = &mut out.raw;
    r.smooth_viewpoint = f3(&eye);
    r.smooth_viewpoint_vel = f3(&vel);
    (r.smooth_eye_l, r.smooth_eye_r) = eyes(r.smooth_viewpoint);
    r.raw_viewpoint = r.smooth_viewpoint;
    (r.raw_eye_l, r.raw_eye_r) = (r.smooth_eye_l, r.smooth_eye_r);
    r.raw_head_pos = head_pos;
    r.raw_head_quat = head_quat;
    fill_settings(r, tuning);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: f64, tuning: &ViewTuning) -> Full {
        let mut f = Full::default();
        fill(&mut f, t, tuning);
        f
    }

    #[test]
    fn stays_in_a_plausible_seated_volume() {
        for i in 0..10_000 {
            let f = at(i as f64 * 0.01, &ViewTuning::default());
            for v in [f.packet.viewpoint, f.raw.raw_viewpoint] {
                assert!(v[0].abs() <= 0.13 && v[1].abs() <= 0.0601);
                assert!((0.51..=0.69).contains(&v[2]), "{v:?}");
            }
            assert!(f.packet.has(flags::FACE | flags::EYES));
            let q = f.packet.head_quat;
            let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            assert!((n - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn velocity_matches_finite_difference() {
        let tunings = [
            ViewTuning::OFF,
            ViewTuning::default(),
            ViewTuning {
                turn_gain: 0.0,
                z_gain: 0.5,
                ..ViewTuning::default()
            },
        ];
        let (t, dt) = (12.345, 1e-3);
        for tuning in &tunings {
            let (a, b, c) = (at(t - dt, tuning), at(t, tuning), at(t + dt, tuning));
            for i in 0..3 {
                for (lo, hi, v) in [
                    (
                        a.packet.viewpoint,
                        c.packet.viewpoint,
                        b.packet.viewpoint_vel,
                    ),
                    (
                        a.raw.smooth_viewpoint,
                        c.raw.smooth_viewpoint,
                        b.raw.smooth_viewpoint_vel,
                    ),
                ] {
                    let fd = (hi[i] - lo[i]) / (2.0 * dt as f32);
                    assert!((fd - v[i]).abs() < 2e-3, "axis {i}: {fd} vs {}", v[i]);
                }
            }
        }
    }

    #[test]
    fn eyes_straddle_viewpoint_by_ipd() {
        let p = at(3.0, &ViewTuning::default()).packet;
        assert!((p.eye_r[0] - p.eye_l[0] - 2.0 * HALF_IPD_M).abs() < 1e-6);
        assert!(((p.eye_r[0] + p.eye_l[0]) / 2.0 - p.viewpoint[0]).abs() < 1e-6);
    }

    #[test]
    fn the_correction_shows_in_the_packet_and_not_in_the_raw_block() {
        let off = at(1.0, &ViewTuning::OFF);
        let on = at(1.0, &ViewTuning::default());
        assert_eq!(off.packet.viewpoint, off.raw.smooth_viewpoint);
        assert_eq!(on.raw.smooth_viewpoint, off.raw.smooth_viewpoint);
        assert!((on.packet.viewpoint[0] - off.packet.viewpoint[0]).abs() > 1e-3);
        assert_eq!((on.raw.turn_gain, off.raw.turn_gain), (0.5, 1.0));
        assert_eq!((on.raw.z_gain, off.raw.z_gain), (0.5, 1.0));
    }
}
