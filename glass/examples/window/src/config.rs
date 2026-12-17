//! Physical screen geometry. The window effect is only right if the renderer knows the visible
//! panel's real size: a wrong size makes the world "swim" as the head moves. The M2 Air's eDP
//! EDID is empty, so the size cannot come from the display.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::offaxis::Screen;

/// Spec-derived default for the M2 Air 13.6" panel: 2560x1600 px at 224 ppi = 290.3 x 181.4 mm.
/// Not ruler-measured; used (with a warning) when nothing is configured.
pub const UNCALIBRATED_MM: (f32, f32) = (290.3, 181.4);

#[derive(Debug, Deserialize)]
struct File {
    screen: Option<ScreenSection>,
}

#[derive(Debug, Deserialize)]
struct ScreenSection {
    width_mm: f32,
    height_mm: f32,
}

/// Where the screen size came from.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Cli,
    File(PathBuf),
    Uncalibrated,
}

/// Parse the `[screen]` section of a glass.toml. `Ok(None)` if the section is absent.
pub fn parse_screen_mm(text: &str) -> Result<Option<(f32, f32)>, String> {
    let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
    match f.screen {
        None => Ok(None),
        Some(s) if s.width_mm > 10.0 && s.height_mm > 10.0 => Ok(Some((s.width_mm, s.height_mm))),
        Some(s) => Err(format!(
            "implausible [screen] size {} x {} mm",
            s.width_mm, s.height_mm
        )),
    }
}

/// Config files in priority order: `--config`, `./glass.toml`, `$XDG_CONFIG_HOME/glass/glass.toml`
/// (or `~/.config/glass/glass.toml`).
pub fn candidates(explicit: Option<&Path>) -> Vec<PathBuf> {
    if let Some(p) = explicit {
        return vec![p.to_path_buf()];
    }
    let mut v = vec![PathBuf::from("glass.toml")];
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    if let Some(x) = xdg {
        v.push(x.join("glass/glass.toml"));
    }
    v
}

/// Resolve the screen size in millimetres: CLI beats file beats the uncalibrated default.
/// An explicit `--config` that is missing or invalid is an error; the implicit ones are skipped.
pub fn resolve_mm(
    cli_mm: Option<(f32, f32)>,
    explicit: Option<&Path>,
) -> Result<((f32, f32), Origin), String> {
    if let Some(mm) = cli_mm {
        return Ok((mm, Origin::Cli));
    }
    for path in candidates(explicit) {
        match std::fs::read_to_string(&path) {
            Ok(text) => match parse_screen_mm(&text) {
                Ok(Some(mm)) => return Ok((mm, Origin::File(path))),
                Ok(None) if explicit.is_some() => {
                    return Err(format!("{}: no [screen] section", path.display()));
                }
                Ok(None) => {}
                Err(e) => return Err(format!("{}: {e}", path.display())),
            },
            Err(e) if explicit.is_some() => return Err(format!("{}: {e}", path.display())),
            Err(_) => {}
        }
    }
    Ok((UNCALIBRATED_MM, Origin::Uncalibrated))
}

/// The part of the screen this window covers, in metres. Fullscreen ≈ the whole panel; a window
/// is `window px × (panel mm / monitor px)`, assumed centred (Wayland clients cannot read their
/// own position).
pub fn window_screen(
    panel_mm: (f32, f32),
    monitor_px: (u32, u32),
    window_px: (u32, u32),
) -> Screen {
    let sx = window_px.0 as f32 / monitor_px.0.max(1) as f32;
    let sy = window_px.1 as f32 / monitor_px.1.max(1) as f32;
    Screen {
        w_m: panel_mm.0 * 1e-3 * sx,
        h_m: panel_mm.1 * 1e-3 * sy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// glass.example.toml also carries glass-track's `[camera]` / `[filter]` sections.
    #[test]
    fn config_example_file_parses_alongside_tracking_sections() {
        let s = include_str!("../../../glass.example.toml");
        assert_eq!(parse_screen_mm(s), Ok(Some((290.3, 181.4))));
    }

    #[test]
    fn config_parses_screen_section() {
        let t = "# comment\n[screen]\nwidth_mm = 290.3\nheight_mm = 181.4\n";
        assert_eq!(parse_screen_mm(t), Ok(Some((290.3, 181.4))));
        assert_eq!(parse_screen_mm("[other]\nx = 1\n"), Ok(None));
        assert!(
            parse_screen_mm("[screen]\nwidth_mm = 0.3\nheight_mm = 0.2\n").is_err(),
            "metres, not mm"
        );
        assert!(
            parse_screen_mm("[screen]\nwidth_mm = 290\n").is_err(),
            "missing height"
        );
    }

    #[test]
    fn config_resolution_order() {
        let dir = std::env::temp_dir().join(format!("glass-window-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("g.toml");
        std::fs::write(&f, "[screen]\nwidth_mm = 300\nheight_mm = 200\n").unwrap();
        assert_eq!(
            resolve_mm(Some((1.0, 2.0)), Some(&f)).unwrap(),
            ((1.0, 2.0), Origin::Cli)
        );
        assert_eq!(
            resolve_mm(None, Some(&f)).unwrap(),
            ((300.0, 200.0), Origin::File(f.clone()))
        );
        assert!(resolve_mm(None, Some(&dir.join("missing.toml"))).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn config_window_fraction_of_panel() {
        let full = window_screen((290.3, 181.4), (2560, 1600), (2560, 1600));
        assert!((full.w_m - 0.2903).abs() < 1e-6 && (full.h_m - 0.1814).abs() < 1e-6);
        let half = window_screen((290.3, 181.4), (2560, 1600), (1280, 800));
        assert!((half.w_m - 0.14515).abs() < 1e-6 && (half.h_m - 0.0907).abs() < 1e-6);
    }
}
