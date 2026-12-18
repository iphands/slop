//! Run the tracker on NV12 dumps, draw the 478 landmarks, time tracked steps (Plan 04 T5).
//!
//!   cargo run --release -p glass-track --example track -- captures/frame_*_640x480.nv12 \
//!       --out-dir captures/p4_lm

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use glass_track::backend::{OrtBackend, OrtOptions};
use glass_track::detect::Detector;
use glass_track::landmarks::{LandmarkModel, Landmarks, idx};
use glass_track::tracker::Tracker;
use glass_track::warp::{Norm, Nv12, ycbcr_to_rgb};

#[derive(Debug, Parser)]
struct Args {
    inputs: Vec<PathBuf>,
    #[arg(long, default_value = "640x480")]
    size: String,
    #[arg(long, default_value = "models")]
    models: PathBuf,
    #[arg(long)]
    out_dir: PathBuf,
    /// Landmark input scaling: unit (0..1) or signed (−1..1).
    #[arg(long, default_value = "unit")]
    norm: String,
    #[arg(long, default_value_t = 4)]
    threads: usize,
    /// Tracked steps to time on the first input.
    #[arg(long, default_value_t = 200)]
    bench: usize,
}

fn to_rgb(f: &Nv12<'_>) -> Vec<u8> {
    let mut px = Vec::with_capacity(f.width * f.height * 3);
    for y in 0..f.height {
        for x in 0..f.width {
            let q = (y / 2) * f.stride + (x / 2) * 2;
            let rgb = ycbcr_to_rgb(
                f.y[y * f.stride + x] as f32,
                f.uv[q] as f32,
                f.uv[q + 1] as f32,
            );
            px.extend(rgb.map(|v| (v * 255.0).round() as u8));
        }
    }
    px
}

fn dot(px: &mut [u8], w: usize, h: usize, x: f32, y: f32, r: i32, c: [u8; 3]) {
    for dy in -r..=r {
        for dx in -r..=r {
            let (xx, yy) = (x + dx as f32, y + dy as f32);
            if xx >= 0.0 && yy >= 0.0 && (xx as usize) < w && (yy as usize) < h {
                let i = (yy as usize * w + xx as usize) * 3;
                px[i..i + 3].copy_from_slice(&c);
            }
        }
    }
}

fn draw(px: &mut [u8], w: usize, h: usize, l: &Landmarks) {
    for p in &l.pts[..468] {
        dot(px, w, h, p[0], p[1], 0, [0, 255, 0]);
    }
    for (base, c) in [(idx::IRIS_A, [255, 0, 0]), (idx::IRIS_B, [0, 120, 255])] {
        for p in &l.pts[base + 1..base + 5] {
            dot(px, w, h, p[0], p[1], 0, c);
        }
        let p = l.pts[base];
        dot(px, w, h, p[0], p[1], 2, c);
    }
    for i in [idx::EYE_CORNER_IMG_LEFT, idx::EYE_CORNER_IMG_RIGHT] {
        dot(px, w, h, l.pts[i][0], l.pts[i][1], 2, [255, 255, 0]);
    }
}

fn pct(v: &mut [u64], p: f64) -> f64 {
    v.sort_unstable();
    v[((v.len() - 1) as f64 * p).round() as usize] as f64 / 1e3
}

fn main() -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,ort=warn"));
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .init();
    let a = Args::parse();
    let (w, h) = a.size.split_once('x').context("--size WxH")?;
    let (w, h): (usize, usize) = (w.parse()?, h.parse()?);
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
    let mut lm = LandmarkModel::new(OrtBackend::load(
        &a.models.join("face_landmarks_detector.onnx"),
        opts,
    )?)?;
    lm.norm = match a.norm.as_str() {
        "unit" => Norm::UNIT,
        "signed" => Norm {
            scale: 2.0,
            bias: -1.0,
        },
        o => anyhow::bail!("--norm unit|signed, got {o}"),
    };
    let mut t = Tracker::new(det, lm);
    std::fs::create_dir_all(&a.out_dir)?;

    for path in &a.inputs {
        let data = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let frame = Nv12::packed(&data, w, h).context("file too small")?;
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        t.reset();
        let first = t.step(&frame)?.map(|l| l.presence);
        let det_us = t.times.detect_ns as f64 / 1e3;
        let second = t.step(&frame)?.cloned();
        let mut px = to_rgb(&frame);
        match (&first, &second) {
            (Some(p1), Some(l)) => {
                let (a_, b_) = (l.pts[idx::IRIS_A], l.pts[idx::IRIS_B]);
                println!(
                    "{name:<36} presence {p1:.3} → tracked {:.3}  roi ({:.0},{:.0}) {:.0} {:+.2} rad  iris {} ({:.0},{:.0})  {} ({:.0},{:.0})  detect {det_us:.0} us, tracked step: warp {:.0} us lm {:.0} us",
                    l.presence,
                    l.roi.cx,
                    l.roi.cy,
                    l.roi.size,
                    l.roi.angle,
                    idx::IRIS_A,
                    a_[0],
                    a_[1],
                    idx::IRIS_B,
                    b_[0],
                    b_[1],
                    t.times.warp_ns as f64 / 1e3,
                    t.times.landmarks_ns as f64 / 1e3,
                );
                draw(&mut px, w, h, l);
            }
            _ => println!(
                "{name:<36} no track (first {first:?}, tracked {:?})",
                second.map(|l| l.presence)
            ),
        }
        let out = a.out_dir.join(format!("{name}.ppm"));
        let mut f = std::fs::File::create(&out)?;
        write!(f, "P6\n{w} {h}\n255\n")?;
        f.write_all(&px)?;
    }

    if let Some(path) = a.inputs.first()
        && a.bench > 0
    {
        let data = std::fs::read(path)?;
        let frame = Nv12::packed(&data, w, h).context("file too small")?;
        t.reset();
        let (mut warp, mut lmt) = (Vec::new(), Vec::new());
        for _ in 0..a.bench {
            t.step(&frame)?;
            if !t.times.detected {
                warp.push(t.times.warp_ns);
                lmt.push(t.times.landmarks_ns);
            }
        }
        println!(
            "tracked steps on {}: n {}  warp p50 {:.0} us p99 {:.0} us  landmarks p50 {:.0} us p99 {:.0} us  detector runs {}",
            path.display(),
            warp.len(),
            pct(&mut warp, 0.5),
            pct(&mut warp, 0.99),
            pct(&mut lmt, 0.5),
            pct(&mut lmt, 0.99),
            t.detector_runs
        );
    }
    Ok(())
}
