//! Landmark-model run time by input content (Plan 04 T5 finding): constant inputs run ~1.7×
//! faster than any real or random image, so benchmarks must use real crops.
//!
//!   cargo run --release -p glass-track --example lm_timing -- captures/frame_..._centre_640x480.nv12 --threads 4
//!
//! `--gap-ms 25` reproduces glassd's 30 fps duty cycle; `--uclamp-min N` sets a clock floor (Plan 05).
//!
//! `--clip <file.glassrec>` (Plan 05 T11) times the model over every frame of a recorded clip
//! instead: an untimed tracking pre-pass finds the ROI each frame's landmark run uses, then the
//! timed loop warps each frame with its ROI (outside the timing) and times `run()` only.
//!
//! `--pin-threads` (Plan 05 T12) puts the main thread and each ORT pool worker on its own P-core.
//! `--profile <prefix>` (Plan 05 T5) runs ORT's per-node profiler on the timed session only and
//! prints the JSON's path; summarise it with `tools/ort_profile_summary.py`.
//! `--backend tract` (feature `tract`, Plan 05 T7) times the same model on tract instead of ORT.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Parser;
use glass_capture::Clip;
use glass_track::backend::{Backend, OrtBackend, OrtOptions};
use glass_track::detect::Detector;
use glass_track::landmarks::{LM_N, LandmarkModel};
use glass_track::pipeline::{DETECTOR_FILE, LANDMARKS_FILE};
use glass_track::tracker::Tracker;
use glass_track::warp::{Norm, Nv12, Roi, warp_nv12};

#[derive(Debug, Parser)]
struct Args {
    /// NV12 dump with a face (640x480). Give this or `--clip`.
    #[arg(required_unless_present = "clip", conflicts_with = "clip")]
    input: Option<PathBuf>,
    /// Recorded clip (`.glassrec`, Plan 08): time the model over all its frames.
    #[arg(long)]
    clip: Option<PathBuf>,
    /// Timed runs in `--clip` mode (default: one per tracked frame). Not with `input`: clap waives
    /// a `requires = "clip"` when `input` (which conflicts with `--clip`) is present.
    #[arg(long, conflicts_with = "input")]
    runs: Option<usize>,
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
    /// One P-core per run thread: the main thread on the first, each ORT pool worker on the next
    /// (Plan 05 T12). Fails when there are fewer P-cores than `--threads`.
    #[arg(long)]
    pin_threads: bool,
    /// Load the model file as it is (glassd rewrites PRelu at load by default; Plan 05 T8/T9).
    #[arg(long)]
    no_prelu_rewrite: bool,
    /// ORT profile of the timed session: file-name prefix (ORT adds a timestamp and `.json`).
    /// Single-frame mode profiles the real face crop only.
    #[arg(long)]
    profile: Option<PathBuf>,
    /// Inference backend for the timed model: ort | tract (`tract` needs `--features tract`).
    #[arg(long, default_value = "ort")]
    backend: String,
}

/// The timed landmark model on the chosen backend.
enum Timed {
    Ort(OrtBackend),
    #[cfg(feature = "tract")]
    Tract(glass_track::tract_backend::TractBackend),
}

impl Timed {
    fn inner(&self) -> &dyn Backend {
        match self {
            Timed::Ort(b) => b,
            #[cfg(feature = "tract")]
            Timed::Tract(b) => b,
        }
    }

    fn inner_mut(&mut self) -> &mut dyn Backend {
        match self {
            Timed::Ort(b) => b,
            #[cfg(feature = "tract")]
            Timed::Tract(b) => b,
        }
    }
}

impl Backend for Timed {
    fn input_info(&self) -> &glass_track::backend::TensorInfo {
        self.inner().input_info()
    }
    fn output_info(&self) -> &[glass_track::backend::TensorInfo] {
        self.inner().output_info()
    }
    fn input_mut(&mut self) -> &mut [f32] {
        self.inner_mut().input_mut()
    }
    fn run(&mut self) -> Result<()> {
        self.inner_mut().run()
    }
    fn output(&self, i: usize) -> &[f32] {
        self.inner().output(i)
    }
}

/// Load the timed landmark model on `--backend` (ORT with `--profile` when asked).
fn load_timed(a: &Args, opts: OrtOptions) -> Result<Timed> {
    let path = a.models.join(LANDMARKS_FILE);
    match a.backend.as_str() {
        "ort" => Ok(Timed::Ort(OrtBackend::load_profiled(
            &path,
            opts,
            a.profile.as_deref(),
        )?)),
        #[cfg(feature = "tract")]
        "tract" => {
            anyhow::ensure!(a.profile.is_none(), "--profile is ORT-only");
            let t = Instant::now();
            let b = glass_track::tract_backend::TractBackend::load(&path, a.threads)?;
            println!(
                "tract: loaded + optimised in {:.1} s, {} matmul thread(s)",
                t.elapsed().as_secs_f64(),
                a.threads
            );
            Ok(Timed::Tract(b))
        }
        other => anyhow::bail!(
            "--backend {other}: expected ort{}",
            if cfg!(feature = "tract") {
                " | tract"
            } else {
                " (build with --features tract for tract)"
            }
        ),
    }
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
    let plan = if a.pin_threads {
        let perf = glass_track::sched::perf_cpus();
        Some(
            glass_track::sched::pin_plan(&perf, a.threads).with_context(|| {
                format!("--pin-threads: {} threads, P-cores {perf:?}", a.threads)
            })?,
        )
    } else {
        None
    };
    let opts = OrtOptions {
        intra_threads: a.threads,
        spinning: true,
        worker_cpus: plan.map_or(0, |(_, mask)| mask),
        rewrite_prelu: !a.no_prelu_rewrite,
    };
    if let Some(clip) = &a.clip {
        return clip_mode(&a, clip, opts, plan);
    }
    let input = a.input.as_ref().expect("clap: input or --clip");
    let mut m = load_timed(&a, opts)?;
    pin_main(plan)?;
    let data = std::fs::read(input).with_context(|| format!("read {}", input.display()))?;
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
        if a.profile.is_some() && *label != "real face crop" {
            continue; // one input per profile, so its per-run numbers are not a blend
        }
        m.input_mut().copy_from_slice(input);
        for _ in 0..20 {
            m.run()?;
        }
        let mut us: Vec<f64> = (0..300)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(a.gap_ms));
                timed_run(&mut m)
            })
            .collect::<Result<_>>()?;
        us.sort_by(f64::total_cmp);
        println!(
            "  {label:<28} p50 {:>6.0} us  p99 {:>6.0} us",
            pct(&us, 50),
            pct(&us, 99)
        );
    }
    end_profile(&a, &mut m)
}

/// Write the profile, if one was started, and print where it went.
fn end_profile(a: &Args, m: &mut Timed) -> Result<()> {
    if let (Some(_), Timed::Ort(m)) = (&a.profile, m) {
        println!(
            "profile: {} (includes the 20 warm-up runs)",
            m.end_profiling()?
        );
    }
    Ok(())
}

/// Pin the calling thread per `plan` (after the session exists, so its workers keep their own
/// pins and do not inherit this one).
fn pin_main(plan: Option<(usize, u64)>) -> Result<()> {
    if let Some((main, mask)) = plan {
        glass_track::sched::pin_current_thread(main).context("sched_setaffinity")?;
        let workers: Vec<String> = glass_track::sched::mask_cpus(mask)
            .into_iter()
            .map(|c| format!("cpu{c}"))
            .collect();
        println!("pinned main=cpu{main} workers={}", workers.join(","));
    }
    Ok(())
}

/// One `run()`, in µs.
fn timed_run(m: &mut impl Backend) -> Result<f64> {
    let t = Instant::now();
    m.run()?;
    Ok(t.elapsed().as_secs_f64() * 1e6)
}

/// The `p`th percentile of sorted `us` (index `len·p/100`: 150 and 297 for 300 runs).
fn pct(us: &[f64], p: usize) -> f64 {
    us[us.len() * p / 100]
}

/// Runs slower than this are counted: the 2.2× slow mode sits at ~12.4 ms (Plan 05 T4).
const SLOW_US: f64 = 9000.0;

fn clip_mode(a: &Args, path: &Path, opts: OrtOptions, plan: Option<(usize, u64)>) -> Result<()> {
    let clip = Clip::load(path, None).with_context(|| format!("load {}", path.display()))?;
    let (w, h) = (clip.header.width as usize, clip.header.height as usize);
    let frame = |i: u64| Nv12::packed(clip.frame(i), w, h).context("clip frame size");

    // Untimed pre-pass: the ROI each frame's landmark run uses. Normally the ROI carried into the
    // step; on a re-detection frame, the ROI after it (the face's ROI in that same frame).
    let mut rois: Vec<(u64, Roi)> = Vec::with_capacity(clip.len() as usize);
    let mut redetections = 0;
    {
        let det = Detector::new(OrtBackend::load(&a.models.join(DETECTOR_FILE), opts)?)?;
        let lm = LandmarkModel::new(OrtBackend::load(&a.models.join(LANDMARKS_FILE), opts)?)?;
        let mut t = Tracker::new(det, lm);
        for i in 0..clip.len() {
            let before = t.roi();
            let found = t.step(&frame(i)?)?.is_some();
            redetections += usize::from(t.times.detected);
            let used = if t.times.detected { t.roi() } else { before };
            if let (true, Some(roi)) = (found, used) {
                rois.push((i, roi));
            }
        }
    } // the pre-pass sessions and their thread pools are gone before timing starts
    println!(
        "clip: {} frames, tracked {}, re-detections {redetections}",
        clip.len(),
        rois.len()
    );
    anyhow::ensure!(!rois.is_empty(), "no face tracked in {}", path.display());

    let mut m = load_timed(a, opts)?;
    pin_main(plan)?;
    let prepare = |m: &mut Timed, k: usize| -> Result<()> {
        let (i, roi) = rois[k % rois.len()];
        warp_nv12(&frame(i)?, &roi, LM_N, Norm::UNIT, m.input_mut());
        Ok(())
    };
    prepare(&mut m, 0)?;
    for _ in 0..20 {
        m.run()?;
    }
    let runs = a.runs.unwrap_or(rois.len());
    let mut us = Vec::with_capacity(runs);
    for k in 0..runs {
        prepare(&mut m, k)?;
        std::thread::sleep(Duration::from_millis(a.gap_ms));
        us.push(timed_run(&mut m)?);
    }
    let slow = us.iter().filter(|&&u| u > SLOW_US).count();
    us.sort_by(f64::total_cmp);
    println!("threads {} gap {} ms", a.threads, a.gap_ms);
    println!(
        "  {:<28} p50 {:>6.0} us  p99 {:>6.0} us  runs > {:.0} ms: {slow}/{runs}",
        format!("clip ({} frames)", rois.len()),
        pct(&us, 50),
        pct(&us, 99),
        SLOW_US / 1e3
    );
    end_profile(a, &mut m)
}
