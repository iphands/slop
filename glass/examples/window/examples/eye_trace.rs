//! The eye glass-window would render from, at 60 Hz, without opening a window (Plan 13 T3): turn
//! gain 1 (today) and `--gain` side by side, prediction included. CSV on stdout, mm.
//!
//!   GLASS_SOCKET=<private> cargo run --release -p glass-window --example eye_trace -- --secs 63

use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use glass_window::eye::TurnGain;
use glass_window::input::{EyeSource, Mode, Source};

#[derive(Debug, Parser)]
struct Args {
    #[arg(long, default_value_t = 10.0)]
    secs: f64,
    #[arg(long, default_value_t = 0.0)]
    gain: f32,
}

const FRAME: Duration = Duration::from_nanos(16_666_667);

fn main() -> Result<()> {
    let a = Args::parse();
    let turn = |gain| TurnGain {
        gain,
        ..TurnGain::default()
    };
    let mut today = EyeSource::new(Mode::Auto, true, turn(1.0));
    let mut damped = EyeSource::new(Mode::Auto, true, turn(a.gain));
    println!("seq,x1,y1,z1,xg,yg,zg");
    let start = Instant::now();
    let mut due = start;
    while start.elapsed().as_secs_f64() < a.secs {
        let delay = FRAME.as_nanos() as u64;
        let (t, d) = (today.sample((1, 1), delay), damped.sample((1, 1), delay));
        // A packet landing between the two reads gives them different frames: skip that pair.
        if let (Some(s), true, Source::Glass) = (t.seq, t.seq == d.seq, d.source) {
            let (t, d) = (t.eye * 1e3, d.eye * 1e3);
            println!(
                "{s},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}",
                t.x, t.y, t.z, d.x, d.y, d.z
            );
        }
        due += FRAME;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    Ok(())
}
