//! Rotated region of interest (ROI) → planar RGB f32 model input, sampled straight from an NV12
//! frame. RGB exists only inside the crop; the full frame is never converted (README *How it
//! works* step 3).
//!
//! Conventions (image space): x right, y down, pixel centres at integer + 0.5. An [`Roi`] is a
//! square of side `size` centred on (`cx`, `cy`), rotated by `angle` radians (positive turns the
//! square's +x axis toward image +y, i.e. clockwise on screen). Model pixel (u, v) of an `n`×`n`
//! input samples the frame at `c + R(angle)·size·((u+0.5)/n − 0.5, (v+0.5)/n − 0.5)`.
//!
//! Colour: BT.601 limited range (16–235 luma). apple-isp frames measured Y 17–237 (Plan 04 T3).

/// A square, rotated crop of the frame, in frame pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roi {
    pub cx: f32,
    pub cy: f32,
    pub size: f32,
    pub angle: f32,
}

impl Roi {
    /// Frame position of the model-space point (`u`, `v`) (model pixels, continuous) for an
    /// `n`×`n` model input.
    pub fn to_frame(&self, n: usize, u: f32, v: f32) -> (f32, f32) {
        let k = self.size / n as f32;
        let (dx, dy) = ((u - n as f32 * 0.5) * k, (v - n as f32 * 0.5) * k);
        let (s, c) = self.angle.sin_cos();
        (self.cx + c * dx - s * dy, self.cy + s * dx + c * dy)
    }

    /// Inverse of [`Roi::to_frame`].
    pub fn from_frame(&self, n: usize, x: f32, y: f32) -> (f32, f32) {
        let k = n as f32 / self.size;
        let (dx, dy) = (x - self.cx, y - self.cy);
        let (s, c) = self.angle.sin_cos();
        (
            (c * dx + s * dy) * k + n as f32 * 0.5,
            (-s * dx + c * dy) * k + n as f32 * 0.5,
        )
    }
}

/// A borrowed NV12 frame: `y` is `stride × height`, `uv` interleaved CbCr `stride × height/2`.
#[derive(Debug, Clone, Copy)]
pub struct Nv12<'a> {
    pub y: &'a [u8],
    pub uv: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

impl<'a> Nv12<'a> {
    /// A tightly packed NV12 buffer (`--dump-nv12` files): stride = width.
    pub fn packed(data: &'a [u8], width: usize, height: usize) -> Option<Self> {
        let ylen = width * height;
        (data.len() >= ylen + width * (height / 2)).then(|| Self {
            y: &data[..ylen],
            uv: &data[ylen..],
            width,
            height,
            stride: width,
        })
    }
}

/// How model inputs are scaled: `value = rgb01 * scale + bias` (rgb01 in 0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Norm {
    pub scale: f32,
    pub bias: f32,
}

impl Norm {
    /// 0..1 — what both models declare (Qualcomm metadata `value_range` 0..1; MediaPipe).
    pub const UNIT: Norm = Norm {
        scale: 1.0,
        bias: 0.0,
    };
}

/// Clamped sample at continuous frame position (x, y) (pixel centres at integer + 0.5): bilinear
/// luma, nearest chroma. Used only within 1 px of the frame edge; the interior uses the
/// fixed-point path in [`warp_nv12`], which samples the same way.
fn sample_edge(f: &Nv12<'_>, x: f32, y: f32) -> (f32, f32, f32) {
    let (w, h) = (f.width, f.height);
    let lx = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let ly = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (lx as usize, ly as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (lx - x0 as f32, ly - y0 as f32);
    let at = |xx: usize, yy: usize| f.y[yy * f.stride + xx] as f32;
    let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
    let bot = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
    let cx = ((x.max(0.0) as usize) >> 1).min(w / 2 - 1);
    let cy = ((y.max(0.0) as usize) >> 1).min(h / 2 - 1);
    let q = cy * f.stride + 2 * cx;
    (top + (bot - top) * fy, f.uv[q] as f32, f.uv[q + 1] as f32)
}

/// BT.601 limited range YCbCr (0..255 code values) → RGB in 0..1, clamped.
#[inline(always)]
pub fn ycbcr_to_rgb(y: f32, cb: f32, cr: f32) -> [f32; 3] {
    // Coefficients pre-divided by 255 (multiplies, not divides, in the per-pixel path).
    const K: f32 = 1.0 / 255.0;
    let yy = (1.164_383 * K) * (y - 16.0);
    let (u, v) = (cb - 128.0, cr - 128.0);
    let r = yy + (1.596_027 * K) * v;
    let g = yy - (0.391_762 * K) * u - (0.812_968 * K) * v;
    let b = yy + (2.017_232 * K) * u;
    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

/// Fill `out` (planar NCHW, 3 × `n` × `n`) with the `roi` crop of `frame`: bilinear luma,
/// nearest chroma (the plane is half resolution; bilinear chroma cost 2× for no visible gain at
/// face-crop scale — Plan 04 T3). Samples outside the frame are black (`norm.bias`).
/// Allocation-free.
pub fn warp_nv12(frame: &Nv12<'_>, roi: &Roi, n: usize, norm: Norm, out: &mut [f32]) {
    assert_eq!(out.len(), 3 * n * n, "output must be 3 × n × n");
    let (w, h, stride) = (frame.width, frame.height, frame.stride);
    assert!(
        w >= 4 && h >= 4 && w % 2 == 0 && h % 2 == 0,
        "frame must be even and ≥ 4x4"
    );
    assert!(stride >= w, "stride < width");
    // These bounds make the unchecked reads in the interior path sound.
    assert!(
        frame.y.len() >= stride * h,
        "luma plane shorter than stride × height"
    );
    assert!(
        frame.uv.len() >= stride * (h / 2),
        "chroma plane shorter than stride × height/2"
    );
    assert!(
        w < 1 << 14 && h < 1 << 14,
        "frame too large for 16.16 fixed point"
    );

    let (r_out, rest) = out.split_at_mut(n * n);
    let (g_out, b_out) = rest.split_at_mut(n * n);
    let (yp, uvp) = (frame.y, frame.uv);

    // The affine map in 16.16 fixed point, in *luma index* space (x − 0.5, y − 0.5).
    const ONE: f32 = 65536.0;
    let (s, c) = roi.angle.sin_cos();
    let k = roi.size / n as f32;
    let (dux, duy) = ((c * k * ONE).round() as i32, (s * k * ONE).round() as i32); // per +1 u
    let (dvx, dvy) = ((-s * k * ONE).round() as i32, (c * k * ONE).round() as i32); // per +1 v
    let (x00, y00) = roi.to_frame(n, 0.5, 0.5);
    let (fx00, fy00) = (
        ((x00 - 0.5) * ONE).round() as i64,
        ((y00 - 0.5) * ONE).round() as i64,
    );
    // Interior = both bilinear taps in range: index x0 ∈ [0, w − 2], y0 ∈ [0, h − 2].
    let (xmax, ymax) = (((w - 1) as i64) << 16, ((h - 1) as i64) << 16);
    let (sc, bi) = (norm.scale, norm.bias);

    for v in 0..n {
        let mut fx = fx00 + dvx as i64 * v as i64;
        let mut fy = fy00 + dvy as i64 * v as i64;
        let row = v * n;
        for u in 0..n {
            let i = row + u;
            if fx >= 0 && fy >= 0 && fx < xmax && fy < ymax {
                let (xi, yi) = (fx as usize, fy as usize);
                let (x0, y0) = (xi >> 16, yi >> 16);
                let (wx, wy) = ((xi >> 8) & 0xff, (yi >> 8) & 0xff); // 8-bit weights
                let p = y0 * stride + x0;
                // Nearest chroma: sample j covers luma x ∈ [2j, 2j + 2) → j = ⌊x / 2⌋ with
                // x = xi/2¹⁶ + 0.5, i.e. (xi + 2¹⁵) >> 17 (same as `sample_edge`).
                let cxs = (xi + 0x8000) >> 17;
                let cys = (yi + 0x8000) >> 17;
                let q = cys * stride + 2 * cxs;
                // SAFETY: x0 ≤ w − 2 and y0 ≤ h − 2 (interior test), so p + stride + 1 <
                // stride × h ≤ y.len(). cxs ≤ (w − 1 + 0.5)/2 < w/2 and cys < h/2, so
                // q + 1 < stride × h/2 ≤ uv.len(). Both lengths are asserted above.
                let (l00, l01, l10, l11, cb, cr) = unsafe {
                    (
                        *yp.get_unchecked(p) as u32,
                        *yp.get_unchecked(p + 1) as u32,
                        *yp.get_unchecked(p + stride) as u32,
                        *yp.get_unchecked(p + stride + 1) as u32,
                        *uvp.get_unchecked(q) as f32,
                        *uvp.get_unchecked(q + 1) as f32,
                    )
                };
                let (wx, wy) = (wx as u32, wy as u32);
                let top = l00 * (256 - wx) + l01 * wx;
                let bot = l10 * (256 - wx) + l11 * wx;
                let yv = (top * (256 - wy) + bot * wy) as f32 * (1.0 / 65536.0);
                let [r, g, b] = ycbcr_to_rgb(yv, cb, cr);
                r_out[i] = r * sc + bi;
                g_out[i] = g * sc + bi;
                b_out[i] = b * sc + bi;
            } else {
                let (x, y) = (fx as f32 / ONE + 0.5, fy as f32 / ONE + 0.5);
                if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
                    r_out[i] = bi;
                    g_out[i] = bi;
                    b_out[i] = bi;
                } else {
                    let (yv, cb, cr) = sample_edge(frame, x, y);
                    let [r, g, b] = ycbcr_to_rgb(yv, cb, cr);
                    r_out[i] = r * sc + bi;
                    g_out[i] = g * sc + bi;
                    b_out[i] = b * sc + bi;
                }
            }
            fx += dux as i64;
            fy += duy as i64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, y: u8, cb: u8, cr: u8) -> Vec<u8> {
        let mut d = vec![y; w * h];
        for _ in 0..w * h / 4 {
            d.push(cb);
            d.push(cr);
        }
        d
    }

    #[test]
    fn solid_colours_convert() {
        let (w, h, n) = (64, 48, 8);
        let roi = Roi {
            cx: 32.0,
            cy: 24.0,
            size: 20.0,
            angle: 0.3,
        };
        let mut out = vec![0.0; 3 * n * n];
        // Mid grey, BT.601 limited: Y 126 → (126-16)*1.164/255 = 0.502.
        let d = solid(w, h, 126, 128, 128);
        warp_nv12(
            &Nv12::packed(&d, w, h).unwrap(),
            &roi,
            n,
            Norm::UNIT,
            &mut out,
        );
        assert!(
            out.iter().all(|&x| (x - 0.5022).abs() < 1.0 / 255.0),
            "{:?}",
            &out[..3]
        );
        // BT.601 limited red (Y 81, Cb 90, Cr 240) → ≈ (1, 0, 0).
        let d = solid(w, h, 81, 90, 240);
        warp_nv12(
            &Nv12::packed(&d, w, h).unwrap(),
            &roi,
            n,
            Norm::UNIT,
            &mut out,
        );
        let (r, g, b) = (out[0], out[n * n], out[2 * n * n]);
        assert!(r > 0.99 && g < 0.01 && b < 0.01, "{r} {g} {b}");
    }

    #[test]
    fn rotation_turns_a_horizontal_ramp_vertical() {
        // Luma = x (a left→right ramp). Unrotated: model u follows x. Rotated +90°: model +u maps to
        // frame +y (no change in luma), model +v maps to frame −x (luma falls).
        let (w, h, n) = (64, 64, 16);
        let mut d = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                d[y * w + x] = (16 + 3 * x) as u8;
            }
        }
        d.extend(std::iter::repeat_n(128u8, w * h / 2));
        let f = Nv12::packed(&d, w, h).unwrap();
        let mut out = vec![0.0; 3 * n * n];
        let g = |out: &[f32], u: usize, v: usize| out[n * n + v * n + u]; // green ≈ luma when chroma is neutral

        let roi = Roi {
            cx: 32.0,
            cy: 32.0,
            size: 32.0,
            angle: 0.0,
        };
        warp_nv12(&f, &roi, n, Norm::UNIT, &mut out);
        assert!(g(&out, 12, 8) > g(&out, 4, 8) + 0.1);
        assert!((g(&out, 8, 12) - g(&out, 8, 4)).abs() < 1e-3);

        let roi = Roi {
            angle: std::f32::consts::FRAC_PI_2,
            ..roi
        };
        warp_nv12(&f, &roi, n, Norm::UNIT, &mut out);
        assert!((g(&out, 12, 8) - g(&out, 4, 8)).abs() < 1e-3);
        assert!(g(&out, 8, 12) + 0.1 < g(&out, 8, 4));
    }

    #[test]
    fn roi_maps_round_trip_and_hit_corners() {
        let roi = Roi {
            cx: 100.0,
            cy: 80.0,
            size: 50.0,
            angle: -0.7,
        };
        for (u, v) in [(0.0, 0.0), (128.0, 0.0), (37.5, 200.25), (256.0, 256.0)] {
            let (x, y) = roi.to_frame(256, u, v);
            let (u2, v2) = roi.from_frame(256, x, y);
            assert!((u - u2).abs() < 1e-3 && (v - v2).abs() < 1e-3);
        }
        let (x, y) = roi.to_frame(256, 128.0, 128.0);
        assert!((x - 100.0).abs() < 1e-4 && (y - 80.0).abs() < 1e-4);
        let unrot = Roi { angle: 0.0, ..roi };
        assert_eq!(unrot.to_frame(256, 0.0, 0.0), (75.0, 55.0));
    }

    #[test]
    fn fixed_point_interior_matches_the_float_sampler() {
        // Pseudo-random texture; compare every interior output pixel with `sample_edge` (float,
        // clamped — identical maths away from the edges) at the same position.
        let (w, h, n) = (96, 80, 32);
        let mut seed = 0x2545_f491_u32;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 24) as u8
        };
        let d: Vec<u8> = (0..w * h * 3 / 2).map(|_| rnd()).collect();
        let f = Nv12::packed(&d, w, h).unwrap();
        let roi = Roi {
            cx: 47.3,
            cy: 41.9,
            size: 44.0,
            angle: 0.37,
        };
        let mut out = vec![0.0; 3 * n * n];
        warp_nv12(&f, &roi, n, Norm::UNIT, &mut out);
        let mut worst = 0.0f32;
        for v in 0..n {
            for u in 0..n {
                let (x, y) = roi.to_frame(n, u as f32 + 0.5, v as f32 + 0.5);
                let (yv, cb, cr) = sample_edge(&f, x, y);
                let want = ycbcr_to_rgb(yv, cb, cr);
                for (ch, w) in want.iter().enumerate() {
                    worst = worst.max((out[ch * n * n + v * n + u] - w).abs());
                }
            }
        }
        // 8-bit bilinear weights: luma error ≤ ~1 code value → ≤ 1.164·2.017/255-ish per channel.
        assert!(worst < 3.0 / 255.0, "worst channel error {worst}");
    }

    #[test]
    fn outside_the_frame_is_black() {
        let (w, h, n) = (32, 32, 8);
        let d = solid(w, h, 200, 128, 128);
        let mut out = vec![9.0; 3 * n * n];
        let roi = Roi {
            cx: -100.0,
            cy: -100.0,
            size: 16.0,
            angle: 0.0,
        };
        warp_nv12(
            &Nv12::packed(&d, w, h).unwrap(),
            &roi,
            n,
            Norm {
                scale: 2.0,
                bias: -1.0,
            },
            &mut out,
        );
        assert!(out.iter().all(|&x| x == -1.0));
    }
}
