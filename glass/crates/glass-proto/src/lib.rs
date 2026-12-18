//! glass wire protocol, version 2.
//!
//! `glassd` pushes one message per processed camera frame to every client connected to an
//! `AF_UNIX` / `SOCK_SEQPACKET` socket (see [`socket_path`]). A client chooses what it gets:
//!
//! * **Corrected only** (the default; nothing to send): each `recv` returns one [`Packet`] of
//!   [`PACKET_LEN`] bytes, with the eye to render from in `viewpoint`.
//! * **Corrected + raw** (after sending [`Control::raw`]`(true)`): the same packet followed by a
//!   [`Raw`] block: the unfiltered and the uncorrected positions, the settings in force, timings.
//!   See [`decode_full`].
//!
//! A client may also change the settings, for every client at once, with the other [`Control`]s.
//!
//! Version 2 (2026-12-18) has version 1's layout; the eye fields now carry glassd's corrections
//! (turn gain, distance gain), so every client inherits them.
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

/// First four bytes of every packet of this layout.
pub const MAGIC: [u8; 4] = *b"GLS1";
/// Protocol version this crate writes. Readers accept any version `>= 1` with [`MAGIC`].
pub const VERSION: u16 = 2;
/// Exact size of a packet on the wire.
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
    /// The user's left eye centre (m), corrected like `viewpoint`.
    pub eye_l: [f32; 3],
    /// The user's right eye centre (m), corrected like `viewpoint`.
    pub eye_r: [f32; 3],
    /// The eye point to render from (m): the midpoint of the eyes, smoothed, with glassd's
    /// corrections applied. The uncorrected midpoint is [`Raw::smooth_viewpoint`].
    pub viewpoint: [f32; 3],
    /// d(viewpoint)/dt (m/s), for client-side prediction.
    pub viewpoint_vel: [f32; 3],
    /// Combined gaze direction relative to the head (rad); low accuracy.
    pub gaze_yaw_pitch: [f32; 2],
    /// Tracking confidence, 0..=1.
    pub confidence: f32,
    /// Measured camera frame rate × 1000.
    pub cam_fps_milli: u32,
    /// Zero.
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

/// First four bytes of the raw block.
pub const RAW_MAGIC: [u8; 4] = *b"GLR1";
/// Raw block version this crate writes.
pub const RAW_VERSION: u16 = 1;
/// Size of the raw block this crate writes. It may grow at the end: see [`Raw::len`].
pub const RAW_LEN: usize = 192;

/// Bits of [`Raw::flags`]. Readers must ignore bits they do not know.
pub mod raw_flags {
    /// The face detector ran on this frame (it does on acquisition, not on every frame).
    pub const DETECTED: u32 = 1 << 0;
}

/// What lies behind a [`Packet`], for a client that wants to handle more itself. Follows the
/// packet in the same message, so the two always describe the same frame. 192 bytes,
/// `#[repr(C)]`, little-endian. Same frame and units as the packet.
///
/// * `raw_*`: measured on this frame alone, no smoothing, no correction.
/// * `smooth_*`: smoothed, no correction: what `viewpoint` and the eyes were before version 2.
/// * The settings never affect either. (`head_pos` and `head_quat` in the packet are smoothed and
///   no setting affects them, so they are not repeated here.)
///
/// The pose fields are valid when the packet has [`flags::FACE`]; the settings always are.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Raw {
    /// [`RAW_MAGIC`].
    pub magic: [u8; 4],
    /// [`RAW_VERSION`] of the writer.
    pub version: u16,
    /// Bytes in the writer's block, at least [`RAW_LEN`]; fields past the ones a reader knows are
    /// skipped.
    pub len: u16,
    /// [`raw_flags`] bits.
    pub flags: u32,
    /// How well the head pose fits the landmarks: RMS error (px).
    pub fit_rms_px: f32,
    /// Eye midpoint (m).
    pub raw_viewpoint: [f32; 3],
    pub raw_eye_l: [f32; 3],
    pub raw_eye_r: [f32; 3],
    /// Head centre (m).
    pub raw_head_pos: [f32; 3],
    /// Head orientation quaternion `x, y, z, w`.
    pub raw_head_quat: [f32; 4],
    /// Smoothed eye midpoint (m), uncorrected.
    pub smooth_viewpoint: [f32; 3],
    /// d(smooth_viewpoint)/dt (m/s).
    pub smooth_viewpoint_vel: [f32; 3],
    pub smooth_eye_l: [f32; 3],
    pub smooth_eye_r: [f32; 3],
    /// Setting: share of the eye motion kept when the head turns or nods (1 = all of it).
    pub turn_gain: f32,
    /// Setting: neck pivot → eye midpoint, head axes (m; +X right ear, +Y up, +Z out of the back).
    pub turn_pivot: [f32; 3],
    /// Setting: scale of the eye's distance change around `z_ref` (1 = unchanged).
    pub z_gain: f32,
    /// Setting: the distance (m) that `z_gain` leaves alone.
    pub z_ref: f32,
    /// Camera timestamp → frame in glassd's hands (ns).
    pub t_deliver_ns: u32,
    /// Stage times (ns); 0 for a stage that did not run.
    pub t_detect_ns: u32,
    pub t_warp_ns: u32,
    pub t_landmarks_ns: u32,
    pub t_solve_ns: u32,
    pub t_filter_ns: u32,
    /// Zero.
    pub reserved: [u32; 4],
}

// ---- layout contract (mirrored in include/glass.h) ----
const _: () = assert!(size_of::<Raw>() == RAW_LEN);
const _: () = assert!(offset_of!(Raw, magic) == 0);
const _: () = assert!(offset_of!(Raw, version) == 4);
const _: () = assert!(offset_of!(Raw, len) == 6);
const _: () = assert!(offset_of!(Raw, flags) == 8);
const _: () = assert!(offset_of!(Raw, fit_rms_px) == 12);
const _: () = assert!(offset_of!(Raw, raw_viewpoint) == 16);
const _: () = assert!(offset_of!(Raw, raw_eye_l) == 28);
const _: () = assert!(offset_of!(Raw, raw_eye_r) == 40);
const _: () = assert!(offset_of!(Raw, raw_head_pos) == 52);
const _: () = assert!(offset_of!(Raw, raw_head_quat) == 64);
const _: () = assert!(offset_of!(Raw, smooth_viewpoint) == 80);
const _: () = assert!(offset_of!(Raw, smooth_viewpoint_vel) == 92);
const _: () = assert!(offset_of!(Raw, smooth_eye_l) == 104);
const _: () = assert!(offset_of!(Raw, smooth_eye_r) == 116);
const _: () = assert!(offset_of!(Raw, turn_gain) == 128);
const _: () = assert!(offset_of!(Raw, turn_pivot) == 132);
const _: () = assert!(offset_of!(Raw, z_gain) == 144);
const _: () = assert!(offset_of!(Raw, z_ref) == 148);
const _: () = assert!(offset_of!(Raw, t_deliver_ns) == 152);
const _: () = assert!(offset_of!(Raw, t_detect_ns) == 156);
const _: () = assert!(offset_of!(Raw, t_warp_ns) == 160);
const _: () = assert!(offset_of!(Raw, t_landmarks_ns) == 164);
const _: () = assert!(offset_of!(Raw, t_solve_ns) == 168);
const _: () = assert!(offset_of!(Raw, t_filter_ns) == 172);
const _: () = assert!(offset_of!(Raw, reserved) == 176);

impl Raw {
    /// An empty block: header set, identity orientation, gains of 1, everything else zero.
    pub const fn new_empty() -> Self {
        Self {
            magic: RAW_MAGIC,
            version: RAW_VERSION,
            len: RAW_LEN as u16,
            flags: 0,
            fit_rms_px: 0.0,
            raw_viewpoint: [0.0; 3],
            raw_eye_l: [0.0; 3],
            raw_eye_r: [0.0; 3],
            raw_head_pos: [0.0; 3],
            raw_head_quat: [0.0, 0.0, 0.0, 1.0],
            smooth_viewpoint: [0.0; 3],
            smooth_viewpoint_vel: [0.0; 3],
            smooth_eye_l: [0.0; 3],
            smooth_eye_r: [0.0; 3],
            turn_gain: 1.0,
            turn_pivot: [0.0; 3],
            z_gain: 1.0,
            z_ref: 0.0,
            t_deliver_ns: 0,
            t_detect_ns: 0,
            t_warp_ns: 0,
            t_landmarks_ns: 0,
            t_solve_ns: 0,
            t_filter_ns: 0,
            reserved: [0; 4],
        }
    }

    /// Parse a raw block (the bytes after the packet). `bytes` may be unaligned.
    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let bad_len = DecodeError::BadLength(PACKET_LEN + bytes.len());
        let Some(known) = bytes.get(..RAW_LEN) else {
            return Err(bad_len);
        };
        let r: Raw = bytemuck::pod_read_unaligned(known);
        if r.magic != RAW_MAGIC {
            return Err(DecodeError::BadMagic);
        }
        if r.version == 0 {
            return Err(DecodeError::UnsupportedVersion(0));
        }
        // Also catches a message cut short by a small receive buffer.
        if r.len as usize != bytes.len() {
            return Err(bad_len);
        }
        Ok(r)
    }
}

impl Default for Raw {
    fn default() -> Self {
        Self::new_empty()
    }
}

/// Size of a packet with its raw block.
pub const FULL_LEN: usize = PACKET_LEN + RAW_LEN;

/// A packet and its raw block, as they lie in one message.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Full {
    pub packet: Packet,
    pub raw: Raw,
}

const _: () = assert!(size_of::<Full>() == FULL_LEN);
const _: () = assert!(offset_of!(Full, raw) == PACKET_LEN);

impl Full {
    /// The wire bytes of packet + raw block, borrowed without copying.
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::bytes_of(self)
    }
}

/// Parse a message in either form: a packet, or a packet followed by its raw block.
pub fn decode_full(bytes: &[u8]) -> Result<(Packet, Option<Raw>), DecodeError> {
    let Some((packet, rest)) = bytes.split_at_checked(PACKET_LEN) else {
        return Err(DecodeError::BadLength(bytes.len()));
    };
    let packet = Packet::decode(packet)?;
    if rest.is_empty() {
        return Ok((packet, None));
    }
    Ok((packet, Some(Raw::decode(rest)?)))
}

/// Legal ranges of the settings. glassd clamps to them.
pub mod limits {
    pub const TURN_GAIN: (f32, f32) = (0.0, 1.0);
    pub const Z_GAIN: (f32, f32) = (0.0, 2.0);
    /// Metres.
    pub const Z_REF: (f32, f32) = (0.1, 3.0);
}

/// First four bytes of every client → glassd message.
pub const CONTROL_MAGIC: [u8; 4] = *b"GLC1";
/// Control message version this crate writes.
pub const CONTROL_VERSION: u16 = 1;
/// Exact size of a control message.
pub const CONTROL_LEN: usize = 16;

/// Values of [`Control::op`]. glassd ignores ones it does not know.
pub mod ops {
    /// `value` ≠ 0: append the raw block to this client's packets; 0: stop. This client only.
    pub const RAW: u16 = 1;
    /// Set the turn gain, for every client.
    pub const TURN_GAIN: u16 = 2;
    /// Set the distance gain, for every client.
    pub const Z_GAIN: u16 = 3;
    /// Set the distance (m) the distance gain leaves alone, for every client.
    pub const Z_REF: u16 = 4;
    /// The same, to the user's distance now (`value` unused). Ignored while no face is tracked.
    pub const Z_REF_HERE: u16 = 5;
}

/// A client → glassd message. 16 bytes, `#[repr(C)]`, little-endian. Never required: a client that
/// sends nothing gets the corrected packets.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Control {
    /// [`CONTROL_MAGIC`].
    pub magic: [u8; 4],
    /// [`CONTROL_VERSION`] of the writer.
    pub version: u16,
    /// One of [`ops`].
    pub op: u16,
    /// The operand; must be finite.
    pub value: f32,
    /// Zero.
    pub reserved: u32,
}

const _: () = assert!(size_of::<Control>() == CONTROL_LEN);
const _: () = assert!(offset_of!(Control, magic) == 0);
const _: () = assert!(offset_of!(Control, version) == 4);
const _: () = assert!(offset_of!(Control, op) == 6);
const _: () = assert!(offset_of!(Control, value) == 8);
const _: () = assert!(offset_of!(Control, reserved) == 12);

impl Control {
    pub const fn new(op: u16, value: f32) -> Self {
        Self {
            magic: CONTROL_MAGIC,
            version: CONTROL_VERSION,
            op,
            value,
            reserved: 0,
        }
    }

    /// Ask for (or stop) the raw block on this connection.
    pub const fn raw(on: bool) -> Self {
        Self::new(ops::RAW, if on { 1.0 } else { 0.0 })
    }

    /// The wire bytes.
    #[inline]
    pub fn encode(&self) -> [u8; CONTROL_LEN] {
        bytemuck::cast(*self)
    }

    /// Parse one control message. A non-finite value is refused: it must never reach the maths.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() != CONTROL_LEN {
            return Err(DecodeError::BadLength(bytes.len()));
        }
        let c: Control = bytemuck::pod_read_unaligned(bytes);
        if c.magic != CONTROL_MAGIC {
            return Err(DecodeError::BadMagic);
        }
        if c.version == 0 {
            return Err(DecodeError::UnsupportedVersion(0));
        }
        if !c.value.is_finite() {
            return Err(DecodeError::BadValue);
        }
        Ok(c)
    }
}

/// Why bytes could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Not the length this kind of message has.
    BadLength(usize),
    /// The first four bytes are not the expected magic.
    BadMagic,
    /// A control value is NaN or infinite.
    BadValue,
    /// Version field is 0 (never valid).
    UnsupportedVersion(u16),
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BadLength(n) => write!(f, "wrong length: {n} bytes"),
            Self::BadMagic => write!(f, "bad magic (not a glass message)"),
            Self::BadValue => write!(f, "control value is not finite"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported version {v}"),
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
        assert_eq!(u16::from_le_bytes([b[4], b[5]]), 2);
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
        for v in [1u16, 2, 3] {
            b[4..6].copy_from_slice(&v.to_le_bytes());
            assert_eq!(Packet::decode(&b).unwrap().version, v);
        }
    }

    fn full() -> Full {
        Full {
            packet: sample(),
            raw: Raw {
                raw_viewpoint: [0.1, 0.2, 0.3],
                turn_gain: 0.4,
                t_filter_ns: 0x0102_0304,
                ..Raw::new_empty()
            },
        }
    }

    #[test]
    fn full_message_is_the_packet_then_the_raw_block() {
        let f = full();
        let b = f.as_bytes();
        assert_eq!(b.len(), 320);
        assert_eq!(b[..128], sample().encode());
        assert_eq!(&b[128..132], b"GLR1");
        assert_eq!(u16::from_le_bytes([b[134], b[135]]), 192);
        assert_eq!(&b[128 + 128..128 + 132], &0.4f32.to_le_bytes());
        assert_eq!(&b[128 + 172..128 + 176], &0x0102_0304u32.to_le_bytes());
        assert_eq!(decode_full(b).unwrap(), (f.packet, Some(f.raw)));
        assert_eq!(decode_full(&b[..128]).unwrap(), (f.packet, None));
        // A reader of the default form never mistakes it for a packet.
        assert_eq!(Packet::decode(b), Err(DecodeError::BadLength(320)));
    }

    #[test]
    fn raw_block_may_grow_but_never_be_cut_short() {
        let mut b = [0u8; 400];
        b[..320].copy_from_slice(full().as_bytes());
        b[134..136].copy_from_slice(&272u16.to_le_bytes()); // a later version's longer block
        let (p, r) = decode_full(&b).unwrap();
        assert_eq!((p, r.unwrap().turn_gain), (sample(), 0.4));
        // The same message truncated, in the new part and in the known part.
        assert_eq!(decode_full(&b[..390]), Err(DecodeError::BadLength(390)));
        assert_eq!(decode_full(&b[..200]), Err(DecodeError::BadLength(200)));
        assert_eq!(decode_full(&b[..100]), Err(DecodeError::BadLength(100)));
        b[128] = b'X';
        assert_eq!(decode_full(&b), Err(DecodeError::BadMagic));
    }

    #[test]
    fn control_round_trip_and_rejects() {
        let c = Control::new(ops::TURN_GAIN, 0.4);
        let mut b = c.encode();
        assert_eq!((b.len(), &b[..4]), (16, &b"GLC1"[..]));
        assert_eq!(&b[6..12], &[2, 0, 0xcd, 0xcc, 0xcc, 0x3e]);
        assert_eq!(Control::decode(&b), Ok(c));
        assert_eq!(Control::raw(true), Control::new(1, 1.0));
        assert_eq!(Control::raw(false), Control::new(1, 0.0));
        assert_eq!(Control::decode(&b[..15]), Err(DecodeError::BadLength(15)));
        for v in [f32::NAN, f32::INFINITY] {
            let bad = Control::new(ops::Z_REF, v).encode();
            assert_eq!(Control::decode(&bad), Err(DecodeError::BadValue));
        }
        b[0] = b'x';
        assert_eq!(Control::decode(&b), Err(DecodeError::BadMagic));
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
