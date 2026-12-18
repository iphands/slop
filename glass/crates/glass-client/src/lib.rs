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
//!
//! The packet holds the corrected eye, which is all most programs need. To do more yourself, ask
//! for the raw block as well:
//!
//! ```no_run
//! let mut sub = glass_client::Subscriber::connect_default()?;
//! sub.request_raw(true)?;
//! if let Some((p, Some(raw))) = sub.latest_full()? {
//!     let (corrected, uncorrected) = (p.viewpoint, raw.smooth_viewpoint);
//!     let _ = (corrected, uncorrected);
//! }
//! # Ok::<(), std::io::Error>(())
//! ```

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;

pub use glass_proto::{self as proto, Control, Packet, Raw, flags, ops};
use rustix::io::Errno;
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, connect, recv,
    send, socket_with,
};
use rustix::time::{ClockId, clock_gettime};

/// Receive buffer: room for a packet and a raw block that has grown; a longer (foreign) message
/// fails to decode instead of passing as a truncated one.
const RECV_BUF: usize = 1024;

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
    /// Messages that failed [`proto::decode_full`].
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
    fn recv_one(&mut self, flags: RecvFlags) -> io::Result<Option<(Packet, Option<Raw>)>> {
        let mut buf = [0u8; RECV_BUF];
        let n = loop {
            match recv(&self.fd, &mut buf[..], flags) {
                Ok((_, n)) => break n,
                Err(Errno::INTR) => continue,
                Err(Errno::AGAIN) => return Ok(None),
                // glassd closed with a message of ours still unread.
                Err(Errno::CONNRESET) => return Err(disconnected()),
                Err(e) => return Err(e.into()),
            }
        };
        if n == 0 {
            return Err(disconnected());
        }
        match proto::decode_full(&buf[..n.min(RECV_BUF)]) {
            Ok((p, raw)) => {
                if let Some(last) = self.last_seq {
                    if p.seq > last + 1 {
                        self.stats.seq_gaps += p.seq - last - 1;
                    }
                }
                self.last_seq = Some(p.seq);
                self.stats.received += 1;
                Ok(Some((p, raw)))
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
        Ok(self.latest_full()?.map(|(p, _)| p))
    }

    /// [`latest`](Self::latest) with the raw block of the same frame. The block is there once
    /// glassd has seen [`request_raw`](Self::request_raw), a frame or so later; a glassd from
    /// before version 2 never sends it.
    pub fn latest_full(&mut self) -> io::Result<Option<(Packet, Option<Raw>)>> {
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
        Ok(self.recv_full()?.0)
    }

    /// [`recv`](Self::recv) with the raw block of the same frame, if this client asked for it.
    pub fn recv_full(&mut self) -> io::Result<(Packet, Option<Raw>)> {
        loop {
            if let Some(got) = self.recv_one(RecvFlags::empty())? {
                return Ok(got);
            }
        }
    }

    /// Ask glassd to add the raw block to this client's packets, or to stop. Lasts as long as the
    /// connection: ask again after a reconnect.
    pub fn request_raw(&self, on: bool) -> io::Result<()> {
        self.send_control(&Control::raw(on))
    }

    /// Send a control message. Never blocks: `WouldBlock` means glassd is not reading them (one
    /// from before version 2 never does). Settings apply to **every** client; the raw block shows
    /// what is in force.
    pub fn send_control(&self, c: &Control) -> io::Result<()> {
        let bytes = c.encode();
        loop {
            match send(&self.fd, &bytes, SendFlags::DONTWAIT | SendFlags::NOSIGNAL) {
                Ok(_) => return Ok(()),
                Err(Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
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
    use rustix::net::socketpair;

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
        push(&tx, &long); // trailing bytes that are no raw block: not a packet
        push(&tx, &pkt(3).encode());
        assert_eq!(sub.latest().unwrap().unwrap().seq, 3);
        assert_eq!(sub.stats().decode_errors, 2);
        assert_eq!(sub.stats().received, 2);
    }

    #[test]
    fn both_forms_are_read_by_both_calls() {
        let (tx, mut sub) = pair();
        let full = proto::Full {
            packet: pkt(2),
            raw: Raw {
                turn_gain: 0.25,
                ..Raw::new_empty()
            },
        };
        push(&tx, &pkt(1).encode());
        assert_eq!(sub.latest_full().unwrap(), Some((pkt(1), None)));
        push(&tx, full.as_bytes());
        assert_eq!(
            sub.latest_full().unwrap(),
            Some((full.packet, Some(full.raw)))
        );
        push(&tx, full.as_bytes());
        assert_eq!(sub.latest().unwrap(), Some(full.packet));
        assert_eq!(sub.stats().decode_errors, 0);
    }

    #[test]
    fn controls_go_out_and_never_block() {
        let (peer, sub) = pair();
        sub.request_raw(true).unwrap();
        let mut buf = [0u8; 64];
        let (_, n) = recv(&peer, &mut buf[..], RecvFlags::empty()).unwrap();
        assert_eq!(Control::decode(&buf[..n]), Ok(Control::raw(true)));
        // A peer that never reads (an older glassd) fills up; it must not hang the caller.
        let full = (0..100_000).find_map(|_| sub.request_raw(true).err());
        assert_eq!(full.unwrap().kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn a_reset_is_a_disconnect() {
        let (peer, mut sub) = pair();
        sub.request_raw(true).unwrap();
        drop(peer); // closed with our message unread: ECONNRESET, not end of stream
        assert_eq!(
            sub.recv().unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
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
