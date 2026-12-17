//! Stream N frames and print per-frame timing:
//! `cargo run -p glass-capture --example smoke -- /dev/video1 90`
use std::time::Duration;

use glass_capture::{Capture, Prefs, enumerate_modes, select_mode};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "/dev/video1".into());
    let n: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(90);

    let dev = v4l::Device::with_path(&path)?;
    let prefs = Prefs::default();
    let modes = enumerate_modes(&dev, &prefs)?;
    println!("{} modes enumerated", modes.len());
    let mode = select_mode(&modes, &prefs).expect("no usable mode");
    drop(dev);
    println!("selected: {mode}");

    let mut cap = Capture::open(path.as_ref(), &mode, 3)?;
    println!("negotiated: {:?}", cap.negotiated());
    let mut prev: Option<(u64, u32)> = None;
    for i in 0..n {
        let f = cap.next_newest(Duration::from_millis(1000))?;
        let (t, seq, drained, flags, mono) =
            (f.t_ns, f.sequence, f.drained, f.flags, f.ts_from_driver);
        let lag = f.t_dqbuf_ns.saturating_sub(f.t_ns);
        let (ylen, uvlen) = (f.y.len(), f.uv.map(|u| u.len()));
        let samples = (f.y.len() / 97).max(1) as u64;
        let ymean = f.y.iter().step_by(97).map(|&v| v as u64).sum::<u64>() / samples;
        // `f` (which borrows `cap`) is not used past this point.
        match prev {
            Some((pt, ps)) => println!(
                "{i:3} seq {seq:6} (+{}) dt {:7.3} ms  dqbuf-lag {:6.3} ms  drained {drained}  \
                 flags {flags:#07x} mono {mono}  y-mean {ymean}",
                seq.wrapping_sub(ps),
                (t - pt) as f64 / 1e6,
                lag as f64 / 1e6
            ),
            None => println!(
                "  0 seq {seq:6} first frame  flags {flags:#07x} mono {mono}  ts-src {:?}  \
                 y {ylen} uv {uvlen:?}  y-mean {ymean}",
                cap.timestamp_source()
            ),
        }
        prev = Some((t, seq));
    }
    Ok(())
}
