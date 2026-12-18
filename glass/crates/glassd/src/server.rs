//! Non-blocking fan-out server on an `AF_UNIX` / `SOCK_SEQPACKET` socket.
//!
//! * `bind` owns the socket path: it creates the parent directory (`0700`), clears a *stale*
//!   socket left by a crashed daemon, and refuses to touch a live socket or a non-socket file.
//! * An accept thread hands new client fds to the publisher through a channel; the publisher
//!   picks them up at the next [`Server::publish`]. Allocation happens only when a client
//!   connects, never in steady state.
//! * Every send is `MSG_DONTWAIT | MSG_NOSIGNAL`: a client whose socket buffer is full misses
//!   that packet (`EAGAIN`, counted), a dead client is dropped (`EPIPE`/`ECONNRESET`), and the
//!   caller — the tracker's hot loop — never blocks and never gets `SIGPIPE`.
//! * Each client gets the corrected packet, or the packet and its raw block if it asked
//!   ([`glass_proto::Control::raw`]). What clients send is read by [`Server::poll_controls`],
//!   which the hot loop calls *after* publishing: non-blocking and a few messages per client.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

use glass_proto::{CONTROL_LEN, Control, Full, ops};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, Shutdown, SocketAddrUnix, SocketFlags, SocketType,
    accept_with, bind, connect, listen, recv, send, shutdown, socket_with,
};

/// Clients beyond this many still work; the client list just reallocates once.
const CLIENT_CAPACITY: usize = 64;
/// Messages read per client and [`Server::poll_controls`] call, so that a client that floods costs
/// the hot loop a few µs at most. The rest waits in its socket.
const CONTROLS_PER_POLL: usize = 4;
/// Last messages kept from clients that sent them and hung up.
const INBOX_CAPACITY: usize = 64;

#[derive(Debug)]
struct Client {
    fd: OwnedFd,
    /// Packets this client missed because its receive buffer was full.
    dropped: u64,
    /// It asked for the raw block.
    raw: bool,
}

/// One message from a client.
enum Incoming {
    Control(Control),
    Bad,
    Nothing,
}

/// Read one message without blocking.
fn recv_control(fd: &OwnedFd) -> Incoming {
    // Longer than a control message, so that an over-long one is not cut down to a valid one.
    let mut buf = [0u8; 2 * CONTROL_LEN];
    loop {
        return match recv(fd, &mut buf[..], RecvFlags::DONTWAIT) {
            Ok((_, 0)) => Incoming::Nothing, // hung up: publish() removes it
            Ok((_, n)) => match Control::decode(&buf[..n.min(buf.len())]) {
                Ok(c) => Incoming::Control(c),
                Err(_) => Incoming::Bad,
            },
            // A client that hung up with our packets unread leaves one ECONNRESET ahead of what
            // it sent; reading the error clears it.
            Err(Errno::INTR) | Err(Errno::CONNRESET) => continue,
            Err(_) => Incoming::Nothing,
        };
    }
}

/// What one [`Server::publish`] call did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PublishStats {
    /// Clients that received the packet.
    pub sent: u32,
    /// Clients that missed it (buffer full).
    pub dropped: u32,
    /// Clients removed because they disconnected.
    pub removed: u32,
    /// Clients connected after this call.
    pub clients: u32,
}

/// The listening socket plus the connected clients.
#[derive(Debug)]
pub struct Server {
    path: PathBuf,
    listener: Arc<OwnedFd>,
    incoming: Receiver<OwnedFd>,
    clients: Vec<Client>,
    accept_thread: Option<JoinHandle<()>>,
    total_dropped: u64,
    /// What clients sent just before they hung up (fixed capacity).
    inbox: Vec<Control>,
    bad_controls: u64,
}

fn seqpacket() -> io::Result<OwnedFd> {
    Ok(socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?)
}

/// Remove `path` if it is a socket nobody is listening on; error if it is live or not a socket.
fn clear_stale(path: &Path) -> io::Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !meta.file_type().is_socket() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "{} exists and is not a socket; refusing to replace it",
                path.display()
            ),
        ));
    }
    let probe = seqpacket()?;
    match connect(&probe, &SocketAddrUnix::new(path)?) {
        Ok(()) => Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("another glassd is already listening on {}", path.display()),
        )),
        Err(Errno::CONNREFUSED) => {
            tracing::info!(path = %path.display(), "removing stale socket");
            std::fs::remove_file(path)
        }
        Err(e) => Err(e.into()),
    }
}

impl Server {
    /// Bind and listen on `path`, creating its parent directory (mode `0700`) if needed.
    pub fn bind(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            if !dir.exists() {
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(dir)?;
            }
        }
        clear_stale(&path)?;

        let listener = seqpacket()?;
        bind(&listener, &SocketAddrUnix::new(&path)?)?;
        listen(&listener, 16)?;
        let listener = Arc::new(listener);

        let (tx, incoming) = mpsc::channel();
        let l = Arc::clone(&listener);
        let accept_thread = std::thread::Builder::new()
            .name("glass-accept".into())
            .spawn(move || {
                // Drop any clock floor inherited from the hot thread (glassd sets `uclamp.min`
                // before binding): this thread sleeps in accept() and must not boost the cluster
                // when it wakes. Off Linux this is an error and is ignored.
                let _ = glass_track::sched::set_uclamp_min(0);
                loop {
                    match accept_with(l.as_fd(), SocketFlags::CLOEXEC) {
                        Ok(fd) => {
                            if tx.send(fd).is_err() {
                                return; // server dropped
                            }
                        }
                        Err(Errno::INTR) | Err(Errno::CONNABORTED) => continue,
                        // EINVAL after `shutdown` in Drop: time to exit.
                        Err(_) => return,
                    }
                }
            })?;

        Ok(Self {
            path,
            listener,
            incoming,
            clients: Vec::with_capacity(CLIENT_CAPACITY),
            accept_thread: Some(accept_thread),
            total_dropped: 0,
            inbox: Vec::with_capacity(INBOX_CAPACITY),
            bad_controls: 0,
        })
    }

    /// The socket path this server owns.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Connected clients as of the last [`publish`](Self::publish).
    pub fn client_count(&self) -> usize {
        self.clients.len()
    }

    /// Packets missed by clients (buffer full) since start.
    pub fn total_dropped(&self) -> u64 {
        self.total_dropped
    }

    /// Messages from clients that were no valid control message, since start.
    pub fn bad_controls(&self) -> u64 {
        self.bad_controls
    }

    /// Per-client missed-packet counts, in connection order.
    pub fn client_drops(&self) -> impl Iterator<Item = u64> + '_ {
        self.clients.iter().map(|c| c.dropped)
    }

    /// Adopt clients the accept thread has queued; returns the client count. [`publish`]
    /// does this itself — call it directly only to see new clients without sending.
    ///
    /// [`publish`]: Self::publish
    pub fn accept_pending(&mut self) -> usize {
        while let Ok(fd) = self.incoming.try_recv() {
            self.adopt(fd);
        }
        self.clients.len()
    }

    fn adopt(&mut self, fd: OwnedFd) {
        self.clients.push(Client {
            fd,
            dropped: 0,
            raw: false,
        });
    }

    /// Sleep until a client is connected, at most `timeout`; returns the client count. Clients
    /// that have already hung up do not count, so a connect-and-leave (another glassd looking
    /// whether this one is alive) wakes nobody. A signal does not end the wait: keep it short.
    pub fn wait_client(&mut self, timeout: Duration) -> usize {
        if self.accept_pending() == 0
            && let Ok(fd) = self.incoming.recv_timeout(timeout)
        {
            self.adopt(fd);
            self.accept_pending();
        }
        self.drop_hung_up();
        self.clients.len()
    }

    /// Remove clients that hung up, without sending anything.
    fn drop_hung_up(&mut self) {
        let gone = PollFlags::HUP | PollFlags::ERR;
        let mut i = 0;
        while i < self.clients.len() {
            let mut fds = [PollFd::new(&self.clients[i].fd, PollFlags::empty())];
            let now = Timespec::default();
            if poll(&mut fds, Some(&now)).is_ok() && fds[0].revents().intersects(gone) {
                self.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Forget client `i`, keeping what it sent before it left (`glass-cat --set` style).
    fn remove(&mut self, i: usize) {
        let gone = self.clients.swap_remove(i);
        while self.inbox.len() < INBOX_CAPACITY {
            match recv_control(&gone.fd) {
                Incoming::Control(c) => self.inbox.push(c),
                Incoming::Bad => self.bad_controls += 1,
                Incoming::Nothing => break,
            }
        }
    }

    /// Send the packet to every client, with its raw block to those that asked. Never blocks.
    pub fn publish(&mut self, out: &Full) -> PublishStats {
        self.accept_pending();

        let (packet, full) = (&out.packet.as_bytes()[..], out.as_bytes());
        let mut st = PublishStats::default();
        let mut i = 0;
        while i < self.clients.len() {
            let c = &mut self.clients[i];
            let bytes = if c.raw { full } else { packet };
            match send(&c.fd, bytes, SendFlags::DONTWAIT | SendFlags::NOSIGNAL) {
                Ok(_) => st.sent += 1,
                Err(Errno::AGAIN) => {
                    c.dropped += 1;
                    self.total_dropped += 1;
                    st.dropped += 1;
                }
                Err(Errno::INTR) => continue, // retry this client
                Err(_) => {
                    // EPIPE / ECONNRESET / anything else: the client is gone.
                    self.remove(i);
                    st.removed += 1;
                    continue;
                }
            }
            i += 1;
        }
        st.clients = self.clients.len() as u32;
        st
    }

    /// Read what the clients have sent, without blocking. Requests for the raw block are handled
    /// here; every other control message goes to `setting`. Invalid messages are counted and
    /// dropped. Call it after [`publish`](Self::publish), so that it adds nothing to the latency.
    pub fn poll_controls(&mut self, mut setting: impl FnMut(&Control)) {
        for c in self.inbox.drain(..).filter(|c| c.op != ops::RAW) {
            setting(&c);
        }
        for client in &mut self.clients {
            for _ in 0..CONTROLS_PER_POLL {
                match recv_control(&client.fd) {
                    Incoming::Control(c) if c.op == ops::RAW => client.raw = c.value != 0.0,
                    Incoming::Control(c) => setting(&c),
                    Incoming::Bad => self.bad_controls += 1,
                    Incoming::Nothing => break,
                }
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Wakes the blocked accept() with EINVAL so the thread exits.
        let _ = shutdown(self.listener.as_fd(), Shutdown::Read);
        if let Some(t) = self.accept_thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh, empty directory unique to this test process + call.
    pub(crate) fn temp_dir() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "glassd-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn creates_parent_dir_0700_and_removes_socket_on_drop() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir();
        let path = d.join("sub").join("track.sock");
        {
            let s = Server::bind(&path).unwrap();
            assert!(
                std::fs::symlink_metadata(s.path())
                    .unwrap()
                    .file_type()
                    .is_socket()
            );
            let mode = std::fs::metadata(d.join("sub"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        assert!(!path.exists(), "socket must be unlinked on drop");
    }

    #[test]
    fn clears_stale_socket() {
        let d = temp_dir();
        let path = d.join("track.sock");
        // A socket file with no listener: bind a raw socket, close it, leave the file.
        {
            let fd = seqpacket().unwrap();
            bind(&fd, &SocketAddrUnix::new(&path).unwrap()).unwrap();
        }
        assert!(path.exists());
        let s = Server::bind(&path).expect("stale socket should be replaced");
        assert_eq!(s.client_count(), 0);
    }

    #[test]
    fn refuses_non_socket_file() {
        let d = temp_dir();
        let path = d.join("track.sock");
        std::fs::write(&path, b"precious").unwrap();
        let err = Server::bind(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"precious");
    }

    #[test]
    fn refuses_double_bind_and_first_server_survives() {
        let d = temp_dir();
        let path = d.join("track.sock");
        let mut a = Server::bind(&path).unwrap();
        let err = Server::bind(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
        // `a` still accepts clients.
        let c = seqpacket().unwrap();
        connect(&c, &SocketAddrUnix::new(&path).unwrap()).unwrap();
        let mut seen = 0;
        for _ in 0..200 {
            seen = a.publish(&Full::default()).clients;
            if seen == 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(seen, 1);
    }
}
