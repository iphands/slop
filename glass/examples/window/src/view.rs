//! Which view(s) glass-window shows: the real (window-effect) view, the world (debug) view, or
//! one of them in a picture-in-picture inset over the other. Keys: `1` real, `2` world, `P` PiP
//! on/off (on = real main, world inset), `Tab` swap main ↔ inset while PiP is on.

/// One of the two things glass-window can draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    /// The head-coupled window into the room (the product).
    Real,
    /// Third-person debug view: dummy user + laptop where the tracker thinks they are.
    World,
}

impl ViewKind {
    pub fn other(self) -> Self {
        match self {
            ViewKind::Real => ViewKind::World,
            ViewKind::World => ViewKind::Real,
        }
    }
}

/// What is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// One view fills the window.
    Full(ViewKind),
    /// `main` fills the window; the other view sits in the inset ([`inset_rect`]).
    Pip { main: ViewKind },
}

/// A key that changes the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKey {
    /// `1`: real view fullscreen.
    Real,
    /// `2`: world view fullscreen.
    World,
    /// `P`: PiP on (real main) / off (the main view stays, fullscreen).
    Pip,
    /// `Tab`: swap main and inset; no-op outside PiP.
    Swap,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::Full(ViewKind::Real)
    }
}

impl Layout {
    pub fn on_key(self, key: ViewKey) -> Self {
        match (key, self) {
            (ViewKey::Real, _) => Layout::Full(ViewKind::Real),
            (ViewKey::World, _) => Layout::Full(ViewKind::World),
            (ViewKey::Pip, Layout::Full(_)) => Layout::Pip {
                main: ViewKind::Real,
            },
            (ViewKey::Pip, Layout::Pip { main }) => Layout::Full(main),
            (ViewKey::Swap, Layout::Pip { main }) => Layout::Pip { main: main.other() },
            (ViewKey::Swap, full @ Layout::Full(_)) => full,
        }
    }

    /// The view filling the window.
    pub fn main(self) -> ViewKind {
        match self {
            Layout::Full(v) | Layout::Pip { main: v } => v,
        }
    }

    /// The view in the inset, if PiP is on.
    pub fn inset(self) -> Option<ViewKind> {
        match self {
            Layout::Full(_) => None,
            Layout::Pip { main } => Some(main.other()),
        }
    }

    /// Whether `view` is drawn at all.
    pub fn shows(self, view: ViewKind) -> bool {
        self.main() == view || self.inset() == Some(view)
    }

    /// Short name for the title HUD and logs (also the `--view` spelling).
    pub fn label(self) -> &'static str {
        match self {
            Layout::Full(ViewKind::Real) => "real",
            Layout::Full(ViewKind::World) => "world",
            Layout::Pip {
                main: ViewKind::Real,
            } => "pip",
            Layout::Pip {
                main: ViewKind::World,
            } => "pip-swapped",
        }
    }

    /// Parse a `--view` value: `real`, `world`, `pip` (real main) or `pip-swapped` (world main).
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "real" => Ok(Layout::Full(ViewKind::Real)),
            "world" => Ok(Layout::Full(ViewKind::World)),
            "pip" => Ok(Layout::Pip {
                main: ViewKind::Real,
            }),
            "pip-swapped" => Ok(Layout::Pip {
                main: ViewKind::World,
            }),
            _ => Err(format!(
                "--view must be real, world, pip or pip-swapped, got {s:?}"
            )),
        }
    }
}

/// Inset width as a fraction of the window width.
pub const INSET_FRAC: f32 = 0.25;
/// Gap between the inset's border and the window's top/right edges (px).
pub const INSET_MARGIN_PX: u32 = 16;
/// Border drawn around the inset (px).
pub const INSET_BORDER_PX: u32 = 2;

/// A pixel rectangle, origin top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn full(size: (u32, u32)) -> Self {
        Self {
            x: 0,
            y: 0,
            w: size.0.max(1),
            h: size.1.max(1),
        }
    }
}

/// The PiP inset for a window of `size` px: top-right, [`INSET_FRAC`] of the width, the window's
/// aspect (the inset is a scaled copy of a full-window view). Returns `(content, border)`; the
/// border rect is [`INSET_BORDER_PX`] larger on every side. Never empty, never off-window.
pub fn inset_rect(size: (u32, u32)) -> (Rect, Rect) {
    let (ww, wh) = (size.0.max(1), size.1.max(1));
    let w = ((ww as f32 * INSET_FRAC).round() as u32).clamp(1, ww);
    let h = ((w as f64 * wh as f64 / ww as f64).round() as u32).clamp(1, wh);
    let b = INSET_BORDER_PX;
    let x = ww.saturating_sub(INSET_MARGIN_PX + b + w);
    let y = (INSET_MARGIN_PX + b).min(wh - h);
    let content = Rect { x, y, w, h };
    let bx = x.saturating_sub(b);
    let by = y.saturating_sub(b);
    let border = Rect {
        x: bx,
        y: by,
        w: (x + w + b).min(ww) - bx,
        h: (y + h + b).min(wh) - by,
    };
    (content, border)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(keys: &[ViewKey]) -> Vec<&'static str> {
        let mut l = Layout::default();
        keys.iter()
            .map(|&k| {
                l = l.on_key(k);
                l.label()
            })
            .collect()
    }

    #[test]
    fn view_key_sequences() {
        use ViewKey::*;
        assert_eq!(Layout::default().label(), "real");
        assert_eq!(
            run(&[World, Pip, Swap, Swap, Pip]),
            ["world", "pip", "pip-swapped", "pip", "real"]
        );
        // P from the world view still starts PiP with the real view main (user spec).
        assert_eq!(run(&[World, Pip]), ["world", "pip"]);
        // P off keeps whatever is main, fullscreen.
        assert_eq!(run(&[Pip, Swap, Pip]), ["pip", "pip-swapped", "world"]);
        // Tab outside PiP does nothing; 1/2 always leave PiP.
        assert_eq!(run(&[Swap, World, Swap]), ["real", "world", "world"]);
        assert_eq!(run(&[Pip, Real]), ["pip", "real"]);
        assert_eq!(run(&[Pip, World]), ["pip", "world"]);
    }

    #[test]
    fn view_main_inset_shows() {
        let p = Layout::Pip {
            main: ViewKind::World,
        };
        assert_eq!(p.main(), ViewKind::World);
        assert_eq!(p.inset(), Some(ViewKind::Real));
        assert!(p.shows(ViewKind::Real) && p.shows(ViewKind::World));
        let f = Layout::Full(ViewKind::Real);
        assert_eq!(f.inset(), None);
        assert!(!f.shows(ViewKind::World));
    }

    #[test]
    fn view_parse_roundtrips_labels() {
        for s in ["real", "world", "pip", "pip-swapped"] {
            assert_eq!(Layout::parse(s).unwrap().label(), s);
        }
        assert!(Layout::parse("debug").is_err());
    }

    #[test]
    fn view_inset_rect_top_right_quarter() {
        // M2 Air fullscreen surface (wgpu.md: 2559x1599).
        let (c, b) = inset_rect((2559, 1599));
        assert_eq!(
            c,
            Rect {
                x: 2559 - 16 - 2 - 640,
                y: 18,
                w: 640,
                h: 400
            }
        );
        assert_eq!(
            b,
            Rect {
                x: c.x - 2,
                y: 16,
                w: 644,
                h: 404
            }
        );
        assert_eq!(b.x + b.w + 16, 2559, "16 px margin to the right edge");
        let (c, _) = inset_rect((1280, 800));
        assert_eq!((c.w, c.h, c.x, c.y), (320, 200, 1280 - 18 - 320, 18));
    }

    #[test]
    fn view_inset_rect_never_empty_or_off_window() {
        for size in [(0, 0), (1, 1), (10, 5), (40, 300), (300, 40)] {
            let (c, b) = inset_rect(size);
            let (ww, wh) = (size.0.max(1), size.1.max(1));
            assert!(c.w >= 1 && c.h >= 1, "{size:?}");
            assert!(c.x + c.w <= ww && c.y + c.h <= wh, "{size:?} {c:?}");
            assert!(b.x + b.w <= ww && b.y + b.h <= wh, "{size:?} {b:?}");
        }
    }
}
