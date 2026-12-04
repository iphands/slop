# Plan 75 — Reviewed bug fixes — Tracker

## Overview

- Status: 0% complete (0/27 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/75_reviewed_bugfixes.md`
- Source: the 2026-12-04 code review (local notes in gitignored `tmp/fixes_reviewed.md`; the plan
  is self-contained and does not depend on that file surviving).
- Map cache: v26 at plan start → v27 (T6) → v28 (T7).
- Live tasks: T4, T9, T17. Offline tasks: all others.

## Resume Instructions

1. Read `CLAUDE.md` (qbots), `../CLAUDE.md` (git discipline), `context/plans/RULES.md` **in
   full**, then the plan — at least *Pre-Identified Bugs*, *Key Facts*, *Rejected Claims* and the
   task you are on. Skim `context/pitfalls.md` headings for the area you touch.
2. Order: W1 (T1 → T2 → T3 → T4) → W2 (T5) → W3 (T6 → T7 → T8 → T9) → W4 (T10–T12, any order)
   → W5 (T13 → T14 → T15 → T16 → T17) → W6 (T18 → T19) → W7 (T20–T26, any order) → T27.
   W4 and W7 do not depend on the live tasks and can run while a live task is blocked.
3. **Tests first.** Each fix has a test that fails on today's code; run it red, then fix. If a
   test cannot be made to fail first, say why in the row's Notes.
4. **Live work needs the human's go-ahead in-session** and, for T9 and T17, **q2dm1 parked with
   no other players**. The arena server was left on q2dm3 (`timelimit 0`); the human parks the
   map — do not rcon it. If the server is not available, mark the task `blocked` with the
   reason and carry on with offline tasks. Never mark a live task `done` from offline evidence.
5. **Predictions before runs.** T8, T9 and T17 have an *Expected observation* in the plan; copy
   it into the Evidence table and commit it **before** the run.
6. **Stop rules**: T8 — a map that loses spawn connectivity stops the wave (record where; do not
   loosen a threshold). T9 / T17 — more than two below the comparison with 0 deferred: re-run
   once, then bisect as the task says. A LOW POWER batch is void.
7. Do not copy a fix from the merged review list for any item under the plan's *Rejected Claims*.
8. Commit per task as `task(TN): …` with this tracker's row in the same commit, chained on the
   gate: `just all > /tmp/gate.log 2>&1 && git add <explicit paths> && git commit -m "…"`.
   Never push. Never amend. Statuses: `pending` | `in-progress` | `done` | `blocked` | `skipped`.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Keep spawn baselines; delta new entities from them (F13) | `q2proto/src/frame.rs`, `client/src/{parse,conn}.rs` | pending | red test: new entity with only `U_OLDORIGIN` |
| 2 | T2: Zero `event` on carried-through entities (N12) | `q2proto/src/frame.rs` | pending | both carry-through loops |
| 3 | T3: No health goal at full health (N6) | `brain/src/{fsm,items}.rs` | pending | three pickers; stimpack/mega loss accepted |
| 4 | T4: Live — movers carry their modelindex; correct the notes | `context/pitfalls.md`, `qbots/src/main.rs` comment, `brain_notes.md` | pending | **live**; notes untouched if the observation fails |
| 5 | T5: Reached-Active bots are never "never joined" (N2, F2) | `qbots/src/{stats,main,supervisor}.rs` | pending | pure `classify_session_end` + tests |
| 6 | T6: Jump edges need a real drop (N1) | `world/src/{navgraph,mapcache}.rs` | pending | cache **v27**; check non-floor node kinds first |
| 7 | T7: `MASK_PLAYERSOLID` for movement (F15) | `world/src/collision.rs` + movement trace sites | pending | cache **v28**; LOS/shot stay `MASK_SOLID`; per-file counts → Evidence |
| 8 | T8: Regenerate 8 maps, record counts | Evidence | pending | stop if a map loses spawn connectivity |
| 9 | T9: Band after world fixes | Evidence | pending | **live**, q2dm1 parked; prediction first |
| 10 | T10: Real fire pitch; GL lob up (N3, F21) | `brain/src/aim.rs`, `brains/q3/aim.rs` | pending | four tests asserted the bug — rewrite, say so |
| 11 | T11: Dodge yields to traversal (F25) | `brain/src/brains/main.rs` (+ q3/zb2 if same shape) | pending | |
| 12 | T12: Only rockets trigger the dodge jump (F26) | `brain/src/danger.rs` | pending | |
| 13 | T13: `prev_waypoint` reset with the path (N5, F19) | `brain/src/nav.rs` | pending | `commit_path`, `force_replan`, `smooth_with_cm` |
| 14 | T14: Smoothing keeps non-walk edge ends (F44c) | `world/src/navgraph.rs` | pending | no cache bump (runtime only) |
| 15 | T15: Edge blacklist under overlay, capped (F16) | `brain/src/nav.rs`, `world/src/navgraph.rs` | pending | no clear on goal-reached |
| 16 | T16: `nav.update(pos, cm)` in main/q3/xon (N8) | `brains/{main.rs,q3/mod.rs,xon/mod.rs}` | pending | 5 call sites |
| 17 | T17: Band + 5-min fleet smoke after routing fixes | Evidence | pending | **live**; compare with T9 |
| 18 | T18: Player names as `name\skin` (N7) | `brain/src/perception.rs` | pending | existing test pins an invented format |
| 19 | T19: Obituaries — level, victim first, UTF-8 (F10) | `brain/src/observed.rs`, `client/src/conn.rs`, `qbots/src/main.rs` | pending | |
| 20 | T20: Heatmap sees every hit (F22) | `qbots/src/main.rs` | pending | pure `health_event` |
| 21 | T21: jev patrol give-up moves on (F27) | `brains/jev/policy.rs` | pending | also `on_stall` |
| 22 | T22: Resets on death / map change (N15, N16) | `brain/src/traverse.rs`, brains, `jev/policy.rs` | pending | |
| 23 | T23: Life record keeps the ended map (F9) | `qbots/src/main.rs` | pending | |
| 24 | T24: Scenario batch honesty (F35, F5, F8a) | `qbots/src/{main,scenario}.rs`, `brains/core.rs` | pending | up to three commits |
| 25 | T25: `generate-map-cache` fails loudly (F4, N10, F41h) | `qbots/src/main.rs`, `world/src/navgraph.rs` | pending | |
| 26 | T26: Tools exit with usage errors (F45) | `tools/src/bin/*.rs` | pending | |
| 27 | T27: Findings written down; close | `context/pitfalls.md`, `brain_notes.md`, `SERIES.md` | pending | `CLAUDE.md` band edit: propose, ask |

## Gates

| Gate | After | Condition | Result |
|---|---|---|---|
| W1 | T4 | `just all` green; T4 observed, or `blocked` with notes untouched | |
| W3 | T9 | T8: 8/8 maps connected. T9: inside or above the band, or the regression written up and decided | |
| W5 | T17 | no worse than T9 (same conditions), or written up and decided | |

## Evidence

Numbers and live checks. Predictions go in **before** the run.

| Task | What | Prediction (written first) | Result |
|---|---|---|---|
| T4 | `QBOTS_OBSERVE_MOVERS=1 connect-one`, ~1 min | movers log `mi > 0` and `*N`, not `mi=0` / `*?(brush)` | |
| T7 | `MASK_SOLID` uses switched / kept, per file | — | |
| T8 | per map: ok, nodes, edges, jump edges, warnings, spawns connected (v26 → v28) | 8/8 ok, 0 warnings; q2dm1 jump edges ≈ 48,250 → ≈ 13,000 | |
| T9 | 24-bot `spawn-to-spawn`, parked q2dm1: `effective R/C`, deferred, `A` frames/run | effective 13–16/24, 0 deferred; fewer `A` frames than a pre-T6 log | |
| T17 | same batch + 5-min 8-bot `run` | band ≥ T9 − 2; 0 panics, 0 fleet shutdowns; ≥ 1 wall-replan line from a non-runtester brain | |
| T25, T26 | exit codes on the listed bad inputs | all non-zero with a message | |

## Deviations

(none yet)
