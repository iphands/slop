//! glassd's corrections to the viewpoint, applied once for every client (Plan 14).
//!
//! * **Turn gain**: the eyes sit ahead of the neck's pivot, so turning the head 30° carries them
//!   ~5 cm sideways. A true window shows that; on a flat, non-stereo screen it reads as an unwanted
//!   slide. The gain is the share of that motion that is kept.
//! * **Distance gain**: scales the eye's distance change around a reference, so leaning in or out
//!   zooms the scene less than a real window would.
//!
//! Both depart from the true window on purpose; gains of 1 turn them off exactly. What they change
//! is kept next to the result ([`Corrected::smooth`]), for clients that ask for the raw data.

use anyhow::{Result, ensure};
use glass_proto::{Control, limits, ops};
use nalgebra::{UnitQuaternion, Vector3};

use crate::filter::{OneEuro3, OneEuroParams, Smoother};

/// Neck pivot → eye midpoint, head axes (+X right ear, +Y up, +Z out of the back of the head), m.
/// Fitted to one person's recorded turns and nods (Plan 13 T2, 2026-12-18): provisional.
pub const PIVOT_TO_EYES: Vector3<f64> = Vector3::new(0.0, 0.070, -0.118);
/// Both gains: the user's picks after trying them live (2026-12-18; `z_gain` was 0.5 at first).
pub const DEFAULT_TURN_GAIN: f64 = 0.5;
pub const DEFAULT_Z_GAIN: f64 = 0.7;
pub const DEFAULT_Z_REF_M: f64 = 0.6;

/// The correction settings (`[viewpoint]` in `glass.toml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewTuning {
    /// Share of the eye motion kept when the head turns or nods: 1 = true window, 0 = none.
    pub turn_gain: f64,
    /// Neck pivot → eye midpoint, head axes (m).
    pub pivot_to_eyes: Vector3<f64>,
    /// `z' = z_ref + z_gain·(z − z_ref)`: 1 = true window, 0 pins the distance.
    pub z_gain: f64,
    /// The distance (m) `z_gain` leaves alone.
    pub z_ref: f64,
}

impl Default for ViewTuning {
    fn default() -> Self {
        Self {
            turn_gain: DEFAULT_TURN_GAIN,
            pivot_to_eyes: PIVOT_TO_EYES,
            z_gain: DEFAULT_Z_GAIN,
            z_ref: DEFAULT_Z_REF_M,
        }
    }
}

impl ViewTuning {
    /// No correction at all: the true window.
    pub const OFF: Self = Self {
        turn_gain: 1.0,
        pivot_to_eyes: PIVOT_TO_EYES,
        z_gain: 1.0,
        z_ref: DEFAULT_Z_REF_M,
    };

    /// Refuse settings that came from a file or the command line and make no sense.
    pub fn check(&self) -> Result<()> {
        let within = |v: f64, (lo, hi): (f32, f32)| (lo as f64..=hi as f64).contains(&v);
        ensure!(
            within(self.turn_gain, limits::TURN_GAIN),
            "turn_gain {} out of range 0..=1",
            self.turn_gain
        );
        ensure!(
            within(self.z_gain, limits::Z_GAIN),
            "z_gain {} out of range 0..=2",
            self.z_gain
        );
        ensure!(
            within(self.z_ref, limits::Z_REF),
            "z_ref {} m out of range 0.1..=3 (is it in millimetres?)",
            self.z_ref
        );
        let p = self.pivot_to_eyes;
        // z is negative: the eyes are in front of the pivot and +Z points out of the back.
        ensure!(
            p.iter().all(|v| v.abs() <= 0.3) && p.z < 0.0,
            "turn_pivot {:?} mm: expected [right, up, back], each within ±300, back < 0",
            (p * 1e3).as_slice()
        );
        Ok(())
    }

    /// Apply a client's message. `eye_z` is the user's uncorrected distance now, if a face is
    /// tracked. Returns whether a setting changed; out-of-range values are clamped, and messages
    /// that are not a setting are ignored.
    pub fn apply(&mut self, c: &Control, eye_z: Option<f64>) -> bool {
        let before = *self;
        let clamp = |v: f64, (lo, hi): (f32, f32)| v.clamp(lo as f64, hi as f64);
        let v = c.value as f64;
        match c.op {
            ops::TURN_GAIN => self.turn_gain = clamp(v, limits::TURN_GAIN),
            ops::Z_GAIN => self.z_gain = clamp(v, limits::Z_GAIN),
            ops::Z_REF => self.z_ref = clamp(v, limits::Z_REF),
            ops::Z_REF_HERE => {
                if let Some(z) = eye_z {
                    self.z_ref = clamp(z, limits::Z_REF);
                }
            }
            _ => {}
        }
        *self != before
    }

    /// How far the orientation `q` (head → screen) has carried the eyes from where they are when
    /// the head faces the screen.
    pub fn swing(&self, q: &UnitQuaternion<f64>) -> Vector3<f64> {
        q * self.pivot_to_eyes - self.pivot_to_eyes
    }

    /// Remove `1 − turn_gain` of the swing from an eye position measured at orientation `q`.
    pub fn damp_turn(&self, eye: Vector3<f64>, q: &UnitQuaternion<f64>) -> Vector3<f64> {
        if self.turn_gain == 1.0 {
            eye // bit-identical, not merely close
        } else {
            eye - (1.0 - self.turn_gain) * self.swing(q)
        }
    }

    /// Apply the distance gain to a position and its velocity. x and y pass through.
    pub fn scale_z(&self, mut eye: Vector3<f64>, mut vel: Vector3<f64>) -> [Vector3<f64>; 2] {
        if self.z_gain != 1.0 {
            eye.z = self.z_ref + self.z_gain * (eye.z - self.z_ref);
            vel.z *= self.z_gain;
        }
        [eye, vel]
    }
}

/// One frame's measurement, straight from the solver: no smoothing, no correction. Screen frame, m.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// Midpoint of the eyes.
    pub viewpoint: Vector3<f64>,
    pub eye_l: Vector3<f64>,
    pub eye_r: Vector3<f64>,
    pub head_pos: Vector3<f64>,
    pub head_quat: UnitQuaternion<f64>,
}

/// A smoothed eye midpoint with its velocity (m/s), and the eyes around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eyes {
    pub viewpoint: Vector3<f64>,
    pub viewpoint_vel: Vector3<f64>,
    /// The measured eyes, shifted so that their midpoint is `viewpoint`.
    pub eye_l: Vector3<f64>,
    pub eye_r: Vector3<f64>,
}

impl Eyes {
    fn around(viewpoint: Vector3<f64>, viewpoint_vel: Vector3<f64>, m: &Measured) -> Self {
        let shift = viewpoint - m.viewpoint;
        Self {
            viewpoint,
            viewpoint_vel,
            eye_l: m.eye_l + shift,
            eye_r: m.eye_r + shift,
        }
    }
}

/// What [`Corrector::update`] makes of a measurement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corrected {
    /// Smoothed and corrected: what a client renders from.
    pub eyes: Eyes,
    /// Smoothed only. The settings never affect it.
    pub smooth: Eyes,
    pub head_pos: Vector3<f64>,
    pub head_quat: UnitQuaternion<f64>,
}

/// Smooths each measurement and corrects the viewpoint.
///
/// The turn is removed from the **measured** eye with the **measured** orientation, before the One
/// Euro filter: both belong to the same instant there (the smoothed orientation lags the smoothed
/// eye by ~12 ms, Plan 13 T2), and the filter's velocity then describes the corrected motion, so
/// extrapolating it does not bring the turn back.
#[derive(Debug, Clone)]
pub struct Corrector {
    /// May be changed between frames.
    pub tuning: ViewTuning,
    corrected: OneEuro3,
    smooth: Smoother,
}

impl Corrector {
    pub fn new(tuning: ViewTuning, filter: OneEuroParams) -> Self {
        Self {
            tuning,
            corrected: OneEuro3::new(filter),
            smooth: Smoother::new(filter),
        }
    }

    /// Forget the history (on loss of track), so the next sample is taken as-is.
    pub fn reset(&mut self) {
        self.corrected.reset();
        self.smooth.reset();
    }

    /// Feed the measurement taken at `t` (s).
    pub fn update(&mut self, t: f64, m: &Measured) -> Corrected {
        let s = self.smooth.update(t, m.viewpoint, m.head_pos, m.head_quat);
        let c = self
            .corrected
            .update(t, self.tuning.damp_turn(m.viewpoint, &m.head_quat));
        let [viewpoint, vel] = self.tuning.scale_z(c.value, c.velocity);
        Corrected {
            eyes: Eyes::around(viewpoint, vel, m),
            smooth: Eyes::around(s.viewpoint, s.viewpoint_vel, m),
            head_pos: s.head_pos,
            head_quat: s.head_quat,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 30.0;

    fn yaw(a: f64) -> UnitQuaternion<f64> {
        UnitQuaternion::from_axis_angle(&Vector3::y_axis(), a)
    }

    fn pitch(a: f64) -> UnitQuaternion<f64> {
        UnitQuaternion::from_axis_angle(&Vector3::x_axis(), a)
    }

    /// A head whose neck pivot is at `c`.
    fn head(c: Vector3<f64>, q: UnitQuaternion<f64>) -> Measured {
        let viewpoint = c + q * PIVOT_TO_EYES;
        let half = q * Vector3::new(0.0315, 0.0, 0.0);
        Measured {
            viewpoint,
            eye_l: viewpoint - half,
            eye_r: viewpoint + half,
            head_pos: c + q * Vector3::new(0.0, 0.05, -0.02),
            head_quat: q,
        }
    }

    const NECK: Vector3<f64> = Vector3::new(0.02, -0.07, 0.72);

    /// Moving and turning at once, with stops.
    fn busy(i: usize) -> Measured {
        let t = i as f64 * DT;
        let c = NECK
            + Vector3::new(
                0.1 * t.sin(),
                0.03 * (2.0 * t).cos(),
                0.08 * (0.7 * t).sin(),
            );
        head(c, yaw(0.5 * (3.0 * t).sin()) * pitch(0.2 * (1.3 * t).cos()))
    }

    #[test]
    fn tuning_turns_are_removed_and_moves_kept() {
        let ahead = head(NECK, UnitQuaternion::identity()).viewpoint;
        let t = |turn_gain| ViewTuning {
            turn_gain,
            ..ViewTuning::default()
        };
        for q in [yaw(0.5), yaw(-0.5), pitch(0.4), yaw(0.3) * pitch(-0.3)] {
            let e = head(NECK, q).viewpoint;
            assert!((t(0.0).damp_turn(e, &q) - ahead).norm() < 1e-12, "removed");
            assert_eq!(t(1.0).damp_turn(e, &q), e, "gain 1 is bit-identical");
            let half = t(0.5).damp_turn(e, &q);
            assert!((half - (e + ahead) / 2.0).norm() < 1e-12, "half way");
            let by = Vector3::new(0.1, 0.03, -0.05);
            let moved = t(0.0).damp_turn(head(NECK + by, q).viewpoint, &q);
            assert!((moved - ahead - by).norm() < 1e-12, "moves pass through");
        }
        // +yaw = nose to the user's left, and the eyes go left (−X) with it.
        assert!(ViewTuning::default().swing(&yaw(0.5)).x < -0.05);
    }

    #[test]
    fn tuning_distance_gain_scales_z_and_its_velocity_only() {
        let (e, v) = (Vector3::new(0.05, -0.02, 0.4), Vector3::new(0.3, 0.2, -1.0));
        let t = |z_gain| ViewTuning {
            z_gain,
            z_ref: 0.6,
            ..ViewTuning::default()
        };
        assert_eq!(t(1.0).scale_z(e, v), [e, v], "gain 1 is bit-identical");
        let [d, w] = t(0.5).scale_z(e, v);
        assert!((d - Vector3::new(0.05, -0.02, 0.5)).norm() < 1e-12);
        assert!((w - Vector3::new(0.3, 0.2, -0.5)).norm() < 1e-12);
        let [p, w] = t(0.0).scale_z(e, v);
        assert_eq!((p.z, w.z), (0.6, 0.0), "pinned");
    }

    #[test]
    fn tuning_off_is_bit_identical_to_the_uncorrected_output() {
        let mut c = Corrector::new(ViewTuning::OFF, OneEuroParams::default());
        for i in 0..300 {
            let out = c.update(i as f64 * DT, &busy(i));
            assert_eq!(out.eyes, out.smooth, "frame {i}");
        }
    }

    #[test]
    fn tuning_never_touches_the_uncorrected_output() {
        let f = OneEuroParams::default();
        let mut off = Corrector::new(ViewTuning::OFF, f);
        let mut on = Corrector::new(
            ViewTuning {
                turn_gain: 0.0,
                z_gain: 0.3,
                ..ViewTuning::default()
            },
            f,
        );
        let mut differs = false;
        for i in 0..300 {
            let (t, m) = (i as f64 * DT, busy(i));
            let (a, b) = (off.update(t, &m), on.update(t, &m));
            assert_eq!(a.smooth, b.smooth, "frame {i}");
            assert_eq!((a.head_pos, a.head_quat), (b.head_pos, b.head_quat));
            differs |= (a.eyes.viewpoint - b.eyes.viewpoint).norm() > 0.02;
            let mid = (b.eyes.eye_l + b.eyes.eye_r) / 2.0;
            assert!(
                (mid - b.eyes.viewpoint).norm() < 1e-12,
                "the eyes follow the corrected viewpoint"
            );
        }
        assert!(differs, "the correction did something");
    }

    /// 0.6 s of turning at 1 rad/s, at rest before and after: the corrected eye must hold still
    /// **and** report no velocity, or a client that predicts ahead sees the scene lurch.
    #[test]
    fn tuning_a_pure_turn_neither_moves_nor_lurches() {
        let mut c = Corrector::new(
            ViewTuning {
                turn_gain: 0.0,
                ..ViewTuning::OFF
            },
            OneEuroParams::default(),
        );
        let ahead = head(NECK, UnitQuaternion::identity()).viewpoint;
        let (mut moved, mut lurch) = (0f64, 0f64);
        for i in 0..60 {
            let t = i as f64 * DT;
            let out = c.update(t, &head(NECK, yaw((t - 0.5).clamp(0.0, 0.6))));
            let e = out.eyes;
            let predicted = e.viewpoint + e.viewpoint_vel * 0.05;
            assert!((predicted - ahead).norm() < 1e-9, "frame {i}");
            moved = moved.max((out.smooth.viewpoint - ahead).norm());
            lurch = lurch.max(out.smooth.viewpoint_vel.norm());
        }
        assert!(moved > 0.05 && lurch > 0.05, "the turn itself is real");
    }

    #[test]
    fn tuning_reset_forgets_the_history() {
        let mut c = Corrector::new(ViewTuning::OFF, OneEuroParams::default());
        for i in 0..10 {
            c.update(i as f64 * DT, &busy(i));
        }
        c.reset();
        let m = head(NECK + Vector3::x(), UnitQuaternion::identity());
        let out = c.update(1.0, &m);
        assert_eq!(out.eyes.viewpoint, m.viewpoint);
        assert_eq!(out.eyes.viewpoint_vel, Vector3::zeros());
    }

    #[test]
    fn tuning_messages_are_clamped_and_unknown_ones_ignored() {
        let mut t = ViewTuning {
            turn_gain: 0.4,
            ..ViewTuning::OFF
        };
        let mut send = |op, v, z| {
            let changed = t.apply(&Control::new(op, v), z);
            (changed, t.turn_gain, t.z_gain, t.z_ref)
        };
        assert_eq!(send(ops::TURN_GAIN, 1.0, None), (true, 1.0, 1.0, 0.6));
        assert_eq!(send(ops::TURN_GAIN, 7.0, None), (false, 1.0, 1.0, 0.6));
        assert_eq!(send(ops::TURN_GAIN, -7.0, None), (true, 0.0, 1.0, 0.6));
        assert_eq!(send(ops::Z_GAIN, 9.0, None), (true, 0.0, 2.0, 0.6));
        assert_eq!(send(ops::Z_REF, 0.5, None), (true, 0.0, 2.0, 0.5));
        assert_eq!(send(ops::Z_REF_HERE, 0.0, None), (false, 0.0, 2.0, 0.5));
        assert_eq!(
            send(ops::Z_REF_HERE, 0.0, Some(0.71)),
            (true, 0.0, 2.0, 0.71)
        );
        assert_eq!(send(ops::RAW, 1.0, None), (false, 0.0, 2.0, 0.71));
        assert_eq!(send(999, 1.0, None), (false, 0.0, 2.0, 0.71));
        t.check().unwrap();
    }

    #[test]
    fn tuning_check_refuses_nonsense() {
        let ok = ViewTuning::default();
        ok.check().unwrap();
        ViewTuning::OFF.check().unwrap();
        let bad = [
            ViewTuning {
                turn_gain: 1.1,
                ..ok
            },
            ViewTuning {
                turn_gain: f64::NAN,
                ..ok
            },
            ViewTuning { z_gain: -0.1, ..ok },
            ViewTuning { z_gain: 2.5, ..ok },
            ViewTuning { z_ref: 600.0, ..ok },
            ViewTuning {
                pivot_to_eyes: Vector3::new(0.0, 0.07, 0.118),
                ..ok
            },
            ViewTuning {
                pivot_to_eyes: Vector3::new(0.0, 0.7, -0.118),
                ..ok
            },
        ];
        for b in bad {
            assert!(b.check().is_err(), "{b:?}");
        }
    }
}
