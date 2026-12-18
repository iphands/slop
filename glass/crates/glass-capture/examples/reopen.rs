//! Open, stream 30 frames and close the camera N times in one process, timing each step; then open
//! it a second time while it streams (Plan 15 T1). Nobody needs to be at the camera.
//! `cargo run --release -p glass-capture --example reopen -- [cycles] [device]`
use std::io;
use std::os::raw::{c_int, c_void};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use glass_capture::{Capture, Mode, Prefs, auto_device, enumerate_modes, select_mode};
use v4l::v4l_sys::{
    v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE as CAPTURE, v4l2_buffer,
    v4l2_memory_V4L2_MEMORY_MMAP as MMAP, v4l2_requestbuffers,
};
use v4l::v4l2::{self, vidioc};
use v4l::video::Capture as _;
use v4l::video::capture::Parameters;
use v4l::{Format, FourCC, Fraction};

const FRAMES: u32 = 30;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn mean(y: &[u8]) -> u64 {
    let n = y.iter().step_by(97).count().max(1) as u64;
    y.iter().step_by(97).map(|&v| v as u64).sum::<u64>() / n
}

fn cycle(i: u32, path: &Path, mode: &Mode) -> io::Result<()> {
    let t = Instant::now();
    let mut cap = Capture::open(path, mode, 3)?;
    let open = ms(t);
    let t = Instant::now();
    let (mut first_ms, mut first_seq, mut last_seq, mut gaps) = (0.0, 0, 0, 0);
    let (mut y0, mut y1) = (0, 0);
    for k in 0..FRAMES {
        let f = cap.next_newest(Duration::from_secs(3))?;
        if k == 0 {
            (first_ms, first_seq, y0) = (ms(t), f.sequence, mean(f.y));
        } else {
            gaps += f.sequence.wrapping_sub(last_seq).saturating_sub(1);
        }
        (last_seq, y1) = (f.sequence, mean(f.y));
    }
    let t = Instant::now();
    drop(cap);
    println!(
        "cycle {i:2}: open {open:7.1} ms  first frame +{first_ms:5.1} ms (seq {first_seq})  gaps {gaps}  \
         close {:6.1} ms  luma {y0} -> {y1}",
        ms(t)
    );
    Ok(())
}

/// The same calls as `Capture::open` without mapping the buffers, timed one by one.
fn steps(path: &Path, mode: &Mode) -> io::Result<()> {
    let t = Instant::now();
    let dev = v4l::Device::with_path(path)?;
    let fd = dev.handle().fd();
    let mut out = format!("steps: open() {:.1}", ms(t));
    let t = Instant::now();
    dev.set_format(&Format::new(
        mode.width,
        mode.height,
        FourCC::new(&mode.fourcc),
    ))?;
    let (num, den) = mode.interval;
    dev.set_params(&Parameters::new(Fraction::new(num, den)))?;
    out += &format!("  S_FMT+S_PARM {:.1}", ms(t));
    let mut call = |name: &str, req, arg: *mut c_void| {
        let t = Instant::now();
        // SAFETY: every call below passes the struct its request expects; `dev` keeps `fd` open.
        unsafe { v4l2::ioctl(fd, req, arg)? };
        out += &format!("  {name} {:.1}", ms(t));
        io::Result::Ok(())
    };
    // SAFETY: zeroed is a valid initial state for these C structs.
    let mut req: v4l2_requestbuffers = unsafe { std::mem::zeroed() };
    (req.count, req.type_, req.memory) = (3, CAPTURE, MMAP);
    let mut ty = CAPTURE as c_int;
    call("REQBUFS", vidioc::VIDIOC_REQBUFS, (&raw mut req).cast())?;
    for i in 0..req.count {
        // SAFETY: as above.
        let mut b: v4l2_buffer = unsafe { std::mem::zeroed() };
        (b.index, b.type_, b.memory) = (i, CAPTURE, MMAP);
        call("QBUF", vidioc::VIDIOC_QBUF, (&raw mut b).cast())?;
    }
    call("STREAMON", vidioc::VIDIOC_STREAMON, (&raw mut ty).cast())?;
    call("STREAMOFF", vidioc::VIDIOC_STREAMOFF, (&raw mut ty).cast())?;
    req.count = 0;
    call("REQBUFS(0)", vidioc::VIDIOC_REQBUFS, (&raw mut req).cast())?;
    let t = Instant::now();
    drop(dev);
    println!("{out}  close() {:.1} ms", ms(t));
    Ok(())
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let cycles: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(10);
    let path = match args.next() {
        Some(p) => PathBuf::from(p),
        None => {
            auto_device()
                .ok_or_else(|| io::Error::other("no camera"))?
                .path
        }
    };
    // As glassd chooses its tracking mode.
    let prefs = Prefs {
        min_width: 640,
        min_height: 480,
        ..Prefs::default()
    };
    let modes = enumerate_modes(&v4l::Device::with_path(&path)?, &prefs)?;
    let mode = select_mode(&modes, &prefs).ok_or_else(|| io::Error::other("no usable mode"))?;
    println!("{} {mode}", path.display());

    for i in 1..=cycles {
        cycle(i, &path, &mode)?;
    }
    for _ in 0..3 {
        steps(&path, &mode)?;
    }

    let mut first = Capture::open(&path, &mode, 3)?;
    first.next_newest(Duration::from_secs(3))?;
    match Capture::open(&path, &mode, 3) {
        Ok(_) => println!("second open while streaming: SUCCEEDED"),
        Err(e) => println!(
            "second open while streaming: {e} (kind {:?}, errno {:?})",
            e.kind(),
            e.raw_os_error()
        ),
    }
    let seq = first.next_newest(Duration::from_secs(3))?.sequence;
    println!("the first one still streams (seq {seq})");
    drop(first);
    cycle(cycles + 1, &path, &mode)
}
