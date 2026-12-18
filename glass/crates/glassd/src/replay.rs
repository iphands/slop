//! Replay mode (Plan 08): track a recorded `.glassrec` clip at a chosen rate, through the same
//! [`FrameLoop`] as the camera, so latency and tracking checks run without a person at the webcam.
//!
//! - The whole clip is in RAM ([`Clip::load`]) before the loop starts: no disk I/O in the timed path.
//! - Frame `k` is due at `start + k × period` (absolute `CLOCK_MONOTONIC` sleeps, no drift).
//!   `t_capture_ns` = the due time (the moment the frame "arrives"); the hand-over time is the
//!   wake-up, so a late wake-up counts as latency, as a late DQBUF does for the camera.
//! - Playback ping-pongs (0…n−1, n−2…1, …) so the tracker never sees a pose jump at a loop seam.
//! - On overrun it drains like the camera: it jumps to the newest due tick and counts the skipped
//!   ones as `drained`; it never queues or bursts to catch up.
//! - With no client the clip pauses (Plan 15), so `seq` keeps counting clip frames
//!   (`tools/replay_signs.py` relies on it) and the first client gets the clip from its start.
//!
//! What replay does **not** include: sensor exposure/readout, the ISP, the driver's delivery and
//! the camera's own timing jitter.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use glass_capture::Clip;
use glass_track::warp::Nv12;
use glassd::Server;

use crate::camera::{FrameLoop, Tracking};
use crate::{now_ns, sleep_until};

/// Clip index for tick `k` of an endless forward-then-backward pass over `n` frames.
pub fn pingpong(k: u64, n: u64) -> u64 {
    if n <= 1 {
        return 0;
    }
    let cycle = 2 * n - 2;
    let r = k % cycle;
    if r < n { r } else { cycle - r }
}

/// Due time of tick `k`.
fn due(start: u64, period_ns: f64, k: u64) -> u64 {
    start + (k as f64 * period_ns) as u64
}

/// The newest tick due at `now` (never earlier than `k`, the tick we were waiting for), and how
/// many ticks between `k` and it were skipped.
pub fn newest_due(start: u64, period_ns: f64, k: u64, now: u64) -> (u64, u64) {
    let mut newest = k;
    while due(start, period_ns, newest + 1) <= now {
        newest += 1;
    }
    (newest, newest - k)
}

pub fn run(
    server: &mut Server,
    clip: &Clip,
    fps: f64,
    tracking: Tracking<'_>,
    stop: &AtomicBool,
) -> Result<()> {
    let (w, h) = (clip.header.width as usize, clip.header.height as usize);
    let n = clip.len();
    let period_ns = 1e9 / fps;
    let mut fl = FrameLoop::new(Some(tracking));
    let mut start = now_ns();
    let mut k: u64 = 0;
    while !stop.load(Ordering::Relaxed) {
        if !fl.wanted(server) {
            server.wait_client(Duration::from_millis(250)); // short, to see `stop`
            start = now_ns().saturating_sub(due(0, period_ns, k)); // tick `k` is due now
            continue;
        }
        let t_due = due(start, period_ns, k);
        sleep_until(t_due);
        let now = now_ns();
        if now < t_due {
            continue; // woken early by a signal: re-check `stop`
        }
        let (newest, drained) = newest_due(start, period_ns, k, now);
        k = newest;
        let idx = pingpong(k, n);
        let frame = Nv12::packed(clip.frame(idx), w, h).context("clip frame too small")?;
        fl.handle(
            server,
            Some(&frame),
            due(start, period_ns, k),
            now,
            k as u32,
            drained as u32,
        )?;
        k += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pingpong_sequences() {
        let seq = |n| (0..12).map(|k| pingpong(k, n)).collect::<Vec<_>>();
        assert_eq!(seq(1), [0; 12]);
        assert_eq!(seq(2), [0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1]);
        assert_eq!(seq(5), [0, 1, 2, 3, 4, 3, 2, 1, 0, 1, 2, 3]);
    }

    #[test]
    fn newest_due_drains_only_on_overrun() {
        let p = 10.0; // 10 ns period, start 100
        assert_eq!(newest_due(100, p, 3, 130), (3, 0)); // on time
        assert_eq!(newest_due(100, p, 3, 139), (3, 0)); // late, but tick 4 not due yet
        assert_eq!(newest_due(100, p, 3, 140), (4, 1)); // tick 4 due: skip 3
        assert_eq!(newest_due(100, p, 3, 175), (7, 4));
        // A fractional period does not accumulate drift: tick 2929 at 29.29 fps is due at 100 s.
        let t = due(0, 1e9 / 29.29, 2929);
        assert!(t.abs_diff(100_000_000_000) <= 1, "{t}");
    }
}
