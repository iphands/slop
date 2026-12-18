//! Eye-position helpers that do not touch the socket or the window (unit-tested).

use glam::{Quat, Vec3};

/// Mouse fallback: half-range of the eye's x/y travel (metres).
pub const MOUSE_RANGE_M: f32 = 0.15;
/// Mouse fallback: eye distance limits and default (metres).
pub const Z_MIN: f32 = 0.3;
pub const Z_MAX: f32 = 1.2;
pub const Z_DEFAULT: f32 = 0.6;
/// A tracked pose older than this is "stale": hold the last eye instead of extrapolating.
pub const STALE_NS: u64 = 200_000_000;

/// Cursor (physical px, origin top-left) → eye position. Window centre = straight ahead.
pub fn mouse_eye(cursor: (f64, f64), size: (u32, u32), z: f32) -> Vec3 {
    let (w, h) = (size.0.max(1) as f64, size.1.max(1) as f64);
    let nx = (cursor.0 / w).clamp(0.0, 1.0) * 2.0 - 1.0;
    let ny = 1.0 - (cursor.1 / h).clamp(0.0, 1.0) * 2.0; // +Y up
    Vec3::new(nx as f32 * MOUSE_RANGE_M, ny as f32 * MOUSE_RANGE_M, z)
}

/// Scroll wheel: one line up moves the eye 5 cm closer.
pub fn scroll_z(z: f32, lines_up: f32) -> f32 {
    (z - 0.05 * lines_up).clamp(Z_MIN, Z_MAX)
}

/// `z_gain` range accepted from the CLI / config / keys.
pub const Z_GAIN_MAX: f32 = 2.0;
/// Step of the `[` / `]` keys.
pub const Z_GAIN_STEP: f32 = 0.1;

/// Damp (or exaggerate) the eye's distance around a reference: `z' = z_ref + gain·(z − z_ref)`.
///
/// `gain` 1 is the true window (no change). Below 1, leaning in or out zooms the scene less than a
/// real window would — a deliberate departure from Kooima that trades the screen plane's lock (it
/// slides a little as you lean) for a calmer background. `gain` 0 pins the eye at `z_ref`. x and y
/// pass through, so side-to-side parallax is untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZGain {
    pub gain: f32,
    /// Distance (m) at which the mapping is the identity; `R` sets it to the current eye distance.
    pub z_ref: f32,
}

impl Default for ZGain {
    fn default() -> Self {
        Self {
            gain: 1.0,
            z_ref: Z_DEFAULT,
        }
    }
}

impl ZGain {
    pub fn apply(&self, eye: Vec3) -> Vec3 {
        Vec3::new(eye.x, eye.y, self.z_ref + self.gain * (eye.z - self.z_ref))
    }

    /// `[` / `]`: step the gain, rounded to the step and clamped to `0..=Z_GAIN_MAX`.
    pub fn step(&mut self, steps: f32) {
        let g = ((self.gain + steps * Z_GAIN_STEP) / Z_GAIN_STEP).round() * Z_GAIN_STEP;
        self.gain = g.clamp(0.0, Z_GAIN_MAX);
    }
}

/// Check a `z_gain` value from the CLI or config.
pub fn check_z_gain(g: f32) -> Result<f32, String> {
    if (0.0..=Z_GAIN_MAX).contains(&g) {
        Ok(g)
    } else {
        Err(format!("z_gain {g} out of range 0..={Z_GAIN_MAX}"))
    }
}

/// Check a `z_ref` distance (m) from the CLI or config.
pub fn check_z_ref(z: f32) -> Result<f32, String> {
    if (0.1..=3.0).contains(&z) {
        Ok(z)
    } else {
        Err(format!("z_ref {z} m out of range 0.1..=3.0"))
    }
}

/// Neck pivot → eye midpoint, head axes (+X right ear, +Y up, +Z out of the back of the head), metres.
/// Fitted to one person's recorded turns and nods (Plan 13 T2, 2026-12-18): provisional.
pub const PIVOT_TO_EYES: Vec3 = Vec3::new(0.0, 0.070, -0.118);
/// Off: glassd corrects the viewpoint now (Plan 14 T2). T4 deletes this.
pub const TURN_GAIN_DEFAULT: f32 = 1.0;
/// Step of the `,` / `.` keys.
pub const TURN_GAIN_STEP: f32 = 0.1;
/// Low-pass of the swing's speed (Hz): glassd's default `d_cutoff`, which `viewpoint_vel` went
/// through, so that subtracting one from the other cancels during a turn.
const SWING_CUTOFF_HZ: f32 = 1.0;

/// Damp the eye motion that comes from turning or nodding the head.
///
/// The eyes sit ahead of the neck's pivot, so a 30° turn carries them ~5 cm sideways. `gain` 1 is
/// the true window, which shows that; 0 removes it, so only moving the head shifts the view. The
/// cost below 1: the perspective is slightly wrong while the head is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnGain {
    pub gain: f32,
    /// Neck pivot → eye midpoint, head axes (m).
    pub pivot_to_eyes: Vec3,
}

impl Default for TurnGain {
    fn default() -> Self {
        Self {
            gain: TURN_GAIN_DEFAULT,
            pivot_to_eyes: PIVOT_TO_EYES,
        }
    }
}

impl TurnGain {
    /// How far the orientation `q` (head → screen) has carried the eyes from where they are when
    /// the head faces the screen.
    pub fn swing(&self, q: Quat) -> Vec3 {
        q * self.pivot_to_eyes - self.pivot_to_eyes
    }

    /// Remove `1 − gain` of `swing` from the eye. Gain 1 returns `eye` untouched.
    pub fn apply(&self, eye: Vec3, swing: Vec3) -> Vec3 {
        if self.gain == 1.0 {
            eye
        } else {
            eye - (1.0 - self.gain) * swing
        }
    }

    /// `,` / `.`: step the gain, rounded to the step and clamped to `0..=1`.
    pub fn step(&mut self, steps: f32) {
        let g = ((self.gain + steps * TURN_GAIN_STEP) / TURN_GAIN_STEP).round() * TURN_GAIN_STEP;
        self.gain = g.clamp(0.0, 1.0);
    }
}

/// Check a `turn_gain` value from the CLI or config.
pub fn check_turn_gain(g: f32) -> Result<f32, String> {
    if (0.0..=1.0).contains(&g) {
        Ok(g)
    } else {
        Err(format!("turn_gain {g} out of range 0..=1"))
    }
}

/// The swing over successive packets, with its speed, so it can be extrapolated to the display time
/// like the viewpoint it is subtracted from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SwingTrack {
    last: Option<(u64, Vec3)>,
    vel: Vec3,
}

impl SwingTrack {
    /// A new packet's swing, captured at `t_ns`.
    pub fn push(&mut self, t_ns: u64, swing: Vec3) {
        match self.last {
            Some((t0, s0)) if t_ns > t0 && t_ns - t0 <= STALE_NS => {
                let dt = (t_ns - t0) as f32 * 1e-9;
                let a = 1.0 / (1.0 + 1.0 / (std::f32::consts::TAU * SWING_CUTOFF_HZ * dt));
                self.vel += a * ((swing - s0) / dt - self.vel);
            }
            Some((t0, _)) if t_ns == t0 => {}
            _ => self.vel = Vec3::ZERO,
        }
        self.last = Some((t_ns, swing));
    }

    /// Forget the history (face lost, tracker gone).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The swing `dt` seconds after the last packet's capture.
    pub fn at(&self, dt: f32) -> Vec3 {
        self.last.map_or(Vec3::ZERO, |(_, s)| s + self.vel * dt)
    }
}

pub fn is_stale(now_ns: u64, t_capture_ns: u64) -> bool {
    now_ns.saturating_sub(t_capture_ns) > STALE_NS
}

/// `R` = recenter: the eye at the moment of the key press becomes (0, 0, z).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Recenter {
    offset: Vec3,
}

impl Recenter {
    pub fn set(&mut self, raw_eye: Vec3) {
        self.offset = Vec3::new(raw_eye.x, raw_eye.y, 0.0);
    }

    pub fn apply(&self, raw_eye: Vec3) -> Vec3 {
        raw_eye - self.offset
    }
}

/// Exponential moving average.
#[derive(Clone, Copy, Debug)]
pub struct Ema {
    alpha: f64,
    value: Option<f64>,
}

impl Ema {
    pub const fn new(alpha: f64) -> Self {
        Self { alpha, value: None }
    }

    pub fn update(&mut self, x: f64) -> f64 {
        let v = match self.value {
            Some(v) => v + self.alpha * (x - v),
            None => x,
        };
        self.value = Some(v);
        v
    }

    pub fn get(&self) -> Option<f64> {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eye_mouse_mapping() {
        let s = (2000, 1000);
        assert_eq!(mouse_eye((1000.0, 500.0), s, 0.6), Vec3::new(0.0, 0.0, 0.6));
        assert_eq!(mouse_eye((2000.0, 0.0), s, 0.6), Vec3::new(0.15, 0.15, 0.6));
        assert_eq!(
            mouse_eye((0.0, 1000.0), s, 0.6),
            Vec3::new(-0.15, -0.15, 0.6)
        );
        assert_eq!(
            mouse_eye((-50.0, 5000.0), s, 0.6),
            Vec3::new(-0.15, -0.15, 0.6),
            "clamped"
        );
    }

    #[test]
    fn eye_scroll_clamps() {
        assert!((scroll_z(0.6, 2.0) - 0.5).abs() < 1e-6);
        assert_eq!(scroll_z(0.35, 10.0), Z_MIN);
        assert_eq!(scroll_z(1.15, -10.0), Z_MAX);
    }

    #[test]
    fn eye_staleness_and_recenter() {
        assert!(!is_stale(1_000_000_000, 900_000_000));
        assert!(is_stale(1_300_000_000, 1_000_000_000));
        assert!(!is_stale(1_000, 2_000), "future-dated is not stale");
        let mut r = Recenter::default();
        r.set(Vec3::new(0.05, -0.02, 0.7));
        assert_eq!(
            r.apply(Vec3::new(0.05, -0.02, 0.7)),
            Vec3::new(0.0, 0.0, 0.7)
        );
        assert_eq!(
            r.apply(Vec3::new(0.10, 0.0, 0.5)),
            Vec3::new(0.05, 0.02, 0.5)
        );
    }

    #[test]
    fn z_gain_identity_damp_and_pin() {
        let e = Vec3::new(0.05, -0.02, 0.4);
        assert_eq!(ZGain::default().apply(e), e, "gain 1 is the true window");
        let half = ZGain {
            gain: 0.5,
            z_ref: 0.6,
        };
        let d = half.apply(e);
        assert_eq!((d.x, d.y), (e.x, e.y), "x/y untouched");
        assert!(
            (d.z - 0.5).abs() < 1e-6,
            "0.6 + 0.5·(0.4 − 0.6) = 0.5, got {}",
            d.z
        );
        assert_eq!(
            half.apply(Vec3::new(0.0, 0.0, 0.6)).z,
            0.6,
            "identity at z_ref"
        );
        let pinned = ZGain {
            gain: 0.0,
            z_ref: 0.6,
        };
        assert_eq!(pinned.apply(e).z, 0.6);
    }

    #[test]
    fn z_gain_steps_round_and_clamp() {
        let mut g = ZGain::default();
        g.step(-3.0);
        assert!((g.gain - 0.7).abs() < 1e-6, "{}", g.gain);
        g.step(-20.0);
        assert_eq!(g.gain, 0.0);
        g.step(50.0);
        assert_eq!(g.gain, Z_GAIN_MAX);
        assert!(check_z_gain(0.4).is_ok());
        assert!(check_z_gain(-0.1).is_err() && check_z_gain(2.5).is_err());
        assert!(check_z_gain(f32::NAN).is_err());
        assert!(check_z_ref(0.6).is_ok() && check_z_ref(0.0).is_err());
    }

    /// The viewpoint of a head whose neck pivot is at `c`.
    fn eye_of(c: Vec3, q: Quat) -> Vec3 {
        c + q * PIVOT_TO_EYES
    }

    #[test]
    fn turn_gain_removes_turns_and_keeps_moves() {
        let c = Vec3::new(0.02, -0.07, 0.7);
        let ahead = eye_of(c, Quat::IDENTITY);
        let g = |gain| TurnGain {
            gain,
            ..TurnGain::default()
        };
        for q in [
            Quat::from_rotation_y(0.5),
            Quat::from_rotation_y(-0.5),
            Quat::from_rotation_x(0.4),
            Quat::from_rotation_y(0.3) * Quat::from_rotation_x(-0.3),
        ] {
            let (e, s) = (eye_of(c, q), g(0.0).swing(q));
            assert!((g(0.0).apply(e, s) - ahead).length() < 1e-5, "turn removed");
            assert_eq!(g(1.0).apply(e, s), e, "gain 1 is bit-identical");
            let half = g(0.5).apply(e, s);
            assert!((half - (e + ahead) / 2.0).length() < 1e-5, "half way");
            let moved = Vec3::new(0.1, 0.03, -0.05);
            let m = g(0.0).apply(eye_of(c + moved, q), s);
            assert!((m - ahead - moved).length() < 1e-5, "moves pass through");
        }
        // +yaw = nose to the user's left, and the eyes go left (−X) with it.
        let left = TurnGain::default().swing(Quat::from_rotation_y(0.5));
        assert!(left.x < -0.05, "{left}");
    }

    #[test]
    fn turn_prediction_does_not_lurch() {
        // 30 fps, 0.6 s of turning at 1 rad/s with stops on both ends; the viewpoint's velocity as
        // glassd computes it (raw difference, 1 Hz low-pass). 45 ms ahead, gain 0 must stay put.
        let (dt, g) = (
            1.0 / 30.0,
            TurnGain {
                gain: 0.0,
                ..TurnGain::default()
            },
        );
        let c = Vec3::new(0.0, -0.07, 0.7);
        let ahead = eye_of(c, Quat::IDENTITY);
        let a = 1.0 / (1.0 + 1.0 / (std::f32::consts::TAU * dt));
        let (mut track, mut prev, mut vel) = (SwingTrack::default(), ahead, Vec3::ZERO);
        let mut uncorrected = 0f32;
        for i in 0..60u64 {
            let yaw = ((i as f32 * dt) - 0.5).clamp(0.0, 0.6);
            let q = Quat::from_rotation_y(yaw);
            let e = eye_of(c, q);
            vel += a * ((e - prev) / dt - vel);
            prev = e;
            track.push(1_000_000_000 + i * 33_333_333, g.swing(q));
            let predicted = e + vel * 0.045;
            let eye = g.apply(predicted, track.at(0.045));
            assert!((eye - ahead).length() < 1e-4, "frame {i}: {}", eye - ahead);
            uncorrected = uncorrected.max((g.apply(predicted, g.swing(q)) - ahead).length());
        }
        assert!(
            uncorrected > 0.002,
            "the velocity term matters: {uncorrected}"
        );
    }

    #[test]
    fn turn_swing_track_resets() {
        let mut t = SwingTrack::default();
        assert_eq!(t.at(0.05), Vec3::ZERO);
        t.push(1_000_000_000, Vec3::X);
        t.push(1_033_000_000, Vec3::X * 2.0);
        assert!(t.at(0.05).x > 2.0);
        t.push(9_000_000_000, Vec3::X);
        assert_eq!(t.at(0.05), Vec3::X, "a long gap drops the speed");
        t.reset();
        assert_eq!(t.at(0.05), Vec3::ZERO);
    }

    #[test]
    fn turn_gain_steps_and_range() {
        let mut g = TurnGain {
            gain: 0.4,
            ..TurnGain::default()
        };
        g.step(1.0);
        assert!((g.gain - 0.5).abs() < 1e-6);
        g.step(20.0);
        assert_eq!(g.gain, 1.0);
        g.step(-7.0);
        assert!((g.gain - 0.3).abs() < 1e-6);
        g.step(-20.0);
        assert_eq!(g.gain, 0.0);
        assert!(check_turn_gain(0.3).is_ok());
        assert!(check_turn_gain(1.1).is_err() && check_turn_gain(f32::NAN).is_err());
    }

    #[test]
    fn eye_ema() {
        let mut e = Ema::new(0.5);
        assert_eq!(e.get(), None);
        assert_eq!(e.update(10.0), 10.0);
        assert_eq!(e.update(20.0), 15.0);
    }
}
