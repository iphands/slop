//! Landmark-model run time by input content (Plan 04 T5 finding): constant inputs run ~1.7×
//! faster than any real or random image, so benchmarks must use real crops.
//!
//!   cargo run --release -p glass-track --example lm_timing -- captures/frame_..._centre_640x480.nv12 --threads 4
//!
//! `--gap-ms 25` reproduces glassd's 30 fps duty cycle; `--uclamp-min N` sets a clock floor (Plan 05).

use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use glass_track::backend::{Backend, OrtBackend, OrtOptions};
use glass_track::warp::{Norm, Nv12, Roi, warp_nv12};

#[derive(Debug, Parser)]
struct Args {
    /// NV12 dump with a face (640x480).
    input: PathBuf,
    #[arg(long, default_value = "models")]
    models: PathBuf,
    #[arg(long, default_value_t = 4)]
    threads: usize,
    /// Face ROI: cx,cy,size,angle (frame pixels / radians).
    #[arg(long, default_value = "325.3,268.8,223.3,-0.043")]
    roi: String,
    /// Idle time between timed runs, ms. 0 = back to back; ~25 mimics glassd at 30 fps, where the
    /// cores idle between frames and schedutil lowers their clock (Plan 04 T9).
    #[arg(long, default_value_t = 0)]
    gap_ms: u64,
    /// Set this thread's `uclamp.min` (0..=1024) before the session loads, so ORT's pool threads
    /// inherit it (Plan 05). Unset = leave the scheduler alone.
    #[arg(long)]
    uclamp_min: Option<u32>,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let r: Vec<f32> = a.roi.split(',').map(str::parse).collect::<Result<_, _>>()?;
    let [cx, cy, size, angle] = r[..] else {
        anyhow::bail!("--roi cx,cy,size,angle")
    };
    if let Some(v) = a.uclamp_min {
        glass_track::sched::set_uclamp_min(v).context("sched_setattr(UTIL_CLAMP_MIN)")?;
        let (req, eff) = glass_track::sched::uclamp_min()?;
        println!("uclamp.min {req} (effective {eff})");
    }
    let opts = OrtOptions {
        intra_threads: a.threads,
        spinning: true,
    };
    let mut m = OrtBackend::load(&a.models.join("face_landmarks_detector.onnx"), opts)?;
    let data = std::fs::read(&a.input).with_context(|| format!("read {}", a.input.display()))?;
    let f = Nv12::packed(&data, 640, 480).context("file too small for 640x480")?;

    let n = m.input_info().len;
    let mut face = vec![0.0; n];
    warp_nv12(
        &f,
        &Roi {
            cx,
            cy,
            size,
            angle,
        },
        256,
        Norm::UNIT,
        &mut face,
    );
    let mut wall = vec![0.0; n];
    warp_nv12(
        &f,
        &Roi {
            cx: 100.0,
            cy: 100.0,
            size: 150.0,
            angle: 0.0,
        },
        256,
        Norm::UNIT,
        &mut wall,
    );
    let mut s = 0x2545_f491_u32;
    let noise: Vec<f32> = (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 8) as f32 / 16_777_216.0
        })
        .collect();
    let inputs: [(&str, Vec<f32>); 5] = [
        ("constant 0.0", vec![0.0; n]),
        ("constant 0.5", vec![0.5; n]),
        ("real face crop", face),
        ("real crop, no face (wall)", wall),
        ("uniform noise 0..1", noise),
    ];
    println!("threads {} gap {} ms", a.threads, a.gap_ms);
    for (label, input) in &inputs {
        m.input_mut().copy_from_slice(input);
        for _ in 0..20 {
            m.run()?;
        }
        let mut us: Vec<f64> = (0..300)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(a.gap_ms));
                let t = Instant::now();
                m.run().map(|_| t.elapsed().as_secs_f64() * 1e6)
            })
            .collect::<Result<_>>()?;
        us.sort_by(f64::total_cmp);
        println!(
            "  {label:<28} p50 {:>6.0} us  p99 {:>6.0} us",
            us[150], us[297]
        );
    }
    Ok(())
}
