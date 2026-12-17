//! 478-point face landmarks (MediaPipe Face Landmarker v2 `face_landmarks_detector`, 256x256,
//! irises included) on a rotated ROI, mapped back to frame pixels.
//!
//! ROI rules follow MediaPipe's graphs (fetched 2026-12-17, `mediapipe/modules/face_landmark/`):
//! - from a detection (`face_detection_front_detection_to_roi.pbtxt`): the detection box, rotation
//!   from keypoint 0 → 1 (the eyes), scale 1.5, square on the long side;
//! - from landmarks (`face_landmark_landmarks_to_roi.pbtxt`): the axis-aligned bounding box of all
//!   landmarks, rotation from landmark 33 → 263 (outer eye corners), scale 1.5, square long side.
//!
//! Rotation: `angle = atan2(dy, dx)` of the start→end vector in image coordinates, which equals
//! MediaPipe's `target − atan2(−dy, dx)` with target 0 and is the [`Roi`] convention.

use anyhow::{Result, ensure};

use crate::backend::Backend;
use crate::detect::Detection;
use crate::warp::{Norm, Nv12, Roi, warp_nv12};

/// Model input side.
pub const LM_N: usize = 256;
/// Landmarks per face (468 mesh + 2 × 5 iris).
pub const NUM_LANDMARKS: usize = 478;

/// Landmark indices used by the tracker and the solver.
pub mod idx {
    /// Outer eye corner on the image-left side (MediaPipe's rotation start).
    pub const EYE_CORNER_IMG_LEFT: usize = 33;
    /// Outer eye corner on the image-right side (rotation end).
    pub const EYE_CORNER_IMG_RIGHT: usize = 263;
    /// Iris centres (each followed by 4 contour points).
    pub const IRIS_A: usize = 468;
    pub const IRIS_B: usize = 473;
}

const ROI_SCALE: f32 = 1.5;

/// Landmarks of one face in frame pixels; `z` is in the same pixel scale (relative depth,
/// negative toward the camera — MediaPipe convention).
#[derive(Debug, Clone)]
pub struct Landmarks {
    pub pts: Vec<[f32; 3]>,
    /// Face presence, 0..1 (sigmoid of the model's logit).
    pub presence: f32,
    /// The ROI the landmarks were computed in.
    pub roi: Roi,
}

impl Landmarks {
    pub fn new() -> Self {
        Self {
            pts: vec![[0.0; 3]; NUM_LANDMARKS],
            presence: 0.0,
            roi: Roi {
                cx: 0.0,
                cy: 0.0,
                size: 1.0,
                angle: 0.0,
            },
        }
    }
}

impl Default for Landmarks {
    fn default() -> Self {
        Self::new()
    }
}

/// A square ROI of side `scale × max(w, h)` centred on (`cx`, `cy`), rotated by the angle of the
/// vector `a → b`.
fn square_roi(cx: f32, cy: f32, w: f32, h: f32, a: [f32; 2], b: [f32; 2]) -> Roi {
    Roi {
        cx,
        cy,
        size: ROI_SCALE * w.max(h),
        angle: (b[1] - a[1]).atan2(b[0] - a[0]),
    }
}

/// ROI for the landmark model from a face detection.
pub fn roi_from_detection(d: &Detection) -> Roi {
    square_roi(d.cx, d.cy, d.w, d.h, d.kps[0], d.kps[1])
}

/// ROI for the next frame from this frame's landmarks.
pub fn roi_from_landmarks(pts: &[[f32; 3]]) -> Roi {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let a = pts[idx::EYE_CORNER_IMG_LEFT];
    let b = pts[idx::EYE_CORNER_IMG_RIGHT];
    square_roi(
        (x0 + x1) / 2.0,
        (y0 + y1) / 2.0,
        x1 - x0,
        y1 - y0,
        [a[0], a[1]],
        [b[0], b[1]],
    )
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-100.0, 100.0)).exp())
}

/// The landmark model on a backend.
#[derive(Debug)]
pub struct LandmarkModel<B> {
    backend: B,
    pub norm: Norm,
}

impl<B: Backend> LandmarkModel<B> {
    pub fn new(backend: B) -> Result<Self> {
        let i = backend.input_info();
        ensure!(
            i.shape == [1, 3, LM_N, LM_N],
            "landmark input {:?}, expected [1, 3, 256, 256]",
            i.shape
        );
        let o = backend.output_info();
        ensure!(
            o.len() >= 2 && o[0].len == NUM_LANDMARKS * 3 && o[1].len == 1,
            "landmark outputs {:?}, expected 1434 coordinates then a presence logit",
            o.iter().map(|t| &t.shape).collect::<Vec<_>>()
        );
        Ok(Self {
            backend,
            norm: Norm::UNIT,
        })
    }

    /// Warp `roi` out of `frame` into the model input (split from [`Self::infer`] for timing).
    pub fn prepare(&mut self, frame: &Nv12<'_>, roi: &Roi) {
        warp_nv12(frame, roi, LM_N, self.norm, self.backend.input_mut());
    }

    /// Run the model on the prepared input and write frame-pixel landmarks into `out`.
    pub fn infer(&mut self, roi: &Roi, out: &mut Landmarks) -> Result<()> {
        self.backend.run()?;
        let raw = self.backend.output(0);
        let z_scale = roi.size / LM_N as f32;
        for (p, r) in out.pts.iter_mut().zip(raw.as_chunks::<3>().0) {
            let (x, y) = roi.to_frame(LM_N, r[0], r[1]);
            *p = [x, y, r[2] * z_scale];
        }
        out.presence = sigmoid(self.backend.output(1)[0]);
        out.roi = *roi;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_roi_is_square_scaled_and_follows_the_eye_line() {
        let d = Detection {
            score: 0.9,
            cx: 100.0,
            cy: 80.0,
            w: 40.0,
            h: 30.0,
            kps: [
                [90.0, 70.0],
                [110.0, 80.0],
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
            ],
        };
        let r = roi_from_detection(&d);
        assert_eq!((r.cx, r.cy, r.size), (100.0, 80.0, 60.0));
        assert!((r.angle - 0.5f32.atan()).abs() < 1e-6); // eye line drops 10 over 20 → clockwise
    }

    #[test]
    fn landmark_roi_uses_the_bounding_box_and_eye_corners() {
        let mut pts = vec![[50.0, 50.0, 0.0]; NUM_LANDMARKS];
        pts[0] = [10.0, 20.0, 0.0];
        pts[1] = [90.0, 100.0, 0.0];
        pts[idx::EYE_CORNER_IMG_LEFT] = [30.0, 40.0, 0.0];
        pts[idx::EYE_CORNER_IMG_RIGHT] = [70.0, 40.0, 0.0];
        let r = roi_from_landmarks(&pts);
        assert_eq!((r.cx, r.cy, r.size, r.angle), (50.0, 60.0, 120.0, 0.0));
    }

    #[test]
    fn model_points_round_trip_through_the_roi() {
        // A landmark at model (u, v) must land where Roi::to_frame puts it; the ROI centre maps to
        // the model centre.
        let roi = Roi {
            cx: 320.0,
            cy: 240.0,
            size: 200.0,
            angle: 0.4,
        };
        let (x, y) = roi.to_frame(LM_N, 128.0, 128.0);
        assert!((x - 320.0).abs() < 1e-3 && (y - 240.0).abs() < 1e-3);
    }
}
