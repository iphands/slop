//! Physical screen geometry. The window effect is only right if the renderer knows the visible
//! panel's real size: a wrong size makes the world "swim" as the head moves. The M2 Air's eDP
//! EDID is empty, so the size cannot come from the display.

use std::path::{Path, PathBuf};

use glam::Vec3;
use serde::Deserialize;

use crate::eye::{TurnGain, ZGain, check_turn_gain, check_z_gain, check_z_ref};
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

/// Webcam pose and field of view as glassd assumes them, for the world view's camera + FOV cone.
///
/// Read from the same `[camera]` keys as `glass-track` (`crates/glass-track/src/config.rs`), with
/// the same defaults: `hfov_deg` 70 (`config.rs:17`), offset `(0, height/2 + 6 mm, 0)` on the top
/// bezel (`frames.rs:30-43`; height = the file's `[screen] height_mm`, else 181.4 mm), tilt 0.
/// A second reader of one file by the standing decision; unifying the parsers is Plan 06's call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraGeom {
    /// Horizontal field of view (degrees).
    pub hfov_deg: f32,
    /// Optical centre in the screen frame (m).
    pub offset_m: Vec3,
    /// Rotation about screen X (rad); positive tips the optical axis down.
    pub tilt_rad: f32,
    /// `offset_mm` was given (glassd then sets `SCREEN_CAL`).
    pub configured: bool,
}

/// glass-track's `DEFAULT_HFOV_DEG`.
pub const DEFAULT_HFOV_DEG: f32 = 70.0;
/// glass-track's `DEFAULT_SCREEN_HEIGHT_MM` (used for the default offset only).
pub const DEFAULT_SCREEN_HEIGHT_MM: f32 = 181.4;
/// glass-track's `DEFAULT_BEZEL_MM`: camera centre above the panel's top edge.
pub const DEFAULT_BEZEL_MM: f32 = 6.0;

impl Default for CameraGeom {
    fn default() -> Self {
        Self::top_bezel(DEFAULT_SCREEN_HEIGHT_MM)
    }
}

impl CameraGeom {
    fn top_bezel(screen_height_mm: f32) -> Self {
        Self {
            hfov_deg: DEFAULT_HFOV_DEG,
            offset_m: Vec3::new(0.0, (screen_height_mm / 2.0 + DEFAULT_BEZEL_MM) * 1e-3, 0.0),
            tilt_rad: 0.0,
            configured: false,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct CamFile {
    camera: Option<CameraSection>,
    screen: Option<ScreenHeight>,
}

#[derive(Debug, Default, Deserialize)]
struct CameraSection {
    hfov_deg: Option<f32>,
    offset_mm: Option<[f32; 3]>,
    tilt_deg: Option<f32>,
}

#[derive(Debug, Default, Deserialize)]
struct ScreenHeight {
    height_mm: Option<f32>,
}

/// Parse the `[camera]` geometry of a glass.toml (absent keys → glassd's defaults).
pub fn parse_camera(text: &str) -> Result<CameraGeom, String> {
    let f: CamFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let height = f
        .screen
        .and_then(|s| s.height_mm)
        .unwrap_or(DEFAULT_SCREEN_HEIGHT_MM);
    let cam = f.camera.unwrap_or_default();
    let mut g = CameraGeom::top_bezel(height);
    if let Some([x, y, z]) = cam.offset_mm {
        g.offset_m = Vec3::new(x, y, z) * 1e-3;
        g.configured = true;
    }
    g.tilt_rad = cam.tilt_deg.unwrap_or(0.0).to_radians();
    g.hfov_deg = cam.hfov_deg.unwrap_or(DEFAULT_HFOV_DEG);
    if !(g.hfov_deg > 1.0 && g.hfov_deg < 179.0) {
        return Err(format!("[camera] hfov_deg {} out of range", g.hfov_deg));
    }
    Ok(g)
}

/// The camera geometry glassd would use: the first config file that exists (an explicit one
/// must), parsed with [`parse_camera`], else the defaults. Same lookup as `glass-track`'s
/// `TrackConfig::load`.
pub fn resolve_camera(explicit: Option<&Path>) -> Result<(CameraGeom, Option<PathBuf>), String> {
    for path in candidates(explicit) {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let g = parse_camera(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                return Ok((g, Some(path)));
            }
            Err(e) if explicit.is_some() => return Err(format!("{}: {e}", path.display())),
            Err(_) => {}
        }
    }
    Ok((CameraGeom::default(), None))
}

#[derive(Debug, Default, Deserialize)]
struct WinFile {
    window: Option<WindowSection>,
}

#[derive(Debug, Default, Deserialize)]
struct WindowSection {
    z_gain: Option<f32>,
    z_ref_mm: Option<f32>,
    turn_gain: Option<f32>,
    turn_pivot_mm: Option<[f32; 3]>,
}

/// `[window]`: how glass-window maps the tracked eye to the eye it renders from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewTuning {
    pub z: ZGain,
    pub turn: TurnGain,
}

/// Parse the `[window]` section (glass-window's own view tuning): `z_gain`, `z_ref_mm`,
/// `turn_gain`, `turn_pivot_mm`. Absent keys keep the defaults (gains 1 = the true window).
pub fn parse_view_tuning(text: &str) -> Result<ViewTuning, String> {
    let f: WinFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let w = f.window.unwrap_or_default();
    let mut z = ZGain::default();
    if let Some(g) = w.z_gain {
        z.gain = check_z_gain(g).map_err(|e| format!("[window] {e}"))?;
    }
    if let Some(mm) = w.z_ref_mm {
        z.z_ref = check_z_ref(mm * 1e-3).map_err(|e| format!("[window] {e}"))?;
    }
    let mut turn = TurnGain::default();
    if let Some(g) = w.turn_gain {
        turn.gain = check_turn_gain(g).map_err(|e| format!("[window] {e}"))?;
    }
    if let Some(mm) = w.turn_pivot_mm {
        // z is negative: the eyes are in front of the pivot and +Z points out of the back.
        if !(mm.iter().all(|v| v.abs() <= 300.0) && mm[2] < 0.0) {
            return Err(format!(
                "[window] turn_pivot_mm {mm:?}: expected [right, up, back] in mm, each within \
                 ±300, back < 0"
            ));
        }
        turn.pivot_to_eyes = Vec3::from(mm) / 1000.0;
    }
    Ok(ViewTuning { z, turn })
}

/// The `[window]` tuning from the first config file that exists (an explicit one must).
pub fn resolve_view_tuning(
    explicit: Option<&Path>,
) -> Result<(ViewTuning, Option<PathBuf>), String> {
    for path in candidates(explicit) {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let t = parse_view_tuning(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                return Ok((t, Some(path)));
            }
            Err(e) if explicit.is_some() => return Err(format!("{}: {e}", path.display())),
            Err(_) => {}
        }
    }
    Ok((ViewTuning::default(), None))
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
    fn config_camera_example_file_gives_glassd_defaults() {
        let g = parse_camera(include_str!("../../../glass.example.toml")).unwrap();
        assert!(!g.configured);
        assert_eq!(g.hfov_deg, 70.0);
        assert_eq!(g.tilt_rad, 0.0);
        // 181.4 / 2 + 6 = 96.7 mm above the panel centre.
        assert!((g.offset_m - Vec3::new(0.0, 0.0967, 0.0)).length() < 1e-6);
        assert_eq!(parse_camera("").unwrap(), CameraGeom::default());
    }

    #[test]
    fn config_camera_explicit_keys_and_range() {
        let g = parse_camera(
            "[camera]\ndevice = \"/dev/video1\"\nhfov_deg = 60\noffset_mm = [10, 100, -5]\n\
             tilt_deg = 5\nmirrored = true\n[screen]\nwidth_mm = 300.0\nheight_mm = 200.0\n",
        )
        .unwrap();
        assert!(g.configured);
        assert_eq!(g.hfov_deg, 60.0);
        assert!((g.offset_m - Vec3::new(0.010, 0.100, -0.005)).length() < 1e-6);
        assert!((g.tilt_rad - 5f32.to_radians()).abs() < 1e-6);
        // Screen height alone moves the default offset (as in glass-track) but is not "configured".
        let h = parse_camera("[screen]\nheight_mm = 200.0\n").unwrap();
        assert!(!h.configured);
        assert!((h.offset_m.y - 0.106).abs() < 1e-6);
        assert!(parse_camera("[camera]\nhfov_deg = 0.5\n").is_err());
        assert!(parse_camera("[camera]\nhfov_deg = 180\n").is_err());
    }

    #[test]
    fn config_camera_resolution() {
        let dir = std::env::temp_dir().join(format!("glass-window-cam-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("g.toml");
        std::fs::write(&f, "[camera]\ntilt_deg = -3\n").unwrap();
        let (g, from) = resolve_camera(Some(&f)).unwrap();
        assert_eq!(from, Some(f.clone()));
        assert!((g.tilt_rad + 3f32.to_radians()).abs() < 1e-6);
        assert!(resolve_camera(Some(&dir.join("missing.toml"))).is_err());
        std::fs::write(&f, "[camera]\nhfov_deg = 500\n").unwrap();
        assert!(
            resolve_camera(Some(&f)).is_err(),
            "a bad file is an error, not skipped"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn config_window_tuning() {
        let parse_z_gain = |t: &str| parse_view_tuning(t).map(|v| v.z);
        let ex = parse_view_tuning(include_str!("../../../glass.example.toml")).unwrap();
        assert_eq!(
            ex,
            ViewTuning::default(),
            "the example file keeps the true window"
        );
        assert_eq!(parse_view_tuning("").unwrap(), ViewTuning::default());
        let t = parse_view_tuning("[window]\nturn_gain = 0.3\nturn_pivot_mm = [1, 80, -100]\n")
            .unwrap()
            .turn;
        assert!((t.gain - 0.3).abs() < 1e-6);
        assert!((t.pivot_to_eyes - Vec3::new(0.001, 0.080, -0.100)).length() < 1e-6);
        for bad in [
            "turn_gain = 1.5",
            "turn_gain = -0.1",
            "turn_pivot_mm = [0, 70, 118]",
            "turn_pivot_mm = [0, 700, -118]",
        ] {
            assert!(
                parse_view_tuning(&format!("[window]\n{bad}\n")).is_err(),
                "{bad}"
            );
        }
        let z = parse_z_gain("[window]\nz_gain = 0.4\nz_ref_mm = 550\n").unwrap();
        assert!((z.gain - 0.4).abs() < 1e-6 && (z.z_ref - 0.55).abs() < 1e-6);
        assert!(parse_z_gain("[window]\nz_gain = -1\n").is_err());
        assert!(
            parse_z_gain("[window]\nz_ref_mm = 0.6\n").is_err(),
            "mm, not metres"
        );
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
