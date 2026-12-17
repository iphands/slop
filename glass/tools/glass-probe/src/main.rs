//! glass-probe: list cameras and modes, dump controls, stream N frames and report delivered fps,
//! inter-frame jitter, sequence gaps, drains and DQBUF latency. Exit 1 when the delivered fps is
//! more than 2% off the selected mode's nominal rate (GOALS G1, mechanical); exit 2 on error.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use glass_capture::{
    Capture, Exposure, Mode, Prefs, Support, apply_exposure, enumerate_modes, list_controls,
    list_devices, parse_mode, select_mode,
};

#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Video device (default: the first usable capture device).
    device: Option<PathBuf>,
    /// List video nodes, their support status and modes, then exit.
    #[arg(long)]
    list: bool,
    /// Dump the device's V4L2 controls, then exit.
    #[arg(long)]
    controls: bool,
    /// Frames to stream.
    #[arg(long, default_value_t = 300)]
    frames: u32,
    /// Override mode selection: WxH@fps[:FOURCC].
    #[arg(long, value_parser = parse_mode)]
    mode: Option<Mode>,
    /// Allow MJPEG in automatic mode selection.
    #[arg(long)]
    allow_mjpeg: bool,
    /// auto | locked | <microseconds>.
    #[arg(long, default_value = "auto")]
    exposure: Exposure,
    /// Write the newest frame's luma as binary PGM (P5).
    #[arg(long)]
    snapshot: Option<PathBuf>,
    /// Write the newest frame as raw NV12 (Y rows then interleaved CbCr rows, stride padding
    /// removed: width × height × 3/2 bytes) — offline input for the tracker.
    #[arg(long)]
    dump_nv12: Option<PathBuf>,
    /// MMAP buffers.
    #[arg(long, default_value_t = 3)]
    buffers: u32,
}

/// Percentile (nearest-rank) of a sorted slice.
fn pct(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// One streamed frame's timing.
#[derive(Clone, Copy, Debug)]
struct Sample {
    t_ns: u64,
    t_dqbuf_ns: u64,
    sequence: u32,
    drained: u32,
}

#[derive(Debug, PartialEq)]
struct Report {
    frames: usize,
    fps: f64,
    interval_mean_ms: f64,
    interval_std_ms: f64,
    interval_p99_ms: f64,
    interval_max_ms: f64,
    seq_gaps: u64,
    drained: u64,
    lat_p50_us: f64,
    lat_p99_us: f64,
}

fn analyse(s: &[Sample]) -> Option<Report> {
    if s.len() < 2 {
        return None;
    }
    let mut iv: Vec<u64> = s
        .windows(2)
        .map(|w| w[1].t_ns.saturating_sub(w[0].t_ns))
        .collect();
    let span = s[s.len() - 1].t_ns.saturating_sub(s[0].t_ns);
    let fps = if span == 0 {
        0.0
    } else {
        (s.len() - 1) as f64 * 1e9 / span as f64
    };
    let mean = iv.iter().sum::<u64>() as f64 / iv.len() as f64;
    let var = iv.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / iv.len() as f64;
    iv.sort_unstable();
    let seq_gaps = s
        .windows(2)
        .map(|w| w[1].sequence.wrapping_sub(w[0].sequence).saturating_sub(1) as u64)
        .sum();
    let mut lat: Vec<u64> = s
        .iter()
        .map(|x| x.t_dqbuf_ns.saturating_sub(x.t_ns))
        .collect();
    lat.sort_unstable();
    Some(Report {
        frames: s.len(),
        fps,
        interval_mean_ms: mean / 1e6,
        interval_std_ms: var.sqrt() / 1e6,
        interval_p99_ms: pct(&iv, 99.0) as f64 / 1e6,
        interval_max_ms: *iv.last().unwrap() as f64 / 1e6,
        seq_gaps,
        drained: s.iter().map(|x| x.drained as u64).sum(),
        lat_p50_us: pct(&lat, 50.0) as f64 / 1e3,
        lat_p99_us: pct(&lat, 99.0) as f64 / 1e3,
    })
}

/// G1 pass condition: delivered fps within 2% of nominal.
fn fps_ok(delivered: f64, nominal: f64) -> bool {
    nominal > 0.0 && ((delivered - nominal) / nominal).abs() <= 0.02
}

/// Copy the visible luma (width × height) out of a strided Y plane. YUYV: luma at even bytes.
fn extract_luma(fourcc: [u8; 4], y: &[u8], stride: usize, w: usize, h: usize, out: &mut Vec<u8>) {
    out.clear();
    for row in 0..h {
        let line = &y[row * stride..];
        if &fourcc == b"YUYV" {
            out.extend(line[..2 * w].iter().step_by(2));
        } else {
            out.extend_from_slice(&line[..w]);
        }
    }
}

/// Pack a strided NV12 frame tightly: `w` bytes of each of the `h` luma rows, then `w` bytes of
/// each of the `h / 2` chroma rows.
fn pack_nv12(y: &[u8], uv: &[u8], stride: usize, w: usize, h: usize, out: &mut Vec<u8>) {
    out.clear();
    for row in 0..h {
        out.extend_from_slice(&y[row * stride..row * stride + w]);
    }
    for row in 0..h / 2 {
        out.extend_from_slice(&uv[row * stride..row * stride + w]);
    }
}

fn write_bytes(path: &PathBuf, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes).with_context(|| format!("write {}", path.display()))
}

fn write_pgm(path: &PathBuf, w: usize, h: usize, luma: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut f =
        std::fs::File::create(path).with_context(|| format!("create {}", path.display()))?;
    write!(f, "P5\n{w} {h}\n255\n")?;
    f.write_all(luma)?;
    Ok(())
}

fn list() -> Result<()> {
    let prefs = Prefs::default();
    let devs = list_devices();
    if devs.is_empty() {
        println!("no /dev/video* nodes could be opened");
    }
    for d in devs {
        println!(
            "{}  {:?}  driver={} card={:?} bus={}",
            d.path.display(),
            d.support,
            d.driver,
            d.card,
            d.bus
        );
        if d.support != Support::Ok {
            continue;
        }
        let dev = v4l::Device::with_path(&d.path)?;
        let modes = enumerate_modes(&dev, &prefs)?;
        for m in &modes {
            println!("    {m}");
        }
        match select_mode(&modes, &prefs) {
            Some(m) => println!("    selected: {m}"),
            None => println!("    selected: none usable"),
        }
    }
    Ok(())
}

fn controls(path: &PathBuf) -> Result<()> {
    let dev = v4l::Device::with_path(path)?;
    let ctls = list_controls(&dev)?;
    println!("{}: {} controls", path.display(), ctls.len());
    for d in &ctls {
        let cur = dev
            .control(d.id)
            .map(|c| format!("{:?}", c.value))
            .unwrap_or_else(|e| format!("<{e}>"));
        println!(
            "  {:#010x} {:<32} {:?} min {} max {} step {} default {} current {cur}",
            d.id, d.name, d.typ, d.minimum, d.maximum, d.step, d.default
        );
    }
    Ok(())
}

fn run(args: Args) -> Result<bool> {
    if args.list {
        list()?;
        return Ok(true);
    }
    let path = match args.device.clone() {
        Some(p) => p,
        None => {
            glass_capture::auto_device()
                .context("no usable capture device")?
                .path
        }
    };
    if args.controls {
        controls(&path)?;
        return Ok(true);
    }
    let prefs = Prefs {
        allow_mjpeg: args.allow_mjpeg,
        ..Prefs::default()
    };
    let selected = match args.mode {
        Some(m) => m,
        None => {
            let dev = v4l::Device::with_path(&path)?;
            let modes = enumerate_modes(&dev, &prefs)?;
            select_mode(&modes, &prefs).context("no usable mode")?
        }
    };
    println!("device:     {}", path.display());
    println!("selected:   {selected}");
    let mut cap = Capture::open(&path, &selected, args.buffers)?;
    let neg = cap.negotiated();
    println!(
        "actual:     {} (stride {}, sizeimage {})",
        neg.mode, neg.stride, neg.size
    );
    println!(
        "exposure:   {:?}",
        apply_exposure(
            cap.device(),
            args.exposure,
            (neg.mode.period_ns() / 1000) as u32
        )?
    );

    let mut samples = Vec::with_capacity(args.frames as usize);
    let mut luma = Vec::with_capacity((neg.mode.width * neg.mode.height) as usize);
    if args.dump_nv12.is_some() && &neg.mode.fourcc != b"NV12" {
        anyhow::bail!("--dump-nv12 needs an NV12 mode, negotiated {}", neg.mode);
    }
    let mut nv12 = Vec::with_capacity((neg.mode.width * neg.mode.height * 3 / 2) as usize);
    let mut mono = true;
    for i in 0..args.frames {
        let f = cap.next_newest(Duration::from_secs(2))?;
        mono &= f.ts_from_driver;
        samples.push(Sample {
            t_ns: f.t_ns,
            t_dqbuf_ns: f.t_dqbuf_ns,
            sequence: f.sequence,
            drained: f.drained,
        });
        if args.snapshot.is_some() && i + 1 == args.frames {
            extract_luma(
                f.fourcc,
                f.y,
                f.stride as usize,
                f.width as usize,
                f.height as usize,
                &mut luma,
            );
        }
        if args.dump_nv12.is_some() && i + 1 == args.frames {
            let uv = f.uv.context("NV12 frame without a chroma plane")?;
            pack_nv12(
                f.y,
                uv,
                f.stride as usize,
                f.width as usize,
                f.height as usize,
                &mut nv12,
            );
        }
    }
    let ts_src = cap.timestamp_source();
    drop(cap);

    let r = analyse(&samples).context("need at least 2 frames")?;
    println!(
        "timestamps: {} ({:?})",
        if mono {
            "driver CLOCK_MONOTONIC"
        } else {
            "DQBUF time (driver not monotonic)"
        },
        ts_src
    );
    println!("frames:     {}", r.frames);
    println!(
        "fps:        {:.3} delivered vs {:.3} nominal",
        r.fps,
        neg.mode.fps()
    );
    println!(
        "interval:   mean {:.3} ms  std {:.3} ms  p99 {:.3} ms  max {:.3} ms",
        r.interval_mean_ms, r.interval_std_ms, r.interval_p99_ms, r.interval_max_ms
    );
    println!("seq gaps:   {}   drained: {}", r.seq_gaps, r.drained);
    println!(
        "dqbuf lat:  p50 {:.1} us  p99 {:.1} us (DQBUF return − buffer timestamp)",
        r.lat_p50_us, r.lat_p99_us
    );
    if let Some(p) = &args.snapshot {
        write_pgm(p, neg.mode.width as usize, neg.mode.height as usize, &luma)?;
        let mean = luma.iter().map(|&v| v as u64).sum::<u64>() as f64 / luma.len().max(1) as f64;
        println!(
            "snapshot:   {} ({}x{}, luma mean {:.1})",
            p.display(),
            neg.mode.width,
            neg.mode.height,
            mean
        );
    }
    if let Some(p) = &args.dump_nv12 {
        write_bytes(p, &nv12)?;
        println!(
            "nv12 dump:  {} ({}x{}, {} bytes)",
            p.display(),
            neg.mode.width,
            neg.mode.height,
            nv12.len()
        );
    }
    let ok = fps_ok(r.fps, neg.mode.fps());
    println!("G1 fps check (±2%): {}", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    if args.frames < 2 && !args.list && !args.controls {
        eprintln!("--frames must be at least 2");
        return ExitCode::from(2);
    }
    match run(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_nv12_drops_stride_padding() {
        // 4x2 visible, stride 6: Y rows [0..4) of each 6-byte line, then one chroma row.
        let y: Vec<u8> = (0..12).collect();
        let uv: Vec<u8> = (100..106).collect();
        let mut out = Vec::new();
        pack_nv12(&y, &uv, 6, 4, 2, &mut out);
        assert_eq!(out, [0, 1, 2, 3, 6, 7, 8, 9, 100, 101, 102, 103]);
        assert_eq!(out.len(), 4 * 2 * 3 / 2);
    }

    fn samples(period: u64, n: u32) -> Vec<Sample> {
        (0..n)
            .map(|i| Sample {
                t_ns: 1_000 + i as u64 * period,
                t_dqbuf_ns: 1_000 + i as u64 * period + 80_000,
                sequence: i,
                drained: 0,
            })
            .collect()
    }

    #[test]
    fn steady_30fps() {
        let r = analyse(&samples(33_333_333, 301)).unwrap();
        assert!((r.fps - 30.0).abs() < 1e-3, "{}", r.fps);
        assert!(r.interval_std_ms < 1e-9);
        assert_eq!(r.seq_gaps, 0);
        assert!((r.lat_p50_us - 80.0).abs() < 1e-9);
        assert!(fps_ok(r.fps, 30.0));
        assert!(!fps_ok(15.0, 30.0));
        assert!(fps_ok(29.5, 30.0) && !fps_ok(29.3, 30.0));
    }

    #[test]
    fn gaps_and_drains_counted() {
        let mut s = samples(10_000_000, 5);
        s[3].sequence = 4; // 2 → 4: one lost
        s[4].sequence = 6; // 4 → 6: one lost
        s[2].drained = 2;
        let r = analyse(&s).unwrap();
        assert_eq!(r.seq_gaps, 2);
        assert_eq!(r.drained, 2);
        assert!(analyse(&s[..1]).is_none());
    }

    #[test]
    fn luma_extraction() {
        let mut out = Vec::new();
        // NV12/GREY: stride 4, width 3, height 2
        extract_luma(*b"NV12", &[1, 2, 3, 0, 4, 5, 6, 0], 4, 3, 2, &mut out);
        assert_eq!(out, [1, 2, 3, 4, 5, 6]);
        // YUYV: width 2 → 4 bytes per row, Y at even bytes
        extract_luma(
            *b"YUYV",
            &[10, 99, 11, 98, 12, 97, 13, 96],
            4,
            2,
            2,
            &mut out,
        );
        assert_eq!(out, [10, 11, 12, 13]);
    }
}
