//! Detect-on-loss face tracker: the landmark ROI is carried from the previous frame's landmarks;
//! the detector runs only when there is no ROI, or when the carried ROI lost the face (then in the
//! same frame, so re-acquisition costs no extra frame).

use std::time::Instant;

use anyhow::Result;

use crate::backend::Backend;
use crate::detect::Detector;
use crate::landmarks::{LandmarkModel, Landmarks, roi_from_detection, roi_from_landmarks};
use crate::warp::{Nv12, Roi};

/// Where the time of the last [`Tracker::step`] went (ns). Zero for stages that did not run;
/// `warp_ns` / `landmarks_ns` sum both attempts when a lost track was re-detected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepTimes {
    pub detect_ns: u64,
    pub warp_ns: u64,
    pub landmarks_ns: u64,
    /// The detector ran in this step.
    pub detected: bool,
}

/// Face tracker over a detector and a landmark model.
#[derive(Debug)]
pub struct Tracker<D, L> {
    det: Detector<D>,
    lm: LandmarkModel<L>,
    roi: Option<Roi>,
    lms: Landmarks,
    /// Minimum landmark presence to keep the track (0..1).
    pub presence_min: f32,
    /// Detector runs since construction.
    pub detector_runs: u64,
    /// Timings of the last step.
    pub times: StepTimes,
}

fn ns(t: Instant) -> u64 {
    t.elapsed().as_nanos() as u64
}

impl<D: Backend, L: Backend> Tracker<D, L> {
    pub fn new(det: Detector<D>, lm: LandmarkModel<L>) -> Self {
        Self {
            det,
            lm,
            roi: None,
            lms: Landmarks::new(),
            presence_min: 0.5,
            detector_runs: 0,
            times: StepTimes::default(),
        }
    }

    /// Whether a ROI is carried into the next frame.
    pub fn is_tracking(&self) -> bool {
        self.roi.is_some()
    }

    /// The ROI the next step's landmark run will use first (`None` = the next step detects).
    pub fn roi(&self) -> Option<Roi> {
        self.roi
    }

    /// Drop the track (the next step runs the detector).
    pub fn reset(&mut self) {
        self.roi = None;
    }

    /// Process one frame. `Some` when a face's landmarks were found in it.
    pub fn step(&mut self, frame: &Nv12<'_>) -> Result<Option<&Landmarks>> {
        self.times = StepTimes::default();
        if let Some(roi) = self.roi
            && self.landmarks_at(frame, roi)?
        {
            return Ok(Some(&self.lms));
        }
        self.roi = None;
        let t = Instant::now();
        let d = self.det.detect(frame)?;
        self.times.detect_ns = ns(t);
        self.times.detected = true;
        self.detector_runs += 1;
        let Some(d) = d else { return Ok(None) };
        if self.landmarks_at(frame, roi_from_detection(&d))? {
            Ok(Some(&self.lms))
        } else {
            Ok(None)
        }
    }

    /// Run the landmark model in `roi`; on success carry the next ROI and return true.
    fn landmarks_at(&mut self, frame: &Nv12<'_>, roi: Roi) -> Result<bool> {
        let t = Instant::now();
        self.lm.prepare(frame, &roi);
        self.times.warp_ns += ns(t);
        let t = Instant::now();
        self.lm.infer(&roi, &mut self.lms)?;
        self.times.landmarks_ns += ns(t);
        if self.lms.presence >= self.presence_min {
            self.roi = Some(roi_from_landmarks(&self.lms.pts));
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::backend::TensorInfo;
    use crate::landmarks::{NUM_LANDMARKS, idx};

    /// A backend that returns fixed outputs, counts runs, and whose first output's first value
    /// (or presence logit) can be changed from outside.
    #[derive(Debug)]
    struct Mock {
        input: TensorInfo,
        outputs: Vec<TensorInfo>,
        buf_in: Vec<f32>,
        bufs: Vec<Vec<f32>>,
        presence_logit: Option<Rc<Cell<f32>>>,
        runs: Rc<Cell<u32>>,
    }

    fn ti(name: &str, shape: &[usize]) -> TensorInfo {
        TensorInfo {
            name: name.into(),
            shape: shape.to_vec(),
            len: shape.iter().product(),
        }
    }

    impl Backend for Mock {
        fn input_info(&self) -> &TensorInfo {
            &self.input
        }
        fn output_info(&self) -> &[TensorInfo] {
            &self.outputs
        }
        fn input_mut(&mut self) -> &mut [f32] {
            &mut self.buf_in
        }
        fn run(&mut self) -> Result<()> {
            self.runs.set(self.runs.get() + 1);
            if let Some(p) = &self.presence_logit {
                self.bufs[1][0] = p.get();
            }
            Ok(())
        }
        fn output(&self, i: usize) -> &[f32] {
            &self.bufs[i]
        }
    }

    fn detector_mock(runs: Rc<Cell<u32>>) -> Mock {
        let outputs = vec![
            ti("box_coords_1", &[1, 512, 16]),
            ti("box_coords_2", &[1, 384, 16]),
            ti("box_scores_1", &[1, 512, 1]),
            ti("box_scores_2", &[1, 384, 1]),
        ];
        let mut bufs: Vec<Vec<f32>> = outputs.iter().map(|o| vec![0.0; o.len]).collect();
        bufs[2].fill(-10.0);
        bufs[3].fill(-10.0);
        // One face on anchor 272 (cell (8, 8) of the 16x16 grid): 64x64 px box, eyes ±16 px.
        let a = 272;
        bufs[2][a] = 5.0;
        let c = &mut bufs[0][a * 16..(a + 1) * 16];
        (c[2], c[3]) = (64.0, 64.0);
        (c[4], c[5], c[6], c[7]) = (-16.0, -8.0, 16.0, -8.0);
        Mock {
            input: ti("image", &[1, 3, 256, 256]),
            outputs,
            buf_in: vec![0.0; 3 * 256 * 256],
            bufs,
            presence_logit: None,
            runs,
        }
    }

    fn landmark_mock(presence: Rc<Cell<f32>>, runs: Rc<Cell<u32>>) -> Mock {
        let outputs = vec![
            ti("Identity", &[1, 1, 1, 1434]),
            ti("Identity_1", &[1, 1, 1, 1]),
            ti("Identity_2", &[1, 1]),
        ];
        let mut pts = vec![0.0; NUM_LANDMARKS * 3];
        // Points spread over the middle of the crop; eye corners level.
        for (i, p) in pts.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            p[0] = 88.0 + (i % 20) as f32 * 4.0;
            p[1] = 88.0 + (i / 20) as f32 * 3.0;
        }
        (
            pts[idx::EYE_CORNER_IMG_LEFT * 3],
            pts[idx::EYE_CORNER_IMG_LEFT * 3 + 1],
        ) = (100.0, 110.0);
        (
            pts[idx::EYE_CORNER_IMG_RIGHT * 3],
            pts[idx::EYE_CORNER_IMG_RIGHT * 3 + 1],
        ) = (156.0, 110.0);
        Mock {
            input: ti("input_12", &[1, 3, 256, 256]),
            bufs: vec![pts, vec![0.0], vec![1.0]],
            outputs,
            buf_in: vec![0.0; 3 * 256 * 256],
            presence_logit: Some(presence),
            runs,
        }
    }

    #[test]
    fn detector_runs_only_without_a_track_and_on_loss() {
        let (det_runs, lm_runs) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let presence = Rc::new(Cell::new(5.0));
        let det = Detector::new(detector_mock(det_runs.clone())).unwrap();
        let lm = LandmarkModel::new(landmark_mock(presence.clone(), lm_runs.clone())).unwrap();
        let mut t = Tracker::new(det, lm);
        let data = vec![128u8; 640 * 480 * 3 / 2];
        let f = Nv12::packed(&data, 640, 480).unwrap();

        // 1: no track → detect, landmarks found, ROI carried.
        assert!(t.step(&f).unwrap().is_some());
        assert!(t.times.detected && t.is_tracking());
        assert!(t.roi().is_some_and(|r| r.size > 0.0));
        assert_eq!((det_runs.get(), lm_runs.get()), (1, 1));
        // 2, 3: tracking → no detector.
        for _ in 0..2 {
            assert!(t.step(&f).unwrap().is_some());
            assert!(!t.times.detected);
        }
        assert_eq!((det_runs.get(), lm_runs.get()), (1, 3));
        // 4: the face is lost → carried ROI fails, the detector runs in the same step, the retry
        // also fails → no landmarks, no track.
        presence.set(-5.0);
        assert!(t.step(&f).unwrap().is_none());
        assert!(t.times.detected && !t.is_tracking() && t.roi().is_none());
        assert_eq!((det_runs.get(), lm_runs.get()), (2, 5));
        // 5: the face is back → detect again, track resumes.
        presence.set(5.0);
        assert!(t.step(&f).unwrap().is_some());
        assert_eq!((det_runs.get(), lm_runs.get(), t.detector_runs), (3, 6, 3));
    }
}
