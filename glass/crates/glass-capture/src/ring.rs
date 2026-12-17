//! Our own MMAP streaming ring with non-blocking drain-to-newest.
//!
//! `v4l::io::mmap::Stream::next()` re-queues the previous buffer and then blocks for exactly one
//! more (`v4l-0.14.0/src/io/mmap/stream.rs:190`), and its arena is `pub(crate)`, so a caller
//! cannot dequeue several buffers and keep only the newest. This ring does:
//!
//! 1. re-queue the buffer lent out by the previous call;
//! 2. `poll(POLLIN)` with a timeout, then `DQBUF` (the fd is `O_NONBLOCK`);
//! 3. keep `DQBUF`-ing until `EAGAIN`, re-queuing each older buffer immediately;
//! 4. lend the newest buffer out as a [`Frame`].
//!
//! Nothing allocates after [`Capture::open`].

use std::io;
use std::os::fd::BorrowedFd;
use std::os::raw::{c_int, c_void};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use rustix::time::{ClockId, Timespec, clock_gettime};
use v4l::v4l_sys::{
    V4L2_BUF_FLAG_TIMESTAMP_MASK, V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC, V4L2_BUF_FLAG_TSTAMP_SRC_MASK,
    V4L2_BUF_FLAG_TSTAMP_SRC_SOE, v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE, v4l2_buffer,
    v4l2_memory_V4L2_MEMORY_MMAP, v4l2_requestbuffers,
};
use v4l::v4l2::{self, vidioc};
use v4l::video::Capture as _;
use v4l::{Format, FourCC, Fraction};

use crate::frame::{Frame, plane_layout};
use crate::mode::Mode;

fn now_ns() -> u64 {
    let t = clock_gettime(ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

/// Where the driver says its buffer timestamps come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimestampSource {
    /// `V4L2_BUF_FLAG_TSTAMP_SRC_EOF` (0): end of frame — the V4L2 default.
    EndOfFrame,
    /// `V4L2_BUF_FLAG_TSTAMP_SRC_SOE`: start of exposure.
    StartOfExposure,
}

#[derive(Debug)]
struct Mapping {
    ptr: *mut c_void,
    len: usize,
}

/// Format and timing the driver actually accepted (it may adjust what was requested).
#[derive(Clone, Copy, Debug)]
pub struct Negotiated {
    pub mode: Mode,
    /// `bytesperline`.
    pub stride: u32,
    /// `sizeimage`.
    pub size: u32,
}

/// An open, streaming camera.
pub struct Capture {
    dev: v4l::Device,
    fd: c_int,
    maps: Vec<Mapping>,
    /// Buffer currently lent out as a `Frame`, and its dequeued descriptor.
    held: Option<v4l2_buffer>,
    negotiated: Negotiated,
    warned_clock: bool,
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("fd", &self.fd)
            .field("buffers", &self.maps.len())
            .field("held", &self.held.map(|b| b.index))
            .field("negotiated", &self.negotiated)
            .finish()
    }
}

// SAFETY: the raw pointers are private MMAP regions owned exclusively by this struct; nothing
// aliases them across threads.
unsafe impl Send for Capture {}

fn buf_desc(index: u32) -> v4l2_buffer {
    // SAFETY: v4l2_buffer is a plain C struct; all-zero is a valid initial state.
    let mut b: v4l2_buffer = unsafe { std::mem::zeroed() };
    b.index = index;
    b.type_ = v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE;
    b.memory = v4l2_memory_V4L2_MEMORY_MMAP;
    b
}

impl Capture {
    /// Open `path`, set `mode`, allocate and map `n_bufs` buffers, queue them and stream.
    pub fn open(path: &std::path::Path, mode: &Mode, n_bufs: u32) -> io::Result<Self> {
        let dev = v4l::Device::with_path(path)?; // opens O_RDWR | O_NONBLOCK
        let fd = dev.handle().fd();

        let want = Format::new(mode.width, mode.height, FourCC::new(&mode.fourcc));
        let got = dev.set_format(&want)?;
        let params = dev.set_params(&v4l::video::capture::Parameters::new(Fraction::new(
            mode.interval.0,
            mode.interval.1,
        )))?;
        let actual = Mode {
            fourcc: got.fourcc.repr,
            width: got.width,
            height: got.height,
            interval: (params.interval.numerator, params.interval.denominator),
        }
        .reduced();
        if actual != mode.reduced() {
            tracing::warn!(requested = %mode, accepted = %actual, "driver adjusted the mode");
        }
        if plane_layout(actual.fourcc, got.stride, got.height, got.size as usize).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "unsupported format/size from driver: {actual} stride {} size {}",
                    got.stride, got.size
                ),
            ));
        }

        let mut cap = Self {
            dev,
            fd,
            maps: Vec::with_capacity(n_bufs as usize),
            held: None,
            negotiated: Negotiated {
                mode: actual,
                stride: got.stride,
                size: got.size,
            },
            warned_clock: false,
        };

        // SAFETY: zeroed is valid for this C struct.
        let mut req: v4l2_requestbuffers = unsafe { std::mem::zeroed() };
        req.count = n_bufs;
        req.type_ = v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE;
        req.memory = v4l2_memory_V4L2_MEMORY_MMAP;
        cap.ioctl(vidioc::VIDIOC_REQBUFS, &mut req)?;
        if req.count < 2 {
            return Err(io::Error::other(format!(
                "driver granted only {} buffers",
                req.count
            )));
        }
        // SAFETY: the fd stays open for the lifetime of `cap.dev`.
        let bfd = unsafe { BorrowedFd::borrow_raw(fd) };
        for i in 0..req.count {
            let mut b = buf_desc(i);
            cap.ioctl(vidioc::VIDIOC_QUERYBUF, &mut b)?;
            // SAFETY: offset/length come from QUERYBUF for this fd; mapping is unmapped in Drop.
            let (len, off) = (b.length as usize, unsafe { b.m.offset } as u64);
            let ptr = unsafe {
                mmap(
                    std::ptr::null_mut(),
                    len,
                    ProtFlags::READ | ProtFlags::WRITE,
                    MapFlags::SHARED,
                    bfd,
                    off,
                )?
            };
            cap.maps.push(Mapping { ptr, len });
        }
        for i in 0..req.count {
            cap.ioctl(vidioc::VIDIOC_QBUF, &mut buf_desc(i))?;
        }
        let mut ty: c_int = v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE as c_int;
        cap.ioctl(vidioc::VIDIOC_STREAMON, &mut ty)?;
        tracing::info!(mode = %actual, stride = got.stride, size = got.size, buffers = req.count, "streaming");
        Ok(cap)
    }

    fn ioctl<T>(&self, req: vidioc::_IOC_TYPE, arg: &mut T) -> io::Result<()> {
        // SAFETY: `arg` is the struct type the request expects (callers pair them up).
        unsafe { v4l2::ioctl(self.fd, req, arg as *mut T as *mut c_void) }
    }

    /// The format and frame interval the driver accepted.
    pub fn negotiated(&self) -> Negotiated {
        self.negotiated
    }

    /// The underlying `v4l` device (for controls).
    pub fn device(&self) -> &v4l::Device {
        &self.dev
    }

    /// Non-blocking DQBUF. `Ok(None)` on `EAGAIN`.
    fn try_dqbuf(&self) -> io::Result<Option<v4l2_buffer>> {
        let mut b = buf_desc(0);
        match self.ioctl(vidioc::VIDIOC_DQBUF, &mut b) {
            Ok(()) => Ok(Some(b)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) if e.raw_os_error() == Some(libc_eintr()) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn qbuf(&self, index: u32) -> io::Result<()> {
        self.ioctl(vidioc::VIDIOC_QBUF, &mut buf_desc(index))
    }

    /// Wait up to `timeout` for a frame, then return the **newest** one available, re-queuing
    /// any older ones. The previous frame is returned to the driver first.
    pub fn next_newest(&mut self, timeout: Duration) -> io::Result<Frame<'_>> {
        if let Some(b) = self.held.take() {
            self.qbuf(b.index)?;
        }
        let deadline = now_ns() + timeout.as_nanos() as u64;
        // SAFETY: fd valid for self's lifetime.
        let bfd = unsafe { BorrowedFd::borrow_raw(self.fd) };
        let mut newest = loop {
            let left = deadline.saturating_sub(now_ns());
            let ts = Timespec {
                tv_sec: (left / 1_000_000_000) as _,
                tv_nsec: (left % 1_000_000_000) as _,
            };
            let mut fds = [PollFd::from_borrowed_fd(bfd, PollFlags::IN)];
            match poll(&mut fds, Some(&ts)) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "no frame before timeout",
                    ));
                }
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
            }
            if fds[0]
                .revents()
                .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
            {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "device error/hangup (unplugged?)",
                ));
            }
            if let Some(b) = self.try_dqbuf()? {
                break b;
            }
        };
        let mut drained = 0u32;
        while let Some(b) = self.try_dqbuf()? {
            self.qbuf(newest.index)?;
            newest = b;
            drained += 1;
        }
        let t_dqbuf_ns = now_ns();
        self.held = Some(newest);

        let tv = newest.timestamp;
        let ts_ns = tv.tv_sec as u64 * 1_000_000_000 + tv.tv_usec as u64 * 1_000;
        let mono = newest.flags & V4L2_BUF_FLAG_TIMESTAMP_MASK == V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC;
        if !mono && !self.warned_clock {
            tracing::warn!(
                flags = format_args!("{:#x}", newest.flags),
                "driver timestamps are not CLOCK_MONOTONIC; using DQBUF time"
            );
            self.warned_clock = true;
        }

        let n = self.negotiated;
        let map = &self.maps[newest.index as usize];
        let used = (newest.bytesused as usize).min(map.len);
        // SAFETY: the buffer is dequeued (owned by us) until the next call re-queues it, and
        // the returned slices borrow `self` mutably, so they cannot outlive that.
        let data: &[u8] = unsafe { std::slice::from_raw_parts(map.ptr as *const u8, used) };
        let layout =
            plane_layout(n.mode.fourcc, n.stride, n.mode.height, used).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("short buffer: {used} bytes"),
                )
            })?;
        Ok(Frame {
            data,
            y: &data[..layout.y_len.min(used)],
            uv: layout.uv.map(|(o, l)| &data[o..o + l]),
            fourcc: n.mode.fourcc,
            width: n.mode.width,
            height: n.mode.height,
            stride: n.stride,
            t_ns: if mono { ts_ns } else { t_dqbuf_ns },
            t_dqbuf_ns,
            sequence: newest.sequence,
            drained,
            ts_from_driver: mono,
            flags: newest.flags,
        })
    }

    /// Timestamp source the driver reports for the last frame (meaningful after the first).
    pub fn timestamp_source(&self) -> Option<TimestampSource> {
        self.held.map(|b| {
            if b.flags & V4L2_BUF_FLAG_TSTAMP_SRC_MASK == V4L2_BUF_FLAG_TSTAMP_SRC_SOE {
                TimestampSource::StartOfExposure
            } else {
                TimestampSource::EndOfFrame
            }
        })
    }
}

const fn libc_eintr() -> i32 {
    4 // EINTR on Linux (all architectures)
}

impl Drop for Capture {
    fn drop(&mut self) {
        let mut ty: c_int = v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE as c_int;
        let _ = self.ioctl(vidioc::VIDIOC_STREAMOFF, &mut ty);
        for m in self.maps.drain(..) {
            // SAFETY: each mapping was created by mmap in `open` with this length.
            let _ = unsafe { munmap(m.ptr, m.len) };
        }
        // SAFETY: zeroed is valid; count 0 frees the driver's buffers.
        let mut req: v4l2_requestbuffers = unsafe { std::mem::zeroed() };
        req.type_ = v4l2_buf_type_V4L2_BUF_TYPE_VIDEO_CAPTURE;
        req.memory = v4l2_memory_V4L2_MEMORY_MMAP;
        let _ = self.ioctl(vidioc::VIDIOC_REQBUFS, &mut req);
    }
}
