# Plan 01 — Workspace, packet protocol and Unix-socket IPC

> **Status**: done
> **Created**: 2026-12-16
> **Depends on**: N/A
> **Goal**: A Cargo workspace where `glassd --fake` streams v1 pose packets over a `SOCK_SEQPACKET` socket, and Rust (`glass-cat`, `glass-client`) and C (`include/glass.h` + `clients/c/`) consumers read them. The project gate runs green for the first time.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Stand up the workspace and the whole transport layer: packet v1, daemon socket server
with a synthetic pose source, a debug/stats consumer, and the Rust and C client libraries. Clients
(Plan 03) and capture (Plan 02) can then build on a working, measured pipe.

**Deliverables**:
1. `Cargo.toml` workspace (edition 2024, shared lints, release profile tuned for latency) — gate steps 1–3 pass.
2. `crates/glass-proto`: `#[repr(C)]` 128-byte `Packet`, flags, `encode`/`decode`, socket-path
   resolution, `predict_viewpoint`, compile-time size/offset asserts, unit tests.
3. `crates/glassd`: lib (`Server`: bind/accept/publish, non-blocking fan-out) + bin (`--fake`
   Lissajous head path at a fixed rate; git SHA logged at start-up).
4. `crates/glass-client`: `Subscriber` (`latest()` non-blocking drain, `recv()` blocking),
   `now_monotonic_ns()`.
5. `tools/glass-cat`: print, `--check`, `--stats` (latency + rate + gap histogram).
6. `include/glass.h` + `clients/c/glass_client.c` + `clients/c/example.c` — gate step 4 passes.
7. Integration tests: round-trip over a real socket; a stalled client does not slow publishing (GOALS G4).
8. README *Building and running* and *Wire protocol* sections made true for what exists.

**Estimated effort**: Medium (1 day)

---

## Scope

**In**: workspace root files, `crates/glass-proto`, `crates/glassd`, `crates/glass-client`,
`tools/glass-cat`, `include/`, `clients/c/`, README/GOALS sections they make true, `context/`.
**Out**: camera capture (Plan 02), tracking (later plan), any renderer (Plan 03), shm transport
(roadmap). If a fix needs to cross this line, **stop** and record the blocker in the tracker.

---

## Context

The design (README *Architecture*, *Wire protocol*; GOALS G4, G6) puts a fixed binary packet on an
AF_UNIX `SOCK_SEQPACKET` socket, pushed by the daemon to every client without ever blocking the
hot loop. Every later piece — capture, tracking, the demo scene, future emulator hooks — depends
on this layer. A synthetic source (`--fake`) lets the client side be built and tested with no
camera and no models. Ordering principle (SERIES): unblock clients first.

### Pre-Identified Bug/Issue

Feature work; today nothing builds (the init baseline, RULES Rule A *Project gate*):

```bash
$ cd glass && cargo clippy --workspace --all-targets -- -D warnings
error: could not find `Cargo.toml` in `/home/iphands/prog/slop/glass` or any parent directory
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| — | — | None yet: this plan produces the first numbers (fake-source publish→recv latency). | — | — |

### Why SOCK_SEQPACKET + fixed `repr(C)` packet

Rejected: **`SOCK_DGRAM`** — connectionless, so the server can't keep a subscriber list without a
registration protocol, and a dead client is invisible. **`SOCK_STREAM`** — no message boundaries,
so every client (including C code injected into emulators) needs framing and partial-read
handling. **serde/JSON/protobuf** — allocation and parsing on both sides for 128 bytes of floats.
**Shared memory seqlock** — lowest latency and kept on the roadmap, but needs a notification path
anyway; build the socket first and measure whether it is ever the bottleneck.
SEQPACKET gives: connection (server knows clients, sees disconnects as `EPIPE`), one `recv` = one
packet, `MSG_DONTWAIT` sends that fail fast with `EAGAIN` when a client's buffer is full.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Toolchain | rustc/cargo 1.99.0, clippy 0.1.99, rustfmt 1.10.0; edition 2024 available | `rustc --version`, `cargo clippy --version` on 2026-12-16 |
| Host is little-endian on both targets (x86_64, aarch64) | `encode` can be a byte cast; still `const`-assert `cfg(target_endian = "little")` | target knowledge; assert makes it mechanical |
| rustix 1.1.6 has `SocketType::SEQPACKET`, `socket_with`, `bind`, `accept_with`, `send(fd, buf, SendFlags)`, `recv`, `clock_gettime`, `sched_setaffinity` | API exists | `rustix-1.1.6/src/net/types.rs:27`, `net/socket.rs:89,124,299`, `net/send_recv/mod.rs:62,104`, `time/clock.rs:60`, `thread/sched.rs:127` (registry source, 2026-12-16) |
| `SendFlags::DONTWAIT` / `NOSIGNAL` names in rustix 1.1.6 | unconfirmed exact spelling | confirm in T3 (`grep -n "DONTWAIT\|NOSIGNAL" rustix-1.1.6/src/backend/linux_raw/net/send_recv.rs`) |
| bytemuck 1.25 `derive` gives `Pod`/`Zeroable` | | `cargo search bytemuck` 2026-12-16 → 1.25.2 |
| `core::mem::offset_of!` is stable | usable in `const` asserts | stable since Rust 1.77; toolchain 1.99 |
| `$XDG_RUNTIME_DIR` | `/run/user/1000` on the dev box | `echo $XDG_RUNTIME_DIR` 2026-12-16 |
| C compilers | `/usr/bin/cc`, `gcc`, `clang` present | `command -v` 2026-12-16 |
| Default `SO_SNDBUF` for AF_UNIX SEQPACKET holds many 128-B packets before `EAGAIN` | **278** packets (RESOLVED T6, 3/3 runs) | `cargo test -p glassd --test ipc stalled -- --nocapture` 2026-12-16 |
| Git dir of this sub-project is the slop repo's (`../.git`) | build script must use `git rev-parse`, not a hard-coded `.git` path | hp-scan `ROOT git=/home/iphands/prog/slop` 2026-12-16 |

---

## Step-by-Step Tasks

### Wave 1 — protocol (exits when gate steps 1–3 pass on a workspace containing `glass-proto`)

### T1: Workspace skeleton

**File**: `Cargo.toml` (new), `rust-toolchain.toml` (new, optional — only if a pin is needed), `rustfmt.toml` (new)

**What to do**: Workspace with `resolver = "3"`, `members = ["crates/*", "tools/*"]` (Plan 03 adds
`examples/*`). `[workspace.package]` edition 2024, license, version `0.1.0`.
`[workspace.dependencies]` pins: `bytemuck = { version = "1.25", features = ["derive"] }`,
`rustix = { version = "1.1", features = ["net", "time", "fs", "process", "thread"] }`,
`clap = { version = "4.6", features = ["derive"] }`, `tracing = "0.1"`,
`tracing-subscriber = { version = "0.3", features = ["env-filter"] }`, `anyhow = "1"`.
`[workspace.lints]`: `rust.unsafe_op_in_unsafe_fn = "deny"`, `clippy.all = "warn"` (gate makes
warnings errors). `[profile.release]`: `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`,
`debug = "line-tables-only"` (profilable). Start the plan: plan Status → `in-progress`, SERIES row
→ `in-progress` + *Currently Active*, tracker Start date (RULES *Tracker Format*).

**Verify**:
```bash
cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["workspace_root"])'   # → .../glass
# (members appear as T2 adds them; an empty-member workspace may refuse to build — if so, T1 and T2 land together, note it)
```

**Commit**: `[glass][P1][T1][workspace] add cargo workspace, shared deps, lints and latency release profile` — *commit before marking done (Rule B), tracker row in the same commit.*

### T2: `glass-proto` — packet v1

**File**: `crates/glass-proto/{Cargo.toml,src/lib.rs}` (new)

**What to do**: `#![no_std]`-compatible crate (feature `std` default for `socket_path`).
- `#[repr(C)] #[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)] pub struct Packet` with the
  exact fields and offsets of README *Wire protocol* (magic `[u8;4]`, version u16, flags u16, seq
  u64, t_capture_ns u64, t_publish_ns u64, head_pos [f32;3], head_quat [f32;4], eye_l/eye_r/
  viewpoint/viewpoint_vel [f32;3], gaze_yaw_pitch [f32;2], confidence f32, cam_fps_milli u32,
  reserved u32).
- `const _: () = assert!(size_of::<Packet>() == 128);` and one `offset_of!` assert per field;
  `assert!(cfg!(target_endian = "little"))`.
- `pub const MAGIC: [u8;4] = *b"GLS1"; pub const VERSION: u16 = 1; pub const PACKET_LEN: usize = 128;`
  `pub mod flags { FACE=1<<0, EYES=1<<1, PREDICTED=1<<2, SCREEN_CAL=1<<3 }`.
- `Packet::new_empty()`, `encode(&self) -> [u8;128]`, `decode(&[u8]) -> Result<Packet, DecodeError>`
  (errors: `BadLength(usize)`, `BadMagic`, `UnsupportedVersion(u16)` for `0`; accept `>= 1` so
  newer servers stay readable — README *Compatibility rules*).
- `predict_viewpoint(&self, t_target_ns: u64) -> [f32;3]` with `dt` clamped to `[0, 0.05]` s.
- `socket_path() -> PathBuf`: `$GLASS_SOCKET`, else `$XDG_RUNTIME_DIR/glass/track.sock`, else
  `/tmp/glass-$UID/track.sock` (documented fallback).
- Unit tests: size + every offset (redundant with const asserts but shows in `cargo test`
  output), encode→decode round-trip on non-trivial values, bad length, bad magic, version 0
  rejected, version 2 accepted, prediction clamp at both ends, unknown flag bits preserved.

**Verify**:
```bash
cargo test -p glass-proto 2>&1 | grep 'test result'    # → test result: ok. N passed; 0 failed
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: the const asserts compile (a deliberately wrong offset during development must fail the build — try once, record it in Notes).

**Commit**: `[glass][P1][T2][proto] add Packet v1 with const size/offset asserts, encode/decode and tests`

### Wave 2 — transport (exits when a Rust client receives packets from a running daemon, and gate step 5 is runnable)

### T3: `glassd` library — socket server

**File**: `crates/glassd/{Cargo.toml,src/lib.rs,src/server.rs}` (new)

**What to do**: `Server::bind(path) -> Result<Server>`:
- create the parent dir with mode `0700` if missing;
- if `path` exists and is a socket: try to `connect`; `ECONNREFUSED` → stale, unlink; success →
  error "another glassd is running"; a non-socket file → error (never delete it);
- `socket_with(UNIX, SEQPACKET, SocketFlags::CLOEXEC)`, `bind`, `listen(16)`.
- Accept thread (`std::thread`, named `glass-accept`): blocking `accept_with(CLOEXEC)`, pushes the
  `OwnedFd` into a `std::sync::mpsc::Sender`.
- `Server::publish(&mut self, pkt: &Packet) -> PublishStats`: first `try_recv` all pending new
  clients into a pre-reserved `Vec<Client>` (capacity 64; allocation only on accept, never in
  steady state); then `send(fd, &bytes, DONTWAIT | NOSIGNAL)` to each: `Ok` → sent;
  `EAGAIN` → client.dropped += 1; `EPIPE`/`ECONNRESET`/other → remove (`swap_remove`).
  Returns counts (sent, dropped, removed, clients).
- `Drop`: unlink the socket path it created.

**Verify**:
```bash
cargo test -p glassd server:: 2>&1 | grep 'test result'   # unit tests: stale-socket cleanup, refuses non-socket path, refuses double bind
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P1][T3][ipc] add glassd Server: seqpacket bind/accept, non-blocking fan-out, stale-socket handling`

### T4: `glass-client` — Rust subscriber

**File**: `crates/glass-client/{Cargo.toml,src/lib.rs}` (new)

**What to do**: `Subscriber::connect(path)` / `connect_default()` (uses `glass_proto::socket_path`),
socket `SOCK_SEQPACKET | CLOEXEC`. `latest(&mut self) -> Option<Packet>`: loop `recv(DONTWAIT)` into
a stack `[u8; 256]` (bigger than v1 so a longer future packet is detected, not truncated silently),
decode, keep newest, stop on `EAGAIN`; returns `None` if nothing new; disconnect → `Err`.
`recv(&mut self) -> Result<Packet>` blocking. `stats()` → seq gaps observed, decode errors.
`pub fn now_monotonic_ns() -> u64` via `rustix::time::clock_gettime(ClockId::Monotonic)`.
Doc example matching README *Writing a client*.

**Verify**:
```bash
cargo test -p glass-client 2>&1 | grep 'test result'   # → ok (unit: now_monotonic_ns monotonic; decode-error counting)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P1][T4][client] add glass-client Subscriber with non-blocking latest() and monotonic clock`

### T5: `glassd` binary — `--fake` source + version banner

**File**: `crates/glassd/{src/main.rs,src/fake.rs,build.rs}` (new)

**What to do**:
- `build.rs`: run `git rev-parse --short HEAD` and `git status --porcelain -- .` (scoped to
  `glass/`), export `GLASS_GIT_SHA=<sha>[-dirty]`; `cargo:rerun-if-changed` on the paths from
  `git rev-parse --git-dir` (`HEAD`, `index`). Fallback `unknown` when git is absent.
- `main`: clap args `--fake`, `--rate <hz>` (default 120), `--socket <path>`; `tracing` init;
  log `glassd <version> (<GLASS_GIT_SHA>) socket=<path>` first thing.
- `fake.rs`: Lissajous viewpoint `x = 0.12 sin(2π·0.23 t)`, `y = 0.06 sin(2π·0.31 t)`,
  `z = 0.60 + 0.08 sin(2π·0.11 t)` (m, screen frame); analytic `viewpoint_vel`; eyes =
  viewpoint ± 0.0315 m on X; `head_quat` small yaw following x; flags `FACE|EYES`;
  `t_capture_ns = now - 1 ms` (labelled synthetic), `t_publish_ns` set immediately before
  `publish`. Pacing with `clock_nanosleep(MONOTONIC, ABSTIME)` (rustix `thread::clock_nanosleep_absolute`
  — confirm name) so the rate does not drift.
- SIGINT/SIGTERM → clean exit that unlinks the socket (a `static AtomicBool` set by a handler;
  confirm rustix/`signal-hook` choice in this task and note it).
- Every 5 s at `info`: publish rate, clients, total dropped.

**Verify**:
```bash
cargo run -q -p glassd -- --fake & GP=$!; sleep 1; ls -l "$XDG_RUNTIME_DIR/glass/track.sock"; kill $GP; wait $GP; ls "$XDG_RUNTIME_DIR/glass/track.sock" 2>&1
# → socket listed while running ('s' file type); after SIGTERM: "No such file or directory"; first log line carries the SHA equal to `git rev-parse --short HEAD` (+-dirty)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P1][T5][glassd] add glassd binary with --fake Lissajous source, abs-time pacing and git SHA banner`

### T6: Integration tests — round-trip and stalled client

**File**: `crates/glassd/tests/ipc.rs` (new)

**What to do**: Using a socket path under a `std::env::temp_dir()` unique subdir:
1. **Round-trip**: `Server::bind`, connect a `Subscriber`, publish 1000 packets with seq 0..999;
   blocking-recv all 1000 and assert equality field-for-field and strictly increasing seq.
2. **Stalled client** (G4): connect client A (never reads) and client B (reads in a thread).
   Publish 20 000 packets as fast as possible. Assert: `publish` never blocks (the loop's
   worst-case single `publish` call < 1 ms — record the measured max); B receives all packets
   (or gaps only if B itself falls behind — assert B's received count ≥ 99%); A's `dropped` > 0;
   record how many packets A's buffer absorbed before the first `EAGAIN` (resolves the Key Fact).
3. **Disconnect**: drop a client mid-stream; next `publish` removes it (`removed == 1`), no SIGPIPE.

**Verify**:
```bash
cargo test -p glassd --test ipc -- --nocapture 2>&1 | grep -E 'max publish|absorbed|test result'
# → test result: ok. 3 passed; plus printed max-publish-µs and absorbed-packet count (into tracker Evidence)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Expected observation**:
- **Confirms if**: B gets ≥ 99% of packets, A drops, max single `publish` < 1 ms.
- **Refutes if**: `publish` blocks (test hangs/timeouts) or B's loss tracks A's stall → the
  fan-out design is wrong; stop and record.
- **Within noise if**: max-publish varies run to run under 1 ms — record the 3-run spread (P1).

**Commit**: `[glass][P1][T6][ipc] add socket round-trip, stalled-client and disconnect integration tests`

### T7: `glass-cat` — print, check, stats

**File**: `tools/glass-cat/{Cargo.toml,src/main.rs}` (new)

**What to do**: clap: `--socket`, `--count N` (0 = forever), `--check`, `--stats`, `--quiet`.
Default: one line per packet (`seq flags viewpoint(xyz mm) age_us`). `--check`: assert magic,
length 128 (it receives into a 256-B buffer to catch length mismatches), strictly increasing seq
(gaps allowed but counted and reported); exit 1 with a message on any violation.
`--stats`: pre-allocated `Vec<u32>` of µs values; at the end print rate (Hz from first/last
`t_publish_ns`), p50/p90/p99/max for `publish−capture` and `recv−publish`, seq gaps. Exit 0
only if `--count` packets were received.

**Verify**:
```bash
cargo build -q -p glassd -p glass-cat
target/debug/glassd --fake & GP=$!; sleep 0.5; \
  target/debug/glass-cat --count 120 --check --stats; echo "exit=$?"; kill $GP
# → 120 packets, "check: ok", rate ≈ 120 Hz, recv−publish p99 in µs; exit=0
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P1][T7][tools] add glass-cat with --check and --stats latency/rate/gap reporting`

### Wave 3 — C ABI + docs (exits when the full gate, steps 1–5, passes)

### T8: C header, client and example

**File**: `include/glass.h`, `clients/c/glass_client.c`, `clients/c/example.c` (new)

**What to do**: `glass.h`: `#pragma once`, `extern "C"` guards, `<stdint.h>`, `typedef struct
glass_pose { … } glass_pose;` mirroring `Packet` exactly, `GLASS_MAGIC`, `GLASS_VERSION`,
`GLASS_FLAG_*`, `_Static_assert(sizeof(glass_pose) == 128, …)` and one `offsetof` assert per field.
API: `glass_client *glass_connect(const char *path /* NULL = default */)`, `int
glass_latest(glass_client *, glass_pose *out)` (1 = new packet, 0 = none, <0 = -errno),
`int glass_recv(glass_client *, glass_pose *out)` (blocking), `void glass_close(glass_client *)`,
`int glass_fd(glass_client *)` (for poll loops in host apps). Default path logic identical to
`glass_proto::socket_path`. `example.c`: connect, print N packets (arg, default 60) as
`seq viewpoint(mm)`, exit 0. C11, no allocation besides the client struct.

**Verify**:
```bash
cc -std=c11 -Wall -Wextra -Werror -Iinclude clients/c/*.c -o target/glass_c_example && echo built
cc -std=c11 -Wall -Wextra -Werror -x c++ -std=c++17 -Iinclude -fsyntax-only include/glass.h 2>&1 || true   # header also parses as C++ (emulators) — record result
target/debug/glassd --fake & sleep 0.5; target/glass_c_example 60 | tail -2; kill %1
# → 60 lines of packets, plausible mm values (x within ±120, z ≈ 520–680)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P1][T8][cabi] add include/glass.h with static layout asserts, C client and example`

### T9: Gate, docs and context

**File**: `README.md`, `context/plans/RULES.md` (gate step 5 exact commands only, if they changed), `context/distilled.md`

**What to do**: README: drop *(planned)* from what now exists (wire protocol table is now
authoritative → point to `crates/glass-proto/src/lib.rs` and `include/glass.h`; client snippets
match the real APIs; *Building and running* gains the real commands). `distilled.md`: the measured
SEQPACKET facts (absorbed packets before `EAGAIN`, max publish µs, fake-source latency) with
`[LIVE 2026-..]` tags. If gate step 5 needed different flags than RULES says, update RULES' gate in
this commit (RULES Rule A item 5). Run the **full** gate steps 1–5 and record each result.

**Verify**:
```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace \
  && cc -std=c11 -Wall -Wextra -Werror -Iinclude clients/c/*.c -o target/glass_c_example
# + gate step 5 (glassd --fake ; glass-cat --count 120 --check ; C example ≥ 60 packets), 3 runs of --stats into Evidence (P1)
grep -n '(planned)' README.md   # → only sections still unbuilt (capture, tracking, window, config)
```

**Commit**: `[glass][P1][T9][docs] make README protocol/build sections true, record IPC measurements in distilled.md`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `Cargo.toml` | *new* — workspace, deps, lints, release profile | P0 |
| `crates/glass-proto/src/lib.rs` | *new* — Packet v1, the contract every client depends on | P0 |
| `crates/glassd/src/server.rs` | *new* — fan-out server | P0 |
| `crates/glassd/src/main.rs`, `fake.rs`, `build.rs` | *new* — daemon + synthetic source + SHA banner | P0 |
| `crates/glass-client/src/lib.rs` | *new* — Rust subscriber | P0 |
| `include/glass.h` | *new* — C mirror of Packet v1 | P0 |
| `crates/glassd/tests/ipc.rs` | *new* — G4 back-pressure proof | P1 |
| `tools/glass-cat/src/main.rs` | *new* — gate step 5 tool | P1 |
| `clients/c/glass_client.c`, `example.c` | *new* | P1 |
| `README.md`, `context/distilled.md` | update | P1 |

---

## Open Questions / Risks

1. ~~**Is the effect above noise?** Here the numbers are baselines (publish→recv µs), not deltas;
   record spread over 3 runs so later plans have something to compare against.~~ RESOLVED (T6, T7):
   3-run baselines with spread are in the tracker Evidence and `context/distilled.md`.
2. ~~**Does it survive a restart?** Socket cleanup on SIGTERM, stale-socket recovery after SIGKILL —
   T3 unit test + T5 verify cover both.~~ RESOLVED (T3, T5): `clears_stale_socket` simulates the
   SIGKILL leftover; T5 showed the socket removed after SIGTERM (exit 0).
3. **Risk: packet layout regret after v1 ships.** *Mitigation*: v1 is not "shipped" until Plan 03 and
   the tracking plan have consumed it; layout changes before then are free but still go through a
   plan revision (RULES plan-gate row 1). README already reserves a later packet type for raw
   camera-frame values. **deferred — v1 is consumed first by Plan 03 and the tracking plan; layout
   regret can only be judged then.**
4. **Risk: SIGPIPE kills glassd when a client dies.** *Mitigation*: `MSG_NOSIGNAL` on every send; T6
   disconnect test. RESOLVED (T6): `disconnected_client_is_removed_without_sigpipe` passes.
5. **Question: who may connect?** Socket dir `0700` under `$XDG_RUNTIME_DIR` limits to the user.
   *How we'll settle it*: enough for MVP; multi-user/`SO_PEERCRED` checks — deferred — no use case yet.
6. ~~**Risk: an empty-member workspace may not build in T1.** *Mitigation*: land T1 with T2 if needed and note the merge in the tracker.~~
   RESOLVED (T1): it happened — globs matching nothing are a cargo error; T1+T2 landed together
   (`4f8e84d`), members are an explicit list.

---

## Verification Checklist

- [x] T1: `cargo metadata` shows workspace root `glass/` with shared deps/lints
- [x] T2: `cargo test -p glass-proto` → all pass incl. size/offset/round-trip/bad-magic/version tests; a deliberately wrong offset breaks the build
- [x] T3: server unit tests pass (stale cleanup, non-socket refusal, double-bind refusal)
- [x] T4: `glass-client` tests pass; `latest()` returns newest of several queued packets
- [x] T5: `glassd --fake` creates the socket, logs a SHA equal to `git rev-parse --short HEAD`, removes the socket on SIGTERM
- [x] T6: `--test ipc` 3 passed; max publish < 1 ms with a stalled client; absorbed-packet count recorded
- [x] T7: `glass-cat --count 120 --check --stats` exit 0, rate ≈ 120 Hz, p50/p99 printed
- [x] T8: C example compiles with `-Werror` and prints 60 packets from the daemon
- [x] T9: README protocol/build sections match the code; distilled.md entries present (re-read)
- [x] All: the project gate (Rule A) steps 1–5 pass on the final commit
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
