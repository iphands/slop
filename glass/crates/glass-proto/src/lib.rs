//! glass wire protocol, version 1.
//!
//! `glassd` pushes one [`Packet`] per processed camera frame to every client connected to an
//! `AF_UNIX` / `SOCK_SEQPACKET` socket (see [`socket_path`]). Each `recv` returns exactly one
//! whole packet of [`PACKET_LEN`] bytes.
//!
//! The layout is `#[repr(C)]`, little-endian and naturally aligned with no padding. It is
//! mirrored byte-for-byte by `include/glass.h`; both sides assert every offset at compile time.
//!
//! Units: metres, radians, nanoseconds of `CLOCK_MONOTONIC`. Spatial fields are in the
//! **screen frame**: origin at the centre of the visible display area, +X right, +Y up, +Z out
//! of the screen toward the viewer (README, *Coordinate frames*).
#![cfg_attr(not(feature = "std"), no_std)]

use bytemuck::{Pod, Zeroable};
use core::mem::{offset_of, size_of};

/// First four bytes of every v1-layout packet.
pub const MAGIC: [u8; 4] = *b"GLS1";
/// Protocol version this crate writes. Readers accept any version `>= 1` with [`MAGIC`].
pub const VERSION: u16 = 1;
/// Exact size of a v1 packet on the wire.
pub const PACKET_LEN: usize = 128;

/// Bits of [`Packet::flags`]. Readers must ignore bits they do not know.
pub mod flags {
    /// Head pose (`head_pos`, `head_quat`) and `viewpoint` are valid.
    pub const FACE: u16 = 1 << 0;
    /// Eye fields (`eye_l`, `eye_r`, `gaze_yaw_pitch`) are valid.
    pub const EYES: u16 = 1 << 1;
    /// Extrapolated: no fresh measurement backs this packet.
    pub const PREDICTED: u16 = 1 << 2;
    /// The camera→screen transform came from configuration, not defaults.
    pub const SCREEN_CAL: u16 = 1 << 3;
}

/// One tracking sample. 128 bytes, `#[repr(C)]`, little-endian.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Packet {
    /// [`MAGIC`].
    pub magic: [u8; 4],
    /// [`VERSION`] of the writer.
    pub version: u16,
    /// [`flags`] bits.
    pub flags: u16,
    /// Increments by one per published packet; a gap means this reader missed packets.
    pub seq: u64,
    /// Camera buffer timestamp (V4L2, `CLOCK_MONOTONIC`) of the frame this sample came from.
    pub t_capture_ns: u64,
    /// `CLOCK_MONOTONIC` immediately before the packet was sent.
    pub t_publish_ns: u64,
    /// Head centre (m).
    pub head_pos: [f32; 3],
    /// Head orientation quaternion `x, y, z, w`; identity = upright, facing the screen.
    pub head_quat: [f32; 4],
    /// The user's left eye centre (m).
    pub eye_l: [f32; 3],
    /// The user's right eye centre (m).
    pub eye_r: [f32; 3],
    /// Midpoint of the eyes (m) — the eye point for mono head-coupled rendering.
    pub viewpoint: [f32; 3],
    /// d(viewpoint)/dt (m/s), for client-side prediction.
    pub viewpoint_vel: [f32; 3],
    /// Combined gaze direction relative to the head (rad); low accuracy.
    pub gaze_yaw_pitch: [f32; 2],
    /// Tracking confidence, 0..=1.
    pub confidence: f32,
    /// Measured camera frame rate × 1000.
    pub cam_fps_milli: u32,
    /// Zero in v1.
    pub reserved: u32,
}

// ---- layout contract (mirrored by `_Static_assert`s in include/glass.h) ----
const _: () = assert!(
    cfg!(target_endian = "little"),
    "glass packets are little-endian"
);
const _: () = assert!(size_of::<Packet>() == PACKET_LEN);
const _: () = assert!(offset_of!(Packet, magic) == 0);
const _: () = assert!(offset_of!(Packet, version) == 4);
const _: () = assert!(offset_of!(Packet, flags) == 6);
const _: () = assert!(offset_of!(Packet, seq) == 8);
const _: () = assert!(offset_of!(Packet, t_capture_ns) == 16);
const _: () = assert!(offset_of!(Packet, t_publish_ns) == 24);
const _: () = assert!(offset_of!(Packet, head_pos) == 32);
const _: () = assert!(offset_of!(Packet, head_quat) == 44);
const _: () = assert!(offset_of!(Packet, eye_l) == 60);
const _: () = assert!(offset_of!(Packet, eye_r) == 72);
const _: () = assert!(offset_of!(Packet, viewpoint) == 84);
const _: () = assert!(offset_of!(Packet, viewpoint_vel) == 96);
const _: () = assert!(offset_of!(Packet, gaze_yaw_pitch) == 108);
const _: () = assert!(offset_of!(Packet, confidence) == 116);
const _: () = assert!(offset_of!(Packet, cam_fps_milli) == 120);
const _: () = assert!(offset_of!(Packet, reserved) == 124);

/// Maximum extrapolation [`Packet::predict_viewpoint`] will apply.
pub const MAX_PREDICT_S: f32 = 0.05;

/// Why bytes could not be decoded as a [`Packet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Not exactly [`PACKET_LEN`] bytes.
    BadLength(usize),
    /// First four bytes are not [`MAGIC`].
    BadMagic,
    /// Version field is 0 (never valid).
    UnsupportedVersion(u16),
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BadLength(n) => write!(f, "packet is {n} bytes, expected {PACKET_LEN}"),
            Self::BadMagic => write!(f, "bad magic (not a glass v1 packet)"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported packet version {v}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DecodeError {}

impl Packet {
    /// A packet with magic and version set and everything else zero (identity quaternion).
    pub const fn new_empty() -> Self {
        Self {
            magic: MAGIC,
            version: VERSION,
            flags: 0,
            seq: 0,
            t_capture_ns: 0,
            t_publish_ns: 0,
            head_pos: [0.0; 3],
            head_quat: [0.0, 0.0, 0.0, 1.0],
            eye_l: [0.0; 3],
            eye_r: [0.0; 3],
            viewpoint: [0.0; 3],
            viewpoint_vel: [0.0; 3],
            gaze_yaw_pitch: [0.0; 2],
            confidence: 0.0,
            cam_fps_milli: 0,
            reserved: 0,
        }
    }

    /// The wire bytes (a plain copy: the host is little-endian, asserted at compile time).
    #[inline]
    pub fn encode(&self) -> [u8; PACKET_LEN] {
        bytemuck::cast(*self)
    }

    /// The wire bytes, borrowed without copying.
    #[inline]
    pub fn as_bytes(&self) -> &[u8; PACKET_LEN] {
        bytemuck::cast_ref(self)
    }

    /// Parse one packet. `bytes` may be unaligned.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() != PACKET_LEN {
            return Err(DecodeError::BadLength(bytes.len()));
        }
        if bytes[0..4] != MAGIC {
            return Err(DecodeError::BadMagic);
        }
        let p: Packet = bytemuck::pod_read_unaligned(bytes);
        if p.version == 0 {
            return Err(DecodeError::UnsupportedVersion(0));
        }
        Ok(p)
    }

    /// True if every bit in `mask` is set.
    #[inline]
    pub fn has(&self, mask: u16) -> bool {
        self.flags & mask == mask
    }

    /// `viewpoint` extrapolated with `viewpoint_vel` to `t_target_ns` (`CLOCK_MONOTONIC`).
    /// The extrapolation interval is measured from `t_capture_ns` and clamped to
    /// `[0, MAX_PREDICT_S]`, so a stale or future-dated packet can never fling the eye away.
    pub fn predict_viewpoint(&self, t_target_ns: u64) -> [f32; 3] {
        let dt_ns = t_target_ns.saturating_sub(self.t_capture_ns);
        let dt = (dt_ns as f64 * 1e-9).min(MAX_PREDICT_S as f64) as f32;
        let (p, v) = (self.viewpoint, self.viewpoint_vel);
        [p[0] + v[0] * dt, p[1] + v[1] * dt, p[2] + v[2] * dt]
    }
}

impl Default for Packet {
    fn default() -> Self {
        Self::new_empty()
    }
}

/// Environment variable that overrides the socket path.
pub const SOCKET_ENV: &str = "GLASS_SOCKET";

/// Where glassd listens and clients connect:
/// `$GLASS_SOCKET`, else `$XDG_RUNTIME_DIR/glass/track.sock`, else `/tmp/glass-<uid>/track.sock`.
#[cfg(feature = "std")]
pub fn socket_path() -> std::path::PathBuf {
    use std::path::PathBuf;
    if let Some(p) = std::env::var_os(SOCKET_ENV).filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d).join("glass").join("track.sock");
    }
    use std::os::unix::fs::MetadataExt;
    let uid = std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(0);
    PathBuf::from(format!("/tmp/glass-{uid}/track.sock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Packet {
        Packet {
            flags: flags::FACE | flags::EYES | 0x8000,
            seq: 0x0102_0304_0506_0708,
            t_capture_ns: 1_000_000_000,
            t_publish_ns: 1_002_500_000,
            head_pos: [0.01, -0.02, 0.6],
            head_quat: [0.0, 0.1, 0.0, 0.995],
            eye_l: [-0.03, 0.0, 0.6],
            eye_r: [0.033, 0.0, 0.6],
            viewpoint: [0.0015, 0.0, 0.6],
            viewpoint_vel: [1.0, -2.0, 0.5],
            gaze_yaw_pitch: [0.1, -0.05],
            confidence: 0.9,
            cam_fps_milli: 30_000,
            ..Packet::new_empty()
        }
    }

    #[test]
    fn size_and_offsets_match_readme() {
        assert_eq!(size_of::<Packet>(), 128);
        let expect = [
            (offset_of!(Packet, magic), 0),
            (offset_of!(Packet, version), 4),
            (offset_of!(Packet, flags), 6),
            (offset_of!(Packet, seq), 8),
            (offset_of!(Packet, t_capture_ns), 16),
            (offset_of!(Packet, t_publish_ns), 24),
            (offset_of!(Packet, head_pos), 32),
            (offset_of!(Packet, head_quat), 44),
            (offset_of!(Packet, eye_l), 60),
            (offset_of!(Packet, eye_r), 72),
            (offset_of!(Packet, viewpoint), 84),
            (offset_of!(Packet, viewpoint_vel), 96),
            (offset_of!(Packet, gaze_yaw_pitch), 108),
            (offset_of!(Packet, confidence), 116),
            (offset_of!(Packet, cam_fps_milli), 120),
            (offset_of!(Packet, reserved), 124),
        ];
        for (got, want) in expect {
            assert_eq!(got, want);
        }
    }

    #[test]
    fn wire_bytes_are_little_endian_at_documented_offsets() {
        let b = sample().encode();
        assert_eq!(&b[0..4], b"GLS1");
        assert_eq!(u16::from_le_bytes([b[4], b[5]]), 1);
        assert_eq!(&b[8..16], &0x0102_0304_0506_0708u64.to_le_bytes());
        assert_eq!(&b[120..124], &30_000u32.to_le_bytes());
    }

    #[test]
    fn round_trip() {
        let p = sample();
        let q = Packet::decode(&p.encode()).unwrap();
        assert_eq!(p, q);
        assert_eq!(p.as_bytes(), &p.encode());
    }

    #[test]
    fn decode_unaligned() {
        let mut buf = [0u8; PACKET_LEN + 1];
        buf[1..].copy_from_slice(&sample().encode());
        assert_eq!(Packet::decode(&buf[1..]).unwrap(), sample());
    }

    #[test]
    fn bad_length() {
        let b = sample().encode();
        assert_eq!(Packet::decode(&b[..127]), Err(DecodeError::BadLength(127)));
        let mut long = [0u8; 129];
        long[..128].copy_from_slice(&b);
        assert_eq!(Packet::decode(&long), Err(DecodeError::BadLength(129)));
    }

    #[test]
    fn bad_magic() {
        let mut b = sample().encode();
        b[3] = b'2';
        assert_eq!(Packet::decode(&b), Err(DecodeError::BadMagic));
    }

    #[test]
    fn version_zero_rejected_newer_accepted() {
        let mut b = sample().encode();
        b[4..6].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(Packet::decode(&b), Err(DecodeError::UnsupportedVersion(0)));
        b[4..6].copy_from_slice(&2u16.to_le_bytes());
        assert_eq!(Packet::decode(&b).unwrap().version, 2);
    }

    #[test]
    fn unknown_flag_bits_preserved() {
        let q = Packet::decode(&sample().encode()).unwrap();
        assert_eq!(q.flags & 0x8000, 0x8000);
        assert!(q.has(flags::FACE | flags::EYES));
        assert!(!q.has(flags::PREDICTED));
    }

    #[test]
    fn prediction_clamps() {
        let p = sample();
        // target before capture -> no extrapolation
        assert_eq!(p.predict_viewpoint(0), p.viewpoint);
        // 10 ms ahead -> v * 0.01
        let v = p.predict_viewpoint(p.t_capture_ns + 10_000_000);
        assert!((v[0] - (0.0015 + 0.01)).abs() < 1e-6);
        assert!((v[1] - (-0.02)).abs() < 1e-6);
        // 1 s ahead -> clamped to 50 ms
        let v = p.predict_viewpoint(p.t_capture_ns + 1_000_000_000);
        assert!((v[0] - (0.0015 + 0.05)).abs() < 1e-6);
        assert!((v[2] - (0.6 + 0.025)).abs() < 1e-6);
    }

    #[test]
    fn empty_packet_is_valid() {
        let p = Packet::new_empty();
        assert_eq!(Packet::decode(&p.encode()).unwrap(), p);
        assert_eq!(p.head_quat, [0.0, 0.0, 0.0, 1.0]);
    }

    #[cfg(feature = "std")]
    #[test]
    fn socket_path_is_absolute_and_named() {
        let p = socket_path();
        assert!(p.is_absolute());
        // with GLASS_SOCKET unset in the test env this is the XDG or /tmp default
        if std::env::var_os(SOCKET_ENV).is_none() {
            assert!(p.ends_with("track.sock"));
        }
    }
}
