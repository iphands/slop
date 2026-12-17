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
use glass_capture::{Capture, Exposure, Mode, apply_exposure};
use glass_proto::{Packet, flags};
use glass_track::backend::OrtBackend;
use glass_track::pipeline::{Pipeline, Sample};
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
}

const RING: usize = 1024;
const LOG_EVERY_NS: u64 = 5_000_000_000;

fn is_gone(e: &io::Error) -> bool {
    // ENODEV (19) from DQBUF after unplug; poll HUP/ERR surfaces as BrokenPipe.
    e.raw_os_error() == Some(19) || e.kind() == io::ErrorKind::BrokenPipe
}

/// The tracker, and whether the camera mount was configured (→ `SCREEN_CAL`).
pub type Tracking<'a> = (&'a mut Pipeline<OrtBackend, OrtBackend>, bool);

fn f3(v: &glass_track::pipeline::Vec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

/// Copy a tracked sample into the packet (screen frame, f32).
fn fill(pkt: &mut Packet, s: &Sample, screen_cal: bool) {
    pkt.flags = flags::FACE
        | if s.eyes_valid { flags::EYES } else { 0 }
        | if screen_cal { flags::SCREEN_CAL } else { 0 };
    pkt.head_pos = f3(&s.head_pos);
    let q = s.head_quat.coords; // nalgebra stores (i, j, k, w) = (x, y, z, w)
    pkt.head_quat = [q.x as f32, q.y as f32, q.z as f32, q.w as f32];
    pkt.eye_l = f3(&s.eye_l);
    pkt.eye_r = f3(&s.eye_r);
    pkt.viewpoint = f3(&s.viewpoint);
    pkt.viewpoint_vel = f3(&s.viewpoint_vel);
    pkt.gaze_yaw_pitch = [s.gaze_yaw_pitch[0] as f32, s.gaze_yaw_pitch[1] as f32];
    pkt.confidence = s.confidence;
}

/// No face: clear the flags and every tracked field.
fn clear(pkt: &mut Packet) {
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

pub fn run(
    server: &mut Server,
    opts: &CameraOpts<'_>,
    mut tracking: Option<Tracking<'_>>,
    stop: &AtomicBool,
) -> Result<()> {
    let mut cap = Capture::open(opts.path, &opts.mode, opts.buffers)
        .with_context(|| format!("opening {} as {}", opts.path.display(), opts.mode))?;
    let neg = cap.negotiated();
    let exp = apply_exposure(
        cap.device(),
        opts.exposure,
        (neg.mode.period_ns() / 1000) as u32,
    )?;
    tracing::info!(mode = %neg.mode, stride = neg.stride, exposure = ?exp, "camera source");

    // Stage rings: driver timestamp → DQBUF return, DQBUF return → packet built,
    // publish() call, and the end-to-end publish − capture.
    let mut dq = StageRing::new(RING);
    let mut build = StageRing::new(RING);
    let mut send = StageRing::new(RING);
    let mut total = StageRing::new(RING);
    // Tracking stages (only filled when tracking).
    let mut warp = StageRing::new(RING);
    let mut det = StageRing::new(RING);
    let mut lm = StageRing::new(RING);
    let mut solve = StageRing::new(RING);
    let mut filt = StageRing::new(RING);
    let mut win_faces = 0u64;
    let mut scratch: Vec<u64> = Vec::with_capacity(RING);

    let mut pkt = Packet::new_empty();
    let mut fps = FpsEma::default();
    let mut seq: u64 = 0;
    let (mut win_start, mut win_frames, mut win_drained, mut win_gaps) =
        (now_ns(), 0u64, 0u64, 0u64);
    let mut last_seq: Option<u32> = None;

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
        let (t_cap, t_dq, drv_seq, drained) = (f.t_ns, f.t_dqbuf_ns, f.sequence, f.drained);
        match tracking.as_mut() {
            None => pkt.flags = 0,
            Some((pipe, screen_cal)) => {
                let uv =
                    f.uv.context("tracking needs NV12 frames (no chroma plane)")?;
                let frame = Nv12 {
                    y: f.y,
                    uv,
                    width: f.width as usize,
                    height: f.height as usize,
                    stride: f.stride as usize,
                };
                match pipe.process(&frame, t_cap as f64 * 1e-9)? {
                    Some(s) => {
                        fill(&mut pkt, &s, *screen_cal);
                        win_faces += 1;
                    }
                    None => clear(&mut pkt),
                }
                let tm = pipe.times;
                if tm.step.detected {
                    det.push(tm.step.detect_ns);
                }
                if tm.step.landmarks_ns > 0 {
                    warp.push(tm.step.warp_ns);
                    lm.push(tm.step.landmarks_ns);
                }
                if tm.solve_ns > 0 {
                    solve.push(tm.solve_ns);
                }
                if tm.filter_ns > 0 {
                    filt.push(tm.filter_ns);
                }
            }
        }

        fps.update(t_cap);
        pkt.seq = seq;
        pkt.t_capture_ns = t_cap;
        pkt.cam_fps_milli = fps.milli();
        let t_built = now_ns();
        pkt.t_publish_ns = t_built;
        server.publish(&pkt);
        let t_sent = now_ns();

        dq.push(t_dq.saturating_sub(t_cap));
        build.push(t_built.saturating_sub(t_dq));
        send.push(t_sent.saturating_sub(t_built));
        total.push(t_built.saturating_sub(t_cap));
        seq += 1;
        win_frames += 1;
        win_drained += drained as u64;
        if let Some(p) = last_seq {
            win_gaps += drv_seq.wrapping_sub(p).saturating_sub(1) as u64;
        }
        last_seq = Some(drv_seq);

        let now = now_ns();
        if now - win_start >= LOG_EVERY_NS {
            let us = |r: &StageRing, s: &mut Vec<u64>| {
                r.summary(s).map_or((0.0, 0.0, 0.0), |(a, b, c)| {
                    (a as f64 / 1e3, b as f64 / 1e3, c as f64 / 1e3)
                })
            };
            let (dq50, dq99, _) = us(&dq, &mut scratch);
            let (b50, b99, _) = us(&build, &mut scratch);
            let (s50, s99, _) = us(&send, &mut scratch);
            let (t50, t99, tmax) = us(&total, &mut scratch);
            let hz = win_frames as f64 / ((now - win_start) as f64 * 1e-9);
            tracing::info!(
                fps = format_args!("{hz:.2}"),
                drv_gaps = win_gaps,
                drained = win_drained,
                clients = server.client_count(),
                dropped_total = server.total_dropped(),
                "stages us p50/p99: dqbuf {dq50:.0}/{dq99:.0} build {b50:.1}/{b99:.1} \
                 publish {s50:.1}/{s99:.1} | publish-capture {t50:.0}/{t99:.0} max {tmax:.0}"
            );
            if tracking.is_some() {
                let det_runs = det.len();
                let (w50, w99, _) = us(&warp, &mut scratch);
                let (d50, d99, _) = us(&det, &mut scratch);
                let (l50, l99, _) = us(&lm, &mut scratch);
                let (s50, s99, _) = us(&solve, &mut scratch);
                let (f50, f99, _) = us(&filt, &mut scratch);
                tracing::info!(
                    faces = win_faces,
                    frames = win_frames,
                    "track us p50/p99: warp {w50:.0}/{w99:.0} detect {d50:.0}/{d99:.0} ({det_runs}x) \
                     landmarks {l50:.0}/{l99:.0} solve {s50:.1}/{s99:.1} filter {f50:.1}/{f99:.1}"
                );
            }
            for r in [
                &mut dq, &mut build, &mut send, &mut total, &mut warp, &mut det, &mut lm,
                &mut solve, &mut filt,
            ] {
                r.clear();
            }
            (win_start, win_frames, win_drained, win_gaps, win_faces) = (now, 0, 0, 0, 0);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
