//! Subscribe to glass pose packets.
//!
//! ```no_run
//! let mut sub = glass_client::Subscriber::connect_default()?;
//! loop {
//!     if let Some(p) = sub.latest()? {
//!         // render with the eye predicted ~one display frame ahead
//!         let eye = p.predict_viewpoint(glass_client::now_monotonic_ns() + 16_000_000);
//!         let _ = eye;
//!     }
//!     // render();
//! #   break;
//! }
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! The daemon pushes one packet per camera frame. [`Subscriber::latest`] drains whatever has
//! queued since the last call without blocking and returns the newest; [`Subscriber::recv`]
//! blocks for the next one.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;

pub use glass_proto::{self as proto, Packet, flags};
use rustix::io::Errno;
use rustix::net::{
    AddressFamily, RecvFlags, SocketAddrUnix, SocketFlags, SocketType, connect, recv, socket_with,
};
use rustix::time::{ClockId, clock_gettime};

/// Receive buffer: larger than a v1 packet so a longer (future/foreign) message is detected as
/// a length error instead of being silently truncated to 128 bytes.
const RECV_BUF: usize = 256;

/// `CLOCK_MONOTONIC` in nanoseconds — the clock every packet timestamp uses.
pub fn now_monotonic_ns() -> u64 {
    let t = clock_gettime(ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

/// Counters a subscriber keeps about what it has received.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Valid packets received.
    pub received: u64,
    /// Packets skipped according to `seq` (this reader missed them).
    pub seq_gaps: u64,
    /// Messages that failed [`Packet::decode`].
    pub decode_errors: u64,
}

/// A connection to glassd.
#[derive(Debug)]
pub struct Subscriber {
    fd: OwnedFd,
    last_seq: Option<u64>,
    stats: Stats,
}

fn disconnected() -> io::Error {
    io::Error::new(
        io::ErrorKind::ConnectionAborted,
        "glassd closed the connection",
    )
}

impl Subscriber {
    /// Connect to the socket at `path`.
    pub fn connect(path: impl AsRef<Path>) -> io::Result<Self> {
        let fd = socket_with(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )?;
        connect(&fd, &SocketAddrUnix::new(path.as_ref())?)?;
        Ok(Self::from_fd(fd))
    }

    /// Connect to [`glass_proto::socket_path`] (`$GLASS_SOCKET`, else
    /// `$XDG_RUNTIME_DIR/glass/track.sock`).
    pub fn connect_default() -> io::Result<Self> {
        Self::connect(glass_proto::socket_path())
    }

    /// Wrap an already-connected `SOCK_SEQPACKET` fd.
    pub fn from_fd(fd: OwnedFd) -> Self {
        Self {
            fd,
            last_seq: None,
            stats: Stats::default(),
        }
    }

    /// Counters since connect.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// One `recv`. `Ok(None)` = nothing queued (non-blocking only) or an undecodable message.
    fn recv_one(&mut self, flags: RecvFlags) -> io::Result<Option<Packet>> {
        let mut buf = [0u8; RECV_BUF];
        let n = loop {
            match recv(&self.fd, &mut buf[..], flags) {
                Ok((_, n)) => break n,
                Err(Errno::INTR) => continue,
                Err(Errno::AGAIN) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        };
        if n == 0 {
            return Err(disconnected());
        }
        match Packet::decode(&buf[..n.min(RECV_BUF)]) {
            Ok(p) => {
                if let Some(last) = self.last_seq {
                    if p.seq > last + 1 {
                        self.stats.seq_gaps += p.seq - last - 1;
                    }
                }
                self.last_seq = Some(p.seq);
                self.stats.received += 1;
                Ok(Some(p))
            }
            Err(_) => {
                self.stats.decode_errors += 1;
                Ok(None)
            }
        }
    }

    /// Drain everything queued without blocking; return the newest valid packet, or `None` if
    /// nothing new arrived. `Err` means the daemon went away.
    pub fn latest(&mut self) -> io::Result<Option<Packet>> {
        let mut newest = None;
        loop {
            let before = self.stats;
            match self.recv_one(RecvFlags::DONTWAIT)? {
                Some(p) => newest = Some(p),
                None if self.stats.decode_errors > before.decode_errors => continue,
                None => return Ok(newest),
            }
        }
    }

    /// Block until the next valid packet.
    pub fn recv(&mut self) -> io::Result<Packet> {
        loop {
            if let Some(p) = self.recv_one(RecvFlags::empty())? {
                return Ok(p);
            }
        }
    }
}

impl AsFd for Subscriber {
    /// For integrating into a host program's own `poll`/`epoll` loop.
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::net::{SendFlags, send, socketpair};

    fn pair() -> (OwnedFd, Subscriber) {
        let (a, b) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        (a, Subscriber::from_fd(b))
    }

    fn pkt(seq: u64) -> Packet {
        Packet {
            seq,
            viewpoint: [seq as f32, 0.0, 0.6],
            ..Packet::new_empty()
        }
    }

    fn push(fd: &OwnedFd, bytes: &[u8]) {
        send(fd, bytes, SendFlags::NOSIGNAL).unwrap();
    }

    #[test]
    fn monotonic_clock_advances() {
        let a = now_monotonic_ns();
        let b = now_monotonic_ns();
        assert!(a > 0 && b >= a);
    }

    #[test]
    fn latest_returns_none_when_idle_and_newest_of_many() {
        let (tx, mut sub) = pair();
        assert_eq!(sub.latest().unwrap(), None);
        for s in 0..5 {
            push(&tx, &pkt(s).encode());
        }
        assert_eq!(sub.latest().unwrap().unwrap().seq, 4);
        assert_eq!(sub.latest().unwrap(), None);
        assert_eq!(sub.stats().received, 5);
    }

    #[test]
    fn counts_seq_gaps() {
        let (tx, mut sub) = pair();
        for s in [10, 11, 15, 16] {
            push(&tx, &pkt(s).encode());
        }
        sub.latest().unwrap();
        assert_eq!(sub.stats().seq_gaps, 3);
    }

    #[test]
    fn skips_and_counts_bad_messages() {
        let (tx, mut sub) = pair();
        push(&tx, &pkt(1).encode());
        push(&tx, b"not a packet");
        let mut long = [0u8; 200];
        long[..128].copy_from_slice(&pkt(2).encode());
        push(&tx, &long); // wrong length must not decode as a truncated v1 packet
        push(&tx, &pkt(3).encode());
        assert_eq!(sub.latest().unwrap().unwrap().seq, 3);
        assert_eq!(sub.stats().decode_errors, 2);
        assert_eq!(sub.stats().received, 2);
    }

    #[test]
    fn blocking_recv_and_disconnect() {
        let (tx, mut sub) = pair();
        push(&tx, &pkt(7).encode());
        assert_eq!(sub.recv().unwrap().seq, 7);
        drop(tx);
        let e = sub.latest().unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::ConnectionAborted);
        assert_eq!(
            sub.recv().unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
    }
}
