# Plan 01 — Workspace, packet protocol and Unix-socket IPC — Tracker

## Overview

- Status: 0% complete (0/9 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/01_workspace_protocol_ipc.md`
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
| 1 | T1: Workspace skeleton | `Cargo.toml` | pending | |
| 2 | T2: `glass-proto` packet v1 | `crates/glass-proto` | pending | |
| 3 | T3: `glassd` server lib | `crates/glassd/src/server.rs` | pending | |
| 4 | T4: `glass-client` subscriber | `crates/glass-client` | pending | |
| 5 | T5: `glassd` bin `--fake` + SHA banner | `crates/glassd/src/{main,fake}.rs`, `build.rs` | pending | |
| 6 | T6: IPC integration tests | `crates/glassd/tests/ipc.rs` | pending | |
| 7 | T7: `glass-cat` | `tools/glass-cat` | pending | |
| 8 | T8: C header, client, example | `include/glass.h`, `clients/c/` | pending | |
| 9 | T9: Gate, docs, context | `README.md`, `context/distilled.md` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
