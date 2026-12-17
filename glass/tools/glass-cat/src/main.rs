//! glass-cat — print, validate and measure the packets glassd publishes.
//!
//! * default: one line per packet
//! * `--check`: exit 1 on a bad packet (magic/length → decode error) or a non-increasing `seq`
//! * `--stats`: rate and latency percentiles at the end (gate steps 5 and 6)

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use glass_client::{Packet, Subscriber, now_monotonic_ns};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::time::Timespec;

#[derive(Debug, Parser)]
#[command(version, about = "Print, validate and measure glass pose packets")]
struct Args {
    /// Socket path (default: $GLASS_SOCKET, else $XDG_RUNTIME_DIR/glass/track.sock).
    #[arg(long)]
    socket: Option<PathBuf>,
    /// Stop after this many packets (0 = run until the daemon goes away).
    #[arg(long, short = 'n', default_value_t = 0)]
    count: u64,
    /// Validate every packet; exit 1 on the first violation.
    #[arg(long)]
    check: bool,
    /// Print rate and latency percentiles at the end.
    #[arg(long)]
    stats: bool,
    /// Don't print a line per packet.
    #[arg(long, short)]
    quiet: bool,
    /// Give up if no packet arrives for this many seconds.
    #[arg(long, default_value_t = 5.0)]
    timeout: f64,
}

fn flag_str(f: u16) -> String {
    use glass_proto::flags::*;
    [
        (FACE, 'F'),
        (EYES, 'E'),
        (PREDICTED, 'P'),
        (SCREEN_CAL, 'C'),
    ]
    .iter()
    .map(|&(b, c)| if f & b != 0 { c } else { '-' })
    .collect()
}

/// Percentile (nearest-rank) of a sorted slice.
fn pct(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn summary(name: &str, v: &mut [u64]) -> String {
    v.sort_unstable();
    let us = |ns: u64| ns as f64 / 1000.0;
    format!(
        "{name:<16} p50 {:>9.1} us  p90 {:>9.1} us  p99 {:>9.1} us  max {:>9.1} us",
        us(pct(v, 50.0)),
        us(pct(v, 90.0)),
        us(pct(v, 99.0)),
        us(*v.last().unwrap_or(&0))
    )
}

/// Wait until the socket is readable or `timeout_s` passes.
fn wait_readable(sub: &Subscriber, timeout_s: f64) -> Result<bool> {
    let ts = Timespec {
        tv_sec: timeout_s.trunc() as _,
        tv_nsec: (timeout_s.fract() * 1e9) as _,
    };
    let mut fds = [PollFd::new(sub, PollFlags::IN)];
    loop {
        match poll(&mut fds, Some(&ts)) {
            Ok(n) => return Ok(n > 0),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

fn run(args: &Args) -> Result<()> {
    let path = args.socket.clone().unwrap_or_else(glass_proto::socket_path);
    let mut sub = Subscriber::connect(&path)
        .with_context(|| format!("connecting to {} (is glassd running?)", path.display()))?;

    let cap = if args.count > 0 {
        args.count as usize
    } else {
        1 << 16
    };
    let mut cap_to_pub = Vec::with_capacity(cap);
    let mut pub_to_recv = Vec::with_capacity(cap);
    let (mut first, mut last): (Option<Packet>, Option<Packet>) = (None, None);
    let mut n: u64 = 0;

    while args.count == 0 || n < args.count {
        if !wait_readable(&sub, args.timeout)? {
            bail!("no packet for {:.1} s (received {n})", args.timeout);
        }
        let p = match sub.recv() {
            Ok(p) => p,
            Err(e) if args.count == 0 && e.kind() == std::io::ErrorKind::ConnectionAborted => {
                break;
            }
            Err(e) => return Err(e).context(format!("after {n} packets")),
        };
        let t_recv = now_monotonic_ns();
        if args.check {
            if sub.stats().decode_errors > 0 {
                bail!("bad packet (magic/length/version) after {n} good ones");
            }
            if let Some(prev) = last {
                if p.seq <= prev.seq {
                    bail!("seq not increasing: {} then {}", prev.seq, p.seq);
                }
            }
        }
        cap_to_pub.push(p.t_publish_ns.saturating_sub(p.t_capture_ns));
        pub_to_recv.push(t_recv.saturating_sub(p.t_publish_ns));
        if !args.quiet {
            let v = p.viewpoint;
            println!(
                "seq {:>8} {} viewpoint ({:>7.1}, {:>7.1}, {:>7.1}) mm  conf {:.2}  age {:>7.1} us",
                p.seq,
                flag_str(p.flags),
                v[0] * 1e3,
                v[1] * 1e3,
                v[2] * 1e3,
                p.confidence,
                t_recv.saturating_sub(p.t_capture_ns) as f64 / 1e3
            );
        }
        first.get_or_insert(p);
        last = Some(p);
        n += 1;
    }

    let st = sub.stats();
    if args.check {
        println!(
            "check: ok ({n} packets, {} seq gaps, {} decode errors)",
            st.seq_gaps, st.decode_errors
        );
    }
    if args.stats {
        if let (Some(a), Some(b)) = (first, last) {
            let span = b.t_publish_ns.saturating_sub(a.t_publish_ns) as f64 * 1e-9;
            let rate = if span > 0.0 {
                (n - 1) as f64 / span
            } else {
                0.0
            };
            println!(
                "packets {n}  rate {rate:.2} Hz  seq gaps {}  cam_fps {:.2}",
                st.seq_gaps,
                b.cam_fps_milli as f64 / 1000.0
            );
        }
        println!("{}", summary("capture->publish", &mut cap_to_pub));
        println!("{}", summary("publish->recv", &mut pub_to_recv));
    }
    if args.count > 0 && n < args.count {
        bail!("daemon went away after {n} of {} packets", args.count);
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("glass-cat: {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentiles() {
        let v: Vec<u64> = (1..=100).collect();
        assert_eq!(pct(&v, 50.0), 50);
        assert_eq!(pct(&v, 99.0), 99);
        assert_eq!(pct(&v, 100.0), 100);
        assert_eq!(pct(&[7], 99.0), 7);
        assert_eq!(pct(&[], 50.0), 0);
    }

    #[test]
    fn flags_render() {
        use glass_proto::flags::*;
        assert_eq!(flag_str(FACE | EYES), "FE--");
        assert_eq!(flag_str(0), "----");
        assert_eq!(flag_str(PREDICTED | SCREEN_CAL), "--PC");
    }
}
