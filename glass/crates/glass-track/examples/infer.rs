//! Inference smoke + timing (Plan 04 T1): load each model, print its I/O, time repeated runs on a
//! constant input.
//!
//!   cargo run --release -p glass-track --example infer -- --threads 1

use std::path::PathBuf;
use std::time::Instant;

use anyhow::Result;
use clap::Parser;
use glass_track::backend::{Backend, OrtBackend, OrtOptions};

#[derive(Debug, Parser)]
struct Args {
    /// Directory holding the fetched models (tools/fetch_models.sh).
    #[arg(long, default_value = "models")]
    models: PathBuf,
    /// Intra-op threads.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Disable intra-op spinning.
    #[arg(long)]
    no_spin: bool,
    /// Timed runs per model (after 20 warm-up runs).
    #[arg(long, default_value_t = 1000)]
    runs: usize,
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

fn main() -> Result<()> {
    // ort logs every graph transform at INFO; keep it to warnings unless RUST_LOG says otherwise.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,ort=warn"));
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .init();
    let args = Args::parse();
    let opts = OrtOptions {
        intra_threads: args.threads,
        spinning: !args.no_spin,
        worker_cpus: 0,
        rewrite_prelu: true,
    };
    println!(
        "threads {} spinning {} runs {}",
        opts.intra_threads, opts.spinning, args.runs
    );

    for file in ["face_detector.onnx", "face_landmarks_detector.onnx"] {
        let path = args.models.join(file);
        let t_load = Instant::now();
        let mut m = OrtBackend::load(&path, opts)?;
        let load_ms = t_load.elapsed().as_secs_f64() * 1e3;
        println!("{file}  (load {load_ms:.0} ms)");
        let i = m.input_info();
        println!("  in   {:<28} {:?}", i.name, i.shape);
        for o in m.output_info() {
            println!("  out  {:<28} {:?}", o.name, o.shape);
        }

        m.input_mut().fill(0.5);
        for _ in 0..20 {
            m.run()?;
        }
        let mut ms = Vec::with_capacity(args.runs);
        for _ in 0..args.runs {
            let t = Instant::now();
            m.run()?;
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "  time ms  p50 {:.3}  p90 {:.3}  p99 {:.3}  max {:.3}",
            pct(&ms, 0.5),
            pct(&ms, 0.9),
            pct(&ms, 0.99),
            ms[ms.len() - 1]
        );
        for (k, o) in m.output_info().iter().enumerate() {
            let v = m.output(k);
            let (lo, hi) = v
                .iter()
                .fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
            println!(
                "  out  {:<28} range [{lo:.3}, {hi:.3}] (constant 0.5 input)",
                o.name
            );
        }
    }
    Ok(())
}
