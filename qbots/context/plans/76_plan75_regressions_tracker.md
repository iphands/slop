# Plan 76 — Fix what Plan 75 broke or exposed — Tracker

## Overview

- Status: 80% complete (4/5 tasks done: T1, T2, T3, T4)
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
| 1 | T1: either-direction flat sweep, exit scans, headroom, directed test, cache v29 | `world/src/{navgraph,build,mapcache}.rs`, `navmesh/heightfield.rs`, `world/tests/spawn_reach.rs` | **done** | `flat_hull_clear` (reverse sweep only when the forward one did not start in solid); both column exit scans back to `MASK_SOLID`; heightfield headroom retries from `STEP` above the floor; `directed_spawn_reach` + `tests/spawn_reach.rs` (q2dm5 0, q2dm4 0, q2dm3 ≤ 16). **Red first:** with the reverse sweep stubbed out the test reports q2dm5 36/72 (min reach 4) and q2dm3 33/42 (min reach 123); q2dm4 passes on the exit-scan revert alone. No synthetic fixture: the asymmetry needs real brush geometry, so the regression test is pak-backed (skips without the pak). Gate 829/0 on rustc 1.100.1. v29 regenerated, 8/8. |
| 2 | T2: `sg` hands the leg to A\* when the mesh has no route | `brain/src/hybrid/segment.rs` | **done** | `navmesh_or_blind`: after the navmesh's `set_goal`, no usable plan → A\* owns the leg for `MESH_BLIND_HOLD` (30 ticks), then the navmesh is re-probed from a forced fresh plan; A\* also keeps a ride edge it is executing. Tests over a real two-island mesh (`world::Heightfield` + `NavMesh::build`, no BSP): 3 new, **red first** (3 failed on the unfixed code); `stays_on_navmesh_in_open_space` rewritten — it used an EMPTY mesh and asserted `Navmesh`, i.e. it pinned the bug. `hr`/`rc`/`fb` read and left alone (they already fall through to A\*). |
| 3 | T3: item-avoid list for pickers + FSM pickup rule | `brain/src/{items,fsm}.rs`, `brains/{main.rs,q3/mod.rs,xon/mod.rs,zb2.rs}` | **done** | `items::ItemAvoid` (per bot, by entity number, 20 s): **Refused** = within 24 u for 1 s and still on the wire; **NoRoute** = no pursue point for 0.5 s; **NoProgress** = goal for 5 s without closing 16 u; a > 0.5 s observation gap (a fight) restarts the clocks; reset on death and map change. Both pickers take it; `nearest_wanted_item` (health guard + avoid) replaces `view.nearest_item` in the FSM's pickup transition, `roam` and `flee`. Wired into main, q3 (so jev) and xon; zb2 keeps its own `is_blocked` and passes an empty list (deviation, below). T3's false armor comment corrected against `Pickup_Armor`. Tests: 9 `items`, 3 `fsm`, 1 main-brain end-to-end. **Mutation check** (avoid logic + guard disabled): 8 tests fail, incl. two of Plan 75 T3's. |
| 4 | T4: megahealth rot is not damage | `qbots/src/main.rs` | **done** | `is_overheal_rot(prev, cur)` (`prev > 100` and a drop of exactly 1) gates block 2's `on_self_damage`; `health_event` itself is unchanged (rot IS a decrease — the stall monitor and the "being hit" log still see it). Test `health_event_rot_is_not_a_hit` (matches the `cargo test -p qbots health_event` filter). Found by reading, not observed live: no megahealth pickup was caught in the matches. |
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

### T1 — after (v29, 2026-12-04)

Directed spawn→spawn pairs with no A\* route (fresh generate; the v29 caches match):
q2dm1 0/90, q2dm2 0/42, q2dm3 16/42, q2dm4 0/110, q2dm5 0/72, q2dm6 0/56, q2dm7 8/30,
q2dm8 0/30. One-way edges now equal the jump-edge count on every map but q2dm1/q2dm4 (the
remainder are ride/teleport edges), i.e. no stray one-way walk edges are left.

`just mapcache` ROW table: q2dm1 nodes 14602 jump 3426; q2dm2 9205 / 538; q2dm3 6297 / 2500;
q2dm4 23253 / 4266; q2dm5 15009 / 1488; q2dm6 11308 / 5220; q2dm7 6442 / 569; q2dm8 16274 /
3529; `in_largest == total_spawns` on all eight (that column is the UNDIRECTED measure).

A\* spawn→item pairs with no route (nearest-node snap), v28 → v29: q2dm2 7 → 0, q2dm3 229 →
105, q2dm4 334 → 44, q2dm5 305 → 9, q2dm6 8 → 8, q2dm1 90 → 90, q2dm7 36 → 36, q2dm8 60 → 48.

### Head-to-head r2 (pre-fix, the human's roster shape)

q2dm3, 10 min, 2 bots per group, one match, pre-75 vs HEAD (v28): main/nm 15 K / 39 D / 21 env
vs 26 / 45 / 24; main/sg 25 / 48 / 29 vs 26 / 60 / 40; q3-cam/nm 10 / 33 / 23 vs 7 / 36 / 22;
q3-cam/sg 11 / 43 / 23 vs 11 / 47 / 23. Kills are within noise; about half of all deaths are
lava in both builds. Main-brain ticks with no pursue point at t=462 s: nm 3749 vs 5364,
sg 2911 vs 4656 (of ~9,240 bot-ticks each).

## Deviations

- Plan 75 is still `in-progress` (26/27, its last item is the human's band-gate decision).
  Plan 76 starts anyway because the human asked for the review and fixes; Plan 75 is not
  moved or re-statused by this plan.
- **T3: zb2 does not get an `ItemAvoid`.** The plan said every brain. zb2 commits to graph
  routes and already drops a weapon goal its stuck detector blocked (`is_blocked`); it passes
  an empty list. Its refused-pickup case (weapons-stay servers) is therefore still open.
- **T3: the pickup rule keeps its priority over "enemy in sight".** The review flagged the
  ordering; the fix filters what the rule can fire on instead of reordering, because a hurt bot
  40 u from a pack should take it before turning to fight.
