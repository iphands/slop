//! Run the face detector on NV12 dumps and draw the result (Plan 04 T4).
//!
//!   cargo run --release -p glass-track --example detect -- captures/frame_*_640x480.nv12 \
//!       --out-dir captures/p4_det

use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use glass_track::backend::{OrtBackend, OrtOptions};
use glass_track::detect::{Detection, Detector};
use glass_track::warp::{Norm, Nv12, ycbcr_to_rgb};

#[derive(Debug, Parser)]
struct Args {
    /// Tightly packed NV12 files.
    inputs: Vec<PathBuf>,
    #[arg(long, default_value = "640x480")]
    size: String,
    #[arg(long, default_value = "models")]
    models: PathBuf,
    #[arg(long)]
    out_dir: PathBuf,
    /// Model input scaling: unit (0..1) or signed (−1..1).
    #[arg(long, default_value = "unit")]
    norm: String,
    #[arg(long, default_value_t = 4)]
    threads: usize,
}

/// Full frame → RGB8 (for drawing only).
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

fn plot(px: &mut [u8], w: usize, h: usize, x: f32, y: f32, c: [u8; 3]) {
    if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h {
        let i = (y as usize * w + x as usize) * 3;
        px[i..i + 3].copy_from_slice(&c);
    }
}

fn draw(px: &mut [u8], w: usize, h: usize, d: &Detection) {
    let (x0, y0, x1, y1) = (
        d.cx - d.w / 2.0,
        d.cy - d.h / 2.0,
        d.cx + d.w / 2.0,
        d.cy + d.h / 2.0,
    );
    let green = [0, 255, 0];
    for t in 0..=400 {
        let f = t as f32 / 400.0;
        for o in [-1.0, 0.0, 1.0] {
            plot(px, w, h, x0 + (x1 - x0) * f, y0 + o, green);
            plot(px, w, h, x0 + (x1 - x0) * f, y1 + o, green);
            plot(px, w, h, x0 + o, y0 + (y1 - y0) * f, green);
            plot(px, w, h, x1 + o, y0 + (y1 - y0) * f, green);
        }
    }
    // right eye red, left eye blue, nose yellow, mouth magenta, ears cyan/white
    let colours = [
        [255, 0, 0],
        [0, 80, 255],
        [255, 255, 0],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    for (k, c) in d.kps.iter().zip(colours) {
        for dy in -3..=3 {
            for dx in -3..=3 {
                plot(px, w, h, k[0] + dx as f32, k[1] + dy as f32, c);
            }
        }
    }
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
    let backend = OrtBackend::load(
        &a.models.join("face_detector.onnx"),
        OrtOptions {
            intra_threads: a.threads,
            spinning: true,
            worker_cpus: 0,
            rewrite_prelu: true,
        },
    )?;
    let mut det = Detector::new(backend)?;
    det.norm = match a.norm.as_str() {
        "unit" => Norm::UNIT,
        "signed" => Norm {
            scale: 2.0,
            bias: -1.0,
        },
        o => anyhow::bail!("--norm unit|signed, got {o}"),
    };
    std::fs::create_dir_all(&a.out_dir)?;

    for path in &a.inputs {
        let data = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let frame = Nv12::packed(&data, w, h).context("file too small")?;
        let t = Instant::now();
        let d = det.detect(&frame)?;
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        match &d {
            Some(d) => println!(
                "{name:<40} face score {:.3}  box ({:.0},{:.0}) {:.0}x{:.0}  eyes R({:.0},{:.0}) L({:.0},{:.0})  {ms:.2} ms",
                d.score, d.cx, d.cy, d.w, d.h, d.kps[0][0], d.kps[0][1], d.kps[1][0], d.kps[1][1]
            ),
            None => println!(
                "{name:<40} no face (max score {:.3})  {ms:.2} ms",
                det.last_max_score()
            ),
        }
        let mut px = to_rgb(&frame);
        if let Some(d) = &d {
            draw(&mut px, w, h, d);
        }
        let out = a.out_dir.join(format!("{name}.ppm"));
        let mut f = std::fs::File::create(&out)?;
        write!(f, "P6\n{w} {h}\n255\n")?;
        f.write_all(&px)?;
    }
    Ok(())
}
