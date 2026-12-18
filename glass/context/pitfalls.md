# Pitfalls & Gotchas — glass

Every bug, gotcha and trap — **especially anything that took more than one attempt to fix.** Read
before new work. Tag entries that actually bit `[OBSERVED YYYY-MM-DD]`; untagged entries are
hazards seeded from reading, not incidents.

Cross-cutting entries also go up to `../../context/pitfalls.md`; project-specific ones stay here.

<!-- Entry template (~200 words per half; quote the symptom verbatim):

# <Pitfall title>

## Problem
[OBSERVED YYYY-MM-DD] What happened, the exact error/output, why it was confusing, what was
tried first and why that failed.

## How to avoid
The fix, the rule that prevents it, and how to detect it early next time.

## Sources
- <project/sub-project>: `<short_filename>` (`<function_name>`)
-->

---

# A "retry until delivered" loop spins forever once the receiver has hung up

## Problem
[OBSERVED 2026-12-16] `crates/glassd/tests/ipc.rs` (stalled-client test) hung for 10 minutes
(`has been running for over 60 seconds`, then the 600 s tool timeout). The reader thread returned
as soon as it saw the last `seq`, which **dropped its `Subscriber`**. The main thread then looped
`while s.publish(&last).sent < 1 { … }` to make sure the last packet arrived — but the peer was now
closed, so every send hit `EPIPE`, the server removed the client, and `sent` stayed 0 forever. The
non-blocking fan-out did exactly what it is designed to do; the test logic assumed the client was
still there. It looked like a publisher bug ("publish blocks?") until the drop order was traced.

## How to avoid
Never loop on a delivery condition the peer can make permanently false. Signal completion
explicitly (an `AtomicBool` set by the reader), keep the reader's socket alive until it is joined
(return it from the thread), and give every wait loop a deadline that `assert!`s with a message.
In tests that can hang, poll (`latest()` + short sleep) rather than block in `recv()`. Run new
socket tests under `timeout 120 cargo test …` until they are known to terminate.

## Sources
- glass: `crates/glassd/tests/ipc.rs` (`stalled_client_never_blocks_publisher_or_starves_others`)

# `cargo build && ./daemon &` backgrounds the build too

## Problem
[OBSERVED 2026-12-16] In bash, `&` binds looser than `&&`: `cargo build -q -p glassd &&
target/release/glassd --fake & sleep 1.5; ./client` runs the *build and the daemon* in the
background, so the client starts while cargo is still building or relinking and fails with
`glass_connect: No such file or directory (is glassd running?)`. It first appeared while writing
Plan 01's Verify commands and then actually bit in Plan 01 T8; it looks like a daemon or socket bug.

## How to avoid
Build in its own statement, then start the daemon: `cargo build -q --release -p glassd;
target/release/glassd --fake & GP=$!; sleep 0.5; …; kill $GP`. Keep `$!` and kill exactly that
pid (never `pkill` broadly). Gate step 5 commands in RULES follow this shape.

[OBSERVED 2026-12-17, again] It also swallows **assignments and exports** earlier in the chain:
`S=/x && export GLASS_SOCKET=$S/s && glassd --replay … & G=$!` runs all of it in a background
subshell, so `$S` is empty in the main shell (`/t6_out.txt: Permission denied`), and `$!` is the
subshell, so `kill $G` leaves glassd running. Put assignments, `export` and the backgrounded
daemon in **separate statements**, and check `pgrep -a glassd` afterwards.

[OBSERVED 2026-12-17, a third time] Plan 05 T9's glass-window look: same shape, same symptom
(`/gw_a.log: Permission denied`, glassd left running and stopped by pid). Write the launch as a
multi-line script (one statement per line), not one long `&&` chain.

## Sources
- glass: `context/plans/completed/01_workspace_protocol_ipc.md` (T7 Verify), Plan 01 T8 live check
- glass: Plan 08 T6 (first end-to-end sign check; glassd stopped by pid, re-run)
- glass: Plan 05 T9 (glass-window look on replay)

# Procedural mesh winding: "u × v = normal" assumed, grid emitted "v × u"

## Problem
[OBSERVED 2026-12-17] One shared `grid()` helper indexed every parametric surface, and each
generator assumed its own (u, v) convention. The helper actually wound triangles CCW around
`v × u` while the rounded box and room were written for `u × v`. Every mesh *looked* right as data
(unit normals, sane bounds); the bug only shows on the GPU as invisible or inside-out faces under
back-face culling, which is easy to misread as a lighting or depth bug. Fixing it by intuition took
four rounds (box, room side walls, cylinder side, knot each had the opposite convention). A
separate trap: `sin(PI)` is −8.7e-8 in f32, so sphere-pole "degenerate" triangles have area of about
1e-8 and fail a `< 1e-9` degeneracy check with a random sign.

## How to avoid
Document the helper's convention precisely (`CCW around u × v`, u = column, v = row) and keep a
unit test that, for **every** generator, checks `cross(b − a, c − a) · (nₐ + n_b + n_c) > 0` per
triangle (`mesh_winding_matches_normals`). Derive each generator's u × v at one sample point (for
example θ = 0) instead of guessing. Use a degeneracy threshold well above f32 noise (1e-6 for
unit meshes).

## Sources
- glass: `examples/window/src/mesh.rs` (`grid`, `mesh_winding_matches_normals`), Plan 03 T3

# A heredoc ends the `&&` chain: `edit <<'EOF' … EOF` then `git commit` on the next line runs anyway

## Problem
[OBSERVED 2026-12-17] An edit-then-commit script was written as
`helper a && helper b && python3 - <<'EOF'` + script body + `EOF` + a new line
`git add … && git commit …`. The line after the heredoc terminator is a **new command**, not part of
the `&&` chain. When `helper b` failed, the python edit was skipped (correctly) but `git add` and
`git commit` still ran, committing a partial set of edits (`c1f85c0`, Plan 04 T4). This is the
exact failure the slop "chain edit-then-commit" rule exists for, reached through shell syntax
rather than a forgotten `&&`.

## How to avoid
Put the continuation **on the heredoc's first line**: `python3 - <<'EOF' && git add … && git commit …`
followed by the body and `EOF` — bash attaches the heredoc to `python3` and keeps the chain. Or end
the script with `set -e`. After any scripted commit, check `git status --short` for edits that
should have been in it; if some are missing, fix with a new commit that says so (never amend).

## Sources
- glass: Plan 04 T4 (`c1f85c0`, corrected by the commit after it).

# One ambiguous "left/right is flipped" report overturned a correct default — A/B before you flip

> Fixed in place 2026-12-17: this entry first said the apple-isp feed was mirrored. That was the
> mistake it now describes.

## Problem
[OBSERVED 2026-12-17] Plan 04 T2 had settled from two instructed stills that apple-isp frames are
unmirrored, and glassd negated image x accordingly. During T8 the user wrote "glass-window has
left/right flipped". Fixed-eye renders showed glass-window's projection was right, so the sign of the
published X looked inverted; the camera was declared mirrored and the default flipped (821bf08),
with docs to match. The user then ran both settings and found `--mirrored false` — the original
behaviour — is what gives the correct effect. The first report was never pinned down (which mode,
which motion, which build), and nothing in the chain had actually been measured live against it.

## How to avoid
Treat a "it's flipped" report as a hypothesis to test, not a finding: make the setting switchable
first, then A/B it live with the person (`glassd --mirrored true` vs `false`, same motion, say which
is right) before changing any default or rewriting docs. Ask what exactly they saw and in which mode
(mouse, `--fake`, live). Prefer a check that needs no left/right instruction (readable text held to
the camera reveals mirroring at once). Keep orientation a setting so either answer is a flag, not code.

## Sources
- glass: `crates/glass-track/src/frames.rs` (`unmirror_pose`), `crates/glassd/src/main.rs` (default)
- glass: `context/plans/completed/04_face_tracking_tracker.md` (T8 notes); commits 821bf08 (wrong flip) and its correction

# Reconfiguring a wgpu surface while holding its frame — and why it only crashed on the user's machine

## Problem
[OBSERVED 2026-12-17] glass-window aborted when toggling fullscreen: `In Texture::create_view
failed / Texture with '<Surface Texture>' label has been destroyed`. `acquire()` called
`surface.configure()` in the `Suboptimal(t)` arm and returned `t`; configure destroys the acquired
texture. The agent's ~1000 scripted toggles never crashed: they ran on native Wayland, which never
returns Suboptimal here. The user's shell launched winit on **X11** (XWayland), where every resize
yields Suboptimal. The user's log (with a temporary `warn!` in the Suboptimal arm) settled it.

## How to avoid
Never `configure` a surface while a `SurfaceTexture` from it is alive: defer to after `present`.
When a user's crash will not reproduce, diff the environments first — the windowing backend line in
their log (`winit::platform_impl::linux::x11`) was the whole answer. Reproduce the X11 path with
`env -u WAYLAND_DISPLAY`. Instrument the suspected branch and let the user run the same build.

## Sources
- glass: `examples/window/src/gpu.rs` (`acquire`, `after_present`); Plan 03 tracker Notes (T1 bug)

# A back-to-back benchmark runs at full clock; the 30 fps loop does not

## Problem
[OBSERVED 2026-12-17] The landmark model timed 5.6 ms in `examples/lm_timing` (runs back to back) but
8.7–9.0 ms inside glassd at 30 fps, pinned to the same cores. Under tuned `balanced` (schedutil) the
P-cluster drops to ~1.7 GHz in the ~25 ms idle gaps between frames, and the next inference starts at
that clock. The first attempt to show it misled: a frequency sampler left unpinned ran on the
P-cluster itself, kept it busy, and read 3204 MHz with 5.5 ms timings.

## How to avoid
Benchmark at the real duty cycle (`lm_timing --gap-ms 25` ≈ 30 fps) as well as back to back, and
record the tuned profile / governor with every number (`tuned-adm active`). Sample
`/sys/devices/system/cpu/cpuN/cpufreq/scaling_cur_freq` from a process pinned to a *different*
cluster (`taskset -c 0`), or the observer changes the result. Fixes belong to the latency budget
(uclamp.min / pinning), not to the benchmark.

## Sources
- glass: `crates/glass-track/examples/lm_timing.rs` (`--gap-ms`); Plan 04 T9 tracker Evidence

# A summary pipe hides a failing `cargo test` — the commit after it lies

## Problem
[OBSERVED 2026-12-17] The gate was chained as `cargo test --workspace -q 2>&1 | grep 'test result' |
awk '{…} END {print …}' && … && git commit`. The run printed `11 suites, passed=107, failed=1`, yet
the chain continued and committed a message claiming "Gate 1-4 pass": a pipeline's status is its
last command's (`awk`, exit 0), and the failing test's output had been filtered away, so the failure
could not be identified from that run. (It did not reproduce in 53 reruns; the next gate run with
the log kept caught it: a `max < 1 ms` bound over 20 000 debug-build calls, broken by one 3.18 ms
preemption — assert a high percentile plus a generous ceiling instead.)

## How to avoid
Make the summary carry the verdict: `set -o pipefail` and end the awk with
`exit (f>0 || NR<EXPECTED_SUITES)`, so a failure or a short run stops the chain. Keep the full log
(`| tee <scratch>/gate.log`) so an intermittent failure can be diagnosed. Read the summary line
before writing a message that cites it. A wrong commit is corrected by a new commit, never amended.

## Sources
- glass: Plan 04 T10 (b338244, corrected by the commit after it)

---

# glassd survives `| grep -m1`; a `[1]+ Done` line after the test was our own `kill`

## Problem
[OBSERVED 2026-12-17] With `glassd --fake 2>&1 | grep -m1 … &` ahead of a glass-window capture loop,
a `[1]+ Done` line was read as glassd dying of SIGPIPE; the loop was rerun and a (wrong) pitfall
written. Reproduction: glassd keeps running and serving after grep exits — Rust ignores SIGPIPE and
`tracing-subscriber` drops EPIPE log writes. The `Done` line reported the script's own `kill`.
Generic lesson: slop-wide `../../context/pitfalls.md`, *A `[1]+ Done` job line is not proof your
background daemon died*.

## How to avoid
Log glassd to a file (`glassd --fake > "$SP/glassd.log" 2>&1 & GP=$!`) and prove it was used:
`kill -0 $GP` before stopping it, glassd's `clients=N` line, and glass-window's
`eye source source="glass"` (not `mouse`) per run. The version line for the *Build actually loaded*
check is in the log file (`glassd 0.1.0 (<sha>)`).

## Sources
- glass: Plan 07 T7 tracker Notes (gate step 7 capture loop)

---

# The charger was plugged in mid-benchmark: one "set" of runs mixed battery and AC

## Problem
[OBSERVED 2026-12-17] Plan 07 T8 recorded power once, at the start of a 12-run interleaved
`glass-window --bench` set: `AC=0`. At the end it read `AC=1` — the user had plugged in partway
through. Per-run log mtimes plus the kernel's `macsmc 23e400000.smc: RTKit: … Elec: Elec Cause …`
lines (11:53:26) put the change inside round 2, so rounds 1–2 ran on battery and round 3 on AC: two
things changed at once (RULES P1.4), and the set could not be used. Start/end-only environment
snapshots would have hidden a plug-unplug-plug sequence entirely.

## How to avoid
Log power state **per run**, not per set: `cat /sys/class/power_supply/macsmc-ac/online` before each
run into the capture directory (`power.txt`), and before trusting the set check
`journalctl --since "<set start>" | grep -c "Elec Cause"` → 0. Any change → keep the set, mark it
discarded in Evidence with the timestamp, rerun under one state. Prefer AC (Plan 03's baselines are
on AC). Tell a human who is at the machine before a long bench, since they may plug in or out.

## Sources
- glass: Plan 07 T8 (`captures/p7_bench_2026-12-17_mixedpower/` discarded, `_ac/` used)

---

# Prompts for a person must not depend on a backgrounded command's output

## Problem
[OBSERVED 2026-12-17] The Plan 08 recording session ran as a background command in the agent
session, so its stdout (the "move LEFT" cues) was invisible to the person at the camera until it
finished. Relaying cues by polling the output would put them seconds behind the frame indices the
recorder writes to `.cues`. A first attempt also had a spoken announcement the person could not
make out ("3/3 LIVE run, ~40 s …" read aloud by `spd-say`). They had to ask in chat what it meant.

## How to avoid
Drive a person directly from the script: `notify-send` for the full text plus `spd-say` for **one
or two plain words** ("left", "stay still"). Never have symbols, `~`, `/` or numbers read out. Put
a `grep --line-buffered` relay between the tool's stderr and the notifier. Before starting, tell
the person in chat what each step asks of them, in plain words, so the speech is only a trigger.

## Sources
- glass: Plan 08 T4 (`captures/p08_t4_2026-12-17/session.sh`)

---

# `glass-cat … | head -1` panics glass-cat: Rust ignores SIGPIPE, so print! hits EPIPE

## Problem
[OBSERVED 2026-12-17] In a gate step 5 run, `glass-cat --count 120 --check --stats --quiet | head -1`
printed `check: ok`, then glass-cat aborted with `failed printing to stdout: Broken pipe (os error
32)` and a core dump. `head` exits after one line; Rust programs ignore SIGPIPE, so the next
`println!` gets EPIPE and panics (`panic = "abort"` in release → core dump). Whether it fires depends
on timing (earlier `| head -2` runs looked clean), so it reads as a flaky glass-cat bug.

## How to avoid
Never truncate a Rust tool's stdout with `head` in the gate. Let it finish and filter afterwards:
redirect to a file (`> out.txt`), then `grep`/`head` the file, or pipe to `grep` (which reads to
EOF), and check the tool's own exit code (`echo "cat exit $?"`). A panic after the line you wanted
still means that run's exit status is not trustworthy.

## Sources
- glass: Plan 08 close, gate step 5 on HEAD a7982dc (re-run without `head`: exit 0)

---

# clap ignores `requires` and `conflicts_with` in two quiet cases

## Problem
[OBSERVED 2026-12-17] (1) `lm_timing`'s `--runs` had `requires = "clip"`, yet `lm_timing frame.nv12
--runs 5` ran single-frame mode: clap waives a missing required argument when a present argument
conflicts with it (`input` conflicts with `--clip`). (2) glassd's `--pin-threads` got
`conflicts_with = "cpu"` and a default of `true`: clap does not apply conflicts to default values,
so `--cpu 4` alone would have pinned the hot thread twice (`--cpu`, then `--pin-threads`).

## How to avoid
Say the rule in the form clap enforces: for "only with X" against a positional that conflicts
with X, write `conflicts_with = "<positional>"`. For a defaulted flag, `conflicts_with` only
catches an explicit spelling; enforce the precedence in code too
(`args.pin_threads && args.cpu.is_none()`). Test every bad combination for exit 2.

## Sources
- glass: `crates/glass-track/examples/lm_timing.rs` (`--runs`), `crates/glassd/src/main.rs`
  (`--pin-threads`), Plan 05 T11/T12

# grep finds nothing in glassd logs and shell tools: ANSI colour codes sit inside the text

## Problem
[OBSERVED 2026-12-17] glassd's `tracing_subscriber::fmt()` logger writes ANSI colour codes even
when stderr goes to a file, and puts them *between* a field's key and its `=`
(`ESC[3mdrained ESC[0m ESC[2m= ESC[0m0`). `grep -o 'drained=[0-9]*'` over the T9 logs printed
nothing for any run, which reads as "no drains" rather than "no match". Same family: in this
shell `ls` is aliased to `ls --color`, so `O=$(ls -d …/ort-*)` held escape codes and every path
built from it failed (`No such file or directory`) on a directory that exists.

## How to avoid
Strip before matching: `sed 's/\x1b\[[0-9;]*m//g' x.log | grep -o 'drained=[0-9]*'`. Treat an
empty result from a log grep as suspect: check that a line you know is there matches first. In
scripts use globs or `\ls` / `command ls`, never `$(ls …)`. (A glassd fix — no ANSI when stderr
is not a terminal — is a Plan 05 follow-up.)

## Sources
- glass: Plan 05 T9 (`captures/p05_t9_2026-12-17/*.glassd.log`, `drained` check), Plan 05 T8 (ort crate path)

# Printed, timed prompts cannot guide a person who has to look away from the screen

## Problem
[OBSERVED 2026-12-18] The first `glass-probe --prompts turns` (Plan 13 T1) printed 14 cues on a fixed
3 s clock, with a terminal bell, while asking the user to turn their head away from the terminal. The
user could not know what to do or when without looking back, which ruins the very motion being
recorded, and the clock ran on regardless. It had been handed over on unit tests of the cue table
alone; nobody had tried to follow it. (`moves` gets away with it: the face stays toward the screen.)

## How to avoid
- The person paces it: read the next action **aloud**, wait for **Enter**, record only the take.
- Signal the **end** of an action with one sound through the speakers; terminal bells are often off.
- Drop frames while waiting rather than stopping the stream, so exposure and the driver stay settled.
- Before handing a guided script over, run it end to end with the sound on and ask, per step, "what
  does the person see and hear at this moment, in this pose?".

## Sources
- glass: `tools/glass-probe/src/guided.rs` (`Guide`, `record`), Plan 13 T1

# A check that greps glassd's log can count 0 because of the colour codes

## Problem
[OBSERVED 2026-12-18] Plan 15 T3's live script counted camera openings with `grep -c 'streaming mode'` on
glassd's log and printed "opened 0 times for 10 clients", although all 10 had just received packets.
`tracing-subscriber` writes ANSI colour codes even into a file, and puts them around **field names**:
`streaming ESC[3mmodeESC[0mESC[2m=…`. Plain message text matches, anything that spans a `key=` does not. The
bad count also emptied a second check: "0 more openings after another glassd looked" compared 0 with 0.

## How to avoid
- Strip first: `sed 's/\x1b\[[0-9;]*m//g'`, or run glassd with `NO_COLOR=1`; match message text, not fields.
- Give every "nothing happened" check a partner that shows the counter *can* count (here: 6 openings expected).

## Sources
- glass: Plan 15 T3 tracker Evidence, `captures/p15_t3_2026-12-18/`
