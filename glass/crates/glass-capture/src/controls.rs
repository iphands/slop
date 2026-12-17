//! Exposure control, best-effort and per-driver.
//!
//! Auto exposure can lengthen the exposure past the frame period, which silently lowers the
//! frame rate in dim light (observed on apple-isp: 30 → 15 fps, Plan 02 T2). Where the driver
//! offers UVC-style controls we can lock or set exposure; where it offers none (apple-isp
//! answers `ENOTTY` to every control query) this reports [`ExposureOutcome::Unsupported`] and
//! never fails.

use std::io;

use v4l::control::{Control, Description, Value};
use v4l::v4l_sys::{
    V4L2_CID_EXPOSURE_ABSOLUTE, V4L2_CID_EXPOSURE_AUTO, V4L2_CID_EXPOSURE_AUTO_PRIORITY,
    v4l2_exposure_auto_type_V4L2_EXPOSURE_MANUAL,
};

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Leave the driver's auto exposure alone.
    Auto,
    /// Keep the current exposure value but stop auto exposure from changing it.
    Locked,
    /// Manual exposure in microseconds (clamped to the frame period).
    Manual(u32),
}

impl std::str::FromStr for Exposure {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(Self::Auto),
            "locked" => Ok(Self::Locked),
            us => us
                .parse::<u32>()
                .map(Self::Manual)
                .map_err(|_| format!("expected auto, locked or microseconds, got {us:?}")),
        }
    }
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExposureOutcome {
    /// Nothing requested (`Auto`).
    LeftAuto,
    /// The driver has no exposure controls; nothing was changed.
    Unsupported { reason: String },
    /// Controls written: `(name, value)` pairs.
    Applied(Vec<(&'static str, i64)>),
}

/// Every control the device offers; an empty list if it answers `ENOTTY`/`EINVAL` (no controls).
pub fn list_controls(dev: &v4l::Device) -> io::Result<Vec<Description>> {
    match dev.query_controls() {
        Ok(v) => {
            for d in &v {
                tracing::debug!(
                    id = format_args!("{:#010x}", d.id),
                    name = %d.name,
                    typ = ?d.typ,
                    min = d.minimum,
                    max = d.maximum,
                    default = d.default,
                    "control"
                );
            }
            Ok(v)
        }
        Err(e) if matches!(e.raw_os_error(), Some(25) | Some(22)) => Ok(Vec::new()), // ENOTTY, EINVAL
        Err(e) => Err(e),
    }
}

/// The subset of a control description [`plan_exposure`] needs (keeps the logic testable).
#[derive(Clone, Copy, Debug)]
pub struct Ctl {
    pub id: u32,
    pub min: i64,
    pub max: i64,
}

impl From<&Description> for Ctl {
    fn from(d: &Description) -> Self {
        Self {
            id: d.id,
            min: d.minimum,
            max: d.maximum,
        }
    }
}

/// Decide which controls to write. `current_abs` = current `exposure_absolute` (100 µs units),
/// used by `Locked`. Pure function.
pub fn plan_exposure(
    ctls: &[Ctl],
    want: Exposure,
    frame_period_us: u32,
    current_abs: Option<i64>,
) -> Result<Vec<(&'static str, u32, i64)>, String> {
    let find = |id| ctls.iter().find(|c| c.id == id).copied();
    let auto = find(V4L2_CID_EXPOSURE_AUTO);
    let abs = find(V4L2_CID_EXPOSURE_ABSOLUTE);
    let prio = find(V4L2_CID_EXPOSURE_AUTO_PRIORITY);
    if want == Exposure::Auto {
        return Ok(Vec::new());
    }
    let (Some(_auto), Some(abs)) = (auto, abs) else {
        return Err("no exposure_auto/exposure_absolute controls".into());
    };
    // exposure_absolute is in 100 µs units; never exceed the frame period.
    let max_units = (frame_period_us as i64 / 100).max(abs.min);
    let units = match want {
        Exposure::Manual(us) => us as i64 / 100,
        Exposure::Locked => current_abs.unwrap_or(max_units),
        Exposure::Auto => unreachable!(),
    }
    .clamp(abs.min, abs.max.min(max_units));
    let mut out = Vec::new();
    if prio.is_some() {
        out.push((
            "exposure_dynamic_framerate",
            V4L2_CID_EXPOSURE_AUTO_PRIORITY,
            0,
        ));
    }
    out.push((
        "exposure_auto",
        V4L2_CID_EXPOSURE_AUTO,
        v4l2_exposure_auto_type_V4L2_EXPOSURE_MANUAL as i64,
    ));
    out.push(("exposure_absolute", V4L2_CID_EXPOSURE_ABSOLUTE, units));
    Ok(out)
}

/// Apply `want` to the device. Never errors because a control is missing.
pub fn apply_exposure(
    dev: &v4l::Device,
    want: Exposure,
    frame_period_us: u32,
) -> io::Result<ExposureOutcome> {
    if want == Exposure::Auto {
        return Ok(ExposureOutcome::LeftAuto);
    }
    let descs = list_controls(dev)?;
    let ctls: Vec<Ctl> = descs.iter().map(Ctl::from).collect();
    let current_abs = dev
        .control(V4L2_CID_EXPOSURE_ABSOLUTE)
        .ok()
        .and_then(|c| match c.value {
            Value::Integer(v) => Some(v),
            _ => None,
        });
    let plan = match plan_exposure(&ctls, want, frame_period_us, current_abs) {
        Ok(p) => p,
        Err(reason) => {
            let reason = if descs.is_empty() {
                "driver exposes no V4L2 controls".to_string()
            } else {
                reason
            };
            tracing::info!("exposure control not supported: {reason}");
            return Ok(ExposureOutcome::Unsupported { reason });
        }
    };
    let mut applied = Vec::new();
    for (name, id, value) in plan {
        dev.set_control(Control {
            id,
            value: Value::Integer(value),
        })?;
        applied.push((name, value));
    }
    tracing::info!(?applied, "exposure set");
    Ok(ExposureOutcome::Applied(applied))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uvc() -> Vec<Ctl> {
        vec![
            Ctl {
                id: V4L2_CID_EXPOSURE_AUTO,
                min: 0,
                max: 3,
            },
            Ctl {
                id: V4L2_CID_EXPOSURE_ABSOLUTE,
                min: 3,
                max: 2047,
            },
            Ctl {
                id: V4L2_CID_EXPOSURE_AUTO_PRIORITY,
                min: 0,
                max: 1,
            },
        ]
    }

    #[test]
    fn auto_writes_nothing() {
        assert!(
            plan_exposure(&uvc(), Exposure::Auto, 33_333, None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn manual_is_clamped_to_frame_period() {
        let p = plan_exposure(&uvc(), Exposure::Manual(50_000), 33_333, None).unwrap();
        assert_eq!(
            p[0],
            (
                "exposure_dynamic_framerate",
                V4L2_CID_EXPOSURE_AUTO_PRIORITY,
                0
            )
        );
        assert_eq!(p[1].2, 1); // manual mode
        assert_eq!(p[2], ("exposure_absolute", V4L2_CID_EXPOSURE_ABSOLUTE, 333));
        let p = plan_exposure(&uvc(), Exposure::Manual(10_000), 16_666, None).unwrap();
        assert_eq!(p[2].2, 100);
    }

    #[test]
    fn locked_keeps_current_value_within_period() {
        let p = plan_exposure(&uvc(), Exposure::Locked, 33_333, Some(150)).unwrap();
        assert_eq!(p[2].2, 150);
        let p = plan_exposure(&uvc(), Exposure::Locked, 16_666, Some(400)).unwrap();
        assert_eq!(p[2].2, 166);
    }

    #[test]
    fn no_controls_is_unsupported_not_panic() {
        assert!(plan_exposure(&[], Exposure::Locked, 33_333, None).is_err());
    }

    #[test]
    fn parse() {
        assert_eq!("auto".parse(), Ok(Exposure::Auto));
        assert_eq!("locked".parse(), Ok(Exposure::Locked));
        assert_eq!("8000".parse(), Ok(Exposure::Manual(8000)));
        assert!("fast".parse::<Exposure>().is_err());
    }
}
