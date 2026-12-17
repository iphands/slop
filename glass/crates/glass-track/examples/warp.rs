//! Crop a rotated ROI out of an NV12 dump and write it as PPM; time the warp (Plan 04 T3).
//!
//!   cargo run --release -p glass-track --example warp -- captures/frame_..._640x480.nv12 \
//!       --roi 320,240,300,0.3 --out captures/p4_crop.ppm

use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::Parser;
use glass_track::warp::{Norm, Nv12, Roi, warp_nv12};

#[derive(Debug, Parser)]
struct Args {
    /// Tightly packed NV12 file (`glass-probe --dump-nv12`).
    input: PathBuf,
    /// Frame size.
    #[arg(long, default_value = "640x480")]
    size: String,
    /// cx,cy,size,angle_rad (frame pixels).
    #[arg(long, default_value = "320,240,300,0")]
    roi: String,
    /// Model input side.
    #[arg(long, default_value_t = 256)]
    n: usize,
    #[arg(long)]
    out: PathBuf,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let (w, h) = a.size.split_once('x').context("--size WxH")?;
    let (w, h): (usize, usize) = (w.parse()?, h.parse()?);
    let r: Vec<f32> = a.roi.split(',').map(str::parse).collect::<Result<_, _>>()?;
    let [cx, cy, size, angle] = r[..] else {
        bail!("--roi needs cx,cy,size,angle")
    };
    let roi = Roi {
        cx,
        cy,
        size,
        angle,
    };
    let data = std::fs::read(&a.input).with_context(|| format!("read {}", a.input.display()))?;
    let frame = Nv12::packed(&data, w, h).context("file too small for --size")?;

    let mut out = vec![0.0f32; 3 * a.n * a.n];
    for _ in 0..20 {
        warp_nv12(&frame, &roi, a.n, Norm::UNIT, &mut out);
    }
    let mut us: Vec<f64> = (0..1000)
        .map(|_| {
            let t = Instant::now();
            warp_nv12(&frame, &roi, a.n, Norm::UNIT, &mut out);
            t.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    us.sort_by(f64::total_cmp);
    println!(
        "warp {}x{} from {w}x{h}: p50 {:.1} us  p99 {:.1} us",
        a.n, a.n, us[500], us[990]
    );

    let nn = a.n * a.n;
    let mut f = std::fs::File::create(&a.out)?;
    write!(f, "P6\n{} {}\n255\n", a.n, a.n)?;
    let px: Vec<u8> = (0..nn)
        .flat_map(|i| [out[i], out[nn + i], out[2 * nn + i]])
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect();
    f.write_all(&px)?;
    println!("wrote {}", a.out.display());
    Ok(())
}
