//! A borrowed camera frame and the plane layout of the raw formats glass accepts.

/// Where the planes live inside one single-planar V4L2 buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneLayout {
    /// Bytes of the luma plane (`stride × height`). For YUYV this is the whole packed image.
    pub y_len: usize,
    /// Offset and length of the interleaved chroma plane (NV12 only).
    pub uv: Option<(usize, usize)>,
}

/// Plane layout for `fourcc` with `stride` = `bytesperline`. `None` if `bytesused` is too small
/// for the expected planes (a truncated/corrupt buffer) or the format is unknown.
pub fn plane_layout(
    fourcc: [u8; 4],
    stride: u32,
    height: u32,
    bytesused: usize,
) -> Option<PlaneLayout> {
    let y_len = stride as usize * height as usize;
    let layout = match &fourcc {
        // NV12, single-planar: Y (stride × h) then interleaved CbCr (stride × h/2).
        b"NV12" => PlaneLayout {
            y_len,
            uv: Some((y_len, stride as usize * (height as usize).div_ceil(2))),
        },
        // GREY: Y only. YUYV: Y0 U Y1 V packed, stride ≥ 2·width; luma at even bytes.
        b"GREY" | b"YUYV" | b"MJPG" => PlaneLayout { y_len, uv: None },
        _ => return None,
    };
    let need = layout.uv.map_or(layout.y_len, |(off, len)| off + len);
    (bytesused >= need || &fourcc == b"MJPG").then_some(layout)
}

/// The newest frame, borrowed from the capture ring until the next `next_newest` call.
#[derive(Debug)]
pub struct Frame<'a> {
    /// The whole buffer (`bytesused` bytes).
    pub data: &'a [u8],
    /// Luma plane (`stride × height`); YUYV: the packed image.
    pub y: &'a [u8],
    /// NV12 interleaved CbCr plane (`stride × height/2`).
    pub uv: Option<&'a [u8]>,
    pub fourcc: [u8; 4],
    pub width: u32,
    pub height: u32,
    /// Bytes per line of the luma plane (and of the NV12 chroma plane).
    pub stride: u32,
    /// Capture timestamp, `CLOCK_MONOTONIC` ns (driver buffer timestamp, or DQBUF time if the
    /// driver's timestamps are not monotonic — see `ts_from_driver`).
    pub t_ns: u64,
    /// `CLOCK_MONOTONIC` when this frame was dequeued.
    pub t_dqbuf_ns: u64,
    /// Driver frame sequence number (gaps = frames the driver dropped).
    pub sequence: u32,
    /// Older frames discarded by this call to reach the newest.
    pub drained: u32,
    /// True if `t_ns` is the driver's monotonic buffer timestamp.
    pub ts_from_driver: bool,
    /// Raw `v4l2_buffer.flags`.
    pub flags: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_planes() {
        // 640x480 NV12 with stride 640: Y = 307200, UV = 153600, total 460800.
        let l = plane_layout(*b"NV12", 640, 480, 460_800).unwrap();
        assert_eq!(l.y_len, 307_200);
        assert_eq!(l.uv, Some((307_200, 153_600)));
        // padded stride
        let l = plane_layout(*b"NV12", 704, 480, 704 * 720).unwrap();
        assert_eq!(l.uv, Some((704 * 480, 704 * 240)));
        // odd height rounds chroma rows up
        let l = plane_layout(*b"NV12", 64, 5, 64 * 8).unwrap();
        assert_eq!(l.uv, Some((320, 192)));
    }

    #[test]
    fn grey_and_yuyv() {
        assert_eq!(
            plane_layout(*b"GREY", 320, 240, 76_800),
            Some(PlaneLayout {
                y_len: 76_800,
                uv: None
            })
        );
        assert_eq!(
            plane_layout(*b"YUYV", 640, 240, 153_600),
            Some(PlaneLayout {
                y_len: 153_600,
                uv: None
            })
        );
    }

    #[test]
    fn truncated_or_unknown_is_none() {
        assert_eq!(plane_layout(*b"NV12", 640, 480, 400_000), None);
        assert_eq!(plane_layout(*b"RGB3", 640, 480, 1 << 20), None);
    }
}
