//! End-to-end socket tests: glassd's Server publishing to real glass-client Subscribers.
//!
//! `-- --nocapture` prints the measurements recorded in the Plan 01 tracker
//! (max single-publish time with a stalled client, packets a stalled client absorbs).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use glass_client::Subscriber;
use glass_proto::Packet;
use glassd::Server;

fn temp_sock() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "glassd-ipc-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("track.sock")
}

/// Wait (bounded) until the server has adopted `n` clients.
fn wait_clients(s: &mut Server, n: usize) {
    let t0 = Instant::now();
    while s.accept_pending() < n {
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "clients never arrived"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn pkt(seq: u64) -> Packet {
    Packet {
        seq,
        t_capture_ns: 1_000 + seq,
        t_publish_ns: 2_000 + seq,
        viewpoint: [seq as f32 * 1e-3, -0.25, 0.6],
        viewpoint_vel: [0.5, 0.0, -0.1],
        confidence: 0.75,
        flags: glass_proto::flags::FACE,
        ..Packet::new_empty()
    }
}

#[test]
fn round_trip_1000_packets_field_for_field() {
    let path = temp_sock();
    let mut s = Server::bind(&path).unwrap();
    let mut sub = Subscriber::connect(&path).unwrap();
    wait_clients(&mut s, 1);

    let reader = std::thread::spawn(move || {
        let mut got = Vec::with_capacity(1000);
        while got.len() < 1000 {
            got.push(sub.recv().unwrap());
        }
        (got, sub.stats())
    });
    for seq in 0..1000 {
        // Lossless for this test: if the reader's buffer is momentarily full, retry.
        while s.publish(&pkt(seq)).sent != 1 {
            std::thread::sleep(Duration::from_micros(50));
        }
    }
    let (got, stats) = reader.join().unwrap();
    for (i, p) in got.iter().enumerate() {
        assert_eq!(*p, pkt(i as u64), "packet {i} differs");
    }
    assert_eq!(stats.seq_gaps, 0);
    assert_eq!(stats.decode_errors, 0);
}

#[test]
fn stalled_client_never_blocks_publisher_or_starves_others() {
    const N: u64 = 20_000;
    let path = temp_sock();
    let mut s = Server::bind(&path).unwrap();
    let stalled = Subscriber::connect(&path).unwrap(); // never reads
    let mut live = Subscriber::connect(&path).unwrap();
    wait_clients(&mut s, 2);

    let done = Arc::new(AtomicBool::new(false));
    let done_r = Arc::clone(&done);
    // Polls with a deadline so a bug can never hang the suite; keeps `live` open until joined.
    let reader = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(p) = live.latest().unwrap() {
                if p.seq == N - 1 {
                    done_r.store(true, Ordering::SeqCst);
                    return live;
                }
            }
            assert!(Instant::now() < deadline, "live reader timed out");
            std::thread::sleep(Duration::from_micros(20));
        }
    });

    // Every publish's wall time. The bound is on p99.9, plus a generous ceiling on the max: a send
    // that really blocked on the stalled client would wait until it read, i.e. forever. A bare
    // `max < 1 ms` over 20 000 debug-build calls failed intermittently on one preemption
    // (3.18 ms seen, 2026-12-17) while publishing was fine.
    let mut publish_us: Vec<f64> = Vec::with_capacity(N as usize);
    let mut absorbed: Option<u64> = None;
    let t0 = Instant::now();
    for seq in 0..N {
        let t = Instant::now();
        let st = s.publish(&pkt(seq));
        publish_us.push(t.elapsed().as_secs_f64() * 1e6);
        if absorbed.is_none() && st.dropped > 0 {
            absorbed = Some(seq); // packets the stalled client's buffer took before EAGAIN
        }
        // ~20 kHz: 160x the real 120 Hz rate, slow enough that the live reader thread is
        // not itself the bottleneck being measured.
        std::thread::sleep(Duration::from_micros(50));
    }
    // The last packet must reach the live reader so it can stop (bounded).
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < deadline,
            "live reader never saw the last packet"
        );
        s.publish(&pkt(N - 1));
        std::thread::sleep(Duration::from_millis(1));
    }
    publish_us.sort_by(f64::total_cmp);
    let p999 = publish_us[publish_us.len() * 999 / 1000];
    let max_publish = Duration::from_secs_f64(publish_us[publish_us.len() - 1] / 1e6);
    let elapsed = t0.elapsed();
    let live = reader.join().unwrap();
    let live_stats = live.stats();
    // Distinct sequence numbers the live client received out of N (re-sent last ones excluded).
    let live_n = live_stats.received.min(N);
    let drops: Vec<u64> = s.client_drops().collect();

    println!(
        "stalled-client run: {N} packets in {elapsed:?}; publish p99.9 {p999:.1} us, max {:.1} us; \
         stalled client absorbed {} packets before first EAGAIN; drops per client {drops:?}; \
         live reader got {live_n} (seq gaps {})",
        max_publish.as_secs_f64() * 1e6,
        absorbed.map_or("?".into(), |a| a.to_string()),
        live_stats.seq_gaps
    );

    assert!(p999 < 1000.0, "publish p99.9 {p999:.1} us >= 1 ms");
    assert!(
        max_publish < Duration::from_millis(50),
        "publish blocked: {max_publish:?}"
    );
    assert!(
        drops[0] > 0,
        "the stalled client should have dropped packets"
    );
    assert!(
        live_n * 100 >= N * 99,
        "live client got {live_n}/{N} — starved by the stalled one?"
    );
    drop(stalled);
}

#[test]
fn disconnected_client_is_removed_without_sigpipe() {
    let path = temp_sock();
    let mut s = Server::bind(&path).unwrap();
    let a = Subscriber::connect(&path).unwrap();
    let mut b = Subscriber::connect(&path).unwrap();
    wait_clients(&mut s, 2);
    assert_eq!(s.publish(&pkt(0)).sent, 2);
    drop(a);
    // A send to a closed peer fails with EPIPE (MSG_NOSIGNAL: no signal kills the test).
    let st = s.publish(&pkt(1));
    assert_eq!((st.sent, st.removed, st.clients), (1, 1, 1));
    assert_eq!(b.recv().unwrap().seq, 0);
    assert_eq!(b.recv().unwrap().seq, 1);
}
