//! The tracking keys of `glass.toml`: `[camera] hfov_deg / offset_mm / tilt_deg`,
//! `[screen] height_mm` (for the default camera offset), `[filter]` and `[viewpoint]` (the
//! corrections every client inherits). Unknown sections and keys
//! are ignored — the same file carries `glass-window`'s settings, which it parses itself
//! (`examples/window/src/config.rs`). Two small parsers of one file format; a shared config crate
//! is left to the Calibration plan.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use nalgebra::Vector3;
use serde::Deserialize;

use crate::filter::OneEuroParams;
use crate::frames::Mount;
use crate::tuning::ViewTuning;

/// Horizontal field of view used until a calibration exists (README *Configuration*).
pub const DEFAULT_HFOV_DEG: f64 = 70.0;
/// Visible height of the M2 Air 13.6" panel from its spec (`glass-window` uses the same).
pub const DEFAULT_SCREEN_HEIGHT_MM: f64 = 181.4;

/// The user's pick (Plan 15): long enough to restart a client without waiting for the camera.
pub const DEFAULT_IDLE_CLOSE: Duration = Duration::from_secs(30);

/// Seconds without a client until the camera closes: 0 = at once.
pub fn idle_close(seconds: f64) -> Result<Duration> {
    Duration::try_from_secs_f64(seconds).with_context(|| format!("{seconds} is no time span"))
}

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    camera: Camera,
    #[serde(default)]
    screen: Screen,
    #[serde(default)]
    filter: Filter,
    #[serde(default)]
    viewpoint: Viewpoint,
    /// Only to notice the keys that moved to `[viewpoint]` (Plan 14).
    #[serde(default)]
    window: toml::Table,
}

#[derive(Debug, Default, Deserialize)]
struct Viewpoint {
    turn_gain: Option<f64>,
    turn_pivot_mm: Option<[f64; 3]>,
    z_gain: Option<f64>,
    z_ref_mm: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct Camera {
    hfov_deg: Option<f64>,
    offset_mm: Option<[f64; 3]>,
    tilt_deg: Option<f64>,
    mirrored: Option<bool>,
    idle_close_s: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct Screen {
    height_mm: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct Filter {
    min_cutoff: Option<f64>,
    beta: Option<f64>,
    d_cutoff: Option<f64>,
}

/// Resolved tracking configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackConfig {
    pub hfov_deg: f64,
    pub mount: Mount,
    /// `[camera] offset_mm` was given: the camera→screen transform is configured, not assumed
    /// (sets the packet's `SCREEN_CAL` flag).
    pub mount_configured: bool,
    /// `[camera] mirrored`: the camera delivers horizontally mirrored frames. `None` = not set
    /// (glassd then uses false).
    pub mirrored: Option<bool>,
    /// `[camera] idle_close_s`: close the camera after this long without a client.
    pub idle_close: Duration,
    pub filter: OneEuroParams,
    /// `[viewpoint]`: the corrections applied to the eye for every client.
    pub tuning: ViewTuning,
}

impl Default for TrackConfig {
    fn default() -> Self {
        Self {
            hfov_deg: DEFAULT_HFOV_DEG,
            mount: Mount::top_bezel(DEFAULT_SCREEN_HEIGHT_MM),
            mount_configured: false,
            mirrored: None,
            idle_close: DEFAULT_IDLE_CLOSE,
            filter: OneEuroParams::default(),
            tuning: ViewTuning::default(),
        }
    }
}

/// Config files in priority order: `--config`, `./glass.toml`, `$XDG_CONFIG_HOME/glass/glass.toml`
/// (or `~/.config/glass/glass.toml`) — the same lookup as `glass-window`.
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

impl TrackConfig {
    /// The first config file that exists (an explicit one must), or the defaults. A file that
    /// exists but does not parse is an error, never silently skipped.
    pub fn load(explicit: Option<&Path>) -> Result<(Self, Option<PathBuf>)> {
        for path in candidates(explicit) {
            match std::fs::read_to_string(&path) {
                Ok(s) => {
                    let c = Self::from_toml(&s).with_context(|| format!("{}", path.display()))?;
                    return Ok((c, Some(path)));
                }
                Err(e) if explicit.is_none() && e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
            }
        }
        Ok((Self::default(), None))
    }

    pub fn from_toml(s: &str) -> Result<Self> {
        let f: File = toml::from_str(s).context("parse glass.toml")?;
        let d = OneEuroParams::default();
        for k in ["turn_gain", "turn_pivot_mm", "z_gain", "z_ref_mm"] {
            if f.window.contains_key(k) {
                tracing::warn!("[window] {k} is ignored: it moved to the [viewpoint] section");
            }
        }
        let t = ViewTuning::default();
        let height = f.screen.height_mm.unwrap_or(DEFAULT_SCREEN_HEIGHT_MM);
        let mut mount = match f.camera.offset_mm {
            Some([x, y, z]) => Mount {
                offset: Vector3::new(x, y, z) / 1000.0,
                tilt: 0.0,
            },
            None => Mount::top_bezel(height),
        };
        mount.tilt = f.camera.tilt_deg.unwrap_or(0.0).to_radians();
        let c = Self {
            hfov_deg: f.camera.hfov_deg.unwrap_or(DEFAULT_HFOV_DEG),
            mount,
            mount_configured: f.camera.offset_mm.is_some(),
            mirrored: f.camera.mirrored,
            idle_close: match f.camera.idle_close_s {
                Some(s) => idle_close(s).context("[camera] idle_close_s")?,
                None => DEFAULT_IDLE_CLOSE,
            },
            filter: OneEuroParams {
                min_cutoff: f.filter.min_cutoff.unwrap_or(d.min_cutoff),
                beta: f.filter.beta.unwrap_or(d.beta),
                d_cutoff: f.filter.d_cutoff.unwrap_or(d.d_cutoff),
            },
            tuning: ViewTuning {
                turn_gain: f.viewpoint.turn_gain.unwrap_or(t.turn_gain),
                pivot_to_eyes: f
                    .viewpoint
                    .turn_pivot_mm
                    .map_or(t.pivot_to_eyes, |mm| Vector3::from(mm) / 1000.0),
                z_gain: f.viewpoint.z_gain.unwrap_or(t.z_gain),
                z_ref: f.viewpoint.z_ref_mm.map_or(t.z_ref, |mm| mm / 1000.0),
            },
        };
        c.tuning.check().context("[viewpoint]")?;
        anyhow::ensure!(
            c.hfov_deg > 1.0 && c.hfov_deg < 179.0,
            "[camera] hfov_deg {} out of range",
            c.hfov_deg
        );
        anyhow::ensure!(
            c.filter.min_cutoff > 0.0 && c.filter.d_cutoff > 0.0 && c.filter.beta >= 0.0,
            "[filter] needs min_cutoff > 0, d_cutoff > 0, beta >= 0"
        );
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_example_file_gives_the_defaults() {
        let s = include_str!("../../../glass.example.toml");
        let c = TrackConfig::from_toml(s).unwrap();
        assert!(!c.mount_configured);
        assert_eq!(c.mirrored, None);
        assert_eq!(c.hfov_deg, DEFAULT_HFOV_DEG);
        assert_eq!(c.filter, OneEuroParams::default());
        assert_eq!(c.tuning, ViewTuning::default());
        assert!((c.mount.offset.y - (181.4 / 2.0 + 6.0) / 1000.0).abs() < 1e-12);
    }

    #[test]
    fn config_explicit_camera_and_filter_keys() {
        let c = TrackConfig::from_toml(
            "[camera]\ndevice = \"/dev/video1\"\nhfov_deg = 60\noffset_mm = [10, 100, -5]\ntilt_deg = 5\nmirrored = true\nidle_close_s = 2.5\n\
             [screen]\nwidth_mm = 300.0\nheight_mm = 200.0\n[filter]\nbeta = 10\n[output]\nsocket = \"auto\"\n",
        )
        .unwrap();
        assert!(c.mount_configured);
        assert_eq!(c.mirrored, Some(true));
        assert_eq!(c.idle_close, Duration::from_millis(2500));
        for bad in ["-1", "nan", "inf"] {
            let s = format!("[camera]\nidle_close_s = {bad}");
            assert!(TrackConfig::from_toml(&s).is_err(), "{bad}");
        }
        assert_eq!(c.hfov_deg, 60.0);
        assert!((c.mount.offset - Vector3::new(0.010, 0.100, -0.005)).norm() < 1e-12);
        assert!((c.mount.tilt - 5f64.to_radians()).abs() < 1e-12);
        assert_eq!(c.filter.beta, 10.0);
        assert_eq!(c.filter.min_cutoff, OneEuroParams::default().min_cutoff);
        // Screen height alone moves the default offset but is not a configured mount.
        let c = TrackConfig::from_toml("[screen]\nheight_mm = 200.0\n").unwrap();
        assert!(!c.mount_configured);
        assert!((c.mount.offset.y - 0.106).abs() < 1e-12);
        assert!(TrackConfig::from_toml("[filter]\nmin_cutoff = 0\n").is_err());
        assert!(TrackConfig::from_toml("[camera]\noffset_mm = [1, 2]\n").is_err());
    }

    #[test]
    fn config_viewpoint_keys() {
        let t = TrackConfig::from_toml(
            "[viewpoint]\nturn_gain = 0.3\nturn_pivot_mm = [1, 80, -100]\nz_gain = 0.8\n\
             z_ref_mm = 550\n",
        )
        .unwrap()
        .tuning;
        assert_eq!((t.turn_gain, t.z_gain, t.z_ref), (0.3, 0.8, 0.55));
        assert!((t.pivot_to_eyes - Vector3::new(0.001, 0.080, -0.100)).norm() < 1e-12);
        assert_eq!(
            TrackConfig::from_toml("").unwrap().tuning,
            ViewTuning::default()
        );
        for bad in [
            "turn_gain = 1.5",
            "z_gain = -1",
            "z_ref_mm = 0.6",
            "turn_pivot_mm = [0, 70, 118]",
        ] {
            let e = TrackConfig::from_toml(&format!("[viewpoint]\n{bad}\n")).unwrap_err();
            assert!(format!("{e:#}").contains("[viewpoint]"), "{bad}: {e:#}");
        }
        // The keys' former home is ignored (with a warning), not applied and not an error.
        let t = TrackConfig::from_toml("[window]\nturn_gain = 0.9\n").unwrap();
        assert_eq!(t.tuning, ViewTuning::default());
    }
}
