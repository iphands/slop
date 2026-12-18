//! glass-cat — print, validate and measure the packets glassd publishes.
//!
//! * default: one line per packet
//! * `--check`: exit 1 on a bad packet (magic/length → decode error) or a non-increasing `seq`
//! * `--stats`: rate and latency percentiles at the end (gate steps 5 and 6)
//! * `--raw`: ask for the raw block too and print it under each packet
//! * `--set turn-gain=0.4`: change one of glassd's corrections, for every client, and exit

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use glass_client::{Control, Packet, Raw, Subscriber, now_monotonic_ns, ops};
use glass_proto::limits;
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
    /// Also ask for the raw data: the uncorrected and unsmoothed eye, the settings, the timings.
    #[arg(long)]
    raw: bool,
    /// Change a correction for every client of this glassd, then exit: turn-gain=0..1,
    /// z-gain=0..2, z-ref-mm=100..3000 or z-ref-mm=here. Repeatable. Lasts until glassd restarts;
    /// `[viewpoint]` in glass.toml sets where it starts.
    #[arg(long, value_name = "NAME=VALUE", value_parser = parse_set, conflicts_with_all = ["count", "check", "stats", "raw"])]
    set: Vec<Control>,
    /// Don't print a line per packet.
    #[arg(long, short)]
    quiet: bool,
    /// Give up if no packet arrives for this many seconds.
    #[arg(long, default_value_t = 5.0)]
    timeout: f64,
}

/// `--set`: refuse what glassd would clamp or ignore, so that a typo is an error and not a surprise.
fn parse_set(s: &str) -> Result<Control, String> {
    let (name, value) = s.split_once('=').ok_or("expected NAME=VALUE")?;
    let (op, (lo, hi), unit) = match name {
        "turn-gain" => (ops::TURN_GAIN, limits::TURN_GAIN, 1.0),
        "z-gain" => (ops::Z_GAIN, limits::Z_GAIN, 1.0),
        "z-ref-mm" if value == "here" => return Ok(Control::new(ops::Z_REF_HERE, 0.0)),
        "z-ref-mm" => (ops::Z_REF, limits::Z_REF, 1e3),
        _ => {
            return Err(format!(
                "unknown setting {name}: turn-gain, z-gain or z-ref-mm"
            ));
        }
    };
    let v: f32 = value.parse().map_err(|_| format!("{value} is no number"))?;
    if !(lo * unit..=hi * unit).contains(&v) {
        return Err(format!("{name} must be in {}..={}", lo * unit, hi * unit));
    }
    Ok(Control::new(op, v / unit))
}

fn settings_str(r: &Raw) -> String {
    let p = r.turn_pivot.map(|v| v * 1e3);
    format!(
        "turn-gain {:.2}  z-gain {:.2}  z-ref-mm {:.0}  (pivot {:.0}, {:.0}, {:.0} mm)",
        r.turn_gain,
        r.z_gain,
        r.z_ref * 1e3,
        p[0],
        p[1],
        p[2]
    )
}

/// The raw block as lines under its packet.
fn raw_str(r: &Raw) -> String {
    let mm = |v: [f32; 3]| {
        let [x, y, z] = v.map(|c| c * 1e3);
        format!("({x:>7.1}, {y:>7.1}, {z:>7.1}) mm")
    };
    let us = |ns: u32| ns as f32 / 1e3;
    format!(
        "    uncorrected {}  unsmoothed {}  fit {:.2} px\n    {}\n    us: deliver {:.0} detect {:.0} \
         warp {:.0} landmarks {:.0} solve {:.0} filter {:.1}",
        mm(r.smooth_viewpoint),
        mm(r.raw_viewpoint),
        r.fit_rms_px,
        settings_str(r),
        us(r.t_deliver_ns),
        us(r.t_detect_ns),
        us(r.t_warp_ns),
        us(r.t_landmarks_ns),
        us(r.t_solve_ns),
        us(r.t_filter_ns)
    )
}

/// Send the settings, then wait until glassd reports them in force.
fn set(args: &Args, sub: &mut Subscriber) -> Result<()> {
    sub.request_raw(true)?;
    for c in &args.set {
        sub.send_control(c)?;
    }
    let in_force = |r: &Raw| {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        args.set.iter().all(|c| match c.op {
            ops::TURN_GAIN => close(r.turn_gain, c.value),
            ops::Z_GAIN => close(r.z_gain, c.value),
            ops::Z_REF => close(r.z_ref, c.value),
            _ => true,
        })
    };
    let t0 = now_monotonic_ns();
    let mut last = None;
    while (now_monotonic_ns() - t0) as f64 * 1e-9 < args.timeout {
        if !wait_readable(sub, args.timeout)? {
            break;
        }
        let (p, raw) = sub.recv_full()?;
        last = Some((p.version, raw));
        if let Some((_, Some(r))) = &last
            && in_force(r)
        {
            println!("{}", settings_str(r));
            return Ok(());
        }
    }
    match last {
        None => bail!("no packet for {:.1} s", args.timeout),
        Some((1, _)) => bail!("this glassd is too old (packet version 1): rebuild and restart it"),
        Some((_, None)) => bail!("glassd sent no raw data, so the change is not confirmed"),
        Some((_, Some(r))) => bail!("not applied; glassd has {}", settings_str(&r)),
    }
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

    if !args.set.is_empty() {
        return set(args, &mut sub);
    }
    if args.raw {
        sub.request_raw(true)?;
    }

    let cap = if args.count > 0 {
        args.count as usize
    } else {
        1 << 16
    };
    let mut cap_to_pub = Vec::with_capacity(cap);
    let mut pub_to_recv = Vec::with_capacity(cap);
    let (mut first, mut last): (Option<Packet>, Option<Packet>) = (None, None);
    let mut n: u64 = 0;
    let mut with_raw: u64 = 0;

    while args.count == 0 || n < args.count {
        if !wait_readable(&sub, args.timeout)? {
            bail!("no packet for {:.1} s (received {n})", args.timeout);
        }
        let (p, raw) = match sub.recv_full() {
            Ok(got) => got,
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
            // The raw block starts a packet or so after the request, and then never stops.
            if raw.is_some() && !args.raw {
                bail!("packet {}: a raw block nobody asked for", p.seq);
            }
            if raw.is_none() && with_raw > 0 {
                bail!("packet {}: the raw block is missing", p.seq);
            }
        }
        with_raw += raw.is_some() as u64;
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
            if let Some(r) = &raw {
                println!("{}", raw_str(r));
            }
        }
        first.get_or_insert(p);
        last = Some(p);
        n += 1;
    }

    let st = sub.stats();
    if args.check {
        if args.raw && with_raw == 0 {
            bail!("no raw block in {n} packets (is this glassd too old?)");
        }
        println!(
            "check: ok ({n} packets, {with_raw} with raw data, {} seq gaps, {} decode errors)",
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
    fn set_parses_units_and_refuses_nonsense() {
        let ok = |s: &str| parse_set(s).unwrap();
        assert_eq!(ok("turn-gain=0.4"), Control::new(ops::TURN_GAIN, 0.4));
        assert_eq!(ok("z-gain=2"), Control::new(ops::Z_GAIN, 2.0));
        assert_eq!(ok("z-ref-mm=600"), Control::new(ops::Z_REF, 0.6));
        assert_eq!(ok("z-ref-mm=here"), Control::new(ops::Z_REF_HERE, 0.0));
        for bad in [
            "turn-gain",
            "turn-gain=",
            "turn-gain=1.5",
            "turn-gain=nan",
            "z-ref-mm=0.6",
            "turn_gain=0.4",
        ] {
            assert!(parse_set(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn flags_render() {
        use glass_proto::flags::*;
        assert_eq!(flag_str(FACE | EYES), "FE--");
        assert_eq!(flag_str(0), "----");
        assert_eq!(flag_str(PREDICTED | SCREEN_CAL), "--PC");
    }
}
