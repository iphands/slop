//! One frame in, one tracking sample out: landmarks (`tracker.rs`) → head pose (`pose.rs`) → eyes
//! and gaze (`eyes.rs`) → screen frame (`frames.rs`) → One Euro and the viewpoint corrections
//! (`filter.rs`, `tuning.rs`). glassd's hot loop calls [`Pipeline::process`] once per frame and copies [`Sample`] into a packet.

use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
use nalgebra::{UnitQuaternion, Vector3};

use crate::backend::{Backend, OrtBackend, OrtOptions};
use crate::canonical::Canonical;
use crate::config::TrackConfig;
use crate::detect::Detector;
use crate::eyes::{EyeModel, gaze_yaw_pitch};
use crate::frames::{Mount, mirror_point, unmirror_pose};
use crate::landmarks::LandmarkModel;
use crate::pose::{Intrinsics, Pose, PoseSolver};
use crate::tracker::{StepTimes, Tracker};
use crate::tuning::{Corrector, Eyes, Measured, ViewTuning};
use crate::warp::Nv12;

/// Model files inside the models directory (`tools/fetch_models.sh`).
pub const DETECTOR_FILE: &str = "face_detector.onnx";
pub const LANDMARKS_FILE: &str = "face_landmarks_detector.onnx";
pub const CANONICAL_FILE: &str = "canonical_face_model.obj";

/// The vector type of [`Sample`]'s fields (re-exported so callers need no nalgebra dependency).
pub type Vec3 = Vector3<f64>;
/// The orientation type of [`Sample`]'s fields.
pub type Quat = UnitQuaternion<f64>;

/// A tracked frame, screen frame (m, rad).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Smoothed and corrected ([`ViewTuning`]): what a client renders from.
    pub eyes: Eyes,
    /// Smoothed, not corrected.
    pub smooth: Eyes,
    /// This frame's measurement, neither smoothed nor corrected.
    pub measured: Measured,
    /// Smoothed.
    pub head_pos: Vector3<f64>,
    pub head_quat: UnitQuaternion<f64>,
    /// Low accuracy; see [`gaze_yaw_pitch`].
    pub gaze_yaw_pitch: [f64; 2],
    /// Landmark presence score, 0..=1.
    pub confidence: f32,
    /// Both eyes were placed in front of the camera.
    pub eyes_valid: bool,
    /// Pose-fit RMS (px).
    pub rms_px: f64,
}

/// Per-frame stage costs (ns); zero for stages that did not run.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Times {
    pub step: StepTimes,
    pub solve_ns: u64,
    pub filter_ns: u64,
}

/// The whole per-frame tracking pipeline.
#[derive(Debug)]
pub struct Pipeline<D: Backend, L: Backend> {
    pub tracker: Tracker<D, L>,
    solver: PoseSolver,
    eyes: EyeModel,
    corrector: Corrector,
    mount: Mount,
    /// The camera delivers mirrored frames (`[camera] mirrored`).
    mirrored: bool,
    /// The last solved pose as seen in the image (mirrored or not): the solver's warm start.
    prev: Option<Pose>,
    pub times: Times,
}

impl Pipeline<OrtBackend, OrtBackend> {
    /// Load both models and the canonical face from `models`, for frames of `width`×`height`.
    pub fn load(
        models: &Path,
        opts: OrtOptions,
        cfg: &TrackConfig,
        width: usize,
        height: usize,
    ) -> Result<Self> {
        let need = |f: &str| {
            let p = models.join(f);
            anyhow::ensure!(
                p.is_file(),
                "{} is missing: run tools/fetch_models.sh (or pass --models <dir>)",
                p.display()
            );
            Ok(p)
        };
        let det = Detector::new(OrtBackend::load(&need(DETECTOR_FILE)?, opts)?)?;
        let lm = LandmarkModel::new(OrtBackend::load(&need(LANDMARKS_FILE)?, opts)?)?;
        let canonical = Canonical::load(&need(CANONICAL_FILE)?)?;
        Ok(Self::new(
            Tracker::new(det, lm),
            &canonical,
            cfg,
            width,
            height,
        ))
    }
}

impl<D: Backend, L: Backend> Pipeline<D, L> {
    pub fn new(
        tracker: Tracker<D, L>,
        canonical: &Canonical,
        cfg: &TrackConfig,
        width: usize,
        height: usize,
    ) -> Self {
        let intr = Intrinsics::from_hfov(width, height, cfg.hfov_deg);
        Self {
            tracker,
            solver: PoseSolver::new(canonical, intr),
            eyes: EyeModel::new(canonical),
            corrector: Corrector::new(cfg.tuning, cfg.filter),
            mount: cfg.mount,
            mirrored: cfg.mirrored.unwrap_or(false),
            prev: None,
            times: Times::default(),
        }
    }

    /// The correction settings; a change takes effect on the next frame.
    pub fn tuning_mut(&mut self) -> &mut ViewTuning {
        &mut self.corrector.tuning
    }

    pub fn tuning(&self) -> &ViewTuning {
        &self.corrector.tuning
    }

    /// Track one frame captured at `t_s` (seconds, any monotonic origin). `None` = no face.
    pub fn process(&mut self, frame: &Nv12<'_>, t_s: f64) -> Result<Option<Sample>> {
        self.times = Times::default();
        // Copy the few values needed (fixed-size, no allocation) so the tracker borrow ends here.
        let got = self.tracker.step(frame).context("tracker step")?.map(|l| {
            (
                PoseSolver::gather(&l.pts),
                EyeModel::iris_px(&l.pts),
                l.presence,
            )
        });
        self.times.step = self.tracker.times;
        let Some((uv, (ir, il), confidence)) = got else {
            self.lost();
            return Ok(None);
        };
        let t0 = Instant::now();
        let Some(sol) = self.solver.solve(&uv, self.prev.as_ref()) else {
            self.times.solve_ns = t0.elapsed().as_nanos() as u64;
            self.lost();
            return Ok(None);
        };
        let pose = sol.pose;
        self.prev = Some(pose);
        let mut eyes = self.eyes.place(&pose, &self.solver.intrinsics(), ir, il);
        let eyes_valid = eyes.right.z > 0.0 && eyes.left.z > 0.0;
        let mut gaze = gaze_yaw_pitch(&self.eyes, &pose, &eyes);
        let mut pose = pose;
        if self.mirrored {
            // Everything above was solved on the mirrored view: reflect it back. The model's
            // "right" eye of the reflected face is the user's left one.
            let (r, t) = unmirror_pose(&pose.r, &pose.t);
            pose = Pose { r, t };
            (eyes.right, eyes.left) = (mirror_point(&eyes.left), mirror_point(&eyes.right));
            gaze[0] = -gaze[0];
        }
        let m = self.mount;
        let (eye_r, eye_l) = (
            m.point_to_screen(&eyes.right),
            m.point_to_screen(&eyes.left),
        );
        let measured = Measured {
            viewpoint: (eye_r + eye_l) / 2.0,
            eye_l,
            eye_r,
            head_pos: m.point_to_screen(&pose.t),
            head_quat: m.head_to_screen(&pose.r),
        };
        let t1 = Instant::now();
        self.times.solve_ns = (t1 - t0).as_nanos() as u64;

        let c = self.corrector.update(t_s, &measured);
        self.times.filter_ns = t1.elapsed().as_nanos() as u64;
        Ok(Some(Sample {
            eyes: c.eyes,
            smooth: c.smooth,
            measured,
            head_pos: c.head_pos,
            head_quat: c.head_quat,
            gaze_yaw_pitch: gaze,
            confidence,
            eyes_valid,
            rms_px: sol.rms_px,
        }))
    }

    /// Forget the face: the next frame detects, and starts the filters afresh. For a gap in the
    /// frames, after which the last pose says nothing. The settings stay.
    pub fn reset(&mut self) {
        self.tracker.reset();
        self.lost();
    }

    fn lost(&mut self) {
        self.prev = None;
        self.corrector.reset();
    }
}
