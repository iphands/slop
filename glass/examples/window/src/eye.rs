//! Eye-position helpers that do not touch the socket or the window (unit-tested).

use glam::Vec3;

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

/// Step of the gain keys (`[` `]` `,` `.`).
pub const GAIN_STEP: f32 = 0.1;

/// The next value for a gain key: `steps` away, rounded to the step, within `range`.
pub fn step_gain(gain: f32, steps: f32, (lo, hi): (f32, f32)) -> f32 {
    (((gain / GAIN_STEP) + steps).round() * GAIN_STEP).clamp(lo, hi)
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
    fn eye_gain_steps_round_and_clamp() {
        let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        close(step_gain(0.4, 1.0, (0.0, 1.0)), 0.5);
        close(step_gain(0.43, -1.0, (0.0, 1.0)), 0.3);
        assert_eq!(step_gain(0.9, 5.0, (0.0, 1.0)), 1.0);
        assert_eq!(step_gain(0.2, -5.0, (0.0, 1.0)), 0.0);
        close(step_gain(1.0, 3.0, (0.0, 2.0)), 1.3);
    }

    #[test]
    fn eye_ema() {
        let mut e = Ema::new(0.5);
        assert_eq!(e.get(), None);
        assert_eq!(e.update(10.0), 10.0);
        assert_eq!(e.update(20.0), 15.0);
    }
}
