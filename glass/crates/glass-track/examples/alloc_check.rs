//! Heap allocations per tracked frame (Plan 04 T8, Open Question 2): a counting global allocator
//! around `Pipeline::process` on a dumped frame, after warm-up.
//!
//!   cargo run --release -p glass-track --example alloc_check -- captures/frame_..._centre_640x480.nv12

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use anyhow::{Context, Result};
use clap::Parser;
use glass_track::backend::OrtOptions;
use glass_track::config::TrackConfig;
use glass_track::pipeline::Pipeline;
use glass_track::warp::Nv12;

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: forwards every call to `System` unchanged; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(l.size() as u64, Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(n as u64, Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[derive(Debug, Parser)]
struct Args {
    /// NV12 dump with a face (640x480).
    input: PathBuf,
    #[arg(long, default_value = "models")]
    models: PathBuf,
    #[arg(long, default_value_t = 4)]
    threads: usize,
    #[arg(long, default_value_t = 200)]
    steps: u64,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let opts = OrtOptions {
        intra_threads: a.threads,
        spinning: true,
        worker_cpus: 0,
        rewrite_prelu: true,
    };
    let mut p = Pipeline::load(&a.models, opts, &TrackConfig::default(), 640, 480)?;
    let data = std::fs::read(&a.input).with_context(|| format!("read {}", a.input.display()))?;
    let f = Nv12::packed(&data, 640, 480).context("too small for 640x480")?;
    for i in 0..20 {
        p.process(&f, i as f64 / 30.0)?
            .context("no face in the warm-up")?;
    }
    let (n0, b0) = (ALLOCS.load(Relaxed), BYTES.load(Relaxed));
    let mut faces = 0u64;
    for i in 0..a.steps {
        faces += p.process(&f, (20 + i) as f64 / 30.0)?.is_some() as u64;
    }
    let (n, b) = (ALLOCS.load(Relaxed) - n0, BYTES.load(Relaxed) - b0);
    println!(
        "{} steps ({faces} with a face, detector runs {}): {n} allocations, {b} bytes = {:.1} allocs / {:.0} B per step",
        a.steps,
        p.tracker.detector_runs,
        n as f64 / a.steps as f64,
        b as f64 / a.steps as f64
    );
    Ok(())
}
