//! glassd — the glass tracking daemon.
//!
//! Sources: a camera (`--device`, default `auto`), tracked by `glass-track` unless `--no-track`,
//! or the synthetic head path (`--fake`). Whatever the source, the shape is the same: one hot
//! loop that builds a packet, stamps `t_publish_ns` and hands it to the non-blocking fan-out
//! [`Server`].

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use clap::Parser;
use glass_capture::{Exposure, Mode, Prefs, enumerate_modes, parse_mode, select_mode};
use glass_proto::Packet;
use glass_track::backend::OrtOptions;
use glass_track::config::TrackConfig;
use glass_track::pipeline::Pipeline;
use glassd::Server;
use rustix::time::{ClockId, Timespec, clock_gettime};

mod camera;
mod fake;

/// The build this binary came from: `<short-sha>[-dirty]`.
const GIT_SHA: &str = env!("GLASS_GIT_SHA");

#[derive(Debug, Parser)]
#[command(version = concat!(env!("CARGO_PKG_VERSION"), " (", env!("GLASS_GIT_SHA"), ")"))]
#[command(about = "glass tracking daemon: streams head/eye pose over a Unix socket")]
struct Args {
    /// Publish a synthetic head path instead of tracking a camera.
    #[arg(long, conflicts_with_all = ["device", "mode", "exposure"])]
    fake: bool,
    /// Camera: a /dev/videoN path, or `auto` (the first usable capture device). Default: auto.
    #[arg(long)]
    device: Option<String>,
    /// Camera mode override: WxH@fps[:FOURCC] (default: fastest small raw mode).
    #[arg(long, value_parser = parse_mode)]
    mode: Option<Mode>,
    /// Camera exposure: auto | locked | <microseconds> (best-effort; driver-dependent).
    #[arg(long)]
    exposure: Option<Exposure>,
    /// Camera MMAP buffers.
    #[arg(long, default_value_t = 3)]
    buffers: u32,
    /// Pin the hot thread to this CPU.
    #[arg(long)]
    cpu: Option<usize>,
    /// Packets per second in --fake mode.
    #[arg(long, default_value_t = 120.0)]
    rate: f64,
    /// Socket path (default: $GLASS_SOCKET, else $XDG_RUNTIME_DIR/glass/track.sock).
    #[arg(long)]
    socket: Option<PathBuf>,
    /// Camera without tracking: capture-timestamped packets with no flags (plumbing checks).
    #[arg(long, conflicts_with = "fake")]
    no_track: bool,
    /// Directory holding the tracking models (`tools/fetch_models.sh`).
    #[arg(long, default_value = "models")]
    models: PathBuf,
    /// Intra-op threads per model session.
    #[arg(long, default_value_t = 4)]
    threads: usize,
    /// The camera delivers mirrored frames: true | false (overrides `[camera] mirrored`; default
    /// per driver, see `mirrored_by_default`).
    #[arg(long)]
    mirrored: Option<bool>,
    /// Config file (default: ./glass.toml, then $XDG_CONFIG_HOME/glass/glass.toml).
    #[arg(long)]
    config: Option<PathBuf>,
}

/// Whether a driver's frames are mirrored when nothing says otherwise. apple-isp (the M-series
/// FaceTime camera on Asahi): mirrored — the user saw left/right swapped with the unmirrored
/// assumption (Plan 04 T8, 2026-12-17), against T2's reading of instructed poses.
fn mirrored_by_default(driver: &str) -> bool {
    driver == "apple-isp"
}

fn now_ns() -> u64 {
    let t = clock_gettime(ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

/// Sleep until an absolute `CLOCK_MONOTONIC` time; returns early on a signal.
fn sleep_until(t_ns: u64) {
    let ts = Timespec {
        tv_sec: (t_ns / 1_000_000_000) as _,
        tv_nsec: (t_ns % 1_000_000_000) as _,
    };
    let _ = rustix::thread::clock_nanosleep_absolute(ClockId::Monotonic, &ts);
}

fn run_fake(server: &mut Server, rate: f64, stop: &AtomicBool) {
    let period_ns = (1e9 / rate) as u64;
    let start = now_ns();
    let mut next = start;
    let mut pkt = Packet::new_empty();
    let mut seq: u64 = 0;
    let (mut win_start, mut win_count) = (start, 0u64);

    while !stop.load(Ordering::Relaxed) {
        let now = now_ns();
        fake::fill(&mut pkt, (now - start) as f64 * 1e-9);
        pkt.seq = seq;
        // Synthetic: pretend the "frame" was captured 1 ms ago so latency fields are non-zero.
        pkt.t_capture_ns = now.saturating_sub(1_000_000);
        pkt.cam_fps_milli = (rate * 1000.0) as u32;
        pkt.t_publish_ns = now_ns();
        server.publish(&pkt);
        seq += 1;
        win_count += 1;

        if now - win_start >= 5_000_000_000 {
            let hz = win_count as f64 / ((now - win_start) as f64 * 1e-9);
            tracing::info!(
                rate_hz = format_args!("{hz:.1}"),
                clients = server.client_count(),
                dropped_total = server.total_dropped(),
                "fake source"
            );
            (win_start, win_count) = (now, 0);
        }

        next += period_ns;
        let after = now_ns();
        if next <= after {
            next = after; // fell behind: don't burst to catch up
        } else {
            sleep_until(next);
        }
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,ort=warn")),
        )
        .init();
    let args = Args::parse();
    let path = args.socket.unwrap_or_else(glass_proto::socket_path);
    tracing::info!(
        "glassd {} ({GIT_SHA}) socket={}",
        env!("CARGO_PKG_VERSION"),
        path.display()
    );

    if args.fake && !(args.rate.is_finite() && args.rate > 0.0 && args.rate <= 10_000.0) {
        bail!("--rate must be in (0, 10000]");
    }
    // Resolve the camera before binding, so a missing camera fails without touching the socket.
    let cam = if args.fake {
        None
    } else {
        let dev = match args.device.as_deref() {
            None | Some("auto") => {
                glass_capture::auto_device()
                    .context("no usable capture device (try --device /dev/videoN, or --fake)")?
                    .path
            }
            Some(p) => PathBuf::from(p),
        };
        let mode = match args.mode {
            Some(m) => m,
            None => {
                let d = v4l::Device::with_path(&dev)
                    .with_context(|| format!("opening {}", dev.display()))?;
                let modes = enumerate_modes(&d, &Prefs::default())?;
                select_mode(&modes, &Prefs::default())
                    .with_context(|| format!("{}: no usable raw mode", dev.display()))?
            }
        };
        tracing::info!(device = %dev.display(), %mode, "camera selected");
        Some((dev, mode))
    };
    // Load the models before binding too: a missing model fails fast, naming the fetch script.
    let tracking = match &cam {
        Some((dev, mode)) if !args.no_track => {
            anyhow::ensure!(
                &mode.fourcc == b"NV12",
                "tracking needs an NV12 mode, got {mode} (pass --mode WxH@fps:NV12, or --no-track)"
            );
            let (mut cfg, from) = TrackConfig::load(args.config.as_deref())?;
            let driver = glass_capture::list_devices()
                .into_iter()
                .find(|d| d.path == *dev)
                .map(|d| d.driver)
                .unwrap_or_default();
            cfg.mirrored = Some(
                args.mirrored
                    .or(cfg.mirrored)
                    .unwrap_or_else(|| mirrored_by_default(&driver)),
            );
            tracing::info!(driver, mirrored = cfg.mirrored, "camera orientation");
            tracing::info!(
                config = %from.as_deref().map_or("defaults".into(), |p| p.display().to_string()),
                hfov_deg = cfg.hfov_deg,
                mount_configured = cfg.mount_configured,
                filter = ?cfg.filter,
                "tracking config"
            );
            let opts = OrtOptions {
                intra_threads: args.threads.max(1),
                spinning: true,
            };
            let p = Pipeline::load(
                &args.models,
                opts,
                &cfg,
                mode.width as usize,
                mode.height as usize,
            )?;
            tracing::info!(models = %args.models.display(), threads = opts.intra_threads, "tracking models loaded");
            Some((p, cfg))
        }
        _ => None,
    };

    let stop = Arc::new(AtomicBool::new(false));
    for sig in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(sig, Arc::clone(&stop)).context("installing signal handler")?;
    }

    let mut server = Server::bind(&path).with_context(|| format!("binding {}", path.display()))?;
    // After bind: the accept thread keeps the default affinity; only this (hot) thread is pinned.
    if let Some(cpu) = args.cpu {
        let mut set = rustix::thread::CpuSet::new();
        set.set(cpu);
        match rustix::thread::sched_setaffinity(None, &set) {
            Ok(()) => tracing::info!(cpu, "hot thread pinned"),
            Err(e) => tracing::warn!(cpu, "could not pin hot thread: {e}"),
        }
    }
    let mut tracking = tracking;
    let result = match &cam {
        None => {
            tracing::info!(rate_hz = args.rate, "publishing synthetic head path");
            run_fake(&mut server, args.rate, &stop);
            Ok(())
        }
        Some((dev, mode)) => camera::run(
            &mut server,
            &camera::CameraOpts {
                path: dev,
                mode: *mode,
                exposure: args.exposure.unwrap_or(Exposure::Auto),
                buffers: args.buffers,
            },
            tracking.as_mut().map(|(p, c)| (p, c.mount_configured)),
            &stop,
        ),
    };
    tracing::info!("shutting down");
    drop(server); // unlinks the socket
    result
}
