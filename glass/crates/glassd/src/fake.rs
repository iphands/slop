//! Synthetic head path for developing clients without a camera (`glassd --fake`).
//!
//! The viewpoint traces a slow 3D Lissajous figure around a seated position 60 cm in front of
//! the screen centre, with analytically exact velocity so client-side prediction can be checked.

use glass_proto::{Packet, flags};
use std::f32::consts::TAU;

/// Half the typical adult interpupillary distance (63 mm).
pub const HALF_IPD_M: f32 = 0.0315;

/// Axis amplitudes (m), frequencies (Hz) and centre of the Lissajous path.
const AMP: [f32; 3] = [0.12, 0.06, 0.08];
const FREQ: [f32; 3] = [0.23, 0.31, 0.11];
const CENTER: [f32; 3] = [0.0, 0.0, 0.60];

/// Fill the spatial fields of a packet for time `t_s` seconds since start.
/// Leaves `seq` and the timestamps to the caller.
pub fn fill(p: &mut Packet, t_s: f64) {
    let mut pos = [0.0f32; 3];
    let mut vel = [0.0f32; 3];
    for i in 0..3 {
        // Phase in f64 so hours of runtime don't lose precision.
        let phase = ((TAU as f64) * FREQ[i] as f64 * t_s) % (TAU as f64);
        let w = TAU * FREQ[i];
        pos[i] = CENTER[i] + AMP[i] * (phase as f32).sin();
        vel[i] = AMP[i] * w * (phase as f32).cos();
    }
    // Head turns slightly toward the screen centre as it moves sideways (yaw about +Y).
    let yaw = -0.5 * pos[0].atan2(pos[2]);
    let (s, c) = (0.5 * yaw).sin_cos();

    p.flags = flags::FACE | flags::EYES;
    p.viewpoint = pos;
    p.viewpoint_vel = vel;
    p.head_pos = [pos[0], pos[1], pos[2] + 0.09]; // head centre ~9 cm behind the eyes
    p.head_quat = [0.0, s, 0.0, c];
    p.eye_l = [pos[0] - HALF_IPD_M, pos[1], pos[2]];
    p.eye_r = [pos[0] + HALF_IPD_M, pos[1], pos[2]];
    p.gaze_yaw_pitch = [0.0, 0.0];
    p.confidence = 1.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_a_plausible_seated_volume() {
        let mut p = Packet::new_empty();
        for i in 0..10_000 {
            fill(&mut p, i as f64 * 0.01);
            let v = p.viewpoint;
            assert!(v[0].abs() <= 0.12 + 1e-6);
            assert!(v[1].abs() <= 0.06 + 1e-6);
            assert!((0.52 - 1e-6..=0.68 + 1e-6).contains(&v[2]));
            assert!(p.has(flags::FACE | flags::EYES));
            let q = p.head_quat;
            let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            assert!((n - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn velocity_matches_finite_difference() {
        let (mut a, mut b) = (Packet::new_empty(), Packet::new_empty());
        let (t, dt) = (12.345, 1e-4);
        fill(&mut a, t);
        fill(&mut b, t + dt);
        for i in 0..3 {
            let fd = (b.viewpoint[i] - a.viewpoint[i]) / dt as f32;
            assert!(
                (fd - a.viewpoint_vel[i]).abs() < 2e-3,
                "axis {i}: {fd} vs {}",
                a.viewpoint_vel[i]
            );
        }
    }

    #[test]
    fn eyes_straddle_viewpoint_by_ipd() {
        let mut p = Packet::new_empty();
        fill(&mut p, 3.0);
        assert!((p.eye_r[0] - p.eye_l[0] - 2.0 * HALF_IPD_M).abs() < 1e-6);
        assert!(((p.eye_r[0] + p.eye_l[0]) / 2.0 - p.viewpoint[0]).abs() < 1e-6);
    }
}
