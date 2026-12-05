# Plan 76 — Fix what Plan 75 broke or exposed — Tracker

## Overview

- Status: 100% complete (6/6 tasks done). Closed 2026-12-04.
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
| 5 | T5: live head-to-head, write down | tracker, `context/pitfalls.md` | **done** | **live**, two three-way matches on q2dm3 (pre-75 / Plan 75 head / fixed, same match, 24 bots, 10 min each, map did not change). Pathless share of main-brain ticks: `sg` 28–41 % → 50–57 % → **6–7.5 %**; `nm` 38–40 % → 46–50 % → 40 % (back to its pre-75 level; pure navmesh has no lifts — follow-up); `as` 0 throughout. Kills are within match-to-match noise in every group — not claimed as an improvement. Three pitfalls entries. "Close" is deferred: the human added T6. See Evidence r3/r4. |
| 6 | T6: q2dm3 16/42 and q2dm7 8/30 unreachable spawn pairs | `world/src/{navgraph,build,deadly,mapcache}.rs`, `brain/src/{traverse,nav,ride,move_ctrl}.rs`, `world/tests/spawn_reach.rs` | **done** | `73d9e08c8` + `a1b0b11a2`. Both maps 0 unreachable pairs (all 8 stock maps 0). Two missing capabilities, neither a jump edge: hull-supported floor (q2dm3 rafters) and jump-mounted ladders (`LadderMount::Hang` q2dm3 alcove, `::Leap` q2dm3→none / q2dm7 moat, one-way, added after the drop passes). Live work found nine execution faults, all fixed with tests — see Evidence T6. Cache v31. |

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

### Head-to-head r3 and r4 (2026-12-04, q2dm3, 10 min, 2 bots per group per build, one match each)

r3's fixed build = T1+T2; r4's = T1–T4. K / D / env-deaths, then main-brain ticks with no
pursue point out of ~12,000 (2 bots × 10 Hz × 600 s).

| Group | Match | pre-75 | Plan 75 head | fixed |
|---|---|---|---|---|
| main/as | r3 | 37 / 47 / 9 — 0 | 27 / 47 / 13 — 0 | 34 / 45 / 12 — 0 |
| main/as | r4 | 40 / 57 / 19 — 0 | 44 / 50 / 22 — 0 | 37 / 52 / 19 — 0 |
| main/sg | r3 | 39 / 55 / 22 — 4976 | 38 / 72 / 31 — 6858 | 25 / 50 / 16 — **904** |
| main/sg | r4 | 38 / 46 / 19 — 3341 | 29 / 72 / 38 — 5984 | 40 / 61 / 27 — **700** |
| main/nm | r3 | 44 / 67 / 33 — 4517 | 31 / 77 / 40 — 6052 | 36 / 82 / 48 — 5174 |
| main/nm | r4 | 26 / 54 / 27 — 4752 | 23 / 78 / 36 — 5527 | 31 / 77 / 37 — 4778 |
| q3-cam/sg | r3 | 13 / 50 / 21 | 27 / 58 / 23 | 22 / 38 / 11 |
| q3-cam/sg | r4 | 21 / 57 / 31 | 14 / 59 / 28 | 19 / 52 / 26 |

What this supports: the `sg` pathless share is fixed (both matches, an order of magnitude).
`nm`'s item regression is undone in r4 (4778 vs 5527 at head, 4752 before) — r3's fixed build
did not have T3 yet. What it does not support: any claim about kills; the same build swings
by ±10 kills between r3 and r4. Lava is roughly half of all deaths in every build.
`EVT item_avoid` in r4's fixed build: 257 events (227 NoRoute, 30 NoProgress, 0 Refused) —
nm 182, sg 40, q3/sg 28, as 7. Refused never fired live; it is covered by unit tests only.

### T6 — investigation (2026-12-04)

The generator has walk/stair edges, jump-DOWN edges, ladder/train/plat rides and teleports.
It has no jump-up, no same-height gap jump, no crouch. Mover edges exist on both maps and do
not bridge the gaps. q2dm3, nearest approaches between what the ground floor reaches and
what reaches the middle tier: a 48 u ledge at (-97,55,168)→(-97,-17,216); a 135 u same-height
gap at z=232, x≈-553; the 156 u slime-pit crossing between the lift ledge (floor 192) and the
south ledge (floor 144). The top tier's ladder base (-217,-425,216) sits on a 9-node island.
q2dm7: the unreachable storey (427 nodes, floors 128/192) has no reachable node within 260 u
at a jumpable height; the walkable ramp at x≈1280 is in the reachable set and does not lead
there; no crouch-only passages on either map (scanned).

### T6 — result (2026-12-04)

Offline (fresh generate, stored edge directions): unreachable ordered spawn pairs, all eight
stock maps: 0. Pinned by `crates/world/tests/spawn_reach.rs` (q2dm3/4/5/7 == 0, the rafter and
hanging-ladder links by name, the leap edge's one-way-ness and its absence on q2dm3).

Live, `spawn-to-point` from random spawns. q2dm3 on noir.lan (the parked map); q2dm7 on a
**private localhost-only `q2ded`** built from `vendor/yquake2` in the scratchpad (the human's
server was not re-mapped):

| Map / target | First try | Final |
|---|---|---|
| q2dm3 top tier, 16 bots | 5/16 | 16/16, 16/16, 16/16 |
| q2dm3 top → ground floor, 16 bots | — | 16/16 |
| q2dm7 upper storey, 16 bots | (5-bot groups) 8/15 | 16/16, 16/16, 16/16 |
| q2dm7 upper storey → basement, 16 bots | — | 14/16 (2 fell in the basement slime — not chased) |

What the live runs found, in order (each reproduced from logs, fixed, unit-tested):
1. A 24 u riser stored as a walk edge (`walkable_stair` slices it into two 12 u steps; pmove
   steps 18): `type_riser_hops` re-types uphill walk edges a step-slide walk cannot do but a
   hop can (0.2–0.8 % of edges per map).
2. A held jump is ignored by the engine (`PMF_JUMP_HELD`): `MovementController` now releases
   it for one command on landing — applies to every brain and every jump.
3. Ride legs fell to the 1.5 s walking give-up (a ladder takes ~1.8 s, a train wait ~13 s):
   `RIDE_GIVEUP_TICKS` = 20 s, and no orbit watchdog on a ride leg. Pre-existing; also lifts.
4. Climb direction read from the bot's height: past the exit's height ⇒ "descending" ⇒ hopping
   on top of the brush. Direction now from the leg's endpoints.
5. Hang mount: jumping with sideways speed, pushing in too late, a circular spot tolerance that
   left the bot 1 u under the brush, and a forward-only walk helper that could not step back.
6. Queue under the ladder deadlocked the mount: one bot at a time (`ladder_busy`,
   `mount_spot_taken`), and the leg now STARTS at the alcove mouth so the queue forms outside.
7. Step-off 19 u below a ladder's top while still on the rungs ⇒ hover. Pre-existing.
8. A ladder's top counted as reached from 22 u below ⇒ hanging. Pre-existing.
9. Arriving beside a walk-in ladder at speed ⇒ climbing its side and wedging. Pre-existing.
   Plus: nodes on 65° banks (hull-rest on `nz < 0.7`) routed bots into q2dm7's slime.

Items 2, 3, 7, 8 and 9 change behaviour on every ladder/lift/jump on every map, not only these
two. The r5 match is the regression check for that:

**r5** (q2dm3, 10 min, 2 bots per group per build, pre-75 / Plan 75 head / fixed = T1–T6),
K / D / env — pathless main-brain ticks — completed ladder climbs:

| Group | pre-75 | Plan 75 head | fixed |
|---|---|---|---|
| main/as | 29 / 60 / 23 — 0 — 9 | 35 / 42 / 18 — 0 — 23 | 45 / 45 / 16 — 0 — 24 |
| main/sg | 30 / 56 / 26 — 3425 — 0 | 28 / 58 / 31 — 7487 — 0 | 38 / 54 / 14 — 840 — 28 |
| main/nm | 30 / 65 / 29 — 4027 — 0 | 36 / 71 / 32 — 6164 — 0 | 24 / 78 / 44 — 4914 — 0 |
| q3-cam/sg | 15 / 60 / 32 | 14 / 51 / 15 | 19 / 39 / 19 — 25 climbs |

One match: kills swing ±10 between matches of the same build, so this says "no regression
visible", not "better". `nm` is the worst group in r5 and the best in r4 — noise, and pure
navmesh has no ladder edges at all (the follow-up below).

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
