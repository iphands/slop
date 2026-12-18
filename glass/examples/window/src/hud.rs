//! The stats HUD (Plan 10 T4): one always-on line in the upper-left corner with glass-window's
//! frame rate and frame-time split, and, when glassd is connected, the latency of each hop and
//! the time spent reading packets. [`Window`] averages per-frame samples over a short window and
//! formats the line into a reused `String`; [`layout`] turns it into quads for `overlay.rs`.

use std::fmt::Write as _;

use crate::console::{GLYPH_PX, GlyphInst, PANEL_ALPHA, SOLID, glyph_of, scale_for};

/// How often the line is rebuilt (s): steady enough to read, fast enough to follow.
pub const REFRESH_S: f64 = 0.25;

const TEXT_RGB: [f32; 3] = [0.75, 1.0, 0.75];

/// One rendered frame's numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSample {
    /// Present-to-present interval (ms); `None` on the first frame.
    pub frame_ms: Option<f32>,
    /// Waiting for the surface texture (ms): vsync back-pressure shows up here.
    pub acquire_ms: f32,
    /// Acquire → present returned (ms): scene + overlay encode, submit, present.
    pub draw_ms: f32,
    /// Draining + decoding the socket (µs); `None` = not connected to glassd.
    pub read_us: Option<f32>,
    /// A new packet arrived this frame: (capture→publish ms, publish→read ms, camera fps).
    pub packet: Option<(f32, f32, f32)>,
    /// Render time − capture time of the pose used (ms); `None` = no tracked pose.
    pub age_ms: Option<f32>,
}

/// Running mean + max.
#[derive(Clone, Copy, Debug, Default)]
struct Acc {
    sum: f64,
    n: u32,
    max: f32,
}

impl Acc {
    fn push(&mut self, v: f32) {
        self.sum += v as f64;
        self.n += 1;
        self.max = self.max.max(v);
    }

    fn mean(&self) -> Option<f32> {
        (self.n > 0).then(|| (self.sum / self.n as f64) as f32)
    }
}

/// Samples gathered since the last line.
#[derive(Debug, Default)]
pub struct Window {
    frames: u32,
    frame: Acc,
    acquire: Acc,
    draw: Acc,
    read: Acc,
    cap_pub: Acc,
    pub_rd: Acc,
    cam_fps: Acc,
    age: Acc,
}

impl Window {
    pub fn push(&mut self, s: &FrameSample) {
        self.frames += 1;
        if let Some(v) = s.frame_ms {
            self.frame.push(v);
        }
        self.acquire.push(s.acquire_ms);
        self.draw.push(s.draw_ms);
        if let Some(v) = s.read_us {
            self.read.push(v);
        }
        if let Some((cp, pr, fps)) = s.packet {
            self.cap_pub.push(cp);
            self.pub_rd.push(pr);
            self.cam_fps.push(fps);
        }
        if let Some(v) = s.age_ms {
            self.age.push(v);
        }
    }

    /// Write the line for the `elapsed_s` seconds since the last call into `out` (cleared first)
    /// and start a new window. Each `tail` part goes at the end after ` | ` (eye source, view).
    /// Allocates only if `out` has to grow.
    pub fn finish(&mut self, elapsed_s: f64, tail: &[&str], out: &mut String) {
        out.clear();
        let fps = if elapsed_s > 0.0 {
            self.frames as f64 / elapsed_s
        } else {
            0.0
        };
        let _ = write!(out, "{fps:.0}fps");
        if let Some(m) = self.frame.mean() {
            let _ = write!(out, " {m:.1}/{:.1}ms", self.frame.max);
        }
        if let (Some(a), Some(d)) = (self.acquire.mean(), self.draw.mean()) {
            let _ = write!(out, " acq {a:.1} draw {d:.2}");
        }
        if let Some(cp) = self.cap_pub.mean() {
            let fps = self.cam_fps.mean().unwrap_or(0.0);
            let pr = self.pub_rd.mean().unwrap_or(0.0);
            let _ = write!(out, " | cam {fps:.1}fps cap>pub {cp:.1} pub>rd {pr:.1}");
        } else if self.read.n > 0 {
            out.push_str(" | glassd: no packets");
        }
        if let Some(r) = self.read.mean() {
            let _ = write!(out, " rd {r:.0}us");
        }
        if let Some(a) = self.age.mean() {
            let _ = write!(out, " age {a:.1}ms");
        }
        let mut sep = " |";
        for t in tail {
            let _ = write!(out, "{sep} {t}");
            sep = "";
        }
        *self = Self::default();
    }
}

/// Append the HUD line's quads (a panel, then one per non-space glyph) to `out`, top-left with a
/// margin, at the largest integer scale up to the console's whose line fits in the first
/// `avail_w` pixels of the row (the window width, or the space left of a PiP inset); cut to fit
/// at scale 1.
pub fn layout(text: &str, win: (u32, u32), avail_w: u32, out: &mut Vec<GlyphInst>) {
    let n = text.chars().count();
    let avail_w = avail_w.min(win.0);
    if n == 0 || avail_w == 0 || win.1 == 0 {
        return;
    }
    let fits = |s: u32| (n as u32 * GLYPH_PX + 8 + 16) * s <= avail_w;
    let s = (1..=scale_for(win.1)).rev().find(|&s| fits(s)).unwrap_or(1) as f32;
    let (g, pad, margin) = (GLYPH_PX as f32 * s, 4.0 * s, 8.0 * s);
    let max_cols = ((avail_w as f32 - 2.0 * (margin + pad)) / g).max(0.0) as usize;
    let cols = n.min(max_cols);
    out.push(GlyphInst {
        rect: [margin, margin, cols as f32 * g + 2.0 * pad, g + 2.0 * pad],
        color: [0.0, 0.0, 0.0, PANEL_ALPHA],
        glyph: SOLID,
        _pad: [0; 3],
    });
    for (i, c) in text.chars().take(cols).enumerate() {
        if c != ' ' {
            out.push(GlyphInst {
                rect: [margin + pad + i as f32 * g, margin + pad, g, g],
                color: [TEXT_RGB[0], TEXT_RGB[1], TEXT_RGB[2], 1.0],
                glyph: glyph_of(c),
                _pad: [0; 3],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ms: f32) -> FrameSample {
        FrameSample {
            frame_ms: Some(ms),
            acquire_ms: 1.0,
            draw_ms: 0.5,
            ..Default::default()
        }
    }

    #[test]
    fn hud_window_only_without_glassd() {
        let mut w = Window::default();
        for ms in [16.0, 18.0, 17.0] {
            w.push(&frame(ms));
        }
        let mut s = String::new();
        w.finish(0.05, &["mouse", "real"], &mut s);
        assert_eq!(s, "60fps 17.0/18.0ms acq 1.0 draw 0.50 | mouse real");
        // The window was reset: an empty one has no frame numbers.
        w.finish(0.25, &[], &mut s);
        assert_eq!(s, "0fps");
    }

    #[test]
    fn hud_glassd_hops_are_window_means() {
        let mut w = Window::default();
        let with = |pkt, age| FrameSample {
            read_us: Some(4.0),
            packet: pkt,
            age_ms: age,
            ..frame(16.0)
        };
        w.push(&with(Some((36.0, 2.0, 29.9)), Some(40.0)));
        w.push(&with(None, Some(56.0))); // no new packet: only age and read count
        w.push(&with(Some((38.0, 4.0, 30.1)), Some(42.0)));
        let mut s = String::new();
        w.finish(0.05, &["glass", "real"], &mut s);
        assert_eq!(
            s,
            "60fps 16.0/16.0ms acq 1.0 draw 0.50 | cam 30.0fps cap>pub 37.0 pub>rd 3.0 rd 4us \
             age 46.0ms | glass real"
        );
    }

    #[test]
    fn hud_connected_but_silent() {
        let mut w = Window::default();
        w.push(&FrameSample {
            read_us: Some(3.0),
            ..frame(16.0)
        });
        let mut s = String::new();
        w.finish(0.25, &[], &mut s);
        assert!(s.ends_with(" | glassd: no packets rd 3us"), "{s}");
    }

    #[test]
    fn hud_sits_top_left_and_shrinks_to_fit() {
        let text = "x".repeat(110);
        let mut q = Vec::new();
        layout(&text, (2560, 1600), 2560, &mut q); // console scale 3: 110·24 + 72 > 2560 → scale 2
        assert_eq!(q[0].glyph, SOLID);
        assert_eq!(q[0].rect[0..2], [16.0, 16.0]);
        assert_eq!(q[1].rect[2], 16.0, "glyphs at scale 2");
        assert_eq!(q.len(), 111);
        let right = q[0].rect[0] + q[0].rect[2];
        assert!(right <= 2560.0);

        q.clear();
        layout(&text, (400, 300), 400, &mut q); // too long even at scale 1: cut to fit
        let right = q[0].rect[0] + q[0].rect[2];
        assert!(right <= 400.0 - 8.0, "{right}");
        assert!(q.len() < 111);

        q.clear();
        layout(&text, (2560, 1600), 1900, &mut q); // left of a PiP inset
        let right = q[0].rect[0] + q[0].rect[2];
        assert!(right <= 1900.0 - 16.0, "{right}");
    }

    #[test]
    fn hud_appends_and_skips_empty() {
        let mut q = vec![GlyphInst::default()];
        layout("", (800, 600), 800, &mut q);
        assert_eq!(q.len(), 1, "empty text adds nothing");
        layout("a b", (800, 600), 800, &mut q);
        assert_eq!(
            q.len(),
            1 + 1 + 2,
            "kept the console quad; panel + 2 glyphs (space skipped)"
        );
    }
}
