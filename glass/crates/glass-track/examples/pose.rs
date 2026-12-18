//! Track each NV12 dump, then solve 6DoF head pose against the canonical face (Plan 04 T6).
//!
//!   cargo run --release -p glass-track --example pose -- captures/frame_*_640x480.nv12
//!
//! Prints the OpenCV-camera-frame translation (x right in the image, y down, z forward; metres)
//! and the head's yaw/pitch/roll relative to facing the camera (degrees), plus the fit RMS.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use glass_track::backend::{OrtBackend, OrtOptions};
use glass_track::canonical::Canonical;
use glass_track::detect::Detector;
use glass_track::landmarks::LandmarkModel;
use glass_track::pose::{Intrinsics, PoseSolver};
use glass_track::tracker::Tracker;
use glass_track::warp::Nv12;
use nalgebra::{Matrix3, Rotation3};

#[derive(Debug, Parser)]
struct Args {
    /// NV12 dumps (640x480).
    inputs: Vec<PathBuf>,
    #[arg(long, default_value = "models")]
    models: PathBuf,
    #[arg(long, default_value_t = 4)]
    threads: usize,
    /// Horizontal field of view (README default 70°, uncalibrated).
    #[arg(long, default_value_t = 70.0)]
    hfov: f64,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let opts = OrtOptions {
        intra_threads: a.threads,
        spinning: true,
        worker_cpus: 0,
        rewrite_prelu: true,
    };
    let det = Detector::new(OrtBackend::load(
        &a.models.join("face_detector.onnx"),
        opts,
    )?)?;
    let lm = LandmarkModel::new(OrtBackend::load(
        &a.models.join("face_landmarks_detector.onnx"),
        opts,
    )?)?;
    let canonical = Canonical::load(&a.models.join("canonical_face_model.obj"))?;
    let solver = PoseSolver::new(&canonical, Intrinsics::from_hfov(640, 480, a.hfov));
    // Canonical → camera when facing the camera head-on: 180° about x.
    let facing = Matrix3::new(1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0);
    let mut tracker = Tracker::new(det, lm);
    println!("hfov {}°", a.hfov);
    for path in &a.inputs {
        let data = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let f = Nv12::packed(&data, 640, 480).context("too small for 640x480")?;
        tracker.reset();
        tracker.step(&f)?;
        let name = path.file_name().unwrap().to_string_lossy();
        let Some(l) = tracker.step(&f)? else {
            println!("{name:<44} no face");
            continue;
        };
        let uv = PoseSolver::gather(&l.pts);
        let Some(s) = solver.solve(&uv, None) else {
            println!("{name:<44} no pose");
            continue;
        };
        let rel = Rotation3::from_matrix_unchecked(s.pose.r * facing.transpose());
        // nalgebra: rotations about x, y, z = camera pitch (nod), yaw (turn), roll (tilt).
        let (pitch, yaw, roll) = rel.euler_angles();
        let t = s.pose.t;
        let warm = solver.solve(&uv, Some(&s.pose)).unwrap();
        println!(
            "{name:<44} t ({:+.3}, {:+.3}, {:.3}) m  yaw {:+5.1} pitch {:+5.1} roll {:+5.1}  rms {:.2} px  warm {} it",
            t.x,
            t.y,
            t.z,
            yaw.to_degrees(),
            pitch.to_degrees(),
            roll.to_degrees(),
            s.rms_px,
            warm.iters
        );
    }
    Ok(())
}
