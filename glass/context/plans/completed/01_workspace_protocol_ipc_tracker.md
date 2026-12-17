# Plan 01 — Workspace, packet protocol and Unix-socket IPC — Tracker

## Overview

- Status: 100% complete (9/9 tasks)
- Start date: 2026-12-16
- Plan: `context/plans/completed/01_workspace_protocol_ipc.md`
- Evidence: `glass-cat --stats` and `cargo test --test ipc -- --nocapture` output; raw text in `captures/` (gitignored). Dev box: M2 Air, Asahi, aarch64.

## Resume Instructions

1. Read `glass/CLAUDE.md`, slop `CLAUDE.md` (git discipline), `context/plans/RULES.md` (in full), then `01_workspace_protocol_ipc.md`.
2. Environment: Rust 1.99 + clippy + rustfmt, `cc`. `$XDG_RUNTIME_DIR` set (socket lives in `$XDG_RUNTIME_DIR/glass/`). Stop any `glassd` you start, by its pid.
3. Ordering: waves in order (protocol → transport → C ABI + docs). T1 may have to land with T2 (empty workspace) — note it here if so. T7 (`glass-cat`) is needed before gate step 5 can run.
4. Restore the system state after the session (P2.4): no stray `glassd`, no leftover socket.
5. Commit per task as `[glass][P1][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Workspace skeleton | `Cargo.toml` | done | Explicit `members` list instead of `crates/*`/`tools/*` globs (cargo errors on a glob matching nothing). Landed with T2 (empty workspace can't load). |
| 2 | T2: `glass-proto` packet v1 | `crates/glass-proto` | done | 11 unit tests; deliberately wrong offset (viewpoint==88) fails the build with E0080. |
| 3 | T3: `glassd` server lib | `crates/glassd/src/server.rs` | done | 4 unit tests: 0700 parent dir + unlink on drop, stale-socket cleanup, non-socket refusal, double-bind refusal (first server keeps serving). Accept thread exits via shutdown(SHUT_RD) → EINVAL. |
| 4 | T4: `glass-client` subscriber | `crates/glass-client` | done | 5 unit tests over a SEQPACKET socketpair: newest-of-many, seq-gap count, bad-length/garbage skipped + counted, blocking recv, disconnect → ConnectionAborted. Doc example compiles. |
| 5 | T5: `glassd` bin `--fake` + SHA banner | `crates/glassd/src/{main,fake}.rs`, `build.rs` | done | Socket created (srwx) while running, unlinked after SIGTERM (exit 0); banner `glassd 0.1.0 (bf749e3-dirty)` vs HEAD bf749e3 + uncommitted work. 3 fake-path unit tests. Signals via signal-hook 0.4 flag. |
| 6 | T6: IPC integration tests | `crates/glassd/tests/ipc.rs` | done | 3 passed. Stalled client: max publish 34–233 µs (debug, 3 runs), absorbed 278 pkts before EAGAIN (3/3), live client 20000/20000, 0 gaps. Pacing ~20 kHz (see Notes). |
| 7 | T7: `glass-cat` | `tools/glass-cat` | done | --count 1200 --check --stats ×3 vs glassd --fake: check ok, 120.00 Hz, 0 gaps, exit 0; missing socket → exit 1 with hint. 2 unit tests (percentiles, flags). |
| 8 | T8: C header, client, example | `include/glass.h`, `clients/c/` | done | gcc + clang -Werror build; header parses as C++17; corrupted copy (double confidence) fails size + offset asserts. Live: 60 packets, 0 gaps; seq 61 = (80.4, 50.2, 627.5) mm, identical to glass-cat's seq 61. |
| 9 | T9: Gate, docs, context | `README.md`, `context/distilled.md` | done | README: status, protocol source-of-truth, back-pressure note, real client snippets, Building and running; unbuilt items marked (planned). distilled.md +3 entries, pitfalls.md +1; RULES gate step 5 now exact commands. Full gate 1–5 pass. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-16 | `cargo test -p glassd --test ipc stalled -- --nocapture` (debug build, M2 Air, 20 000 pkts, 2 clients, one never reads) | max single publish: 34.0 / 233.1 / 76.0 µs; stalled client absorbed 278 pkts before first EAGAIN; drops [19722 or 19723, 0]; live 20000/20000, 0 gaps | 3 | max-publish spread is wide (debug build, scheduler noise) but all < 1 ms bound; absorbed count identical in all runs |
| 2026-12-16 | release `glassd --fake` (120 Hz) + `glass-cat --count 1200 --check --stats --quiet`; `captures/glasscat_2026-12-16_fake120_{1,2,3}.txt` | publish→recv p50 23.8 / 30.5 / 30.1 µs; p99 247.9 / 490.4 / 444.7 µs; max 3.98 / 3.64 / 4.53 ms; rate 120.00 Hz, 0 gaps | 3 | p99 spread ~250 µs; ms-scale max = client wake-up under desktop load (glass-cat not RT/pinned). capture→publish ≈ 1.00 ms is the synthetic offset --fake sets, not a measurement |
| 2026-12-16 | `target/glass_c_example 60` vs release `glassd --fake` | 60 packets, 0 seq gaps, 0 decode errors; x ∈ [80, 119] mm, z ∈ [627, 651] mm; seq 61 decodes to the same viewpoint as glass-cat's seq 61 | 1 | functional check, not a measurement |

## Notes / Deviations
- **T1+T2 one commit** (plan Open Question 6 realised): `cargo metadata` with `members = ["crates/*", "tools/*"]` and no crates → `failed to read .../crates/*/Cargo.toml: No such file or directory`. Globs that match nothing are an error, so members are listed explicitly and each task adds its crate.
- T5: signal handling uses `signal-hook` 0.4 (`flag::register`); rustix has no safe sigaction. `clock_nanosleep` returns EINTR on the signal regardless of SA_RESTART, so shutdown is prompt. `-dirty` is computed when build.rs runs (reruns on HEAD/index/ref changes): editing an unstaged non-glassd file won't flip it until glassd rebuilds.
- T6 deviation: the plan said "publish 20 000 as fast as possible". The test paces at ~20 kHz (50 µs sleep, 160× the real rate) so the *live reader thread* isn't the bottleneck being measured; G4's claim is about the stalled client not affecting others, which this isolates. A first version hung (reader dropped its socket → retry loop spun on EPIPE forever) — fixed, recorded in `context/pitfalls.md`.
- **T5 bug found in T7 (premise check worked):** `build.rs` ran `git status --porcelain -- ..`, but build scripts run with cwd = `crates/glassd`, so it only saw `crates/`. With an edited `Cargo.toml` and untracked `tools/glass-cat/` the banner said `092d16b` (clean). T5's verify showed `-dirty` only because its new files happened to be under `crates/`. Fixed: use `$CARGO_MANIFEST_DIR/../..`; banner now `092d16b-dirty`.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Build and run the gate (steps 1–5) on x86_64 | GOALS: both architectures build and pass; only aarch64 verified so far | a later plan / the x86 + NVIDIA box |

