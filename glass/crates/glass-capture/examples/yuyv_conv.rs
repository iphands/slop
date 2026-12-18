//! Time `yuyv_to_nv12` at a camera size (Plan 11 T1): `cargo run --release -p glass-capture
//! --example yuyv_conv [WxH] [iterations]`.

use std::hint::black_box;
use std::time::Instant;

use glass_capture::convert::{nv12_len, yuyv_to_nv12};

fn main() {
    let mut args = std::env::args().skip(1);
    let size = args.next().unwrap_or_else(|| "640x480".into());
    let iters: usize = args.next().map_or(1000, |s| s.parse().expect("iterations"));
    let (w, h) = size.split_once('x').expect("WxH");
    let (w, h): (usize, usize) = (w.parse().expect("width"), h.parse().expect("height"));

    // Not all-zero, so nothing can short-cut the work.
    let src: Vec<u8> = (0..2 * w * h).map(|i| (i * 7 % 251) as u8).collect();
    let mut dst = vec![0u8; nv12_len(w, h)];
    for _ in 0..50 {
        yuyv_to_nv12(black_box(&src), 2 * w, w, h, &mut dst); // warm caches + clocks
    }
    let mut ns: Vec<u64> = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t = Instant::now();
        yuyv_to_nv12(black_box(&src), 2 * w, w, h, black_box(&mut dst));
        ns.push(t.elapsed().as_nanos() as u64);
    }
    ns.sort_unstable();
    let pct = |p: f64| ns[((p * iters as f64).ceil() as usize).clamp(1, iters) - 1] as f64 / 1e3;
    println!(
        "yuyv_to_nv12 {w}x{h}: p50 {:.1} us, p99 {:.1} us, max {:.1} us ({iters} iterations)",
        pct(0.5),
        pct(0.99),
        ns[iters - 1] as f64 / 1e3
    );
}
