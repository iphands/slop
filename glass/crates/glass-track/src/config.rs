//! The tracking keys of `glass.toml`: `[camera] hfov_deg / offset_mm / tilt_deg`,
//! `[screen] height_mm` (for the default camera offset) and `[filter]`. Unknown sections and keys
//! are ignored — the same file carries `glass-window`'s settings, which it parses itself
//! (`examples/window/src/config.rs`). Two small parsers of one file format; a shared config crate
//! is left to the Calibration plan.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use nalgebra::Vector3;
use serde::Deserialize;

use crate::filter::OneEuroParams;
use crate::frames::Mount;

/// Horizontal field of view used until a calibration exists (README *Configuration*).
pub const DEFAULT_HFOV_DEG: f64 = 70.0;
/// Visible height of the M2 Air 13.6" panel from its spec (`glass-window` uses the same).
pub const DEFAULT_SCREEN_HEIGHT_MM: f64 = 181.4;

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    camera: Camera,
    #[serde(default)]
    screen: Screen,
    #[serde(default)]
    filter: Filter,
}

#[derive(Debug, Default, Deserialize)]
struct Camera {
    hfov_deg: Option<f64>,
    offset_mm: Option<[f64; 3]>,
    tilt_deg: Option<f64>,
    mirrored: Option<bool>,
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
    /// (glassd decides per driver).
    pub mirrored: Option<bool>,
    pub filter: OneEuroParams,
}

impl Default for TrackConfig {
    fn default() -> Self {
        Self {
            hfov_deg: DEFAULT_HFOV_DEG,
            mount: Mount::top_bezel(DEFAULT_SCREEN_HEIGHT_MM),
            mount_configured: false,
            mirrored: None,
            filter: OneEuroParams::default(),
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
            filter: OneEuroParams {
                min_cutoff: f.filter.min_cutoff.unwrap_or(d.min_cutoff),
                beta: f.filter.beta.unwrap_or(d.beta),
                d_cutoff: f.filter.d_cutoff.unwrap_or(d.d_cutoff),
            },
        };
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
        assert!((c.mount.offset.y - (181.4 / 2.0 + 6.0) / 1000.0).abs() < 1e-12);
    }

    #[test]
    fn config_explicit_camera_and_filter_keys() {
        let c = TrackConfig::from_toml(
            "[camera]\ndevice = \"/dev/video1\"\nhfov_deg = 60\noffset_mm = [10, 100, -5]\ntilt_deg = 5\nmirrored = true\n\
             [screen]\nwidth_mm = 300.0\nheight_mm = 200.0\n[filter]\nbeta = 10\n[output]\nsocket = \"auto\"\n",
        )
        .unwrap();
        assert!(c.mount_configured);
        assert_eq!(c.mirrored, Some(true));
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
}
