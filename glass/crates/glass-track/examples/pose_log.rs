//! Track a `.glassrec` clip offline and write every frame's pose as CSV (Plan 13 T2):
//! unfiltered and filtered viewpoint and head orientation, so filter lag is visible.
//!
//!   cargo run --release -p glass-track --example pose_log -- captures/rec_<date>_turns.glassrec \
//!       --out captures/p13_pose_turns.csv
//!
//! With a `<clip>.cues` file, each `move` cue starts a new take (`glass-probe --prompts turns`
//! drops the waiting time), and the clock jumps far ahead there, which makes the One Euro filter
//! take the next sample as-is (its smoothing factor goes to 1 as dt grows).

use std::io::{BufWriter, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use glass_capture::Clip;
use glass_track::backend::OrtOptions;
use glass_track::config::TrackConfig;
use glass_track::filter::OneEuroParams;
use glass_track::pipeline::{Pipeline, Sample};
use glass_track::warp::Nv12;

#[derive(Debug, Parser)]
struct Args {
    clip: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long, default_value = "models")]
    models: PathBuf,
    #[arg(long, default_value_t = 4)]
    threads: usize,
    /// glass.toml (default: the usual lookup).
    #[arg(long)]
    config: Option<PathBuf>,
}

/// Seconds the clock jumps between takes.
const TAKE_JUMP_S: f64 = 1000.0;

fn cols(s: &Sample) -> String {
    let (v, d, h, q) = (s.viewpoint, s.viewpoint_vel, s.head_pos, s.head_quat);
    let n = [
        v.x, v.y, v.z, d.x, d.y, d.z, h.x, h.y, h.z, q.i, q.j, q.k, q.w,
    ];
    n.map(|x| format!("{x:.6}")).join(",")
}

fn main() -> Result<()> {
    let a = Args::parse();
    let clip = Clip::load(&a.clip, None).with_context(|| format!("load {}", a.clip.display()))?;
    let (w, h) = (clip.header.width as usize, clip.header.height as usize);
    let fps = clip.header.fps_milli as f64 / 1000.0;
    let cues: Vec<(u64, String)> =
        match std::fs::read_to_string(format!("{}.cues", a.clip.display())) {
            Ok(t) => t
                .lines()
                .map(|l| {
                    let (i, c) = l.split_once(' ').context("bad .cues line")?;
                    Ok((i.parse()?, c.to_string()))
                })
                .collect::<Result<_>>()?,
            Err(_) => Vec::new(),
        };
    let opts = OrtOptions {
        intra_threads: a.threads,
        spinning: true,
        worker_cpus: 0,
        rewrite_prelu: true,
    };
    let (cfg, _) = TrackConfig::load(a.config.as_deref())?;
    let raw_cfg = TrackConfig {
        filter: OneEuroParams {
            min_cutoff: 1e12,
            ..cfg.filter
        },
        ..cfg
    };
    let mut raw = Pipeline::load(&a.models, opts, &raw_cfg, w, h)?;
    let mut filt = Pipeline::load(&a.models, opts, &cfg, w, h)?;
    let mut out = BufWriter::new(std::fs::File::create(&a.out)?);
    let names = "vx,vy,vz,dx,dy,dz,hx,hy,hz,qx,qy,qz,qw";
    let pre = |p: &str| {
        names
            .split(',')
            .map(|n| format!("{p}{n}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    writeln!(
        out,
        "frame,take,cue,t_s,{},{},gaze_yaw,gaze_pitch,conf,rms_px",
        pre("r_"),
        pre("f_")
    )?;
    let (mut take, mut cue, mut lost) = (0u32, "-", 0u32);
    for i in 0..clip.len() {
        if let Some((_, c)) = cues.iter().find(|c| c.0 == i) {
            cue = c;
            take += (c == "move") as u32;
        }
        let t = i as f64 / fps + take as f64 * TAKE_JUMP_S;
        let f = Nv12::packed(clip.frame(i), w, h).context("clip frame too small")?;
        match (raw.process(&f, t)?, filt.process(&f, t)?) {
            (Some(r), Some(s)) => writeln!(
                out,
                "{i},{take},{cue},{t:.6},{},{},{:.5},{:.5},{:.3},{:.3}",
                cols(&r),
                cols(&s),
                r.gaze_yaw_pitch[0],
                r.gaze_yaw_pitch[1],
                r.confidence,
                r.rms_px
            )?,
            _ => lost += 1,
        }
    }
    out.flush()?;
    println!(
        "{}: {} frames at {fps:.2} fps, {take} takes, {lost} without a face -> {}",
        a.clip.display(),
        clip.len(),
        a.out.display()
    );
    Ok(())
}
