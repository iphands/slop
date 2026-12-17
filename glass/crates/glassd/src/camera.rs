//! Camera mode: newest frame → packet → publish, on the calling (hot) thread.
//!
//! No tracking yet (that is the tracking plan): packets carry `flags = 0` and a real
//! `t_capture_ns` (the driver's monotonic buffer timestamp), so clients and `glass-cat --stats`
//! measure the true capture → publish latency of the plumbing. Nothing allocates inside the loop:
//! stage samples go into fixed rings that are sorted in a pre-allocated scratch buffer.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use glass_capture::{Capture, Exposure, Mode, apply_exposure};
use glass_proto::Packet;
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

pub fn run(server: &mut Server, opts: &CameraOpts<'_>, stop: &AtomicBool) -> Result<()> {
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
        // (Tracking will read `f.y` / `f.uv` here.)

        fps.update(t_cap);
        pkt.flags = 0;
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
            for r in [&mut dq, &mut build, &mut send, &mut total] {
                r.clear();
            }
            (win_start, win_frames, win_drained, win_gaps) = (now, 0, 0, 0);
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
