//! Pixel-format conversion for cameras without NV12 (Plan 11): YUYV 4:2:2 → packed NV12 4:2:0,
//! so the tracker (`glass_track::warp::Nv12`) reads every camera the same way.

/// Bytes of a tightly packed NV12 frame (`stride = width`): Y (`w·h`) + CbCr (`w·h/2`).
pub fn nv12_len(width: usize, height: usize) -> usize {
    width * height + width * (height / 2)
}

/// Convert one YUYV frame (`Y0 Cb Y1 Cr` per pixel pair, `src_stride` bytes per line) into packed
/// NV12 in `dst` (`nv12_len(w, h)` bytes, stride = `w`). Luma is copied; chroma goes 4:2:2 →
/// 4:2:0 by averaging rows 2k and 2k+1 (rounded half up). Allocation-free.
///
/// Panics if `w`/`h` are odd or zero, `src_stride < 2·w`, or a slice is too short.
pub fn yuyv_to_nv12(src: &[u8], src_stride: usize, w: usize, h: usize, dst: &mut [u8]) {
    assert!(
        w > 0 && h > 0 && w.is_multiple_of(2) && h.is_multiple_of(2),
        "frame must be even and non-empty"
    );
    assert!(src_stride >= 2 * w, "YUYV stride < 2 × width");
    assert!(
        src.len() >= src_stride * (h - 1) + 2 * w,
        "YUYV buffer too short"
    );
    assert!(dst.len() >= nv12_len(w, h), "NV12 buffer too short");

    let (y_out, uv_out) = dst.split_at_mut(w * h);
    for k in 0..h / 2 {
        let r0 = &src[2 * k * src_stride..][..2 * w];
        let r1 = &src[(2 * k + 1) * src_stride..][..2 * w];
        let (y0, rest) = y_out[2 * k * w..].split_at_mut(w);
        let y1 = &mut rest[..w];
        let uv = &mut uv_out[k * w..][..w];
        for (((a, b), (ya, yb)), c) in r0
            .chunks_exact(4)
            .zip(r1.chunks_exact(4))
            .zip(y0.chunks_exact_mut(2).zip(y1.chunks_exact_mut(2)))
            .zip(uv.chunks_exact_mut(2))
        {
            ya[0] = a[0];
            ya[1] = a[2];
            yb[0] = b[0];
            yb[1] = b[2];
            c[0] = ((a[1] as u16 + b[1] as u16 + 1) >> 1) as u8;
            c[1] = ((a[3] as u16 + b[3] as u16 + 1) >> 1) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// YUYV pixel-pair bytes for pair `p` of row `r`, with distinct values per position.
    fn pair(r: usize, p: usize) -> [u8; 4] {
        let y0 = (r * 16 + 2 * p) as u8;
        [
            y0,
            (100 + r * 10 + p) as u8,
            y0 + 1,
            (200 - r * 10 - p) as u8,
        ]
    }

    fn frame(w: usize, h: usize, stride: usize) -> Vec<u8> {
        let mut v = vec![0xEE; stride * h]; // padding bytes must never leak into the output
        for r in 0..h {
            for p in 0..w / 2 {
                v[r * stride + 4 * p..][..4].copy_from_slice(&pair(r, p));
            }
        }
        v
    }

    fn check(w: usize, h: usize, stride: usize) {
        let src = frame(w, h, stride);
        let mut dst = vec![0u8; nv12_len(w, h)];
        yuyv_to_nv12(&src, stride, w, h, &mut dst);
        for r in 0..h {
            for x in 0..w {
                let want = (r * 16 + x) as u8; // y0 = r*16 + 2p, y1 = y0 + 1
                assert_eq!(dst[r * w + x], want, "Y at ({x}, {r})");
            }
        }
        for k in 0..h / 2 {
            for p in 0..w / 2 {
                let (a, b) = (pair(2 * k, p), pair(2 * k + 1, p));
                let cb = (a[1] as u16 + b[1] as u16).div_ceil(2) as u8;
                let cr = (a[3] as u16 + b[3] as u16).div_ceil(2) as u8;
                let q = w * h + k * w + 2 * p;
                assert_eq!(
                    (dst[q], dst[q + 1]),
                    (cb, cr),
                    "CbCr at pair {p}, chroma row {k}"
                );
            }
        }
    }

    #[test]
    fn converts_tight_and_padded_strides() {
        check(8, 4, 16);
        check(8, 4, 24); // padded lines
        check(2, 2, 4); // smallest frame
    }

    #[test]
    fn chroma_rounds_half_up() {
        // Row 0 Cb 1, row 1 Cb 2 → 1.5 → 2; Cr 254 / 255 → 254.5 → 255.
        let src = [9, 1, 9, 254, 9, 2, 9, 255];
        let mut dst = [0u8; 6];
        yuyv_to_nv12(&src, 4, 2, 2, &mut dst);
        assert_eq!(dst, [9, 9, 9, 9, 2, 255]);
    }

    #[test]
    fn nv12_len_matches_the_planes() {
        assert_eq!(nv12_len(640, 480), 460_800);
    }

    #[test]
    #[should_panic(expected = "stride")]
    fn rejects_a_short_stride() {
        yuyv_to_nv12(&[0; 12], 6, 4, 2, &mut [0; 12]);
    }
}
