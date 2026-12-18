//! V4L2 webcam capture for glass.
//!
//! * [`list_devices`] / [`auto_device`]: find capture nodes (`VIDEO_CAPTURE` + `STREAMING`).
//! * [`mode`]: enumerate what a device offers and pick the fastest small raw mode (GOALS G1).
//! * [`convert`]: YUYV → NV12 for cameras without NV12 (Plan 11).
//! * [`rec`]: the `.glassrec` recorded-clip format (`glass-probe --record`, `glassd --replay`).
//!
//! Device, format and control handling use the `v4l` crate. Streaming uses our own MMAP ring
//! (`ring`), because `v4l::io::mmap::Stream` cannot drain to the newest frame
//! (Plan 02, *Why our own MMAP ring*).

pub mod controls;
pub mod convert;
pub mod frame;
pub mod mode;
pub mod rec;
pub mod ring;

use std::path::{Path, PathBuf};

pub use controls::{Exposure, ExposureOutcome, apply_exposure, list_controls};
pub use frame::{Frame, PlaneLayout, plane_layout};
pub use mode::{Mode, Prefs, enumerate_modes, parse_mode, select_mode};
pub use rec::{Clip, RecHeader, RecWriter};
pub use ring::{Capture, Negotiated, TimestampSource};

/// Whether a `/dev/video*` node can be used by glass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Support {
    /// Single-planar capture with streaming I/O.
    Ok,
    /// Only `VIDEO_CAPTURE_MPLANE` (not supported yet).
    MultiPlanarOnly,
    /// Not a capture device (metadata, m2m, output, …), or no streaming I/O.
    NotCapture,
}

/// A video node and what it is.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub path: PathBuf,
    pub driver: String,
    pub card: String,
    pub bus: String,
    pub support: Support,
}

/// Query one node's capabilities.
pub fn probe_device(path: &Path) -> std::io::Result<DeviceInfo> {
    use v4l::capability::Flags;
    let dev = v4l::Device::with_path(path)?;
    let caps = dev.query_caps()?;
    let c = caps.capabilities;
    let support = if !c.contains(Flags::STREAMING) {
        Support::NotCapture
    } else if c.contains(Flags::VIDEO_CAPTURE) {
        Support::Ok
    } else if c.contains(Flags::VIDEO_CAPTURE_MPLANE) {
        Support::MultiPlanarOnly
    } else {
        Support::NotCapture
    };
    Ok(DeviceInfo {
        path: path.to_path_buf(),
        driver: caps.driver,
        card: caps.card,
        bus: caps.bus,
        support,
    })
}

/// All `/dev/video*` nodes in numeric order, with their support status. Nodes that fail to
/// open (permissions, busy) are skipped with a debug log.
pub fn list_devices() -> Vec<DeviceInfo> {
    let mut nodes: Vec<(u32, PathBuf)> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let n: u32 = name.strip_prefix("video")?.parse().ok()?;
            Some((n, e.path()))
        })
        .collect();
    nodes.sort();
    nodes
        .into_iter()
        .filter_map(|(_, p)| match probe_device(&p) {
            Ok(d) => Some(d),
            Err(e) => {
                tracing::debug!(path = %p.display(), "skipping: {e}");
                None
            }
        })
        .collect()
}

/// The first usable capture device.
pub fn auto_device() -> Option<DeviceInfo> {
    list_devices()
        .into_iter()
        .find(|d| d.support == Support::Ok)
}
