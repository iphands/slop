//! Camera mode: newest frame → track → packet → publish, on the calling (hot) thread.
//!
//! With a [`Pipeline`], each frame is tracked: `FACE` when a head pose was solved, `EYES` when
//! both eyes were placed, `SCREEN_CAL` when `[camera] offset_mm` was configured; `PREDICTED` is
//! never set here. Without one (`--no-track`) packets carry `flags = 0`. Either way `t_capture_ns`
//! is the driver's monotonic buffer timestamp, so `glass-cat --stats` measures the true capture →
//! publish latency. glassd's own loop does not allocate (stage samples go into fixed rings sorted
//! in a pre-allocated scratch buffer); `ort`'s `Session::run` does, 8 small allocations per model
//! run (Plan 04 T8, `examples/alloc_check`).

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use glass_capture::convert::{nv12_len, yuyv_to_nv12};
use glass_capture::{Capture, Exposure, Mode, apply_exposure};
use glass_proto::{Control, Full, Packet, Raw, flags, raw_flags};
use glass_track::backend::OrtBackend;
use glass_track::pipeline::{Pipeline, Sample, Times};
use glass_track::tuning::ViewTuning;
use glass_track::warp::Nv12;
use glassd::Server;

use crate::now_ns;

/// Fixed-capacity ring of the latest stage samples (ns). Overwrites the oldest.
#[derive(Debug)]
pub struct StageRing {
    buf: Box<[u64]>,
    len: usize,
    next: usize,
}

impl StageRing {
    pub fn new(cap: usize) -> Self {
        Self {
            buf: vec![0; cap.max(1)].into_boxed_slice(),
            len: 0,
            next: 0,
        }
    }

    pub fn push(&mut self, v: u64) {
        self.buf[self.next] = v;
        self.next = (self.next + 1) % self.buf.len();
        self.len = (self.len + 1).min(self.buf.len());
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.next = 0;
    }

    /// Samples held (at most the capacity).
    pub fn len(&self) -> usize {
        self.len
    }

    /// (p50, p99, max) via nearest rank, sorting into `scratch` (capacity ≥ ring capacity, so
    /// this never allocates). `None` when empty.
    pub fn summary(&self, scratch: &mut Vec<u64>) -> Option<(u64, u64, u64)> {
        if self.len == 0 {
            return None;
        }
        scratch.clear();
        scratch.extend_from_slice(&self.buf[..self.len]);
        scratch.sort_unstable();
        let rank = |p: f64| scratch[((p * self.len as f64).ceil() as usize).clamp(1, self.len) - 1];
        Some((rank(0.50), rank(0.99), scratch[self.len - 1]))
    }
}

/// Exponential moving average of frame deltas → frames per second.
#[derive(Debug, Default)]
pub struct FpsEma {
    last_t: Option<u64>,
    mean_dt: Option<f64>,
}

impl FpsEma {
    const ALPHA: f64 = 0.1;

    pub fn update(&mut self, t_ns: u64) {
        if let Some(prev) = self.last_t
            && t_ns > prev
        {
            let dt = (t_ns - prev) as f64;
            self.mean_dt = Some(match self.mean_dt {
                Some(m) => m + Self::ALPHA * (dt - m),
                None => dt,
            });
        }
        self.last_t = Some(t_ns);
    }

    /// Milli-fps for `Packet::cam_fps_milli` (0 until two frames are seen).
    pub fn milli(&self) -> u32 {
        self.mean_dt.map_or(0, |dt| (1e12 / dt).round() as u32)
    }
}

/// Options for [`run`].
#[derive(Debug)]
pub struct CameraOpts<'a> {
    pub path: &'a Path,
    pub mode: Mode,
    pub exposure: Exposure,
    pub buffers: u32,
    /// Close the camera after this long without a client.
    pub idle_close: Duration,
}

const RING: usize = 1024;
const LOG_EVERY_NS: u64 = 5_000_000_000;

fn is_gone(e: &io::Error) -> bool {
    // ENODEV (19) from DQBUF after unplug; poll HUP/ERR surfaces as BrokenPipe.
    e.raw_os_error() == Some(19) || e.kind() == io::ErrorKind::BrokenPipe
}

/// The tracker, and whether the camera mount was configured (→ `SCREEN_CAL`).
pub type Tracking<'a> = (&'a mut Pipeline<OrtBackend, OrtBackend>, bool);

pub fn f3(v: &glass_track::pipeline::Vec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

/// Copy a tracked sample into the packet and the raw block's pose fields (screen frame, f32).
fn fill(out: &mut Full, s: &Sample, screen_cal: bool) {
    let pkt = &mut out.packet;
    pkt.flags = flags::FACE
        | if s.eyes_valid { flags::EYES } else { 0 }
        | if screen_cal { flags::SCREEN_CAL } else { 0 };
    pkt.head_pos = f3(&s.head_pos);
    let q = s.head_quat.coords; // nalgebra stores (i, j, k, w) = (x, y, z, w)
    pkt.head_quat = [q.x as f32, q.y as f32, q.z as f32, q.w as f32];
    pkt.eye_l = f3(&s.eyes.eye_l);
    pkt.eye_r = f3(&s.eyes.eye_r);
    pkt.viewpoint = f3(&s.eyes.viewpoint);
    pkt.viewpoint_vel = f3(&s.eyes.viewpoint_vel);
    pkt.gaze_yaw_pitch = [s.gaze_yaw_pitch[0] as f32, s.gaze_yaw_pitch[1] as f32];
    pkt.confidence = s.confidence;

    let raw = &mut out.raw;
    raw.fit_rms_px = s.rms_px as f32;
    raw.raw_viewpoint = f3(&s.measured.viewpoint);
    raw.raw_eye_l = f3(&s.measured.eye_l);
    raw.raw_eye_r = f3(&s.measured.eye_r);
    raw.raw_head_pos = f3(&s.measured.head_pos);
    let q = s.measured.head_quat.coords;
    raw.raw_head_quat = [q.x as f32, q.y as f32, q.z as f32, q.w as f32];
    raw.smooth_viewpoint = f3(&s.smooth.viewpoint);
    raw.smooth_viewpoint_vel = f3(&s.smooth.viewpoint_vel);
    raw.smooth_eye_l = f3(&s.smooth.eye_l);
    raw.smooth_eye_r = f3(&s.smooth.eye_r);
}

/// The raw block's settings: always filled, face or not.
pub fn fill_settings(raw: &mut Raw, t: &ViewTuning) {
    raw.turn_gain = t.turn_gain as f32;
    raw.turn_pivot = f3(&t.pivot_to_eyes);
    raw.z_gain = t.z_gain as f32;
    raw.z_ref = t.z_ref as f32;
}

/// A client's setting, applied from the next frame on. `last` is what was just published.
pub fn apply_setting(t: &mut ViewTuning, c: &Control, last: &Full) {
    let z = last.packet.has(flags::FACE);
    if t.apply(c, z.then_some(last.raw.smooth_viewpoint[2] as f64)) {
        tracing::info!(
            "a client changed the corrections, for all clients; to keep them, in glass.toml: \
             [viewpoint] turn_gain = {:.2}, z_gain = {:.2}, z_ref_mm = {:.0}",
            t.turn_gain,
            t.z_gain,
            t.z_ref * 1e3
        );
    }
}

/// The raw block's stage times.
fn fill_times(raw: &mut Raw, deliver_ns: u64, t: &Times) {
    let ns = |v: u64| v.min(u32::MAX as u64) as u32;
    raw.flags = if t.step.detected {
        raw_flags::DETECTED
    } else {
        0
    };
    raw.t_deliver_ns = ns(deliver_ns);
    raw.t_detect_ns = ns(t.step.detect_ns);
    raw.t_warp_ns = ns(t.step.warp_ns);
    raw.t_landmarks_ns = ns(t.step.landmarks_ns);
    raw.t_solve_ns = ns(t.solve_ns);
    raw.t_filter_ns = ns(t.filter_ns);
}

/// No face: clear the flags and every tracked field.
fn clear(out: &mut Full) {
    out.raw = Raw::new_empty();
    let pkt = &mut out.packet;
    let e = Packet::new_empty();
    pkt.flags = 0;
    pkt.head_pos = e.head_pos;
    pkt.head_quat = e.head_quat;
    pkt.eye_l = e.eye_l;
    pkt.eye_r = e.eye_r;
    pkt.viewpoint = e.viewpoint;
    pkt.viewpoint_vel = e.viewpoint_vel;
    pkt.gaze_yaw_pitch = e.gaze_yaw_pitch;
    pkt.confidence = 0.0;
}

/// The per-frame hot path shared by every frame source (camera, replay): track → packet →
/// publish, plus the stage rings and the 5 s log windows. Allocation-free per frame.
#[derive(Debug)]
pub struct FrameLoop<'a> {
    tracking: Option<Tracking<'a>>,
    // Stage rings: capture timestamp → DQBUF return, DQBUF return → packet built,
    // publish() call, and the end-to-end publish − capture.
    dq: StageRing,
    build: StageRing,
    send: StageRing,
    total: StageRing,
    // Tracking stages (only filled when tracking).
    warp: StageRing,
    det: StageRing,
    lm: StageRing,
    solve: StageRing,
    filt: StageRing,
    scratch: Vec<u64>,
    out: Full,
    fps: FpsEma,
    seq: u64,
    win_start: u64,
    win_frames: u64,
    win_drained: u64,
    win_gaps: u64,
    win_faces: u64,
    last_seq: Option<u32>,
    /// No client, so no work (Plan 15). Starts true: nobody is connected yet.
    paused: bool,
}

impl<'a> FrameLoop<'a> {
    pub fn new(tracking: Option<Tracking<'a>>) -> Self {
        Self {
            tracking,
            dq: StageRing::new(RING),
            build: StageRing::new(RING),
            send: StageRing::new(RING),
            total: StageRing::new(RING),
            warp: StageRing::new(RING),
            det: StageRing::new(RING),
            lm: StageRing::new(RING),
            solve: StageRing::new(RING),
            filt: StageRing::new(RING),
            scratch: Vec::with_capacity(RING),
            out: Full::default(),
            fps: FpsEma::default(),
            seq: 0,
            win_start: now_ns(),
            win_frames: 0,
            win_drained: 0,
            win_gaps: 0,
            win_faces: 0,
            last_seq: None,
            paused: true,
        }
    }

    /// Whether anyone is connected to publish to. Ask before any work on a frame: with no client
    /// the frame is dropped, untracked. The first wanted frame after a pause starts afresh, since
    /// the old face position, filter state and frame count say nothing about it; `seq` goes on.
    pub fn wanted(&mut self, server: &mut Server) -> bool {
        let wanted = server.accept_pending() > 0;
        if wanted == self.paused {
            self.paused = !wanted;
            if wanted {
                if let Some((pipe, _)) = &mut self.tracking {
                    pipe.reset();
                }
                self.fps = FpsEma::default();
                self.last_seq = None;
                self.reset_window(now_ns());
                tracing::info!("client connected: tracking");
            } else {
                tracing::info!("no clients: tracking paused");
            }
        }
        wanted
    }

    pub fn is_tracking(&self) -> bool {
        self.tracking.is_some()
    }

    /// One frame: `frame` is the image to track (`None` = no tracking: `flags = 0`), `t_cap` its
    /// capture time and `t_dq` when it was handed over (both `CLOCK_MONOTONIC` ns), `drv_seq` the
    /// source's frame sequence number (gaps are counted) and `drained` how many older frames were
    /// skipped to reach it.
    pub fn handle(
        &mut self,
        server: &mut Server,
        frame: Option<&Nv12<'_>>,
        t_cap: u64,
        t_dq: u64,
        drv_seq: u32,
        drained: u32,
    ) -> Result<()> {
        match (self.tracking.as_mut(), frame) {
            (Some((pipe, screen_cal)), Some(frame)) => {
                match pipe.process(frame, t_cap as f64 * 1e-9)? {
                    Some(s) => {
                        fill(&mut self.out, &s, *screen_cal);
                        self.win_faces += 1;
                    }
                    None => clear(&mut self.out),
                }
                let tm = pipe.times;
                fill_settings(&mut self.out.raw, pipe.tuning());
                fill_times(&mut self.out.raw, t_dq.saturating_sub(t_cap), &tm);
                if tm.step.detected {
                    self.det.push(tm.step.detect_ns);
                }
                if tm.step.landmarks_ns > 0 {
                    self.warp.push(tm.step.warp_ns);
                    self.lm.push(tm.step.landmarks_ns);
                }
                if tm.solve_ns > 0 {
                    self.solve.push(tm.solve_ns);
                }
                if tm.filter_ns > 0 {
                    self.filt.push(tm.filter_ns);
                }
            }
            (Some(_), None) => bail!("tracking needs a frame to track"),
            (None, _) => self.out.packet.flags = 0,
        }

        self.fps.update(t_cap);
        let pkt = &mut self.out.packet;
        pkt.seq = self.seq;
        pkt.t_capture_ns = t_cap;
        pkt.cam_fps_milli = self.fps.milli();
        let t_built = now_ns();
        pkt.t_publish_ns = t_built;
        server.publish(&self.out);
        let t_sent = now_ns();
        // After the send, so that clients' messages never delay the packet.
        let (tracking, out) = (&mut self.tracking, &self.out);
        server.poll_controls(|c| {
            if let Some((pipe, _)) = tracking {
                apply_setting(pipe.tuning_mut(), c, out);
            }
        });

        self.dq.push(t_dq.saturating_sub(t_cap));
        self.build.push(t_built.saturating_sub(t_dq));
        self.send.push(t_sent.saturating_sub(t_built));
        self.total.push(t_built.saturating_sub(t_cap));
        self.seq += 1;
        self.win_frames += 1;
        self.win_drained += drained as u64;
        if let Some(p) = self.last_seq {
            self.win_gaps += drv_seq.wrapping_sub(p).saturating_sub(1) as u64;
        }
        self.last_seq = Some(drv_seq);

        let now = now_ns();
        if now - self.win_start >= LOG_EVERY_NS {
            self.log_window(server, now);
        }
        Ok(())
    }

    fn log_window(&mut self, server: &Server, now: u64) {
        let scratch = &mut self.scratch;
        let mut us = |r: &StageRing| {
            r.summary(scratch).map_or((0.0, 0.0, 0.0), |(a, b, c)| {
                (a as f64 / 1e3, b as f64 / 1e3, c as f64 / 1e3)
            })
        };
        let (dq50, dq99, _) = us(&self.dq);
        let (b50, b99, _) = us(&self.build);
        let (s50, s99, _) = us(&self.send);
        let (t50, t99, tmax) = us(&self.total);
        let hz = self.win_frames as f64 / ((now - self.win_start) as f64 * 1e-9);
        tracing::info!(
            fps = format_args!("{hz:.2}"),
            drv_gaps = self.win_gaps,
            drained = self.win_drained,
            clients = server.client_count(),
            dropped_total = server.total_dropped(),
            "stages us p50/p99: dqbuf {dq50:.0}/{dq99:.0} build {b50:.1}/{b99:.1} \
             publish {s50:.1}/{s99:.1} | publish-capture {t50:.0}/{t99:.0} max {tmax:.0}"
        );
        if self.tracking.is_some() {
            let det_runs = self.det.len();
            let (w50, w99, _) = us(&self.warp);
            let (d50, d99, _) = us(&self.det);
            let (l50, l99, _) = us(&self.lm);
            let (s50, s99, _) = us(&self.solve);
            let (f50, f99, _) = us(&self.filt);
            tracing::info!(
                faces = self.win_faces,
                frames = self.win_frames,
                "track us p50/p99: warp {w50:.0}/{w99:.0} detect {d50:.0}/{d99:.0} ({det_runs}x) \
                 landmarks {l50:.0}/{l99:.0} solve {s50:.1}/{s99:.1} filter {f50:.1}/{f99:.1}"
            );
        }
        self.reset_window(now);
    }

    fn reset_window(&mut self, now: u64) {
        for r in [
            &mut self.dq,
            &mut self.build,
            &mut self.send,
            &mut self.total,
            &mut self.warp,
            &mut self.det,
            &mut self.lm,
            &mut self.solve,
            &mut self.filt,
        ] {
            r.clear();
        }
        self.win_start = now;
        (
            self.win_frames,
            self.win_drained,
            self.win_gaps,
            self.win_faces,
        ) = (0, 0, 0, 0);
    }
}

/// How long one wait for a client lasts before looking at `stop` again.
pub const WAIT_SLICE: Duration = Duration::from_millis(250);
/// A connection must outlive this to open the camera: another glassd that only looks whether this
/// one is alive has hung up by then. Small next to the ~1.1 s that opening takes.
const STAY: Duration = Duration::from_millis(20);

/// Decides when the camera has gone unused for long enough to close it.
#[derive(Debug)]
struct IdleTimer {
    since: Option<u64>,
    limit_ns: u64,
}

impl IdleTimer {
    fn new(limit: Duration) -> Self {
        Self {
            since: None,
            limit_ns: u64::try_from(limit.as_nanos()).unwrap_or(u64::MAX),
        }
    }

    /// Call once per frame; true = close now.
    fn expired(&mut self, wanted: bool, now: u64) -> bool {
        if wanted {
            self.since = None;
            return false;
        }
        now.saturating_sub(*self.since.get_or_insert(now)) >= self.limit_ns
    }
}

/// Camera mode (Plan 15): the camera is open only while someone is connected, and for
/// `idle_close` after the last one left. Otherwise this thread sleeps.
pub fn run(
    server: &mut Server,
    opts: &CameraOpts<'_>,
    tracking: Option<Tracking<'_>>,
    stop: &AtomicBool,
) -> Result<()> {
    // Outside the open/close cycle: `seq`, the models and the clients' settings live on.
    let mut fl = FrameLoop::new(tracking);
    let mut nv12 = Vec::new();
    let mut warned_busy = false;
    tracing::info!("camera closed until a client connects");
    while !stop.load(Ordering::Relaxed) {
        if server.wait_client(WAIT_SLICE) == 0 {
            warned_busy = false;
            continue;
        }
        std::thread::sleep(STAY);
        if server.wait_client(Duration::ZERO) == 0 {
            continue;
        }
        let cap = match Capture::open(opts.path, &opts.mode, opts.buffers) {
            Ok(cap) => cap,
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {
                if !warned_busy {
                    warned_busy = true;
                    tracing::warn!(
                        "{} is in use by another program; retrying while a client waits",
                        opts.path.display()
                    );
                }
                for _ in 0..4 {
                    if !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(WAIT_SLICE);
                    }
                }
                continue;
            }
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("opening {} as {}", opts.path.display(), opts.mode));
            }
        };
        warned_busy = false;
        stream(server, opts, &mut fl, &mut nv12, cap, stop)?;
    }
    Ok(())
}

/// Track and publish until `stop`, or until no client has been connected for `idle_close`. The
/// camera closes on return.
fn stream(
    server: &mut Server,
    opts: &CameraOpts<'_>,
    fl: &mut FrameLoop<'_>,
    nv12: &mut Vec<u8>,
    mut cap: Capture,
    stop: &AtomicBool,
) -> Result<()> {
    let neg = cap.negotiated();
    let exp = apply_exposure(
        cap.device(),
        opts.exposure,
        (neg.mode.period_ns() / 1000) as u32,
    )?;
    tracing::info!(mode = %neg.mode, stride = neg.stride, exposure = ?exp, "camera source");

    // YUYV cameras (no NV12, e.g. Logitech C615): each frame is converted into this buffer,
    // allocated before the first frame, before it is tracked (~0.11 ms at 640x480 on a 5950X;
    // Plan 11).
    let yuyv = &neg.mode.fourcc == b"YUYV";
    let (w, h) = (neg.mode.width as usize, neg.mode.height as usize);
    if yuyv && fl.is_tracking() {
        nv12.resize(nv12_len(w, h), 0);
    }
    let mut idle = IdleTimer::new(opts.idle_close);
    while !stop.load(Ordering::Relaxed) {
        let f = match cap.next_newest(Duration::from_millis(100)) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                tracing::warn!("no frame for 100 ms");
                continue;
            }
            Err(e) if is_gone(&e) => {
                bail!("camera {} went away: {e}", opts.path.display())
            }
            Err(e) => return Err(e).context("capturing a frame"),
        };
        // With nobody to send it to, the frame is dropped. They are still dequeued, so that a
        // client coming back gets a fresh one and the exposure stays settled.
        let wanted = fl.wanted(server);
        if idle.expired(wanted, f.t_dqbuf_ns) {
            tracing::info!(
                "camera closed: no client for {} s",
                opts.idle_close.as_secs_f64()
            );
            return Ok(());
        }
        if !wanted {
            continue;
        }
        let frame = if fl.is_tracking() && yuyv {
            yuyv_to_nv12(f.y, f.stride as usize, w, h, nv12);
            Nv12::packed(nv12, w, h)
        } else if fl.is_tracking() {
            let uv =
                f.uv.context("tracking needs NV12 frames (no chroma plane)")?;
            Some(Nv12 {
                y: f.y,
                uv,
                width: f.width as usize,
                height: f.height as usize,
                stride: f.stride as usize,
            })
        } else {
            None
        };
        fl.handle(
            server,
            frame.as_ref(),
            f.t_ns,
            f.t_dqbuf_ns,
            f.sequence,
            f.drained,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_client::Subscriber;

    #[test]
    fn idle_timer_closes_at_the_limit_and_a_client_resets_it() {
        const S: u64 = 1_000_000_000;
        let mut t = IdleTimer::new(Duration::from_secs(30));
        assert!(!t.expired(true, 0));
        assert!(!t.expired(false, 100 * S)); // counts from here, not from the last client
        assert!(!t.expired(false, 130 * S - 1));
        assert!(!t.expired(true, 130 * S));
        assert!(!t.expired(false, 131 * S));
        assert!(!t.expired(false, 160 * S));
        assert!(t.expired(false, 161 * S));
        let mut at_once = IdleTimer::new(Duration::ZERO);
        assert!(!at_once.expired(true, S));
        assert!(at_once.expired(false, 2 * S));
    }

    #[test]
    fn without_clients_nothing_is_sent_or_counted() {
        let path = std::env::temp_dir().join(format!("glassd-pause-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut server = Server::bind(&path).unwrap();
        let mut fl = FrameLoop::new(None);
        assert!(!fl.wanted(&mut server));

        let mut sub = Subscriber::connect(&path).unwrap();
        assert_eq!(server.wait_client(Duration::from_secs(5)), 1);
        assert!(fl.wanted(&mut server));
        let frame = |fl: &mut FrameLoop<'_>, server: &mut Server, t: u64, drv: u32| {
            fl.handle(server, None, t, t, drv, 0).unwrap();
        };
        frame(&mut fl, &mut server, 1_000, 10);
        frame(&mut fl, &mut server, 2_000, 12);
        assert_eq!(fl.win_gaps, 1);
        assert_eq!((sub.recv().unwrap().seq, sub.recv().unwrap().seq), (0, 1));

        // It leaves: the next publish notices, and nothing is wanted until another one comes.
        drop(sub);
        frame(&mut fl, &mut server, 3_000, 13);
        assert!(!fl.wanted(&mut server));
        let mut sub = Subscriber::connect(&path).unwrap();
        assert_eq!(server.wait_client(Duration::from_secs(5)), 1);
        assert!(fl.wanted(&mut server));
        // A reopened camera counts from 0 again: no gap, and no rate across the pause.
        frame(&mut fl, &mut server, 9_000_000_000, 0);
        let p = sub.recv().unwrap();
        assert_eq!((p.seq, p.cam_fps_milli, fl.win_gaps), (3, 0, 0));
    }

    #[test]
    fn ring_overwrites_oldest_and_summarises() {
        let mut r = StageRing::new(4);
        let mut s = Vec::with_capacity(4);
        assert_eq!(r.summary(&mut s), None);
        for v in [100, 1, 2, 3, 4] {
            r.push(v); // 100 is overwritten
        }
        assert_eq!(r.summary(&mut s), Some((2, 4, 4)));
        let cap = s.capacity();
        r.summary(&mut s);
        assert_eq!(s.capacity(), cap, "summary must not grow scratch");
        r.clear();
        assert_eq!(r.summary(&mut s), None);
    }

    #[test]
    fn fps_ema_converges() {
        let mut e = FpsEma::default();
        assert_eq!(e.milli(), 0);
        for i in 0..200u64 {
            e.update(i * 33_333_333);
        }
        assert!((e.milli() as i64 - 30_000).abs() <= 1, "{}", e.milli());
        // a switch to 15 fps pulls the EMA down
        for i in 0..200u64 {
            e.update(200 * 33_333_333 + i * 66_666_667);
        }
        assert!((e.milli() as i64 - 15_000).abs() <= 1, "{}", e.milli());
    }
}
