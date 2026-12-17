//! BlazeFace (256x256, 896 anchors) face detection: letterbox the whole frame into the model,
//! decode boxes + 6 keypoints against fixed-size SSD anchors, sigmoid the score logits, keep the
//! best face after weighted non-maximum suppression. Runs only when the tracker has no face.
//!
//! Anchors (MediaPipe's 256x256 "back" SSD options): stride 16 → 16x16 cells × 2 anchors (512,
//! output `box_*_1`), stride 32 → 8x8 cells × 6 anchors (384, `box_*_2`); fixed size 1, centre
//! ((x + 0.5)/grid, (y + 0.5)/grid). Raw coordinates are offsets in 256-pixel model units.
//! Keypoints, in order: the person's right eye, left eye, nose tip, mouth centre, right ear
//! tragion, left ear tragion (MediaPipe face detection).

use anyhow::{Result, ensure};

use crate::backend::Backend;
use crate::warp::{Norm, Nv12, Roi, warp_nv12};

/// Model input side.
pub const DET_N: usize = 256;
/// Anchor count.
pub const NUM_ANCHORS: usize = 896;
/// Values per anchor: box (cx, cy, w, h) + 6 keypoints (x, y).
pub const COORDS: usize = 16;

/// Anchor centres in normalised model coordinates (0..1), output order.
pub fn anchors() -> Vec<[f32; 2]> {
    let mut a = Vec::with_capacity(NUM_ANCHORS);
    for (grid, per_cell) in [(16usize, 2usize), (8, 6)] {
        for y in 0..grid {
            for x in 0..grid {
                let c = [
                    (x as f32 + 0.5) / grid as f32,
                    (y as f32 + 0.5) / grid as f32,
                ];
                a.extend(std::iter::repeat_n(c, per_cell));
            }
        }
    }
    a
}

/// A detected face, in frame pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    pub score: f32,
    /// Box centre and size (axis-aligned in the frame).
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    /// Keypoints (see module docs for the order).
    pub kps: [[f32; 2]; 6],
}

/// Keypoint indices.
pub mod kp {
    pub const RIGHT_EYE: usize = 0;
    pub const LEFT_EYE: usize = 1;
    pub const NOSE: usize = 2;
    pub const MOUTH: usize = 3;
}

/// One decoded candidate in normalised model coordinates.
#[derive(Debug, Clone, Copy)]
struct Cand {
    score: f32,
    v: [f32; COORDS], // cx, cy, w, h, then keypoints, all normalised 0..1
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-100.0, 100.0)).exp())
}

fn iou(a: &[f32; COORDS], b: &[f32; COORDS]) -> f32 {
    let (ax0, ay0, ax1, ay1) = (
        a[0] - a[2] / 2.0,
        a[1] - a[3] / 2.0,
        a[0] + a[2] / 2.0,
        a[1] + a[3] / 2.0,
    );
    let (bx0, by0, bx1, by1) = (
        b[0] - b[2] / 2.0,
        b[1] - b[3] / 2.0,
        b[0] + b[2] / 2.0,
        b[1] + b[3] / 2.0,
    );
    let iw = (ax1.min(bx1) - ax0.max(bx0)).max(0.0);
    let ih = (ay1.min(by1) - ay0.max(by0)).max(0.0);
    let inter = iw * ih;
    let union = a[2] * a[3] + b[2] * b[3] - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

/// Decode raw outputs (`coords` = 896 × 16, `logits` = 896) into candidates above `min_score`.
/// `out` is cleared and reused (no allocation once it has grown).
fn decode(
    anchors: &[[f32; 2]],
    coords: &[f32],
    logits: &[f32],
    min_score: f32,
    out: &mut Vec<Cand>,
) {
    out.clear();
    let s = 1.0 / DET_N as f32;
    for (i, a) in anchors.iter().enumerate() {
        let score = sigmoid(logits[i]);
        if score < min_score {
            continue;
        }
        let r = &coords[i * COORDS..(i + 1) * COORDS];
        let mut v = [0.0; COORDS];
        v[0] = r[0] * s + a[0];
        v[1] = r[1] * s + a[1];
        v[2] = r[2] * s;
        v[3] = r[3] * s;
        for k in 0..6 {
            v[4 + 2 * k] = r[4 + 2 * k] * s + a[0];
            v[5 + 2 * k] = r[5 + 2 * k] * s + a[1];
        }
        out.push(Cand { score, v });
    }
}

/// MediaPipe-style weighted NMS, returning only the best cluster: the top-scoring candidate's
/// coordinates averaged with every candidate overlapping it by more than `iou_thresh`, weighted
/// by score.
fn best_weighted(cands: &mut [Cand], iou_thresh: f32) -> Option<Cand> {
    cands.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
    let top = *cands.first()?;
    let (mut acc, mut wsum) = ([0.0f32; COORDS], 0.0f32);
    for c in cands.iter().filter(|c| iou(&top.v, &c.v) > iou_thresh) {
        for (a, x) in acc.iter_mut().zip(c.v) {
            *a += x * c.score;
        }
        wsum += c.score;
    }
    acc.iter_mut().for_each(|a| *a /= wsum);
    Some(Cand {
        score: top.score,
        v: acc,
    })
}

/// The face detector: a backend plus its anchors and scratch.
#[derive(Debug)]
pub struct Detector<B> {
    backend: B,
    anchors: Vec<[f32; 2]>,
    coords: Vec<f32>,
    logits: Vec<f32>,
    cands: Vec<Cand>,
    pub min_score: f32,
    pub iou_thresh: f32,
    pub norm: Norm,
}

impl<B: Backend> Detector<B> {
    pub fn new(backend: B) -> Result<Self> {
        let i = backend.input_info();
        ensure!(
            i.shape == [1, 3, DET_N, DET_N],
            "detector input {:?}, expected [1, 3, 256, 256]",
            i.shape
        );
        let o = backend.output_info();
        let shapes: Vec<&[usize]> = o.iter().map(|t| t.shape.as_slice()).collect();
        ensure!(
            shapes == [&[1, 512, 16][..], &[1, 384, 16], &[1, 512, 1], &[1, 384, 1]],
            "detector outputs {shapes:?}, expected box_coords_1/2, box_scores_1/2"
        );
        Ok(Self {
            backend,
            anchors: anchors(),
            coords: vec![0.0; NUM_ANCHORS * COORDS],
            logits: vec![0.0; NUM_ANCHORS],
            cands: Vec::with_capacity(NUM_ANCHORS),
            min_score: 0.5,
            iou_thresh: 0.3,
            norm: Norm::UNIT,
        })
    }

    /// The square ROI that letterboxes the whole frame into the model.
    pub fn letterbox(width: usize, height: usize) -> Roi {
        Roi {
            cx: width as f32 / 2.0,
            cy: height as f32 / 2.0,
            size: width.max(height) as f32,
            angle: 0.0,
        }
    }

    /// Detect the best face in `frame`, if any scores ≥ `min_score`.
    pub fn detect(&mut self, frame: &Nv12<'_>) -> Result<Option<Detection>> {
        let roi = Self::letterbox(frame.width, frame.height);
        warp_nv12(frame, &roi, DET_N, self.norm, self.backend.input_mut());
        self.backend.run()?;
        // Concatenate the two heads in anchor order.
        let n1 = 512 * COORDS;
        self.coords[..n1].copy_from_slice(self.backend.output(0));
        self.coords[n1..].copy_from_slice(self.backend.output(1));
        self.logits[..512].copy_from_slice(self.backend.output(2));
        self.logits[512..].copy_from_slice(self.backend.output(3));
        decode(
            &self.anchors,
            &self.coords,
            &self.logits,
            self.min_score,
            &mut self.cands,
        );
        let Some(best) = best_weighted(&mut self.cands, self.iou_thresh) else {
            return Ok(None);
        };
        let n = DET_N as f32;
        let to_frame = |x: f32, y: f32| roi.to_frame(DET_N, x * n, y * n);
        let (cx, cy) = to_frame(best.v[0], best.v[1]);
        let k = roi.size; // normalised → frame pixels (no rotation in the letterbox)
        let mut kps = [[0.0; 2]; 6];
        for (j, p) in kps.iter_mut().enumerate() {
            let (x, y) = to_frame(best.v[4 + 2 * j], best.v[5 + 2 * j]);
            *p = [x, y];
        }
        Ok(Some(Detection {
            score: best.score,
            cx,
            cy,
            w: best.v[2] * k,
            h: best.v[3] * k,
            kps,
        }))
    }

    /// Highest raw score (after sigmoid) of the last run — for diagnostics.
    pub fn last_max_score(&self) -> f32 {
        sigmoid(self.logits.iter().copied().fold(f32::MIN, f32::max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_match_the_head_layout() {
        let a = anchors();
        assert_eq!(a.len(), NUM_ANCHORS);
        assert_eq!(a[0], [1.0 / 32.0, 1.0 / 32.0]); // first 16x16 cell, two anchors
        assert_eq!(a[1], a[0]);
        assert_eq!(a[2], [3.0 / 32.0, 1.0 / 32.0]);
        assert_eq!(a[511], [31.0 / 32.0, 31.0 / 32.0]);
        assert_eq!(a[512], [1.0 / 16.0, 1.0 / 16.0]); // first 8x8 cell, six anchors
        assert_eq!(a[517], a[512]);
        assert_eq!(a[518], [3.0 / 16.0, 1.0 / 16.0]);
        assert_eq!(a[895], [15.0 / 16.0, 15.0 / 16.0]);
    }

    #[test]
    fn decode_applies_anchor_offsets_and_threshold() {
        let a = anchors();
        let mut coords = vec![0.0; NUM_ANCHORS * COORDS];
        let mut logits = vec![-10.0; NUM_ANCHORS];
        // Anchor 600: offset +32 px in x, box 64x48 px, nose keypoint −16 px in y.
        let i = 600;
        logits[i] = 3.0;
        coords[i * COORDS] = 32.0;
        coords[i * COORDS + 2] = 64.0;
        coords[i * COORDS + 3] = 48.0;
        coords[i * COORDS + 4 + 2 * kp::NOSE + 1] = -16.0;
        let mut out = Vec::new();
        decode(&a, &coords, &logits, 0.5, &mut out);
        assert_eq!(out.len(), 1);
        let c = out[0];
        assert!((c.score - sigmoid(3.0)).abs() < 1e-6);
        assert!((c.v[0] - (a[i][0] + 0.125)).abs() < 1e-6);
        assert!((c.v[1] - a[i][1]).abs() < 1e-6);
        assert!((c.v[2] - 0.25).abs() < 1e-6 && (c.v[3] - 0.1875).abs() < 1e-6);
        assert!((c.v[5 + 2 * kp::NOSE] - (a[i][1] - 0.0625)).abs() < 1e-6);
    }

    #[test]
    fn weighted_nms_merges_overlaps_and_ignores_others() {
        let mk = |score: f32, cx: f32| {
            let mut v = [0.0; COORDS];
            (v[0], v[1], v[2], v[3]) = (cx, 0.5, 0.2, 0.2);
            Cand { score, v }
        };
        // Two overlapping boxes (0.9 at x 0.50, 0.6 at 0.52) merge; a lower one at 0.9 is ignored.
        let mut c = vec![mk(0.6, 0.52), mk(0.9, 0.50), mk(0.55, 0.9)];
        let best = best_weighted(&mut c, 0.3).unwrap();
        assert_eq!(best.score, 0.9);
        let want = (0.9 * 0.50 + 0.6 * 0.52) / 1.5;
        assert!((best.v[0] - want).abs() < 1e-6, "{}", best.v[0]);
        assert!(best_weighted(&mut [], 0.3).is_none());
    }
}
