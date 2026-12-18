//! The on-screen console (Plan 10): a few fading lines in the lower-right corner that echo what a
//! key just changed, plus a key-help block toggled with `H`. Pure layout: it turns text into
//! pixel-space quads for `overlay.rs`, which draws them with an 8x8 bitmap font.

use std::collections::VecDeque;

use bytemuck::{Pod, Zeroable};

/// Font cell size in font pixels (font8x8).
pub const GLYPH_PX: u32 = 8;
/// Line pitch in font pixels (2 px of leading).
pub const LINE_PX: u32 = 10;
/// Message lines kept; older ones drop off the top.
pub const MAX_LINES: usize = 6;
/// A message stays fully visible this long (s), then fades out over [`FADE_S`].
pub const HOLD_S: f64 = 4.0;
pub const FADE_S: f64 = 1.0;
/// Longer messages are cut to this many columns.
pub const MAX_COLS: usize = 60;
/// Width of the key column in the help block.
const KEY_COL: usize = 7;
/// `GlyphInst::glyph` of the translucent background panel.
pub const SOLID: u32 = u32::MAX;
/// Opacity of the background panel at full strength.
pub const PANEL_ALPHA: f32 = 0.72;

const MSG_RGB: [f32; 3] = [1.0, 1.0, 1.0];
const HEAD_RGB: [f32; 3] = [0.45, 0.85, 1.0];
const KEY_RGB: [f32; 3] = [1.0, 0.85, 0.3];
const DESC_RGB: [f32; 3] = [0.82, 0.84, 0.88];

/// Every key glass-window handles, in help order. The one source for the `H` block; `main.rs`
/// lists the keys it matches in `HANDLED_KEYS` and a test keeps the two in step.
pub const KEYS: &[(&str, &str)] = &[
    ("M", "eye source: tracker <-> mouse"),
    ("R", "recenter (and set the z gain ref)"),
    ("[ ]", "z gain -/+ 0.1 (1 = true window)"),
    ("1 2", "real view / world view"),
    ("P", "picture-in-picture on/off"),
    ("Tab", "swap PiP main and inset"),
    ("C", "webcam FOV cone (world view)"),
    ("F", "fullscreen on/off"),
    ("H", "this help"),
    ("Esc", "quit"),
    ("mouse", "eye x/y (mouse source)"),
    ("wheel", "eye distance (mouse source)"),
];

const HELP_HEAD: &str = "keys  (H to close)";

/// One quad, in surface pixels (origin top-left, +y down).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable, PartialEq)]
pub struct GlyphInst {
    /// x, y, w, h.
    pub rect: [f32; 4],
    /// Straight (non-premultiplied) RGBA.
    pub color: [f32; 4],
    /// ASCII code (0x20..0x7F) into the font atlas, or [`SOLID`].
    pub glyph: u32,
    pub _pad: [u32; 3],
}

/// Integer font scale for a window `h` pixels tall: ~24 px text on the M2's 1600-px panel.
pub fn scale_for(h: u32) -> u32 {
    ((h as f32 / 540.0).round() as u32).clamp(1, 4)
}

/// The atlas index for `c`: printable ASCII as is, anything else `?`.
pub fn glyph_of(c: char) -> u32 {
    match c {
        ' '..='~' => c as u32,
        _ => '?' as u32,
    }
}

/// Message opacity at `age` seconds.
fn alpha_at(age: f64) -> f32 {
    if age < HOLD_S {
        1.0
    } else if age < HOLD_S + FADE_S {
        (1.0 - (age - HOLD_S) / FADE_S) as f32
    } else {
        0.0
    }
}

#[derive(Debug, Default)]
pub struct Console {
    /// (text, time posted in s).
    lines: VecDeque<(String, f64)>,
    help: bool,
    /// Topic of the newest line, if it came from [`Console::post`].
    last_topic: Option<&'static str>,
}

/// A row to draw: an optional key column, then text.
#[derive(Clone, Copy)]
struct Row<'a> {
    key: Option<&'a str>,
    text: &'a str,
    rgb: [f32; 3],
    alpha: f32,
}

impl Row<'_> {
    fn cols(&self) -> usize {
        let text = self.text.chars().count();
        (self.key.map_or(0, |_| KEY_COL) + text).min(MAX_COLS)
    }
}

impl Console {
    pub fn new() -> Self {
        Self::default()
    }

    /// Post a line at time `now` (s).
    pub fn push(&mut self, now: f64, msg: impl Into<String>) {
        if self.lines.len() == MAX_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back((msg.into(), now));
        self.last_topic = None;
    }

    /// Post a line about `topic`. If the newest line is about the same topic it is replaced (and
    /// its timer restarted), so pressing `]` five times leaves one up-to-date z-gain line.
    pub fn post(&mut self, now: f64, topic: &'static str, msg: impl Into<String>) {
        match self.lines.back_mut() {
            Some(last) if self.last_topic == Some(topic) => *last = (msg.into(), now),
            _ => {
                self.push(now, msg);
                self.last_topic = Some(topic);
            }
        }
    }

    pub fn help(&self) -> bool {
        self.help
    }

    pub fn set_help(&mut self, on: bool) {
        self.help = on;
    }

    /// Flip the key help; returns the new state.
    pub fn toggle_help(&mut self) -> bool {
        self.help = !self.help;
        self.help
    }

    /// Nothing to draw at `now`: no help and every message has faded.
    pub fn is_idle(&self, now: f64) -> bool {
        !self.help && self.lines.iter().all(|(_, t)| alpha_at(now - t) <= 0.0)
    }

    /// The text currently held (oldest first), for tests and logs.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(|(s, _)| s.as_str())
    }

    /// Clear `out` and fill it with this frame's quads for a `win` (px) surface: one panel, then
    /// one quad per visible non-space glyph. Help rows first, newest message last (bottom).
    /// Drops faded messages. Allocates only if `out` has to grow.
    pub fn layout(&mut self, now: f64, win: (u32, u32), out: &mut Vec<GlyphInst>) {
        out.clear();
        while self
            .lines
            .front()
            .is_some_and(|(_, t)| alpha_at(now - t) <= 0.0)
        {
            self.lines.pop_front();
        }
        let help_rows = self.help.then(|| {
            std::iter::once(Row {
                key: None,
                text: HELP_HEAD,
                rgb: HEAD_RGB,
                alpha: 1.0,
            })
            .chain(KEYS.iter().map(|&(k, d)| Row {
                key: Some(k),
                text: d,
                rgb: DESC_RGB,
                alpha: 1.0,
            }))
        });
        let msg_rows = self.lines.iter().map(|(s, t)| Row {
            key: None,
            text: s,
            rgb: MSG_RGB,
            alpha: alpha_at(now - t),
        });
        let rows = || {
            help_rows
                .clone()
                .into_iter()
                .flatten()
                .chain(msg_rows.clone())
        };
        let n_rows = rows().count();
        if n_rows == 0 {
            return;
        }
        let cols = rows().map(|r| r.cols()).max().unwrap_or(0);
        let panel_alpha = rows().map(|r| r.alpha).fold(0.0, f32::max);

        let s = scale_for(win.1) as f32;
        let (g, line, pad, margin) = (GLYPH_PX as f32 * s, LINE_PX as f32 * s, 4.0 * s, 8.0 * s);
        let (pw, ph) = (
            cols as f32 * g + 2.0 * pad,
            n_rows as f32 * line - (LINE_PX - GLYPH_PX) as f32 * s + 2.0 * pad,
        );
        let x0 = (win.0 as f32 - margin - pw).max(0.0);
        let y0 = (win.1 as f32 - margin - ph).max(0.0);
        out.push(GlyphInst {
            rect: [x0, y0, pw, ph],
            color: [0.0, 0.0, 0.0, PANEL_ALPHA * panel_alpha],
            glyph: SOLID,
            _pad: [0; 3],
        });
        for (i, row) in rows().enumerate() {
            let y = y0 + pad + i as f32 * line;
            let mut col = 0usize;
            let mut put = |text: &str, rgb: [f32; 3], col: &mut usize| {
                for c in text.chars() {
                    if *col >= MAX_COLS {
                        return;
                    }
                    if c != ' ' {
                        out.push(GlyphInst {
                            rect: [x0 + pad + *col as f32 * g, y, g, g],
                            color: [rgb[0], rgb[1], rgb[2], row.alpha],
                            glyph: glyph_of(c),
                            _pad: [0; 3],
                        });
                    }
                    *col += 1;
                }
            };
            if let Some(k) = row.key {
                put(k, KEY_RGB, &mut col);
                col = KEY_COL;
            }
            put(row.text, row.rgb, &mut col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: (u32, u32) = (2560, 1600);

    fn quads(c: &mut Console, now: f64) -> Vec<GlyphInst> {
        let mut v = Vec::new();
        c.layout(now, WIN, &mut v);
        v
    }

    #[test]
    fn console_same_topic_replaces_the_newest_line() {
        let mut c = Console::new();
        c.post(0.0, "z", "z gain 0.9");
        c.post(1.0, "z", "z gain 0.8");
        assert_eq!(c.lines().collect::<Vec<_>>(), ["z gain 0.8"]);
        assert!(!c.is_idle(1.0 + HOLD_S), "the timer restarted at t = 1");
        c.post(2.0, "view", "view: pip");
        c.post(3.0, "z", "z gain 0.7");
        assert_eq!(
            c.lines().collect::<Vec<_>>(),
            ["z gain 0.8", "view: pip", "z gain 0.7"],
            "only the newest line is replaced"
        );
        c.push(4.0, "plain");
        c.post(5.0, "z", "z gain 0.6");
        assert_eq!(c.lines().count(), 5, "a plain push breaks the run");
    }

    #[test]
    fn console_empty_draws_nothing() {
        let mut c = Console::new();
        assert!(c.is_idle(0.0));
        assert!(quads(&mut c, 0.0).is_empty());
    }

    #[test]
    fn console_fades_then_drops() {
        let mut c = Console::new();
        c.push(10.0, "z gain 0.4");
        let q = quads(&mut c, 10.0);
        assert_eq!(q[0].glyph, SOLID);
        assert_eq!(
            q.len(),
            1 + "zgain0.4".len(),
            "one quad per non-space glyph + panel"
        );
        assert!(q[1..].iter().all(|g| g.color[3] == 1.0));
        let mid = quads(&mut c, 10.0 + HOLD_S + FADE_S / 2.0);
        assert!((mid[1].color[3] - 0.5).abs() < 1e-4, "{}", mid[1].color[3]);
        assert!(!c.is_idle(10.0 + HOLD_S + 0.9 * FADE_S));
        assert!(c.is_idle(10.0 + HOLD_S + FADE_S));
        assert!(quads(&mut c, 10.0 + HOLD_S + FADE_S + 0.01).is_empty());
        assert_eq!(c.lines().count(), 0, "faded lines are dropped");
    }

    #[test]
    fn console_ring_keeps_newest_at_bottom() {
        let mut c = Console::new();
        for i in 0..MAX_LINES + 3 {
            c.push(0.0, format!("line {i}"));
        }
        assert_eq!(c.lines().count(), MAX_LINES);
        assert_eq!(c.lines().next(), Some("line 3"));
        let q = quads(&mut c, 0.0);
        // The last quad is the newest line's last glyph, on the bottom row.
        let bottom = q.iter().map(|g| g.rect[1]).fold(0.0, f32::max);
        assert_eq!(q.last().unwrap().rect[1], bottom);
        assert_eq!(q.last().unwrap().glyph, '8' as u32);
    }

    #[test]
    fn console_sits_in_the_lower_right_inside_the_window() {
        let mut c = Console::new();
        c.push(0.0, "x");
        c.set_help(true);
        for win in [WIN, (1280, 800), (300, 200)] {
            let mut q = Vec::new();
            c.layout(0.0, win, &mut q);
            let p = q[0].rect;
            let s = scale_for(win.1) as f32;
            assert!(p[0] >= 0.0 && p[1] >= 0.0, "{win:?} {p:?}");
            if p[2] < win.0 as f32 - 8.0 * s {
                assert!(
                    (p[0] + p[2] - (win.0 as f32 - 8.0 * s)).abs() < 1e-3,
                    "right margin"
                );
            }
            if p[3] < win.1 as f32 - 8.0 * s {
                assert!(
                    (p[1] + p[3] - (win.1 as f32 - 8.0 * s)).abs() < 1e-3,
                    "bottom margin"
                );
            }
            for g in &q[1..] {
                assert!(
                    g.rect[0] >= p[0] && g.rect[1] >= p[1],
                    "glyph inside the panel"
                );
                assert!(g.rect[1] + g.rect[3] <= p[1] + p[3] + 1e-3);
            }
        }
    }

    #[test]
    fn console_help_adds_a_row_per_key() {
        let mut c = Console::new();
        assert!(c.toggle_help());
        assert!(!c.is_idle(1e9), "help never fades");
        let q = quads(&mut c, 0.0);
        let rows = {
            let mut ys: Vec<_> = q[1..].iter().map(|g| g.rect[1] as i32).collect();
            ys.dedup();
            ys.len()
        };
        assert_eq!(rows, 1 + KEYS.len(), "heading + one row per key");
        assert!(!c.toggle_help());
        assert!(quads(&mut c, 0.0).is_empty());
    }

    #[test]
    fn console_glyphs_scale_and_fallback() {
        assert_eq!(scale_for(1600), 3);
        assert_eq!(scale_for(800), 1);
        assert_eq!(scale_for(100), 1);
        assert_eq!(scale_for(10_000), 4);
        assert_eq!(glyph_of('a'), 0x61);
        assert_eq!(glyph_of('é'), '?' as u32);
        assert_eq!(glyph_of('\t'), '?' as u32);
        let mut c = Console::new();
        c.push(0.0, "x".repeat(MAX_COLS + 20));
        assert_eq!(quads(&mut c, 0.0).len(), 1 + MAX_COLS, "cut at MAX_COLS");
    }
}
