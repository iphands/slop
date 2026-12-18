//! The eye glass-window would render from, at 60 Hz, without opening a window: glassd's corrected eye
//! next to the uncorrected one from the raw block, prediction included in both. CSV on stdout, mm.
//! Change the gains with `glassd --turn-gain` or `glass-cat --set turn-gain=…`.
//!
//!   GLASS_SOCKET=<private> cargo run --release -p glass-window --example eye_trace -- --secs 63

use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use glam::Vec3;
use glass_client::proto::MAX_PREDICT_S;
use glass_window::input::{EyeSource, Mode, Source};

#[derive(Debug, Parser)]
struct Args {
    #[arg(long, default_value_t = 10.0)]
    secs: f64,
}

const FRAME: Duration = Duration::from_nanos(16_666_667);

fn main() -> Result<()> {
    let a = Args::parse();
    let mut src = EyeSource::new(Mode::Auto, true);
    println!("seq,turn_gain,raw_x,raw_y,raw_z,x,y,z");
    let start = Instant::now();
    let mut due = start;
    while start.elapsed().as_secs_f64() < a.secs {
        let delay = FRAME.as_nanos() as u64;
        let s = src.sample((1, 1), delay);
        if let (Some(seq), Source::Glass, Some(age), Some(r)) =
            (s.seq, s.source, s.pose_age_ns, src.raw())
        {
            let dt = ((age + delay) as f32 * 1e-9).min(MAX_PREDICT_S);
            let raw = Vec3::from(r.smooth_viewpoint) + Vec3::from(r.smooth_viewpoint_vel) * dt;
            let (u, e) = (raw * 1e3, s.eye * 1e3);
            println!(
                "{seq},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}",
                r.turn_gain, u.x, u.y, u.z, e.x, e.y, e.z
            );
        }
        due += FRAME;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    Ok(())
}
