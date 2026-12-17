//! Camera modes: enumeration from a V4L2 device, and the pure "fastest small raw" selection
//! rule (GOALS G1).

use std::cmp::Ordering;
use std::fmt;

/// A pixel format + size + frame interval the device offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mode {
    /// V4L2 fourcc, e.g. `*b"NV12"`.
    pub fourcc: [u8; 4],
    pub width: u32,
    pub height: u32,
    /// Frame interval as `numerator / denominator` seconds (1/30 = 30 fps).
    pub interval: (u32, u32),
}

impl Mode {
    /// Nominal frames per second.
    pub fn fps(&self) -> f64 {
        let (n, d) = self.interval;
        if n == 0 { 0.0 } else { d as f64 / n as f64 }
    }

    /// Nominal frame period in nanoseconds.
    pub fn period_ns(&self) -> u64 {
        let (n, d) = self.interval;
        if d == 0 {
            0
        } else {
            (n as u64 * 1_000_000_000) / d as u64
        }
    }

    /// The same mode with its interval fraction in lowest terms (drivers may report 1/30 as
    /// 256/7680 — observed on apple-isp 2026-12-16).
    pub fn reduced(mut self) -> Self {
        fn gcd(a: u32, b: u32) -> u32 {
            if b == 0 { a } else { gcd(b, a % b) }
        }
        let g = gcd(self.interval.0, self.interval.1);
        if g > 1 {
            self.interval = (self.interval.0 / g, self.interval.1 / g);
        }
        self
    }

    pub fn fourcc_str(&self) -> String {
        String::from_utf8_lossy(&self.fourcc).into_owned()
    }

    /// Exact comparison of frame rates: `Greater` if `self` is faster.
    fn cmp_fps(&self, other: &Self) -> Ordering {
        // fps = d/n; compare d1/n1 vs d2/n2 as d1*n2 vs d2*n1 (no float rounding).
        let (n1, d1) = self.interval;
        let (n2, d2) = other.interval;
        (d1 as u64 * n2 as u64).cmp(&(d2 as u64 * n1 as u64))
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}x{} @ {:.2} fps ({}/{})",
            self.fourcc_str(),
            self.width,
            self.height,
            self.fps(),
            self.interval.0,
            self.interval.1
        )
    }
}

/// Preferences for [`select_mode`].
#[derive(Clone, Copy, Debug)]
pub struct Prefs {
    /// Allow MJPEG (needs a JPEG decode per frame on the hot path; off by default).
    pub allow_mjpeg: bool,
    /// Smallest usable width/height.
    pub min_width: u32,
    pub min_height: u32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            allow_mjpeg: false,
            min_width: 320,
            min_height: 240,
        }
    }
}

/// Rank of a pixel format: lower is better. `None` = not usable.
/// Raw Y-first formats give free grayscale (the Y plane); MJPEG needs a decode.
pub fn format_rank(fourcc: [u8; 4], prefs: &Prefs) -> Option<u8> {
    match &fourcc {
        b"GREY" => Some(0),
        b"NV12" => Some(1),
        b"YUYV" => Some(2),
        b"MJPG" if prefs.allow_mjpeg => Some(3),
        _ => None,
    }
}

/// The fastest mode at the smallest usable size, preferring cheap raw formats:
/// 1. highest frame rate; 2. best format rank; 3. smallest area ≥ min size; 4. landscape.
pub fn select_mode(modes: &[Mode], prefs: &Prefs) -> Option<Mode> {
    modes
        .iter()
        .filter(|m| m.width >= prefs.min_width && m.height >= prefs.min_height)
        .filter(|m| m.interval.0 > 0 && m.interval.1 > 0)
        .filter_map(|m| format_rank(m.fourcc, prefs).map(|r| (m, r)))
        .min_by(|(a, ra), (b, rb)| {
            b.cmp_fps(a) // faster first
                .then(ra.cmp(rb))
                .then((a.width as u64 * a.height as u64).cmp(&(b.width as u64 * b.height as u64)))
                // landscape (w >= h) first: `false` (= landscape) sorts before `true`
                .then((a.width < a.height).cmp(&(b.width < b.height)))
        })
        .map(|(m, _)| *m)
}

/// Enumerate every (format, size, interval) a device offers. Stepwise sizes contribute their
/// smallest size that satisfies `prefs` (rounded up to the step) and their largest; stepwise
/// intervals contribute their fastest.
pub fn enumerate_modes(dev: &v4l::Device, prefs: &Prefs) -> std::io::Result<Vec<Mode>> {
    use v4l::frameinterval::FrameIntervalEnum;
    use v4l::framesize::FrameSizeEnum;
    use v4l::video::Capture;

    let mut out = Vec::new();
    for desc in dev.enum_formats()? {
        let fourcc = desc.fourcc;
        let mut sizes: Vec<(u32, u32)> = Vec::new();
        for fs in dev.enum_framesizes(fourcc)? {
            match fs.size {
                FrameSizeEnum::Discrete(d) => sizes.push((d.width, d.height)),
                FrameSizeEnum::Stepwise(s) => {
                    let up = |v: u32, min: u32, step: u32| {
                        if v <= min || step == 0 {
                            min
                        } else {
                            min + (v - min).div_ceil(step) * step
                        }
                    };
                    let w = up(prefs.min_width, s.min_width, s.step_width).min(s.max_width);
                    let h = up(prefs.min_height, s.min_height, s.step_height).min(s.max_height);
                    sizes.push((w, h));
                    sizes.push((s.max_width, s.max_height));
                }
            }
        }
        sizes.sort_unstable();
        sizes.dedup();
        for (w, h) in sizes {
            for fi in dev.enum_frameintervals(fourcc, w, h)? {
                let frac = match fi.interval {
                    FrameIntervalEnum::Discrete(f) => f,
                    FrameIntervalEnum::Stepwise(s) => s.min,
                };
                out.push(Mode {
                    fourcc: fourcc.repr,
                    width: w,
                    height: h,
                    interval: (frac.numerator, frac.denominator),
                });
            }
        }
    }
    Ok(out)
}

/// Parse `WxH@fps[:FOURCC]`, e.g. `640x480@30:NV12`. The fourcc defaults to `NV12`.
pub fn parse_mode(s: &str) -> Result<Mode, String> {
    let (size_fps, fourcc) = match s.split_once(':') {
        Some((a, f)) => (a, f),
        None => (s, "NV12"),
    };
    let (size, fps) = size_fps
        .split_once('@')
        .ok_or_else(|| format!("expected WxH@fps[:FOURCC], got {s:?}"))?;
    let (w, h) = size
        .split_once('x')
        .ok_or_else(|| format!("expected WxH, got {size:?}"))?;
    let w: u32 = w.parse().map_err(|e| format!("width: {e}"))?;
    let h: u32 = h.parse().map_err(|e| format!("height: {e}"))?;
    let fps: u32 = fps.parse().map_err(|e| format!("fps: {e}"))?;
    let fc = fourcc.as_bytes();
    if fc.len() != 4 || fps == 0 {
        return Err(format!("bad fourcc {fourcc:?} or fps {fps}"));
    }
    Ok(Mode {
        fourcc: [fc[0], fc[1], fc[2], fc[3]],
        width: w,
        height: h,
        interval: (1, fps),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(fourcc: &[u8; 4], w: u32, h: u32, fps: u32) -> Mode {
        Mode {
            fourcc: *fourcc,
            width: w,
            height: h,
            interval: (1, fps),
        }
    }

    /// The apple-isp table probed 2026-12-16: NV12 only, 30 fps at every size, plus portrait.
    #[test]
    fn apple_isp_table_picks_nv12_640x480_30() {
        let mut t = Vec::new();
        for (w, h) in [
            (1920, 1080),
            (1080, 1920),
            (1920, 1440),
            (1440, 1920),
            (1280, 720),
            (720, 1280),
            (1280, 960),
            (960, 1280),
            (640, 480),
            (480, 640),
        ] {
            t.push(m(b"NV12", w, h, 30));
        }
        assert_eq!(
            select_mode(&t, &Prefs::default()),
            Some(m(b"NV12", 640, 480, 30))
        );
    }

    #[test]
    fn uvc_table_prefers_fast_raw_and_mjpeg_only_when_allowed() {
        let t = [
            m(b"YUYV", 640, 480, 30),
            m(b"YUYV", 320, 240, 60),
            m(b"YUYV", 160, 120, 120), // below min size
            m(b"MJPG", 1280, 720, 60),
            m(b"MJPG", 640, 480, 120),
        ];
        assert_eq!(
            select_mode(&t, &Prefs::default()),
            Some(m(b"YUYV", 320, 240, 60))
        );
        let mj = Prefs {
            allow_mjpeg: true,
            ..Prefs::default()
        };
        assert_eq!(select_mode(&t, &mj), Some(m(b"MJPG", 640, 480, 120)));
    }

    #[test]
    fn same_fps_prefers_grey_then_smaller() {
        let t = [
            m(b"YUYV", 320, 240, 60),
            m(b"GREY", 640, 480, 60),
            m(b"GREY", 352, 288, 60),
        ];
        assert_eq!(
            select_mode(&t, &Prefs::default()),
            Some(m(b"GREY", 352, 288, 60))
        );
    }

    #[test]
    fn exact_fraction_comparison() {
        // 30000/1001 (29.97) is slower than 1/30.
        let ntsc = Mode {
            interval: (1001, 30000),
            ..m(b"NV12", 640, 480, 30)
        };
        let t = [ntsc, m(b"NV12", 1280, 720, 30)];
        assert_eq!(select_mode(&t, &Prefs::default()).unwrap().width, 1280);
    }

    #[test]
    fn empty_or_unusable_is_none() {
        assert_eq!(select_mode(&[], &Prefs::default()), None);
        assert_eq!(
            select_mode(&[m(b"RGB3", 640, 480, 60)], &Prefs::default()),
            None
        );
    }

    #[test]
    fn parse_mode_forms() {
        assert_eq!(parse_mode("640x480@30").unwrap(), m(b"NV12", 640, 480, 30));
        assert_eq!(
            parse_mode("320x240@60:YUYV").unwrap(),
            m(b"YUYV", 320, 240, 60)
        );
        assert!(parse_mode("640x480").is_err());
        assert!(parse_mode("640x480@0").is_err());
    }

    #[test]
    fn reduced_interval() {
        let x = Mode {
            interval: (256, 7680),
            ..m(b"NV12", 640, 480, 30)
        };
        assert_eq!(x.reduced(), m(b"NV12", 640, 480, 30));
        assert_eq!(m(b"NV12", 1, 1, 30).reduced().interval, (1, 30));
    }

    #[test]
    fn period_and_fps() {
        let x = m(b"NV12", 640, 480, 30);
        assert_eq!(x.period_ns(), 33_333_333);
        assert!((x.fps() - 30.0).abs() < 1e-9);
    }
}
