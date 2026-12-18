//! glass-probe: list cameras and modes, dump controls, stream N frames and report delivered fps,
//! inter-frame jitter, sequence gaps, drains and DQBUF latency. Exit 1 when the delivered fps is
//! more than 2% off the selected mode's nominal rate (GOALS G1, mechanical); exit 2 on error.
//!
//! `--record <file>` writes every streamed frame to a `.glassrec` clip for `glassd --replay`
//! (Plan 08). It exits 0 only if the clip is continuous (no seq gaps, nothing drained), whatever
//! the G1 verdict.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use glass_capture::{
    Capture, Exposure, Mode, Prefs, RecWriter, Support, apply_exposure, enumerate_modes,
    list_controls, list_devices, parse_mode, select_mode,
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
    /// Record every streamed frame (after a 2 s warm-up) to a `.glassrec` clip (NV12 only).
    #[arg(long)]
    record: Option<PathBuf>,
    /// Cues printed while recording: `still` (sit still), `moves` (a timed head-move sequence) or
    /// `turns` (head turns, nods and eye-only glances with the body still; needs ~45 s). `moves` and
    /// `turns` are also written to `<record>.cues` as `frame_index cue` lines.
    #[arg(long, requires = "record", value_parser = ["still", "moves", "turns"])]
    prompts: Option<String>,
    /// Write one CSV line per frame — `seq,t_ts_ns,t_dq_ns,luma_mean,bytes` (`CLOCK_MONOTONIC` ns;
    /// luma empty for MJPEG) — for the glass-to-glass flash test (`tools/g2g.py`, Plan 12).
    #[arg(long)]
    luma_log: Option<PathBuf>,
    /// `--luma-log` over this rectangle only (`X,Y,W,H` pixels, every pixel), e.g. around a
    /// keyboard LED for the camera-only test (`tools/led_flash.py`).
    #[arg(long, requires = "luma_log", value_parser = parse_roi)]
    luma_roi: Option<Roi>,
}

/// A pixel rectangle: x, y, w, h.
type Roi = (usize, usize, usize, usize);

fn parse_roi(s: &str) -> Result<Roi, String> {
    let v: Vec<usize> = s
        .split(',')
        .map(|p| p.trim().parse().map_err(|e| format!("{p:?}: {e}")))
        .collect::<Result<_, _>>()?;
    match v[..] {
        [x, y, w, h] if w > 0 && h > 0 => Ok((x, y, w, h)),
        _ => Err(format!("expected X,Y,W,H with W, H > 0, got {s:?}")),
    }
}

/// Frames streamed but not recorded at the start, so auto-exposure settles (~2 s at 30 fps).
const RECORD_WARMUP: u32 = 60;

/// The `--prompts moves` sequence: (seconds into the clip, cue, what to tell the person).
const MOVES: [(u32, &str, &str); 12] = [
    (0, "centre", "face the screen, centred, ~60 cm"),
    (5, "left", "move your head to YOUR left"),
    (10, "centre", "back to centre"),
    (15, "right", "move your head to YOUR right"),
    (20, "centre", "back to centre"),
    (25, "up", "raise your head (sit up / lean up)"),
    (30, "centre", "back to centre"),
    (35, "down", "lower your head (slouch down)"),
    (40, "centre", "back to centre"),
    (45, "near", "lean in towards the screen"),
    (50, "centre", "back to centre"),
    (55, "far", "lean back, away from the screen"),
];

/// The `--prompts turns` sequence (Plan 13): rotation without translation. Same shape as [`MOVES`].
/// Each cue rings the terminal bell, because the person may be looking away from the screen.
const TURNS: [(u32, &str, &str); 14] = [
    (
        0,
        "centre",
        "face the screen, ~60 cm; keep your BODY still from now on",
    ),
    (4, "turn-left", "turn your HEAD ~30 deg to YOUR left, hold"),
    (7, "centre", "face the screen"),
    (
        10,
        "turn-right",
        "turn your HEAD ~30 deg to YOUR right, hold",
    ),
    (13, "centre", "face the screen"),
    (16, "nod-up", "tip your head back ~20 deg, hold"),
    (19, "centre", "face the screen"),
    (22, "nod-down", "chin down ~20 deg, hold"),
    (25, "centre", "face the screen"),
    (
        28,
        "eyes-left",
        "head still, only your EYES to YOUR left, hold",
    ),
    (
        31,
        "eyes-right",
        "head still, only your EYES to YOUR right, hold",
    ),
    (34, "centre", "look at the screen"),
    (
        37,
        "shake",
        "keep turning your head left-right-left, about 1 turn/s",
    ),
    (42, "centre", "face the screen until it stops"),
];

/// Cues for a clip of `frames` frames at `fps`: (frame index, cue, message).
fn cues(kind: &str, fps: f64, frames: u32) -> Vec<(u32, &'static str, String)> {
    let at = |s: u32| (s as f64 * fps).round() as u32;
    let timed = |seq: &[(u32, &'static str, &str)]| {
        seq.iter()
            .map(|&(s, cue, msg)| (at(s), cue, msg.to_string()))
            .filter(|&(i, ..)| i < frames)
            .collect()
    };
    match kind {
        "moves" => timed(&MOVES),
        "turns" => timed(&TURNS),
        _ => (0..)
            .map(|k| k * 15)
            .map(|s| {
                let left = (frames as f64 / fps - s as f64).max(0.0);
                (
                    at(s),
                    "still",
                    format!("sit still, face the screen ({left:.0} s left)"),
                )
            })
            .take_while(|&(i, ..)| i < frames)
            .collect(),
    }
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
/// Mean luma (raw formats; `None` for MJPEG): over every 4th pixel of every 4th row, or over
/// every pixel of `roi` (clipped to the frame).
fn luma_mean(
    fourcc: [u8; 4],
    y: &[u8],
    stride: usize,
    w: usize,
    h: usize,
    roi: Option<Roi>,
) -> Option<f64> {
    let bpp = match &fourcc {
        b"YUYV" => 2, // Y0 U Y1 V: luma at even bytes
        b"NV12" | b"GREY" => 1,
        _ => return None,
    };
    let (x0, y0, rw, rh, step) = match roi {
        Some((x, yy, rw, rh)) => (x.min(w), yy.min(h), rw, rh, 1),
        None => (0, 0, w, h, 4),
    };
    let (x1, y1) = ((x0 + rw).min(w), (y0 + rh).min(h));
    let (mut sum, mut n) = (0u64, 0u64);
    for row in (y0..y1).step_by(step) {
        let line = &y[row * stride + x0 * bpp..row * stride + x1 * bpp];
        for &v in line.iter().step_by(step * bpp) {
            sum += v as u64;
            n += 1;
        }
    }
    (n > 0).then(|| sum as f64 / n as f64)
}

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
    let mut rec = match &args.record {
        Some(p) => {
            if &neg.mode.fourcc != b"NV12" {
                anyhow::bail!("--record needs an NV12 mode, negotiated {}", neg.mode);
            }
            let w = RecWriter::create(
                p,
                neg.mode.width,
                neg.mode.height,
                (neg.mode.fps() * 1000.0).round() as u32,
            )
            .with_context(|| format!("create {}", p.display()))?;
            eprintln!(">>> warming up for {RECORD_WARMUP} frames (auto-exposure), then recording");
            Some(w)
        }
        None => None,
    };
    let cue_list = match (&args.record, args.prompts.as_deref()) {
        (Some(_), Some(kind)) => cues(kind, neg.mode.fps(), args.frames),
        _ => Vec::new(),
    };
    let mut luma_log = match &args.luma_log {
        Some(p) => {
            let f = std::fs::File::create(p).with_context(|| format!("create {}", p.display()))?;
            let mut w = std::io::BufWriter::new(f);
            writeln!(w, "seq,t_ts_ns,t_dq_ns,luma_mean,bytes")?;
            Some(w)
        }
        None => None,
    };
    let warmup = if rec.is_some() { RECORD_WARMUP } else { 0 };
    let mut mono = true;
    for k in 0..warmup + args.frames {
        let f = cap.next_newest(Duration::from_secs(2))?;
        if k < warmup {
            continue;
        }
        let i = k - warmup;
        mono &= f.ts_from_driver;
        samples.push(Sample {
            t_ns: f.t_ns,
            t_dqbuf_ns: f.t_dqbuf_ns,
            sequence: f.sequence,
            drained: f.drained,
        });
        if let Some(w) = luma_log.as_mut() {
            let m = luma_mean(
                f.fourcc,
                f.y,
                f.stride as usize,
                f.width as usize,
                f.height as usize,
                args.luma_roi,
            );
            let m = m.map_or(String::new(), |m| format!("{m:.2}"));
            writeln!(
                w,
                "{},{},{},{m},{}",
                f.sequence,
                f.t_ns,
                f.t_dqbuf_ns,
                f.data.len()
            )?;
        }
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
        if let Some(w) = rec.as_mut() {
            if let Some((_, cue, msg)) = cue_list.iter().find(|(at, ..)| *at == i) {
                let bell = if args.prompts.as_deref() == Some("turns") {
                    "\x07"
                } else {
                    ""
                };
                eprintln!(
                    "{bell}>>> [{:5.1} s] {cue:>6}: {msg}",
                    i as f64 / neg.mode.fps()
                );
            }
            let uv = f.uv.context("NV12 frame without a chroma plane")?;
            pack_nv12(
                f.y,
                uv,
                f.stride as usize,
                f.width as usize,
                f.height as usize,
                &mut nv12,
            );
            w.push(&nv12)?;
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
    if let Some(mut w) = luma_log.take() {
        w.flush()?;
    }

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
    if let (Some(w), Some(p)) = (rec, &args.record) {
        let h = w
            .finish()
            .with_context(|| format!("finish {}", p.display()))?;
        println!(
            "recording:  {} ({} frames, {}x{}, {} bytes)",
            p.display(),
            h.frames,
            h.width,
            h.height,
            h.file_len()
        );
        if matches!(args.prompts.as_deref(), Some("moves" | "turns")) {
            let cp = PathBuf::from(format!("{}.cues", p.display()));
            let text: String = cue_list
                .iter()
                .map(|(at, cue, _)| format!("{at} {cue}\n"))
                .collect();
            write_bytes(&cp, text.as_bytes())?;
            println!("cues:       {} ({} cues)", cp.display(), cue_list.len());
        }
        if r.seq_gaps > 0 || r.drained > 0 {
            anyhow::bail!(
                "recording is NOT continuous ({} seq gaps, {} drained): record again",
                r.seq_gaps,
                r.drained
            );
        }
        return Ok(true);
    }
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

    #[test]
    fn luma_mean_samples_every_4th_pixel_and_row() {
        // 8x8 GREY, stride 10: value = column; sampled columns 0 and 4 → mean 2.
        let grey: Vec<u8> = (0..80).map(|i| (i % 10) as u8).collect();
        assert_eq!(luma_mean(*b"GREY", &grey, 10, 8, 8, None), Some(2.0));
        // ROI columns 5..7 of rows 1..3: every pixel → mean of 5, 6 = 5.5; clipped at the edge.
        assert_eq!(
            luma_mean(*b"GREY", &grey, 10, 8, 8, Some((5, 1, 2, 2))),
            Some(5.5)
        );
        assert_eq!(
            luma_mean(*b"GREY", &grey, 10, 8, 8, Some((6, 6, 9, 9))),
            Some(6.5)
        );
        // 8x4 YUYV, stride 16: luma = 200 at even bytes, chroma 0 must not count.
        let yuyv: Vec<u8> = (0..64).map(|i| if i % 2 == 0 { 200 } else { 0 }).collect();
        assert_eq!(luma_mean(*b"YUYV", &yuyv, 16, 8, 4, None), Some(200.0));
        assert_eq!(
            luma_mean(*b"YUYV", &yuyv, 16, 8, 4, Some((1, 1, 3, 2))),
            Some(200.0)
        );
        assert_eq!(luma_mean(*b"MJPG", &yuyv, 16, 8, 4, None), None);
        assert_eq!(parse_roi("1, 2,3,4"), Ok((1, 2, 3, 4)));
        assert!(parse_roi("1,2,0,4").is_err());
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
    fn record_cues() {
        let m = cues("moves", 30.0, 1800);
        assert_eq!(m.len(), 12);
        assert_eq!((m[1].0, m[1].1), (150, "left"));
        assert_eq!((m[11].0, m[11].1), (1650, "far"));
        assert_eq!(
            cues("moves", 30.0, 300).len(),
            2,
            "cues past the clip end are dropped"
        );
        let t = cues("turns", 30.0, 1350);
        assert_eq!(t.len(), 14);
        assert_eq!((t[1].0, t[1].1), (120, "turn-left"));
        assert_eq!((t[13].0, t[13].1), (1260, "centre"));
        let s = cues("still", 30.0, 2700);
        assert_eq!(
            s.iter().map(|c| c.0).collect::<Vec<_>>(),
            [0, 450, 900, 1350, 1800, 2250]
        );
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
