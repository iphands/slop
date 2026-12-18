//! glassd — the glass tracking daemon.
//!
//! Sources: a camera (`--device`, default `auto`), tracked by `glass-track` unless `--no-track`,
//! a recorded clip tracked at a chosen rate (`--replay`, Plan 08), or the synthetic head path
//! (`--fake`). Whatever the source, the shape is the same: one hot
//! loop that builds a packet, stamps `t_publish_ns` and hands it to the non-blocking fan-out
//! [`Server`].

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use clap::Parser;
use glass_capture::{Exposure, Mode, Prefs, enumerate_modes, parse_mode, select_mode};
use glass_proto::Full;
use glass_track::backend::OrtOptions;
use glass_track::config::{TrackConfig, idle_close};
use glass_track::pipeline::Pipeline;
use glass_track::tuning::ViewTuning;
use glassd::Server;
use rustix::time::{ClockId, Timespec, clock_gettime};

mod camera;
mod fake;
mod replay;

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
    /// Clock floor for the tracking threads: `uclamp.min`, 0..=1024 (0 = none). At 1024 the
    /// landmark model runs at full clock under schedutil instead of starting each 30 fps frame at
    /// the idle clock (Plan 05 T1: 9.2 → 5.7 ms; 768 gives 7.0). Unprivileged. Ignored with --fake
    /// and --no-track.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(0..=1024))]
    uclamp_min: u32,
    /// One P-core per landmark-run thread: this (hot) thread on the first P-core, each ORT pool
    /// worker on the next (Plan 05 T12: when two share a core, the model runs ~2.2× slower for
    /// seconds at a time; pinned, replay p99 6.6 ms vs 12.9). true | false (default true).
    /// Skipped with a warning when there are fewer P-cores than --threads; `--cpu` turns it off.
    /// Ignored with --fake and --no-track.
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set, conflicts_with = "cpu")]
    pin_threads: bool,
    /// Rewrite each PRelu in the models into plain element-wise ops at load (exact; Plan 05 T8:
    /// the landmark model runs in about half the time). true | false (default true).
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    prelu_rewrite: bool,
    /// The camera delivers mirrored frames: true | false (overrides `[camera] mirrored`; default
    /// false).
    #[arg(long)]
    mirrored: Option<bool>,
    /// Share of the sideways / up-down eye motion kept when the head turns or nods, 0..=1: 1 = true
    /// window, 0 = only moving the head shifts the view (default 0.5). Overrides `[viewpoint]
    /// turn_gain`. Like the next two, it changes the corrected data that every client gets.
    #[arg(long, value_name = "G")]
    turn_gain: Option<f64>,
    /// Scale of the eye's distance change around --z-ref-mm, 0..=2: 1 = true window, less =
    /// leaning in or out zooms less (default 0.7). Overrides `[viewpoint] z_gain`.
    #[arg(long, value_name = "G")]
    z_gain: Option<f64>,
    /// The eye distance (mm) that --z-gain leaves alone (default 600). Overrides `[viewpoint]
    /// z_ref_mm`.
    #[arg(long, value_name = "MM")]
    z_ref_mm: Option<f64>,
    /// Close the camera after this many seconds without a client, >= 0 (default 30). It opens when
    /// one connects, which takes ~1.2 s on the M2. Overrides `[camera] idle_close_s`.
    #[arg(long, value_name = "SECONDS")]
    idle_close_s: Option<f64>,
    /// Config file (default: ./glass.toml, then $XDG_CONFIG_HOME/glass/glass.toml).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Track a recorded `.glassrec` clip (`glass-probe --record`) instead of the camera, looping
    /// forward and back. Loaded into RAM first; no camera is opened.
    #[arg(long, conflicts_with_all = ["fake", "device", "mode", "exposure", "no_track", "buffers"])]
    replay: Option<PathBuf>,
    /// Frames per second to replay at.
    #[arg(long, default_value_t = 30.0, requires = "replay")]
    replay_fps: f64,
    /// Replay only the first N frames of the clip.
    #[arg(long, requires = "replay")]
    replay_frames: Option<u64>,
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

/// Sets `uclamp.min` on the calling thread and logs what the kernel reports back (a cgroup clamp
/// can lower the effective value). Failure is logged, not fatal: tracking still works, slower.
/// `(main CPU, worker mask)` for `--pin-threads`, or `None` (warned) when it cannot apply.
fn pin_plan(threads: usize) -> Option<(usize, u64)> {
    let perf = glass_track::sched::perf_cpus();
    let plan = glass_track::sched::pin_plan(&perf, threads);
    if plan.is_none() {
        tracing::warn!(
            threads,
            ?perf,
            "--pin-threads: not enough P-cores; not pinning"
        );
    }
    plan
}

fn set_clock_floor(value: u32) {
    match glass_track::sched::set_uclamp_min(value).and_then(|()| glass_track::sched::uclamp_min())
    {
        Ok((req, eff)) => tracing::info!(
            uclamp_min = req,
            effective = eff,
            "hot path clock floor set"
        ),
        Err(e) => tracing::warn!(uclamp_min = value, "could not set the clock floor: {e}"),
    }
}

fn run_fake(server: &mut Server, rate: f64, mut tuning: ViewTuning, stop: &AtomicBool) {
    let period_ns = (1e9 / rate) as u64;
    let start = now_ns();
    let mut next = start;
    let mut out = Full::default();
    let mut seq: u64 = 0;
    let (mut win_start, mut win_count) = (start, 0u64);

    while !stop.load(Ordering::Relaxed) {
        let now = now_ns();
        fake::fill(&mut out, (now - start) as f64 * 1e-9, &tuning);
        let pkt = &mut out.packet;
        pkt.seq = seq;
        // Synthetic: pretend the "frame" was captured 1 ms ago so latency fields are non-zero.
        pkt.t_capture_ns = now.saturating_sub(1_000_000);
        pkt.cam_fps_milli = (rate * 1000.0) as u32;
        pkt.t_publish_ns = now_ns();
        server.publish(&out);
        server.poll_controls(|c| camera::apply_setting(&mut tuning, c, &out));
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
    if !(args.replay_fps.is_finite() && args.replay_fps > 0.0 && args.replay_fps <= 1000.0) {
        bail!("--replay-fps must be in (0, 1000]");
    }
    // `--fake` reads the config too: its path goes through the same corrections.
    let (mut cfg, cfg_from) = TrackConfig::load(args.config.as_deref())?;
    cfg.tuning.turn_gain = args.turn_gain.unwrap_or(cfg.tuning.turn_gain);
    cfg.tuning.z_gain = args.z_gain.unwrap_or(cfg.tuning.z_gain);
    cfg.tuning.z_ref = args.z_ref_mm.map_or(cfg.tuning.z_ref, |mm| mm / 1000.0);
    cfg.tuning.check()?;
    cfg.idle_close = match args.idle_close_s {
        Some(s) => idle_close(s).context("--idle-close-s")?,
        None => cfg.idle_close,
    };
    tracing::info!(
        config = %cfg_from.as_deref().map_or("defaults".into(), |p| p.display().to_string()),
        turn_gain = cfg.tuning.turn_gain,
        z_gain = cfg.tuning.z_gain,
        z_ref_mm = cfg.tuning.z_ref * 1e3,
        "viewpoint corrections (gain 1 = none)"
    );
    let idle = cfg.idle_close;
    // Load a replay clip before binding, so a bad file fails without touching the socket.
    let clip = match &args.replay {
        Some(p) => {
            let c = glass_capture::Clip::load(p, args.replay_frames)
                .with_context(|| format!("loading clip {}", p.display()))?;
            tracing::info!(
                "replay {} @ {} fps, {} frames {}x{} ({:.0} MB in RAM)",
                p.display(),
                args.replay_fps,
                c.len(),
                c.header.width,
                c.header.height,
                c.bytes() as f64 / 1e6
            );
            Some(c)
        }
        None => None,
    };
    // Resolve the camera before binding, so a missing camera fails without touching the socket.
    let cam = if args.fake || clip.is_some() {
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
                // Tracking has only been measured at 640x480 (apple-isp's smallest); a UVC camera
                // would otherwise get 320x240, too few pixels on the face (Plan 11).
                let track_prefs = Prefs {
                    min_width: 640,
                    min_height: 480,
                    ..Prefs::default()
                };
                (!args.no_track)
                    .then(|| select_mode(&modes, &track_prefs))
                    .flatten()
                    .or_else(|| select_mode(&modes, &Prefs::default()))
                    .with_context(|| format!("{}: no usable raw mode", dev.display()))?
            }
        };
        tracing::info!(device = %dev.display(), %mode, "camera selected");
        Some((dev, mode))
    };
    // Load the models before binding too: a missing model fails fast, naming the fetch script.
    let track_size = match (&cam, &clip) {
        (Some((_, mode)), _) if !args.no_track => {
            anyhow::ensure!(
                matches!(&mode.fourcc, b"NV12" | b"YUYV"),
                "tracking needs an NV12 or YUYV mode, got {mode} (pass --mode WxH@fps:NV12, \
                 --mode WxH@fps:YUYV, or --no-track)"
            );
            Some((mode.width as usize, mode.height as usize))
        }
        (_, Some(c)) => Some((c.header.width as usize, c.header.height as usize)),
        _ => None,
    };
    // `--pin-threads` layout, decided before the sessions load (their workers get pinned there).
    let mut pin: Option<(usize, u64)> = None;
    let tracking = match track_size {
        Some((width, height)) => {
            // Unmirrored unless told otherwise: the apple-isp feed is the camera's own view (Plan 04
            // T2; confirmed by the user's live A/B, 2026-12-17).
            cfg.mirrored = Some(args.mirrored.or(cfg.mirrored).unwrap_or(false));
            tracing::info!(mirrored = cfg.mirrored, "camera orientation");
            tracing::info!(
                hfov_deg = cfg.hfov_deg,
                mount_configured = cfg.mount_configured,
                filter = ?cfg.filter,
                "tracking config"
            );
            // Before the sessions load: ORT's intra-op pool threads inherit this thread's clamp.
            set_clock_floor(args.uclamp_min);
            // clap does not apply `conflicts_with` to a default, so `--cpu` alone must win here.
            pin = (args.pin_threads && args.cpu.is_none())
                .then(|| pin_plan(args.threads.max(1)))
                .flatten();
            let opts = OrtOptions {
                intra_threads: args.threads.max(1),
                spinning: true,
                worker_cpus: pin.map_or(0, |(_, mask)| mask),
                rewrite_prelu: args.prelu_rewrite,
            };
            let p = Pipeline::load(&args.models, opts, &cfg, width, height)?;
            tracing::info!(models = %args.models.display(), threads = opts.intra_threads, "tracking models loaded");
            Some((p, cfg))
        }
        None => None,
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
    if let Some((main, mask)) = pin {
        let workers = glass_track::sched::mask_cpus(mask);
        match glass_track::sched::pin_current_thread(main) {
            Ok(()) => tracing::info!(main, ?workers, "threads pinned, one P-core each"),
            Err(e) => tracing::warn!(main, ?workers, "could not pin the hot thread: {e}"),
        }
    }
    let mut tracking = tracking;
    let result = match (&cam, &clip) {
        (_, Some(clip)) => replay::run(
            &mut server,
            clip,
            args.replay_fps,
            tracking
                .as_mut()
                .map(|(p, c)| (p, c.mount_configured))
                .context("replay needs the tracker")?,
            &stop,
        ),
        (None, None) => {
            tracing::info!(rate_hz = args.rate, "publishing synthetic head path");
            run_fake(&mut server, args.rate, cfg.tuning, &stop);
            Ok(())
        }
        (Some((dev, mode)), None) => camera::run(
            &mut server,
            &camera::CameraOpts {
                path: dev,
                mode: *mode,
                exposure: args.exposure.unwrap_or(Exposure::Auto),
                buffers: args.buffers,
                idle_close: idle,
            },
            tracking.as_mut().map(|(p, c)| (p, c.mount_configured)),
            &stop,
        ),
    };
    tracing::info!("shutting down");
    drop(server); // unlinks the socket
    result
}
