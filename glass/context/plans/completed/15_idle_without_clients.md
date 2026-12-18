# Plan 15 — No clients: no tracking, then no camera

> **Status**: done
> **Created**: 2026-12-18
> **Depends on**: Plan 02, Plan 04, Plan 08, Plan 14 (all done)
> **Goal**: With no client connected, `glassd` tracks nothing, and after 30 s closes the camera and sleeps until a client connects.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Two rules, chosen by the user on 2026-12-18 over a four-tier version:
1. **No clients, no maths.** From the next frame on, frames are dequeued and dropped.
2. **Still no clients after a grace period (default 30 s): close the camera and sleep.** A client
   connecting wakes it. `glassd` also *starts* asleep, with the camera closed.

| State | Camera | Work | A client connecting gets its first packet after |
|---|---|---|---|
| Active (≥ 1 client) | streaming | all | — |
| Grace (0 clients, < 30 s) | streaming | dequeue + drop | the next frame, ≤ ~35 ms + tracking |
| Asleep (0 clients, ≥ 30 s, or just started) | **closed** | none | ~1.2 s (open 1.13 s + a frame); a face ~3 frames later |

**Deliverables**:
1. `crates/glass-capture/examples/reopen.rs` and its numbers: open, first frame, close, busy error.
2. The no-clients gate in `glassd`'s camera and replay loops, with a clean restart of the tracker.
3. Sleep / wake with the camera closed, `--idle-close-s` + `[camera] idle_close_s`, retry while the
   camera is in use by another program.
4. README, GOALS, `glass.example.toml` and gate step 6 updated; latency shown unchanged.

**Estimated effort**: Small–Medium (half day).

---

## Scope

**In**: `crates/glassd`, `crates/glass-capture` (an example only), `Pipeline::reset` and the config key
in `crates/glass-track`, docs.
**Out**:
- CPU use **with** a client attached (ORT's spinning workers): a Follow-up, it trades latency.
- `--fake`: no camera and no model, so it keeps publishing as it does today.
- Clients that stay connected but hidden or paused: they count as clients.
- Protocol changes. Clients see nothing new; they just wait for their first packet.
If a task needs to cross this line, **stop** and record it in the tracker.

---

## Context

User, 2026-12-18: "new glassd should not consume mega CPU when zero clients are attached... in fact it
should also not even open a webcam".

### Pre-Identified Bug/Issue

The user's running `glassd` (default flags, camera), with no client connected:

```bash
$ ps -o pid,etime,pcpu,nlwp,rss -p $(pgrep -x glassd)
    PID     ELAPSED %CPU NLWP   RSS
2970545       07:49 99.0    8 65456
$ ss -xa | grep 'glass/track.sock'          # only the listener: no clients
u_seq LISTEN 0      16                                    /run/user/1000/glass/track.sock 8726116            * 0
$ top -H -b -n 2 -d 5 -p $(pgrep -x glassd) # second sample, threads above 0 %
2970613 iphands   20   0  590496  65456  26080 R  27.4   0.3   2:24.04 glassd
2970611 iphands   20   0  590496  65456  26080 R  27.2   0.3   2:22.28 glassd
2970612 iphands   20   0  590496  65456  26080 R  27.2   0.3   2:21.78 glassd
2970545 iphands   20   0  590496  65456  26080 S   9.8   0.3   0:52.75 glassd
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| `captures/**/*.log` with `camera source` (2026-12-17) | setup done → `streaming` (`Capture::open`) | **1.124–1.127 s** | 16 | 3 ms |
| same, first 5 s log window | frames 146–147 in 5.00–5.03 s, faces 143–144 | streams at full rate from the start; a face from about the 4th frame | 12 | 1 frame |
| Plan 09 tracker, T1 | system power: idle 4.72 W, `glassd` tracking 10.55 W | ~5.8 W | 1 | sd 0.27 |
| Plan 14 tracker, `captures/p14_latency_2026-12-18/` | capture→publish on replay, build 45de5b7 | p50 3.19 ms, p99 4.43 ms | 3 × 1000 | 0.075 / 1.39 ms |

### Why two rules

- **Rejected: the four-tier version** (full tracking for 1 s, every 10th frame until 10 s, camera open
  until 30 s, then closed). The middle tiers keep something warm that does not need it: after a gap the
  detector runs once (p50 3.7–4.8 ms) and tracking continues. Only opening the camera is slow.
- **Rejected: never closing the camera.** The sensor and its light stay on, and no other program can use
  the camera.
- **Rejected: closing at once.** Every client restart would wait ~1.2 s.
- **Grace drops frames rather than not reading them.** With nothing dequeued, the 3 buffers fill and hold
  frames up to 30 s old for the returning client, and exposure handling is the driver's guess. Dequeuing
  costs ~29 wake-ups/s. `pitfalls.md` ("guided script") already recommends it for the same reason.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Selecting the camera at start-up does not stream it and is fast | first log line → `camera selected` 0.04–0.2 ms | the same logs, 2026-12-18; `main.rs:254-288` only enumerates modes |
| Where the 1.13 s goes | all in `STREAMON` (1125–1133 ms); the rest < 1 ms | T1, 2026-12-18 |
| Closing and reopening `apple-isp` in one process is reliable, and how long closing takes | yes, 11 of 11; closing 50–53 ms | T1, 2026-12-18 |
| What opening returns while another program streams | `EBUSY` (16); the first stream goes on | T1, 2026-12-18 |
| ORT's workers stop spinning when no model runs | yes: 0.0–0.1 % of a core with no runs | T2, 2026-12-18 |
| A disconnected client is noticed at the next `publish` | `EPIPE` → removed | `crates/glassd/src/server.rs:248-264` |
| New clients arrive over an mpsc channel from the accept thread, so the hot thread can block on it | `incoming: Receiver<OwnedFd>` | `server.rs:93` |
| `Receiver::recv_timeout` does not return on a signal | the wait must be sliced to see `stop` | T3: SIGTERM while asleep exits in 47–215 ms, the rest of a 250 ms slice |
| The driver restarts `sequence` after a reopen | would be counted as a huge gap (`wrapping_sub`) | `camera.rs` `last_seq`; T1 prints it |
| Both clients cope with "connected, but silent" | `glass-window` uses the mouse until a packet comes; benilla-plus keeps its stock view | `examples/window/src/input.rs:240-275`; benilla `source.rs` |
| `glass-cat` waits 5 s for a packet; the C example blocks in `recv` with no timeout | both outlast the ~1.2 s wake-up | `tools/glass-cat/src/main.rs:46`; `clients/c/glass_client.c` `glass_recv_full` |
| `glass-cat --set` waits for a packet as confirmation | so it wakes a sleeping `glassd` | `tools/glass-cat/src/main.rs:111-142` |
| A second `glassd` connects to the socket and hangs up, to see whether it is alive | must not open the camera | `server.rs` `clear_stale` |

### Rejected Claims

- **"Pausing needs the models unloaded."** No: they load in ~25 ms and hold ~65 MB, and use no CPU
  when not run. Keep them.
- **"Replay can keep playing while nobody is connected."** It cannot: `tools/replay_signs.py` maps
  `seq` to the clip frame, and `seq` only counts published frames. The clip must pause with it (T2).

---

## Step-by-Step Tasks

### T1: Measure opening, closing and a busy camera

**File**: `crates/glass-capture/examples/reopen.rs` (*new*)

**What to do**: `reopen [--cycles 10] [--device auto]`: in one process, N times: open, first frame, 30
frames, drop. Print per cycle: open ms, `STREAMON` → first frame ms, close ms, first `sequence`, gaps,
mean luma of the first and 30th frame (is exposure settled?). Time `S_FMT` / `REQBUFS` / `STREAMON`
separately by calling them through `v4l` in the example; do not add timing to `ring.rs`. Then, while one
`Capture` streams, open a second and print the error. The camera must be free: **ask the user to stop
their `glassd`**; nobody needs to sit at the camera.

**Verify**:
```bash
cargo run -q --release -p glass-capture --example reopen   # → 10 cycles, no error; then the busy error
# + project gate steps 1–4
```

**Expected observation**:
- **Confirms if**: 10 of 10 reopen; open ~1.13 s; close < 0.5 s; the second open fails with `EBUSY` (16).
- **Refutes if**: any cycle fails or hangs, or the busy error is another one → revise T3 before writing it
  (worst case: the camera stays open after the first client, and only rule 1 applies).
- **Within noise if**: open times differ by < 10 ms between cycles (16 earlier starts: 3 ms).

**Commit**: `[glass][P15][T1][capture] measure reopening the camera` — *tracker row in the same commit.*

### T2: No clients, no maths

**File**: `crates/glassd/src/{camera,replay}.rs`, `crates/glass-track/src/pipeline.rs`

**What to do**:
- `Pipeline::reset()`: `tracker.reset()` + the existing private `lost()`. Settings stay.
- `FrameLoop::wanted(&mut self, server) -> bool`, called by both loops before any per-frame work (also
  before the YUYV conversion): `server.accept_pending() > 0`. On the first wanted frame after a pause it
  resets the pipeline, `fps`, `last_seq`, the stage rings and the log window, so that neither an old ROI,
  a filter velocity nor a false gap survives. `seq` continues.
- Camera loop: not wanted → drop the frame and go on. Log once per change: `no clients: tracking paused`
  / `client connected: tracking`. The 5 s stats lines stop while paused.
- Replay loop: not wanted → the clip **pauses**: wait for a client (T3's wait, sliced), then re-anchor
  `start` so that tick `k` is due now. `seq ≡ k` still holds, and a run now starts at clip frame 0.

**Before** (`camera.rs`, `run`):
```rust
            Err(e) => return Err(e).context("capturing a frame"),
        };
        let frame = if fl.is_tracking() && yuyv {
```

**After**:
```rust
            Err(e) => return Err(e).context("capturing a frame"),
        };
        if !fl.wanted(server) {
            continue; // nobody to send it to: dropped, untracked
        }
        let frame = if fl.is_tracking() && yuyv {
```

**Verify**:
- Tests: `Pipeline::reset` keeps the tuning and makes the next step detect; a paused `FrameLoop` sends
  nothing and does not advance `seq`; after a pause: no counted gap.
- Replay of the still clip on a private `GLASS_SOCKET`, CPU from `/proc/<pid>/stat` over 10 s, 3 times
  each: with no client, with one (`glass-cat`), and after it left.
- `tools/replay_signs.py` on the moves clip → `signs: ok` (proves `seq` still maps to the clip).
- Project gate steps 1–5.

**Expected observation**:
- **Confirms if**: no client < 1 % of a core (was ~99 %), before the first client and after the last.
- **Refutes if**: the ORT threads still show CPU with no client → they spin without work; look at
  `session.force_spinning_stop` (in our ORT build) before going on.
- **Within noise if**: n/a — the expected change is ~100×.

**Commit**: `[glass][P15][T2][glassd] track nothing while no client is connected`

### T3: Close the camera after the grace period, wake on a client

**File**: `crates/glassd/src/{camera,server,main}.rs`, `crates/glass-track/src/config.rs`,
`glass.example.toml`, `README.md`

**What to do**:
- `Server::wait_client(timeout) -> usize`: blocks on `incoming.recv_timeout`, adopts what arrived, then
  **removes clients that already hung up** (non-blocking look at each; what they sent goes to the inbox,
  as `publish` does). So a second `glassd`'s liveness probe does not open the camera.
- `camera::run` becomes: `wait` (slices of ≤ 250 ms, checks `stop`) → `open` → stream until no client for
  `idle_close` → drop `Capture` → `wait`. `FrameLoop` lives outside, so `seq`, the models and the live
  settings survive. Start in `wait`.
- A pure `IdleTimer { since: Option<u64>, limit }` decides when to close, so it can be unit-tested.
- Opening fails with `EBUSY`: warn once, retry every 1 s while a client is still connected, go back to
  `wait` when none is. **Any other error exits, as today** (missing models or camera still fail at start:
  the mode enumeration stays where it is).
- `--idle-close-s <SECONDS>` (default 30; 0 = at once; finite, ≥ 0) over `[camera] idle_close_s`.
- Logs: `camera closed: no client for 30 s`, `client connected: opening the camera`.
- README: what a first connection costs, the setting, the camera light, sharing the camera with other
  programs, `glass-cat --set` waking it.

**Verify**:
- Tests: `IdleTimer` (closes at the limit, a client resets it, 0 closes at once); `wait_client` wakes on a
  connect, ignores connect-and-hang-up, keeps a control sent before the hang-up, times out; config + flag.
- Live camera (gate step 6; ask the user to stop their `glassd`; nobody needs to sit there), with
  `--idle-close-s 3` on a private socket:
  ```bash
  ls -l /proc/$GP/fd | grep -c video            # → 0 at start
  glass-cat --check --count 300 --stats         # → check: ok, ~29 Hz, 0 gaps; first packet in ~1.2 s
  ls -l /proc/$GP/fd | grep -c video            # → 1 at once, 0 after 3 s
  glass-cat --check --count 30                  # → ok: reopened; ×10 in a loop, with 0 s and 5 s pauses
  ```
  CPU in grace and asleep (10 s, ×3); SIGTERM while asleep → exits < 0.5 s and unlinks the socket; a
  second `glassd` → "already listening", camera stays closed; camera held by `glass-probe` → a warning,
  then packets once it is released.
- Project gate steps 1–5.

**Expected observation**:
- **Confirms if**: the numbers above; grace < 3 % and asleep < 0.5 % of a core.
- **Refutes if**: a reopen fails, or the first packet takes > 2 s.
- **Within noise if**: first-packet time is within 50 ms of T1's open + first frame.

**Commit**: `[glass][P15][T3][glassd] close the camera after 30 s without a client, reopen on connect`

### T4: Latency unchanged, live check, close

**File**: `GOALS.md`, `context/`, `context/plans/RULES.md` (gate step 6), this plan and tracker

**What to do**:
- The hot loop changed, so run gate step 6's latency comparison before (5dd9957) / after, interleaved
  3 + 3 × 1000, as Plan 14 did. **It is a benchmark: ask the user first.**
- GOALS: a "quiet when unused" target with T2/T3's numbers. Gate step 6: add the sleep / wake check.
- `v4l2.md`: T1's open/close/busy facts. `distilled.md`: idle CPU before and after.
- User's live check: start `glassd` alone (camera light off), start benilla-plus or `glass-window` (light
  on, tracking), quit it (light off after ~30 s).

**Verify**: the project gate; each `context/` entry re-read on disk.

**Expected observation**:
- **Within noise if**: p50 and p99 differ by less than the run-to-run spread (Plan 14: 0.075 / 1.4 ms).
- **Refutes if**: p50 rises by more than the spread → find the added work in `wanted()`.

**Commit**: `[glass][P15][T4][docs] idle numbers, latency unchanged`, then the `[close]` commit.

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/glass-capture/examples/reopen.rs` | *new*: open / close / busy measurements | P0 |
| `crates/glassd/src/camera.rs` | `FrameLoop::wanted`, `IdleTimer`, wait → open → stream → close | P0 |
| `crates/glassd/src/server.rs` | `wait_client`, removing clients that hung up | P0 |
| `crates/glassd/src/replay.rs` | pause the clip without clients | P0 |
| `crates/glass-track/src/pipeline.rs` | `reset()` | P0 |
| `crates/glassd/src/main.rs`, `crates/glass-track/src/config.rs` | `--idle-close-s`, `[camera] idle_close_s` | P1 |
| `README.md`, `GOALS.md`, `glass.example.toml`, `context/` | behaviour, setting, facts | P1 |

---

## Open Questions / Risks

1. **Risk: `apple-isp` does not like being reopened many times.** Today it is opened once per process.
   *Mitigation*: T1 first, 10 cycles; T3 repeats it through `glassd`. T1: 11 of 11 without an error.
2. **Risk: a camera problem now shows when a client connects, not at start.** *Mitigation*: start-up
   still finds the camera and its modes; busy is retried; anything else is logged and exits, as an unplug
   does today.
3. **Risk: the first ~1.2 s of a client has no head data.** *Mitigation*: both clients already handle
   silence; `--idle-close-s` can be raised. The user accepted this on 2026-12-18.
4. **Risk: exposure is not settled right after a reopen**, so the first frames are dark and untracked.
   *How we'll settle it*: T1's luma of frames 1 and 30. T1: 16 → 74, so the first frame(s) are
   nearly black; earlier starts tracked a face from about the 4th frame. Same as any start today.
5. **Question: `glass-cat --set` with no other client wakes the camera for 30 s.** Accepted for now: it
   needs a frame to confirm the change. *How we'll settle it*: documented in T3 (README); revisit if it annoys.
6. **Question: how much power does this save?** deferred — Plan 09 measures power; its idle baseline
   (4.72 W vs 10.55 W, one run) suggests ~5.8 W.

---

## Verification Checklist

- [x] T1: `reopen` → 10 of 10 cycles, with open / first frame / close times and the busy error recorded
- [x] T2: replay with no client → < 1 % CPU (was ~99 %); `signs: ok`
- [x] T3: `/proc/<pid>/fd` shows no camera at start and after the grace period; a client gets `check: ok` each time
- [x] T3: a second `glassd`'s probe leaves the camera closed; SIGTERM while asleep exits and unlinks the socket
- [x] T4: latency within noise of 5dd9957, 3 + 3 runs; the user's live check passed (their log shows the camera open and close; the light itself was not mentioned)
- [x] All: the project gate (Rule A) passes on the final commit
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
