# Plan 76 — Fix what Plan 75 broke or exposed — Tracker

## Overview

- Status: 0% complete (0/5 tasks done)
- Start date: 2026-12-04
- Plan: `context/plans/76_plan75_regressions.md`
- Map cache: v28 at plan start → v29 (T1)
- Pre-Plan-75 reference build: `c4bfc3dfe` (worktree outside the repo, own v26 cache)

## Resume Instructions

1. Read `CLAUDE.md` (qbots), `../CLAUDE.md` (git discipline), `context/plans/RULES.md`, then
   the plan's *Pre-Identified Bugs*.
2. Order: T1 → T2 → T3 → T4 → T5. T1–T4 are offline; T5 needs the live server.
3. Gate before every commit: `just all`, chained with `&&` onto the commit.
4. After T1 the stock caches must be regenerated (`just mapcache`) or the fleet refuses to load.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: either-direction flat sweep, exit scans, headroom, directed test, cache v29 | `world/src/{navgraph,build,mapcache}.rs`, `navmesh/heightfield.rs` | in-progress | |
| 2 | T2: `sg` hands the leg to A\* when the mesh has no route | `brain/src/hybrid/segment.rs` | pending | |
| 3 | T3: item-avoid list for pickers + FSM pickup rule | `brain/src/{items,fsm}.rs`, brains | pending | |
| 4 | T4: megahealth rot is not damage | `qbots/src/main.rs` | pending | |
| 5 | T5: live head-to-head, write down, close | tracker, `context/pitfalls.md`, SERIES | pending | |

## Evidence

### Pre-fix measurements (2026-12-04)

- **Head-to-head r1** — q2dm3, 10 min, `astar`, 4 bots per group, one match, map did not
  change: main pre-75 50 K / 89 D / 31 env, HEAD 53 / 74 / 22; q3 pre-75 22 / 103 / 68,
  HEAD 34 / 80 / 40.
- **Directed spawn reachability** — table in the plan (Bug 1); reproduced from both the
  on-disk v28 caches and a fresh in-memory generate.
- **Navmesh spawn→item routes with no path** (fleet build parameters, v28 tree): q2dm1
  272/830, q2dm2 407/476, q2dm3 201/364, q2dm4 406/891, q2dm5 363/657, q2dm6 387/488,
  q2dm7 65/174, q2dm8 42/504.

## Deviations

- Plan 75 is still `in-progress` (26/27, its last item is the human's band-gate decision).
  Plan 76 starts anyway because the human asked for the review and fixes; Plan 75 is not
  moved or re-statused by this plan.
