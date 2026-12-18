//! Landmark parity between two landmark models over a recorded clip (Plan 05 Wave 2: "compare
//! landmarks over every 30th clip frame, max px difference"). The reference models track the clip
//! (untimed pre-pass, as `lm_timing --clip`); then both landmark models run on every `--every`-th
//! tracked frame with that frame's ROI, and the largest x/y difference in frame pixels is reported.
//! The reference loads its files untouched; the variant loads with the PRelu rewrite unless
//! `--variant-raw` (so `--variant models` checks the load-time rewrite itself).
//!
//!   cargo run --release -p glass-track --example lm_parity -- \
//!     --clip captures/rec_….glassrec --variant /path/to/dir/with/face_landmarks_detector.onnx

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use glass_capture::Clip;
use glass_track::backend::{OrtBackend, OrtOptions};
use glass_track::detect::Detector;
use glass_track::landmarks::{LandmarkModel, Landmarks};
use glass_track::pipeline::{DETECTOR_FILE, LANDMARKS_FILE};
use glass_track::tracker::Tracker;
use glass_track::warp::Nv12;

#[derive(Debug, Parser)]
struct Args {
    #[arg(long)]
    clip: PathBuf,
    /// Reference models (detector + landmarks).
    #[arg(long, default_value = "models")]
    models: PathBuf,
    /// Directory holding the variant `face_landmarks_detector.onnx`.
    #[arg(long)]
    variant: PathBuf,
    #[arg(long, default_value_t = 30)]
    every: usize,
    #[arg(long, default_value_t = 4)]
    threads: usize,
    /// Load the variant untouched too (no load-time PRelu rewrite).
    #[arg(long)]
    variant_raw: bool,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let clip = Clip::load(&a.clip, None).with_context(|| format!("load {}", a.clip.display()))?;
    let (w, h) = (clip.header.width as usize, clip.header.height as usize);
    let frame = |i: u64| Nv12::packed(clip.frame(i), w, h).context("clip frame size");
    let opts = OrtOptions {
        intra_threads: a.threads,
        rewrite_prelu: false,
        ..OrtOptions::default()
    };
    let vopts = OrtOptions {
        rewrite_prelu: !a.variant_raw,
        ..opts
    };
    let mut t = Tracker::new(
        Detector::new(OrtBackend::load(&a.models.join(DETECTOR_FILE), opts)?)?,
        LandmarkModel::new(OrtBackend::load(&a.models.join(LANDMARKS_FILE), opts)?)?,
    );
    let mut rois = Vec::new();
    for i in 0..clip.len() {
        let before = t.roi();
        let found = t.step(&frame(i)?)?.is_some();
        let used = if t.times.detected { t.roi() } else { before };
        if let (true, Some(roi)) = (found, used) {
            rois.push((i, roi));
        }
    }
    drop(t);
    let mut r = LandmarkModel::new(OrtBackend::load(&a.models.join(LANDMARKS_FILE), opts)?)?;
    let mut v = LandmarkModel::new(OrtBackend::load(&a.variant.join(LANDMARKS_FILE), vopts)?)?;
    let (mut lr, mut lv) = (Landmarks::new(), Landmarks::new());
    let (mut worst, mut worst_presence, mut diffs) = (0.0f32, 0.0f32, Vec::new());
    for &(i, roi) in rois.iter().step_by(a.every.max(1)) {
        let f = frame(i)?;
        r.prepare(&f, &roi);
        r.infer(&roi, &mut lr)?;
        v.prepare(&f, &roi);
        v.infer(&roi, &mut lv)?;
        let d = lr
            .pts
            .iter()
            .zip(&lv.pts)
            .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
            .fold(0.0f32, f32::max);
        worst = worst.max(d);
        worst_presence = worst_presence.max((lr.presence - lv.presence).abs());
        diffs.push(d);
    }
    diffs.sort_by(f32::total_cmp);
    println!(
        "parity over {} frames (every {} of {} tracked): max {worst:.4} px, median {:.4} px, max presence diff {worst_presence:.4}",
        diffs.len(),
        a.every,
        rois.len(),
        diffs[diffs.len() / 2]
    );
    Ok(())
}
