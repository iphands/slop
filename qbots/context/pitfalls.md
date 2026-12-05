# Pitfalls & Wire-Format Gotchas

Read before new work. Every bug/gotcha, **especially** multi-attempt fixes.
Template: `# Title → Problem → Fix → Source`.

---

# usercmd `msec` hardcoded → bots move at 1/3 human speed (and it masks nav bugs)

## Problem

`MovementController` hardcoded `msec = 33` (a "~30 Hz client rate" assumption).
But the bot loop runs at the **server frame cadence of 10 Hz** (one usercmd per
`svc_frame`, 100 ms apart). The Q2 server runs `PM_Move` **once per received
usercmd**, using `cmd.msec` as the physics timestep
(`pmove.c`: `pml.frametime = pm->cmd.msec * 0.001`). So sending `msec=33` for a
100 ms tick advanced physics only 33 ms — bots ran at **one-third of
`pm_maxspeed`** even though `forwardmove` was a full 320.

A real client at 60 fps sends ~6 usercmds per server tick (each `msec≈16`),
totalling ~96 ms of physics per tick. Our single `msec=33` usercmd is the bug:
the human covers 3× the ground per server tick.

This is insidious because it **masquerades as a navigation/pathing problem.**
For weeks the symptom ("bots are slow, path_efficiency is low, they get stuck")
was chased through nav-graph quality, orbit/giveup tuning, LOOKAHEAD, and
face_then_go throttling — none of which were the root cause. The slow speed also
*inflated* the apparent value of timeout/giveup constants (a bot that crawls
looks "stuck" long before a full-speed bot would).

## Fix / How to avoid

Set `msec` from the **measured server-frame delta** each tick, not a constant:
`move_ctrl.set_msec(dt)` where `dt = (serverframe_delta * 0.1).clamp(...)`.
`set_msec` does `(dt_secs * 1000).clamp(1, 250) as u8`. Call it in **both** the
scenario loop and the main bot loop, right before `build_cmd`.

Result: spawn-to-spawn 17→24/32 (53%→75%); per-frame mean_speed 95→150-250 u/s;
bots visibly match a real player's run speed.

**General lesson:** when "bots are slow / stuck", FIRST verify the physics
timestep the server actually integrates (`cmd.msec`) before touching nav/steer
constants. A wrong `msec` is a single fundamental bug that corrupts BOTH speed
AND pathing metrics simultaneously.

## Sources
- qbots: `crates/brain/src/move_ctrl.rs` (`MovementController::set_msec`)
- qbots: `crates/qbots/src/scenario.rs`, `crates/qbots/src/main.rs` (call sites)
- vendor: `yquake2/src/common/pmove.c` (`pml.frametime = cmd.msec * 0.001`)
- vendor: `yquake2/src/server/sv_user.c` (server runs pmove per usercmd)

---

# `delta_angles` rotates every usercmd view angle — aim AND movement

## Problem

An external bot that does **absolute world-space** aiming (compute a world yaw
from `origin → target`, encode it into `usercmd.angles`) will have its shots
**and** its movement consistently rotated away from the target — bots walk into
walls in the wrong direction and freeze. The symptom looks like a nav-graph or
movement-vector bug, and chasing it through nav direction / forwardmove / yaw
conventions wastes days (it took 5 debug commits here before the real cause).

Root cause: the server does **not** use `usercmd.angles[i]` directly. In pmove it
computes the player's real view angle as:

```c
// pmove.c:1255  (PM_SetAngles, the per-pmove angle resolution)
temp = pm->cmd.angles[i] + pm->s.delta_angles[i];   // i16 wraparound
pm->viewangles[i] = SHORT2ANGLE(temp);
AngleVectors(pm->viewangles, pml.forward, pml.right, pml.up);
```

`delta_angles` is seeded by the gamecode on **every spawn/respawn** and persists:

```c
// game/player/client.c:1675  (ClientRespawn / PutClientInServer)
client->ps.pmove.delta_angles[i] = ANGLE2SHORT(spawn_angles[i] - resp.cmd_angles[i]);
```

So if the bot spawns facing `spawn_angles[YAW]` (often 90°/180° from the spawn
point) and its last `cmd_angles` was 0, `delta_angles[YAW]` becomes a non-zero
constant. Every frame the server adds it to whatever yaw we send. Our desired
world yaw `Y` sent as `ANGLE2SHORT(Y)` becomes `SHORT2ANGLE(ANGLE2SHORT(Y) +
delta) = Y + spawn_yaw_offset`. Constant rotation → wrong aim **and** wrong walk
direction (because pmove builds the movement frame from `AngleVectors` of that
same offset angle).

A **human** client never hits this: it maintains `cl.viewangles` as its own
relative coordinate and turns relatively, so the constant offset cancels. The
offset only matters for a client that targets a **specific world angle** — i.e.
a math-aiming bot.

## Fix / How to avoid

When encoding a desired **world-space** angle `Y` into `usercmd.angles[axis]`,
**subtract** `delta_angles` in i16 modular space, matching `ANGLE2SHORT` and the
server's `short` wraparound:

```rust
let desired = ((yaw_deg * 65536.0 / 360.0).round() as i32).rem_euclid(65536);
let delta   = (delta_angles[axis] as i32).rem_euclid(65536);
let val     = ((desired + 65536 - delta) % 65536) as u16;  // then `as i16`
```

Feed `delta_angles` from the latest `playerstate.pmove.delta_angles` into the
movement controller **every tick** (it changes on respawn/teleport/knockback).

Verify with a round-trip test: `SHORT2ANGLE(encoded + delta)` must equal the
input world yaw (test at offsets 0/90/180°). Done in
`brain/src/move_ctrl.rs` (`MovementController::angle_short`,
`set_delta_angles`).

## Sources
- qbots: `crates/brain/src/move_ctrl.rs` (`MovementController::angle_short`,
  `set_delta_angles`, `build_cmd`)
- qbots: `crates/qbots/src/main.rs` (tick loop feeds `frame.playerstate.pmove.delta_angles`)
- vendor: `vendor/yquake2/src/common/pmove.c:1243-1270` (server angle resolution)
- vendor: `vendor/yquake2/src/common/header/shared.h:1184` (`ANGLE2SHORT`)
- vendor: `vendor/yquake2/src/game/player/client.c:1675` (delta_angles seeding)

---

# FOV-only targeting shoots and chases through walls

## Problem
`view.nearest_enemy(fov)` filtered by view cone but **not** by geometry. The bot would
select the nearest enemy, set `nav_goal = NavGoal::Entity(enemy.origin)`, and fire — even
when a solid wall separated them. Result: bot walks face-first into a wall for 8 s (the
give-up watchdog), fires into geometry, wastes ammo, and ignores reachable enemies.

## Fix
Add a BSP trace (`CollisionModel::trace` with zero-size box and `MASK_SOLID`) from eye to
enemy chest and feet (`has_los_player`). Gate BOTH the nav override (`nav_goal = Entity(...)`)
AND `should_fire` on this check. A 2-frame grace period (`SIGHT_GRACE_FRAMES=2`) keeps the
target alive after momentary occlusion (thin pillars, enemy strafing behind cover), then drops
it. The FSM transitions to Hunt with the last-known position.

## Sources
- qbots: `crates/brain/src/los.rs` (`has_los`, `has_los_player`, `eye_origin`)
- qbots: `crates/brain/src/combat.rs` (`select_target_entity`, `sight_grace_remaining`)
- qbots: `crates/qbots/src/main.rs` (nav-to-enemy LOS gate, Plan 11 T4)

---

# Two divergent stuck detectors + blind reverse caused stall grinding

## Problem
qbots had **two independent stuck detectors** that disagreed:
1. `NavigationDriver.stuck_ticks` in `nav.rs`: flagged stuck at `<16u` movement over 30 ticks
   (3 s), called `is_stuck()`.
2. `stuck_frames` counter in `bot_task` (`main.rs`): flagged stuck at `<1u` movement over 50
   ticks (5 s) — only logged a warning, never acted.

Both had wrong thresholds (Eraser uses **4u / 1s**). When `nav.is_stuck()` fired, the recovery
was a blind view-relative reverse (`mv.move_forward(-1.0)`): this backed the bot *toward
whatever wall it was facing*, then `force_replan` re-ran A* to the **same** goal on the **same**
wedged route. The bot would stall against geometry for 8 s, briefly reverse into the same wall,
and re-wedge — in an infinite loop on tight corners. There was also no lateral scan: if a gap
existed 45° to the side, the bot would never find it.

## Fix / How to avoid
Unify into a single `StuckDetector` (in `brain::recover`) with **4u deadband on a 1s cadence**
matching Eraser's `botRoamFindBestDirection` reference. Return a typed `StuckLevel { None, Mild,
Hard }` and escalate: Mild → jump (clear step/ledge); Hard → back off + `force_replan` (but
only when `!engaging`, to avoid abandoning a live duel). Add a **6-direction fan-out hull trace**
(`find_best_direction`) to pick a clear yaw when no nav node is near. Replace the view-relative
reverse with a **world-space lateral strafe** (decomposed via `move_from_world_dir` so it stays
correct even when view yaw is on an enemy). Hull traces for the fan-out use `HULL_MINS/HULL_MAXS`
matching the player bounding box, lifted by `STEPSIZE=24` to clear ground clutter. Wall-ahead
check uses a 32u forward probe to distinguish "step/ledge" (Jump) from "solid wall" (Strafe).

## Sources
- qbots: `crates/brain/src/recover.rs` (`StuckDetector`, `find_best_direction`, `Recovery`)
- qbots: `crates/brain/src/nav.rs` (removed `stuck_ticks`/`is_stuck`; `force_replan` kept)
- qbots: `crates/qbots/src/main.rs` (Plan 13 T4 steering step 6)
- vendor: `vendor/Quake2BotArchive/research/bots/eraser.md` (§3 stuck/give-up; §9 fan-out)

---

# Missing -1/+1 model-bounds margin made collision "too tight" — nodes rejected as solid

## Problem

`Bsp::parse_models` read `dmodel_t.mins/maxs` straight off the wire. yquake2's loader does
not: `collision.c:1220-1223` applies a 1-unit margin in both directions —
`out->mins[j] = LittleFloat(in->mins[j]) - 1; out->maxs[j] = LittleFloat(in->maxs[j]) + 1;`
(comment: `/* spread the mins / maxs by a pixel */`). Without it our collision model was a
pixel tighter than the real game's on every axis of every model — small enough to look like a
rounding non-issue, but it meant nav-graph waypoint sampling (which traces against this exact
boundary) intermittently classified legitimately walkable floor as `startsolid`, rejecting
nodes near model edges. Symptom: nodes missing at the "wrong" Z levels, spawn points
unreachable, and paths that looked like they should clear geometry getting blocked instead.
It read like a nav-graph or pathfinding bug and took three separate analysis passes
(`bsp_bug_analysis.md`, the original `16_bsp_parsing_fix.md` plan, and its summary doc) before
the 1-pixel margin was identified as the actual root cause — exactly the kind of multi-attempt
fix this file exists to capture, just never written down until now (commit `b72600ae2`).

## Fix / How to avoid

Apply the same `-1`/`+1` margin to `mins`/`maxs` when parsing `LUMP_MODELS`, matching
`collision.c:1220-1223` exactly (don't "round" it away as insignificant — it changes whether
boundary traces hit `startsolid`). Added `model_bounds_have_margin` test to lock this in
(`crates/world/src/bsp.rs`). When a BSP-derived geometry value disagrees with the real game by
a suspiciously small amount, check the vendor loader for an undocumented fudge-factor before
assuming it's noise — Q2's collision code has several ("spread by a pixel" here; `DIST_EPSILON`
elsewhere).

## Sources
- qbots: `crates/world/src/bsp.rs` (`parse_models`, `model_bounds_have_margin` test)
- vendor: `vendor/yquake2/src/common/collision.c:1220-1223`
- qbots: `context/plans/completed/16_bsp_parsing_fix.md`, `16_bsp_parsing_fix_summary.md`,
  `bsp_bug_analysis.md` (the three docs it took to find this)

---

# Nav graph fragmentation: grid-sampling creates disconnected components on multi-level maps

## Problem

The nav graph generated by `NavGraph::generate()` samples waypoints on a 64u grid and connects
8-neighbors if the hull trace clears and height difference ≤ STEP (24u). On multi-level maps
like q2dm1, this naturally creates **disconnected components** (6 components in q2dm1: 3495,
540, 112, 54, 43, 15 nodes). Spawns scattered across these components are **unreachable** from
each other — pathfinding returns `None`, bots get stuck at spawn, or orbit waypoints indefinitely.

Symptom: bots spawn in component 3 (43 nodes) but the farthest goal is in component 0 (3495
nodes). The bot cannot path between them, resulting in 0/8 bots reaching goals. The issue looks
like a movement bug, but it's actually a **connectivity** bug in the nav graph.

## Fix / How to avoid

**Two-part solution:**

1. **Bridge disconnected components** (`NavGraph::connect_components()`):
   - For each pair of components, find the closest node pairs
   - Add bidirectional walk edges if:
     * Horizontal distance ≤ max_bridge_dist (512u)
     * Height difference ≤ STEP (24u)
     * Hull trace is clear
   - Add up to 3 bridges per component pair for redundancy
   - Call after `generate()`, `detect_jump_edges()`, and `seed_spawns()`

2. **Select reachable goals** (`farthest_reachable_spawn()`):
   - Find which component the bot is in
   - Filter spawns to those in the same (or connected) component
   - Pick the farthest among reachable spawns
   - Fall back to nearest spawn if no reachable spawns exist

**Why this works:** Bridges create artificial walkable paths between components that are
geometrically close but not connected by the grid sampler. Reachable goal selection ensures
bots don't attempt impossible paths.

**Trade-offs:**
- Bridges may create paths that are "technically" walkable but suboptimal (bots might take
  longer routes)
- Some components are too far apart or at incompatible heights — they remain disconnected
  (this is correct; forcing bridges would create invalid paths)
- Reachable goal selection means bots may not reach the "true" farthest spawn, but they will
  reach a valid goal

**Results:** Before fix: 0/8 bots reaching goals, stuck at spawn. After fix: 2-3/8 bots reaching,
others traveling 1000-2000 units before getting stuck near goal (path quality issue, not
connectivity).

## Sources
- qbots: `crates/world/src/navgraph.rs` (`NavGraph::connect_components()`, `components()`)
- qbots: `crates/qbots/src/scenario.rs` (`farthest_reachable_spawn()`)
- qbots: `crates/qbots/src/supervisor.rs` (bridge call in nav graph setup)

---

# Diagonal hull trace clips stair risers — only 3/10 spawns reachable

## Problem

`NavGraph::generate()` Phase 3 edge-building had two bugs that together prevented
staircase connectivity on q2dm1 (only 3/10 spawn points in the largest component):

1. **Height-diff gate too tight**: `if (a[2]-b[2]).abs() > STEP { continue; }` — with
   `STEP=18.0` and `GRID_SPACING=24.0`, adjacent floor probes on 8u×8u Q2 stairs can
   differ by ~24u in Z (> STEP), so all stair edges were silently skipped.

2. **Diagonal trace clips stair risers**: Even when dz ≤ STEP, the diagonal hull trace
   from node A `(x, y, floor+24)` to node B `(x+24, y, other_floor+24)` travels through
   the stair riser (the vertical wall between treads). The hull bottom at intermediate X
   positions overlaps the riser brush → `fraction < 1.0` → edge rejected.

The same bugs existed in `seed_spawns()`, preventing spawn nodes from connecting to
staircase grid nodes at height differences just above STEP.

## Fix

Add `walkable_stair(cm, lower, upper) -> bool` — iterative step-climb trace mirroring
Q2 pmove's up→forward movement. For height diff in `(STEP, STAIR_MAX=42u]`, instead of
a diagonal trace, step up by STEP vertically at current XY, then advance horizontally by
the proportional XY fraction toward the target, repeating `ceil(dz/STEP)` times. Actual
walls and cliffs block horizontal sub-traces; stair risers don't block vertical ones.
Apply to both `generate()` Phase 3 and `seed_spawns()`. Add `STAIR_MAX` to the cache
fingerprint so stale caches auto-invalidate. After the fix, regenerate with
`cargo run --bin qbots -- generate-map-cache --map 'q2dm*' --jobs 4`.

## Sources
- qbots: `crates/world/src/navgraph.rs` (`generate()`, `seed_spawns()`, `walkable_stair()`)
- qbots: `crates/world/src/mapcache.rs` (`Fingerprint::stair_max_bits`)

---

# STAIR_MAX too small for multi-flight staircases — q2dm3 3/7 spawns reachable

## Problem

`STAIR_MAX=42` (original) then `STAIR_MAX=128` (raised in prior fix) were both
too small for q2dm3 ("The Frag Chamber"). The multi-floor column probe finds two
floor surfaces at the **same XY** that are 144u apart vertically — the bottom and
top landings of a staircase flight. In `bridge_components`, pairs with `dz > STAIR_MAX`
are skipped entirely (the check is cheap, before any trace). With `STAIR_MAX=128`,
dz=144 pairs were silently dropped, leaving comp1 and comp2 permanently disconnected
(q2dm3 showed 3/7 spawn points in the largest component — a false NAV BUG report).

Raising to 128 (from 42) fixed q2dm1/2/5/6 but still missed q2dm3's dz=144 pairs.
This required a second adjustment to 160 before q2dm3 passed.

## Fix

Set `STAIR_MAX = 160.0`. The `walkable_stair` trace is the real gatekeeper: actual
walls block horizontal sub-traces; stair-riser vertical clearance is not an issue
(the vertical portion of each step goes through open air in the staircase column).
A larger STAIR_MAX only causes **more** traces to be attempted — it never creates
false edges. To determine whether any future map has pairs beyond 160u: run
`cargo run -p qbots -- nav-debug <map>` and look for `dz=N > STAIR_MAX` lines.

## Sources
- qbots: `crates/world/src/navgraph.rs` (`STAIR_MAX`, `bridge_pass`, `walkable_stair`)
- qbots: `context/map_errors.notes.log.md` (q2dm3 session 2 analysis)

---

# BackOffThenRepath nav-override: recovery backward motion silently cancelled

## Problem

In `scenario.rs`, the recovery action match runs BEFORE the forward-nav block:

```rust
match rec_action {
    RecoveryAction::BackOffThenRepath => { mv.move_forward(-0.5); nav.force_replan(); }
    ...
}
// ⚠️ This runs AFTER the match and overwrites -0.5 with positive fwd:
if fwd > 0.0 || side.abs() > 0.0 {
    mv.move_forward(fwd * arrive);  // ← cancels the backward motion
}
```

`mv.move_forward()` is a setter (not an adder), so the last call wins. Because the
nav-forward block comes AFTER the recovery match, BackOffThenRepath never actually
moved the bot backward — the bot stayed glued to the wall, triggering BackOff again
5 seconds later in an endless loop. `main.rs` doesn't have this bug because its nav
block is BEFORE the recovery match (correct order), but scenario.rs was written with
the opposite ordering and the bug went unnoticed since symptom looks like "general
stuck" rather than "recovery not working."

## Fix / How to avoid

In scenario.rs, add a `backoff_ticks` counter. When `BackOffThenRepath` fires, set
`backoff_ticks = 8` (≈0.8 s). In the nav-forward block, gate on `!backing_off`:

```rust
let backing_off = backoff_ticks > 0;
if backing_off { backoff_ticks -= 1; mv.move_forward(-1.0); }
else if fwd > 0.0 { mv.move_forward(fwd * arrive); ... }
```

This ensures the bot sustains backward motion for ~0.8 s before resuming forward nav.
Whenever you add a recovery action that sets movement, ensure the nav-motion block
either runs BEFORE (so recovery can override it) or is gated to skip during recovery.

## Sources
- qbots: `crates/qbots/src/scenario.rs` (BackOffThenRepath match arm + nav-forward block)
- qbots: `crates/qbots/src/main.rs` (correct ordering — nav fwd set before recovery match)

---

# GOAL_GIVEUP infinite loop: giveup fires → replans same blocked path → loops

## Problem

When a bot is stuck at waypoint N for too long (GOAL_GIVEUP_TICKS), the first
implementation:
1. Cleared `current_path`, `current_waypoint`, `last_goal_node`
2. Called A* again on the next tick with the same nav graph → same path → same waypoint N → fires again in 4 seconds → infinite loop

The bot oscillated between: stuck at N → giveup → replan → same N → stuck → repeat.
Each cycle wasted 4-8 seconds (GOAL_GIVEUP_TICKS × tick_dt). With 30+ waypoints
ahead in the path, if the first one is blocked by geometry or another player, the
bot never makes progress. Symptom: bot remains stationary for the entire 60s test,
giveup fires ~8 times per minute, speed=0, endless `goal give-up: replanning` logs.

## Fix / How to avoid

On giveup, push the stuck waypoint index into a `waypoint_blacklist: VecDeque<usize>`
(max 8 entries). Then use `path_excluding()` (A* with 1e6 penalty on blacklisted
nodes) so the next plan avoids the same node. Clear the blacklist ONLY when the goal
is successfully reached (not on force_replan or giveup — those must preserve the
blacklist so alternatives accumulate). GOAL_GIVEUP_TICKS was also reduced 80→30 so
each reroute attempt costs only 3s instead of 8s.

## Sources
- qbots: `crates/brain/src/nav.rs` (`GOAL_GIVEUP_TICKS`, `waypoint_blacklist`, `plan_path`, `force_replan`)
- qbots: `crates/world/src/navgraph.rs` (`path_excluding`, `path_inner`)

---

# False walk-edge: open staircase interior passes walkable_stair

## Problem

`walkable_stair` moves UP then FORWARD in STEP-sized increments using hull traces.
In Q2, staircase volumes are hollow (open air between tread and ceiling). Two nav
nodes on DIFFERENT FLOOR LEVELS (e.g. z=792 and z=912) that happen to be adjacent
in the XY grid (64 u apart) pass `walkable_stair` because all vertical/horizontal
traces go through open staircase air — no wall is ever hit. This creates a false
bidirectional walk edge. The bot then targets the upper node, walks horizontally
toward it at the lower level, reaches the platform edge, and falls off.

Symptom: orbit-timeout fires with large dz (e.g. dz=127.9, horiz=33). Bot cycles
endlessly: navigate to false upper waypoint → fall off ledge → renavigate → repeat.

## Fix / How to avoid

Four independent guards collectively reduce false edges:

1. **seed_spawns SEED_MAX_DZ=54**: limit z-connections to ≤3×STEP=54u when seeding
   goal/weapon nodes. Cross-floor connections via seed are invalid.
2. **smooth_path MAX_SMOOTH_DZ=48**: cap apex↔candidate dz at 48u to preserve
   staircase node sequences during path smoothing.
3. **BRIDGE_HDIST=128** (was 512): adjacent grid cells are ≤64√2≈90u apart.
   128u covers single-cell staircase gaps while blocking cross-floor false bridges
   (observed hdist 146–510u). Reduced from 512 via 192; 128 leaves only 3 edges
   (dz=112, hdist=120-122, slope≈0.93 — real connections).
4. **walkable_stair floor-existence check**: at each stair step, probe downward
   STEP×2=36u. A real tread is ≤24u below the bot's origin (found at fraction≈0.67).
   A false open-air connection has its nearest floor at the lower endpoint, > 36u
   below at intermediate steps → fraction=1.0 → edge rejected. This is the most
   effective single fix: improved 32-bot 120s reach from 10→13 bots.

### Approaches that were tried but DON'T WORK:
- **Slope guard** (dz/hdist > threshold): rejects legitimate steep staircase edges,
  breaking connectivity for areas where only steep connections exist. 11→6 regression.
- **Midpoint floor probe**: works for straight edges but breaks winding staircases
  where the path midpoint XY is in open air away from actual tread geometry.
- **Cost penalty on high-dz edges**: penalty affects BOTH real paths and false ones,
  degrading working paths. The 2 reaching bots dropped to 0. Reverted.
- **GRID_SPACING=12**: 4x more nodes, 15x slower generation (492s vs 31s), no
  significant improvement (1/8 same as baseline on 8-bot test).

### Orbit-timeout discriminant (fell-off-ledge vs false-bridge):
When orbit-timeout fires with dz > LEDGE_DZ=96u, check edge_dz = |prev_z − wp_z|:
- edge_dz > LEDGE_DZ: the NAV EDGE itself goes steeply upward → FALSE BRIDGE →
  blacklist the target node and replan.
- edge_dz ≤ LEDGE_DZ: the nav edge is flat (both nodes at same z) → bot FELL OFF
  LEDGE while navigating → skip forward in the remaining path to the first node near
  the bot's current z (WP_REACH_DZ×3=72u tolerance).

## Sources
- qbots: `crates/world/src/navgraph.rs` (`walkable_stair`, `seed_spawns`, `smooth_path`, `bridge_pass`)
- qbots: `crates/brain/src/nav.rs` (orbit-timeout discriminant, ledge_blacklist)
- qbots: `crates/world/src/build.rs` (BRIDGE_HDIST)

---

# smooth_with_cm point-trace creates 600u+ platform shortcuts → ledge falls

## Problem

`smooth_path` uses a POINT TRACE (zero-size box) to test LOS between nodes. On the
z=920 platform in q2dm1, the open-air trace from one end to the other (600u+) succeeds
because the trace passes through z=920 AIR above the ledge geometry. The bot gets a
waypoint 600u away, races at 300u/s (2 seconds), overshoots the platform edge, and falls.
Symptom: bot from spawn[5] commits a smooth 605u first waypoint and falls off ledge at t=28s.

Using a HULL TRACE instead was tried: hull top at z=952 hits ceiling geometry in narrow
areas (startsolid=true), preventing ALL shortcuts on the z=920 platform → worse navigation.

## Fix / How to avoid

Cap MAX_SMOOTH_HDIST=120u in smooth_path. The cap is checked BEFORE the trace:
if hdist from apex to candidate > 120u, break. This limits shortcuts to 5 grid cells
(120u at 24u spacing), preventing 600u+ dangerous shortcuts while still allowing useful
corner-cutting within 120u. Tests that used 100u spacing needed updating to 50u spacing
(so 2 nodes fit within the 120u cap from apex; see `smooth_path_straight_run_collapses`).

## Sources
- qbots: `crates/world/src/navgraph.rs` (`smooth_path`, `MAX_SMOOTH_HDIST`)

---

# Above-waypoint orbit: bot climbs slope-roof, force-advances off platform

## Problem

On q2dm1 near node 8694 (1351,1215,920), a bot approaching from the south hits a slope
at y≈1140 that pushes it UP to z=1006 (onto the roof geometry). The bot is now ABOVE
the waypoint (dz=86u < LEDGE_DZ=96u threshold), so the old orbit code treated it as a
"normal force-advance" → advanced to next node (SE direction) → bot ran off the platform
edge. Symptom: bot from spawn[6] reaches z=920, climbs to z=1006, falls.

## Fix / How to avoid

In the orbit-timeout handler, ADD A CHECK before the dz > LEDGE_DZ branch:
if `position.z > wp_z + LEDGE_DZ` (bot is significantly ABOVE the waypoint), force
an immediate replan instead of force-advancing. The bot at z=1006 trying to reach
a node at z=920 needs a new A* path from its current elevated position, not a push
to the next waypoint in a direction that leads off the edge.

## Sources
- qbots: `crates/brain/src/nav.rs` (`orbit-timeout: bot above waypoint — replanning`)

---

# ORBIT_RADIUS=80u fires for bots navigating corners → wrong force-advance direction

## Problem

With ORBIT_RADIUS=80u, the orbit timeout fires when a bot is within 80u of a waypoint.
A bot at (1357, 1136) navigating to node 8694 at (1351, 1215) is 85u away — just
barely outside the radius. But after any position jitter, it enters the 80u zone
(horiz=79u) and orbit fires after 1.5s. The "normal" force-advance sends it to the
NEXT node in the path (SE direction) which is wrong for navigating around the corner.
High wrong_turns (50-72) and poor path efficiency indicate premature force-advances.

## Fix / How to avoid

Reduce ORBIT_RADIUS from 80u to 48u (2 grid cells). At 48u, the orbit only fires when
the bot is genuinely unable to reach a very close waypoint — not when navigating a
corner. Let StuckLevel::Hard (5 seconds of stuck) handle corner navigation via
BackOffThenRepath which does a full replan. Also reduces false orbit timeouts for
bots correctly navigating around adjacent-grid walls.

## Sources
- qbots: `crates/brain/src/nav.rs` (`ORBIT_RADIUS = 48.0`)

---

# WP_REACH_HORIZ=16u too tight: 300u/s bots overshoot, accumulate wrong_turns

## Problem

At 300u/s (30u/frame at 10Hz), a bot overshoots a 16u-radius waypoint every tick unless
it decelerates. Q2's actual pmove doesn't decelerate instantly (friction takes ~3 ticks).
The bot passes through the waypoint but doesn't register "reached" (horiz=18u > 16u),
continues forward, and the recorder logs a wrong_turn (moved AWAY from waypoint).
With dozens of waypoints per path, each overshoot accumulates wrong_turns and wastes time.

## Fix / How to avoid

Increase WP_REACH_HORIZ to 24u (one grid cell = one Q2 unit of nav resolution). At
24u radius, a bot traveling 30u/frame registers "reached" when it's within one step of
the waypoint. Setting it to 32u was tried but caused pathological skips (bot skipped
waypoints near wall edges, ended up in wrong areas). 24u is the sweet spot.

## Sources
- qbots: `crates/brain/src/nav.rs` (`WP_REACH_HORIZ = 24.0`)

---

# BackOffThenRepath waypoint blacklisting: too aggressive → valid nodes blacklisted

## Problem

Adding `force_replan_with_blacklist()` to BackOffThenRepath (blacklist current waypoint
unconditionally on every stuck recovery) worked for spawn-to-spawn (5-8/8) but gave
0/8 on spawn-to-weapon. The weapon goal has ONE efficient route through z=920 platform
nodes. With HARD_REPATH_SECS=3s and up to 20 replans in 60s, the blacklist of 8 nodes
filled with critical route waypoints. A* was forced to take absurd detours or fail.

HARD_REPATH_SECS=3s also caused 0/8 on its own (too many replans even without blacklist).

## Fix / How to avoid

Only blacklist a waypoint on BackOffThenRepath if a HULL TRACE from current position
to the waypoint confirms it's physically blocked (fraction < 0.9). Call
`blacklist_waypoint_if_blocked(pos, &cm)` before `force_replan()`. Keep
HARD_REPATH_SECS=5.0 (matching Eraser's reference). The hull trace correctly identifies
walls between bot and waypoint (not just corner-stuck bots that ARE making progress).

## Sources
- qbots: `crates/brain/src/nav.rs` (`blacklist_waypoint_if_blocked`)
- qbots: `crates/qbots/src/scenario.rs` (BackOffThenRepath handler)
- qbots: `crates/brain/src/recover.rs` (`HARD_REPATH_SECS`)

---

# Orbit/giveup boundary oscillation — bot stuck at orbit threshold

## Problem

When a bot's horizontal distance to a waypoint oscillates around the `ORBIT_RADIUS`
boundary (e.g., 47u ↔ 52u with `ORBIT_RADIUS=48u`), two timers fight each other:

- The **orbit** mechanism resets `goal_age_ticks = 0` on EVERY tick where `horiz < ORBIT_RADIUS`.
- The **giveup** mechanism needs `goal_age_ticks > GOAL_GIVEUP_TICKS` (15 continuous ticks
  of `horiz >= ORBIT_RADIUS`) to fire.

If the bot dips below 48u for even 1 tick per cycle, giveup resets. Neither giveup (need
15 continuous far-ticks) nor orbit (need 25 continuous near-ticks) fires. The bot sits stuck
at the boundary until the BackOff StuckDetector fires at 3.5s (much later).

Observed in: q2dm1, z=472 staircase area. Bot at (917,723,472) stuck 3.2s because wpd
oscillated 47↔53u. The orbit-boundary reset consumed 21s of 60s budget across multiple
waypoints in debug traces.

## Fix / How to avoid

Only reset `goal_age_ticks` when `near_wp_ticks >= ORBIT_ENTRY_MIN (3)` — i.e., the bot
has been CONTINUOUSLY inside orbit range for 3+ ticks. A brief 1-2 tick dip below
`ORBIT_RADIUS` (boundary oscillation) does not reset the giveup timer. This lets giveup fire
in ~1.5s even when the bot occasionally touches the orbit boundary.

```rust
const ORBIT_ENTRY_MIN: u32 = 3;
if horiz < ORBIT_RADIUS {
    self.near_wp_ticks += 1;
    if self.near_wp_ticks >= ORBIT_ENTRY_MIN {
        self.goal_age_ticks = 0; // sustained orbit entry: orbit owns this
    }
    ...
}
```

## Sources
- qbots: `crates/brain/src/nav.rs` (orbit watchdog, `ORBIT_ENTRY_MIN`)
- qbots: `context/map_errors.notes.log.md` (2026-06-18 Session 4 analysis)

---

# func_plat elevator deadlock — bots hold the lift up and starve the queue

## Problem

Observed live: many bots pile onto a q2dm1 elevator pad; the platform stays UP and
never returns, so everyone queued at the bottom waits forever. The moment bots
disconnect, it descends.

Ground truth in `vendor/yquake2/src/game/g_func.c`:
- A `func_plat` with no `targetname` (the q2dm1 lift) rests at the BOTTOM (`STATE_BOTTOM`).
- `plat_spawn_inside_trigger` builds a trigger that spans the WHOLE shaft.
- `Touch_Plat_Center`: if the plat is at `STATE_BOTTOM` and a player touches the trigger
  → `plat_go_up` (rides up). If the plat is at `STATE_TOP` and a player is still in the
  trigger → `nextthink = level.time + 1`, i.e. it **keeps resetting its go-down timer**.
- `plat_hit_top` would otherwise auto-descend after 3 s.

So a bot that rides up and **lingers on the pad** (in the shaft trigger) pins the plat at
the top indefinitely; bottom bots can never summon it. Our nav makes this worse:
`build.rs::add_lift` places the lift's top nav node at the plat's center-top — bots steer
straight to a node *on the pad* and dwell there, and bot-on-bot collisions stop them
stepping off.

## Fix / How to avoid

Proper handling (wait at bottom for the plat, ride, step off promptly, read plat z from
entity frames) is a real feature and unbuilt. Interim fix: `add_lift` adds the vertical
ride edge with `+ELEVATOR_PENALTY (5000u)` cost, so A* routes around the lift via any
stair/ramp whenever one exists; the edge stays finite so genuinely lift-only spawns still
resolve. This removes the lift from the common path → far fewer bots crowd it → no mass
deadlock. Also run scenarios at 24 bots (not 32) to cut pad crowding while keeping signal.
Future: model the plat state machine and add wait/ride/step-off + a "don't pile on a busy
lift; back off and re-approach" behaviour (Eraser-style).

## Sources
- qbots: `crates/world/src/build.rs` (`add_lift`, `ELEVATOR_PENALTY`)
- vendor: `yquake2/src/game/g_func.c` (`Touch_Plat_Center`, `plat_hit_top`, `SP_func_plat`)

# qport collision across processes — concurrent fleets never spawn

## Problem

Two `qbots` processes on the **same host** (e.g. `run --name navmesh --count 8` and
`run --name astar --count 8`, to battle the two nav backends) leave many bots stuck in
`state=Connecting`, never spawning — even though 64 bots from a *single* binary work fine
and the server has free slots. Not a UDP-throughput or capacity issue.

Cause: the Q2 server matches an inbound packet to a client slot by **base IP + the 16-bit
qport only** — it deliberately ignores the UDP source port so a client survives NAT
remapping (`sv_main.c:225-238`: `NET_CompareBaseAdr` compares the address *without* port,
then `cl->netchan.qport != qport` is the sole other discriminator; on a source-port
mismatch it logs `fixing up a translated port` and *reassigns* the slot's port). Both
fleets read the same `config.yaml` and assigned qports from a fixed base (`28000..`), so
`navmesh_1` and `astar_1` both claimed slot `(host-IP, 28000)`. The server flip-flopped
that one slot's port on every packet → neither connection ever stabilized.

## Fix / How to avoid

Give each process a **disjoint qport range** — the ranges, not just the bases, must not
overlap, since the fleet hands out `base + i`. `run_fleet` defaults the base to
`default_fleet_qport_base()` = `(pid & 0xFF) << 8`, which spaces processes **256 apart** by
PID low byte: two fleets launched back-to-back get consecutive PIDs whose low bytes differ
by 1 → bases 256 apart → disjoint for any sane fleet size. (A naïve `pid & 0xFFFF` base is
*wrong* here: consecutive PIDs differ by 1, so `count`>1 ranges overlap and one fleet
starves.) `run --qport-base <u16>` pins it for reproducibility. The server's
`fixing up a translated port` spam is the tell that two clients share an `(ip, qport)`.

**The same class bit again inside one process** (Plan 75 T24/F35): four independent
derivations handed out qports — the batch loop (`default_qport() + i`), the single-scenario
base, `supervisor.rs:389`, and the competition path (`:769`) — so a base change could move one
and not another, and the batch loop's `+ i as u16` overflowed in debug near 65535. Fixed by
routing all four through one `fleet_qport(base, i) = base.wrapping_add(i)` helper (two-arg so
the test is deterministic); the residual 1/256 collision across processes whose bases differ
by <256 is documented at the helper, not hidden. Rule of thumb: **one derivation site per
addressable quantity** — if two places compute "the qport for bot i", they will drift.

## Sources
- qbots: `crates/qbots/src/supervisor.rs` (`run_fleet`), `crates/qbots/src/main.rs` (`fleet_qport` — formerly `default_qport`, deleted in Plan 75 T24/F35)
- vendor: `yquake2/src/server/sv_main.c:225` (`SV_ReadPackets` qport/base-addr match)

# OOB `status` map key is `mapname`, not `map`
Map autodetection (`status.rs`, used by `spawn-to-*` / `connect` to pick the
server's current map) silently returned `map = None`, logging
`server status reply carried no map; pass --map to override`. Root cause: the
parser read the serverinfo key `map`, but a real Yamagi/q2pro server publishes the
level under `mapname` — `Cvar_FullSet("mapname", sv.name, CVAR_SERVERINFO|CVAR_NOSET)`
(`vendor/yquake2/src/server/sv_init.c:366`). The bug hid for a long time because the
unit-test fixtures were hand-built with `\map\q2dm1\` (the *wrong* key), so they
matched the bug instead of a real reply.

Avoid: when parsing a protocol field, build test fixtures from a *captured real
packet*, never from your own assumption of the format — a fixture that encodes the
same wrong assumption as the parser is a self-confirming bug. For Q2 serverinfo keys,
grep `vendor/yquake2/src` for `CVAR_SERVERINFO` to see exactly what the server
advertises. Fix kept `map` as a fallback but reads `mapname` first.

Related: missing/unreachable nav data must be FATAL, not a `warn!`+continue. The
combat `run` path (`supervisor.rs::build_map_nav`) used to log a warning and run bots
with no nav on a cache miss — bots flailed silently. Now it `std::process::exit(1)`,
matching the scenario path and the connectivity check.
## Sources
- qbots: `crates/qbots/src/status.rs` (`parse_status_body`), `crates/qbots/src/supervisor.rs` (`build_map_nav`)
- vendor: `yquake2/src/server/sv_init.c:366` (`mapname` CVAR_SERVERINFO)

# Water positions discarded → water-only routes appear unreachable (q2dm1 railgun)
Nav graph generation dropped EVERY position inside a water volume (`navgraph.rs`
`floor_waypoints_multi` skipped `point_contents & MASK_WATER`; the navmesh heightfield
did the same). On q2dm1 the railgun room (`weapon_railgun` at `240 -384 464`) is reachable
ONLY by jumping into water, swimming a submerged tunnel, and surfacing — so with water
excluded, the railgun's dry floor was an ISOLATED component and A* returned NO PATH from
every spawn. This violated the project invariant "all q2dm spawns/items are mutually
reachable": the map was fine, our world model had no representation of water.

Fix (Plan 39): sample submerged + surface swim nodes per water column, connect them with
3-D `EdgeKind::Swim` edges (no STEP/STAIR gate, cost ×2 for slow water move), and add
dry↔water entry/exit edges — the water-surface→dry-ledge EXIT edge is what fuses the
railgun room into the main component. Cap each water edge's |dz| (`WATER_VLINK`=48) so one
edge can't span a whole pool, and validate with a REDUCED hull (`±12`) — the full standing
hull is too strict for tight tunnels. Sample only `CONTENTS_WATER` (never lava/slime).
Protect swim edges from `prune_long_blocked_edges` (a walk/stair hull trace falsely flags
the 3-D vertical link). Then the brain must actually swim it (Plan 40, below).

Diagnose with `navinspect <baseq2> <map> gpath <sx sy sz> <gx gy gz>` (A*-graph path, not
the navmesh `navpath`) + `contents`/`watermap`.
## Sources
- world: `crates/world/src/navgraph.rs` (`water_waypoints_multi`, `try_swim_edge`, `generate`)
- world: `crates/world/src/mapcache.rs` (v13: swim edges + water tags serialized)
- vendor: `yquake2/src/common/pmove.c` (`PM_WaterMove`, `PM_CategorizePosition`)

# No brain set intent.up; recovery avoided water → swim edges weren't followed (Plan 40)
Even after Plan 39 put swim nodes/edges in the graph, bots couldn't traverse them: NO brain
ever set `intent.up` (only `jump` touched `upmove`, a one-shot 270 launch — useless for
sustained swimming), and stuck-recovery's `find_best_direction` actively `continue`s past any
water endpoint while the 4u/1s `StuckDetector` false-fires on slow (0.5×) water movement.

Fix: recompute waterlevel ourselves (`brain::water::water_level`, mirrors
`PM_CategorizePosition` — it's NOT on the wire) since we own the `CollisionModel`+origin; on a
swim edge / when `waterlevel>=2`, set `intent.up = clamp(dz/32,-1,1)` (sustained, NOT
`mv.jump()`) and pitch toward the 3-D target so `pml.forward` carries the vertical component.
For the climb-out onto a ledge, trigger Q2's water-jump: look up (`pitch<=-15`,
`pmove.c:414`) + forward + hold up, with a few-tick hysteresis so the bot doesn't oscillate
at the lip. SUSPEND recovery entirely while swimming. Result: q2dm1
`spawn-to-weapon railgun --navmode astar` reaches in ~11 s (46/93 frames `S`-flagged,
z 238→434 = dive→surface). Pure-navmesh modes still fail (navmesh has no water — by design).
## Sources
- brain: `crates/brain/src/water.rs`, `crates/brain/src/brains/runtester.rs` (+ `main.rs`)
- vendor: `yquake2/src/common/pmove.c:414` (`PM_CheckSpecialMovement` water-jump), `:545` (`PM_WaterMove`)

# Inline-model (func_train/func_plat) wire origin is `corner - mins`, not the stand-center
Detecting a moving platform from a bot client is subtle. A brush model entity (`*N`:
func_train/func_plat/func_door) is sent over the wire with `entity_state.origin` equal to its
**render origin**, which Q2's `train_next` sets to `path_corner.origin - model.mins`
(`g_func.c:2310`; "the targets origin specifies the min point of the train"). That is NOT the
platform's standable top-center — for q2dm3's `*3` it's near `(-32,0,8)`, hundreds of units from
the board ledge `(768,624,~40)`. So a brain that looks for "an entity near the board point" never
matches and waits forever. Fix: at nav-build time, store the platform's expected wire origin per
corner (`corner - model.mins`) in the ride edge (`RideInfo::board_ent`/`far_ent`) and match the
live PVS entity against THAT. Also note inline models are absent from the CollisionModel (only
world model 0), so you cannot trace the platform's surface — detection must be entity-based.
Second pitfall: a func_train's standable top-center is `corner.xy + size.xy/2`,
`corner.z + size.z` (min-corner rule), but that point is open air over a pit whenever the train
isn't there — anchor the bot's board/dismount to an existing solid-ground nav node near it
(`nearest_ground`), or the bot walks off the ledge into the pit while merely approaching.
## Sources
- world: `crates/world/src/build.rs` (`try_add_train`, `add_lift`, `nearest_ground`), `navgraph.rs` (`RideInfo`)
- brain: `crates/brain/src/ride.rs` (`platform_present`)
- vendor: `yquake2/src/game/g_func.c:2155-2362` (func_train / train_next / path_corner)

# func_train deck height ≠ brush bbox top: MEASURE, and don't trust EITHER assumption (q2dm3 *10)

**Problem.** Spent ~60 brain-tuning iterations failing to ride q2dm3's central `func_train *10` to
the quad. Guessed the deck height repeatedly. Two WRONG guesses, both refuted only by measuring +
asking the human who plays the map:
  1. First the nav used **corner-level** (z≈208) — which is actually CORRECT for *10 — but the
     brain's ride tracking + board/dismount were broken, so it looked wrong.
  2. Then, after measuring the brush bbox (`maxs.z=401`), wrongly concluded the deck was the bbox
     **TOP z≈410** and deleted the corner-level edge — also wrong.

**Measured truth.** (a) `QBOTS_OBSERVE_MOVERS=1 connect-one` logs live `*N` movers: they arrive
with **modelindex > 0** and resolve to their `*N` name (T4, 2026-12-05, parked q2dm3: 599 MOVER
samples; ent 146/147/155 = mi 4/5/11 = `*3`/`*4`/`*10` — three moving brush entities sampled;
the MOVER line carries no classname, so train vs plat vs door is not distinguished (*10 is the
quad train). Doors unsampled). The load-bearing evidence is the POSITIVE `mi>0` + name + origin, not the absence of
`mi=0`: pre-T1 default-decode zeroed `origin` too, and the diagnostic's `nonzero` filter drops
those entities, so a quiet log was never evidence either way. The earlier "modelindex=0 (our
delta-decode drops it)" described that pre-T1 bug — `EntityState::default` instead of spawn
baselines zeroes *every* absent field (see the `Baselines` doc in `crates/q2proto/src/frame.rs`);
fixed by T1 `e0fdaa3a0`. Movers still classify `EntityClass::Unknown` (`classify_model` has no
`*N` branch → `unwrap_or(Unknown)`, perception.rs:403), and ride matching stays POSITION-based
(`corner - mins`). (b) `*10` wire origin, measured 2026-12-05: **x=0, z=9 constant** across all
117 logged samples — z=9 constant under Y motion ⇒ a fixed model-relative (min-corner) offset
(the BSP mins were not consulted). Logged Y ping-pongs in **[217, 265]** at ±6/frame, but logged
lines are separated by **40/72-frame PVS gaps**, and at every re-entry the logged dorigin implies
an old_origin one step beyond the logged leg (271 after up-legs, 211 after down-legs — never
logged as an origin), so the logged deltas do NOT chain and the 54/63 sign split cannot be
converted to a displacement. Gap length at 6 u/frame reconstructs the reversals at ≈1 and ≈385
(cycle 40+9+72+9 ≈ 130 frames ≈ two 384-u sweeps) — **consistent with the earlier record's
"Y oscillates 0..384"** (its corner-relative parenthetical "corners t1 y−296 ↔ t2 y88" contradicted
the old note's own absolute band and is not reconciled here): [217,265] is the PVS-visible slice
of the full sweep, not a refutation of it. A path-corner dump from the BSP would settle the
endpoints and the parenthetical permanently. The earlier
record's z≈0 remains a delta this run does not explain (measured z=9 constant); it predates T1.
(c) model bbox z175..401 — but
that is a **DECK at z≈216 with TALL RAILS up to z410**, NOT a solid box. The human's route confirms:
board the deck from the **z216 spawn ledge** at the FAR corner (t1), **sit still** (Q2 trains PUSH
riders — zero input carries you; verified z holds at 216), then **jump off near the near corner onto
the quad ledge z224**. So *10's real ride edge is **board z216 → quad z224** (corner-level), and the
bbox-top z424 ledges are the WRONG anchor.

**Avoid.** (1) The standable deck is NOT derivable from the bbox alone — a func_train can be a deck
with rails (bbox top ≫ deck). `*3/*4` deck = bbox top (z9); `*10` deck = corner level (z216). Keep
the two-height search (try corner AND top, keep whichever finds adjacent ground). (2) When unsure of
a map's geometry, ASK the human who plays it — one sentence ("board at the far point, sit still, jump
off near the quad") beats 60 guesses. (3) Verify ride physics by a live zero-input capture before
tuning board/carry/dismount.
## Sources
- qbots: world/src/build.rs (try_add_train two-height search), brain/src/ride.rs, brain/src/brains/runtester.rs
- qbots: `crates/brain/src/perception.rs` (:399-403, :743-782 — `classify_model` has no `*N`
  branch) — Plan 75 T4 live confirmation (T1 `e0fdaa3a0`; tracker Evidence T4 row), 2026-12-05

# External-client bot "loses despite perfect aim": look at fire cadence, strafe period, and loadout
When tuning `main` to beat `q3`-major in the deathmatch competition (Plan 45), several
"obvious" combat fixes did NOT move the K/D, and the real levers were unintuitive. A bot with
*perfect hitscan aim and a faster reaction than the opponent* can still get farmed. Debug it by
logging OBITUARY prints (`svc_print` names the victim + killer or `None`=self/env), not by
staring at the scoreboard — the death cause is the signal.

What actually starved `main`'s damage / inflated its deaths:
1. **Fire lockouts stack.** Eraser's 0.9 s weapon-switch lockout + a 0.4 s reaction reset =
   ~1.3 s idle at the START of every engagement; the opponent (q3, 0.1 s + 0.3 s) shot first
   every time. Trim `SWITCH_LOCKOUT_SECS` (main+sentry `combat.rs` only, q3 has its own model).
2. **A long circle-strafe period is a straight line.** `STRAFE_PERIOD_SECS = 3.0 s` meant `main`
   slid predictably for 3 s — trivial to LEAD. Dropping to 0.6 s (a real juke) cut deaths 38→25.
   But randomizing the leg to [0.3,0.9]s was WORSE: legs <~0.4 s just vibrate in place (net-zero
   displacement = no dodge). Keep a fixed, ground-covering juke.
3. **Respawn-loadout death spiral.** die → respawn Blaster → lose the projectile duel → die.
   Fix with a loadout-gated posture: Blaster ⇒ evade + go grab a real gun; hitscan ⇒ stand & fight.

Avoid: (a) don't add combat JUMP-jink vs a hitscan opponent — it leads the predictable hop and
tanks your own kills. (b) Widening acquire-FOV / holding long range / full run-to-item retreat all
plateaued ~0.5 (they cut kills ~1:1 with deaths). (c) Positioning/strategy cannot close a
per-engagement combat-quality gap; if aim+reaction are already maxed, the remaining gap is
combat strength, not tactics — say so instead of grinding neutral tweaks.
## Sources
- qbots: brain/src/combat.rs (SWITCH_LOCKOUT_SECS, reaction base), brain/src/steer.rs
  (STRAFE_PERIOD_SECS), brain/src/brains/main.rs (weapon-rush kite/flee_hard), Plan 45 tracker

# Traversal extraction: movement is view-relative, so an executor must own BOTH
When extracting a shared traversal executor (Plan 46) from per-brain swim/ride/ladder copies, the
subtle trap is that `move_from_world_dir(dir, view_yaw, …)` converts a WORLD direction to view-
relative `forward`/`side` using the current view yaw. So you CANNOT let the brain keep aiming at an
enemy while the executor sets forward/side — the movement would push in the wrong world direction.
The executor must own the VIEW as well as the movement axes while a traversal is active; the brain
keeps only the fire button (the bot fires along the traversal heading). Trying to preserve combat
aim during a ride/swim silently breaks the movement direction.

Second trap: the three per-brain copies had DRIFTED — `main`'s swim was vertical-only (reused the
brain's horizontal steer) while `runtester`'s was self-contained, and `main`'s ride was stateless
while `runtester`'s had the board/carry lock. Lift the SELF-CONTAINED copy (runtester's) even if a
plan note says otherwise, and make it the regression anchor (must byte-preserve); the partial copies
then *gain* capability. Verify the anchor live BEFORE adopting it into the other brains.

Third: recovery must be gated OFF *before* it runs (it has side effects — `force_replan`,
`blacklist_waypoint`), so the executor exposes a cheap `gates()` the brain calls before recovery,
separate from `apply()` which overrides movement after. Confirm zero `R` (recovery) recorder frames
overlap `P`/`S`/`L` frames — that's the proof the gate holds.

## Sources
- qbots: brain/src/traverse.rs (TraversalExecutor), brains/{runtester,main,q3}.rs (Plan 46)

# Combat A/B on single competition runs is noise, not signal
Tuning bot combat behavior by running ONE 5-min competition and reading the K/D scoreboard is a
trap: the variance across runs dwarfs the effect you're measuring. Concrete evidence (Plan 30,
q2dm1, 3v3 main-vs-q3, q3 as an UNCHANGED control): q3's K/D came out 1.00, then 0.86, then 2.60 on
three consecutive runs of identical code. Any main-side change looked like a 0.69→0.50→0.28 "trend"
that was pure sampling noise (spawn draws, encounter luck, who-got-the-quad). We nearly reverted a
principled change based on one run.
How to avoid: never conclude a behavior helps/hurts from a single competition. Either (a) run many
samples and average (the Plan 47 acceptance harness is built for this), (b) use much longer runs /
more bots to accumulate encounters, or (c) judge changes on PRINCIPLE + deterministic unit tests and
only gate the *aggregate* behavior in a repeatable suite. Keep an unchanged control group in every
run so the variance is visible — if the control swings wildly, discard the comparison.
## Sources
- qbots: brains/main.rs (Plan 30 resource decisions), context/mode_perf.md (variance note)

# Enemy weapon is NOT inferable from modelindex2 on stock yquake2 (VWep sentinel)
Plan 28 planned to read an enemy's held weapon from the player entity's `modelindex2` (the VWep
third-person wield model, resolvable via CS_MODELS like our own `gunindex`→view-model). Live
verification (QBOTS_P28_DEBUG, 2026-07-10) killed that: EVERY player entity carries
`modelindex2 = 255` — a sentinel (CS_MODELS slot 255 is empty), not a per-weapon index. yquake2's
client resolves a player's weapon model from `ci->weaponmodel[]` (per-clientinfo, `cl_parse.c:1070`)
indexed by modelindex2, and stock gamecode does not vary it per weapon over the wire here. So the
enemy's weapon is simply not on the wire on this server.
How to avoid: don't build combat behavior that REQUIRES the enemy's weapon — gate it on
`Option<Weapon>` and fall back cleanly (Plan 28's `from_wield_model` + `PerceivedEntity.held_weapon`
are correct + unit-tested and will light up on a VWep-per-weapon server, but stay `None` here).
Positioning by YOUR OWN weapon's ideal range (known via `gunindex`) is the enemy-independent,
always-available half — build that. Fallbacks if you truly need enemy weapon: infer from observed
projectile entities (rocket/grenade models) or muzzle/fire sounds, never guess.
## Sources
- qbots: brain/src/{weapons.rs from_wield_model, perception.rs held_weapon}, qbots/src/main.rs (QBOTS_P28_DEBUG)

# func_plat elevator deadlock — CLOSED (Plan 31; history from elevator_todo.md)
The debt item `context/elevator_todo.md` is retired. The bug it tracked: Q2's `Touch_Plat_Center`
resets the plat's go-down timer EVERY tick a body is anywhere in the shaft trigger (`g_func.c`) —
so bots crowding a lift (riders dwelling on top, queuers standing at the bottom trigger) pinned it
and starved everyone. The interim hack was `ELEVATOR_PENALTY` (5000u A* cost on every lift edge,
`--lift-penalty` knob) so A* avoided lifts whenever stairs existed.
Resolution (Plan 31): the shared TraversalExecutor's vertical branch is a 3-phase machine —
**WaitClear** at a standoff OUTSIDE the trigger while the shaft is occupied or the pad is visibly
away (waiting bots no longer pin a raised plat; blind timeout ~4s because PVS can hide both
signals), **Enter** (hop on; if the pad hasn't lifted us in ~5s someone unseen is pinning it →
back off, which is exactly what lets it descend), **BackOff** (jittered 2–4s from the bot's own
standoff spot — deterministic jitter breaks two-bot yield-loop symmetry). Route continuation walks
riders off the pad at the top. The hack, its flag, and its cache-fingerprint field are deleted
(cache v20); lift edges carry honest travel cost.
Detection notes for future mover work: a func_plat's wire origin is [0,0,0] at TOP (ambiguous with
null world entities) and (0,0,-travel) at BOTTOM — only the lowered state is detectable; design
around "can't see it → wait clear, then timeout in".
## Sources
- qbots: brain/src/{ride.rs shaft_occupied/plat_at_bottom, traverse.rs LiftPhase}, world/src/build.rs add_lift

---

# MASK_SOLID floor probes see a lava bed as walkable floor

## Problem

Every "is there ground here?" check that traces down with `MASK_SOLID` only
(`segment_has_floor`, node sampling's floor probe) passes straight *through*
liquids and stops on the solid brush underneath. A shallow lava pool therefore
reads exactly like a walkable floor: the trace hits the lava **bed** within the
probe depth, `fraction < 1.0`, "floor found". On q2dm3 this let the corner-cut
guard (`pursue_target_safe`) approve straight-line shortcuts across the central
lava, and let `floor_waypoints_multi` place "dry" nodes hovering over pools
shallower than 24 u (the node's own water check samples 24 u up). Bots died in
lava constantly and it looked like a steering bug, not a contents bug.

## Fix

After any down-trace floor hit, check `point_contents(endpos + 1u above)` for
`CONTENTS_LAVA | CONTENTS_SLIME` — a deadly-covered floor is NOT support. Also
reject path samples whose own contents are lava/slime (the line passes through
the volume). Keep plain `CONTENTS_WATER` walkable — shallow water is legal.
Regression tests self-locate lava by scanning contents columns (never hard-code
coordinates; interior floors hide lava from a single top-down trace, so scan
point contents, not traces). Plan 48; cache v21.

## Sources

- qbots: `world/src/navgraph.rs` (`segment_has_floor`, `floor_waypoints_multi`, `floor_is_deadly`)
- qbots: `world/tests/lava_q2dm3.rs`

---

# Combat/dodge/recovery world-dirs bypass every nav-graph guarantee

## Problem

Path following is validated (graph edges, hull traces, floor probes) — but
combat movement is not on the path. Circle-strafe, backpedal-from-enemy, kite,
projectile dodge, and stuck-recovery side-steps all emit **enemy-relative or
arbitrary world directions** that no walkability machinery ever sees. On q2dm3
the standard death was backpedaling away from an enemy straight into the lava
while aiming at them. Separately, `main`/`q3` steered at the RAW
`pursue_target` look-ahead for months — `pursue_target_safe` existed (hull +
floor validation) but only `runtester` called it, so even path following could
cut a corner over a pool.

## Fix

One shared probe (`brain::hazard`): `dir_is_hazardous` samples 24/48 u ahead
(lifted STEPSIZE), down-probes 128 u, and flags lava/slime floors and blind
drops (walls are NOT hazards — they stop the bot). Every non-path world dir
goes through it: keep the dir, mirror the strafe/tangential component, else
stand and fight (standing beats swimming in lava). And every brain reads ONE
`pursue_target_safe` point per tick for path steering. When adding a new
movement source, ask: "did this direction come from the graph?" If not, gate it.

## Sources

- qbots: `brain/src/hazard.rs`
- qbots: `brain/src/brains/main.rs`, `brain/src/brains/q3/mod.rs` (attack_move gate), `brain/src/brains/zb2.rs`

---

# A brain's fallback branch must still aim, fire, and steer

## Problem

zb2's no-route branch (route planning failed, e.g. off-graph after a fall) did
NOTHING when an enemy was visible — no aim, no attack, no movement (a frozen
target) — and blind-ran `move_forward(1.0)` with zero steering otherwise,
grinding walls forever. Combined with its hard-stuck replan recommitting the
IDENTICAL polyline (committed routes have no waypoint blacklist), this was the
"zb2 runs into walls instead of engaging" symptom. Fallback/edge branches get
no test coverage and quietly rot: every early-return or else-arm in a brain's
tick is a full behavioral state and must handle look/fire/move like the happy
path.

## Fix

No-route: steer via recovery's `find_best_direction` free-space heading (wall,
ledge AND lava aware) and run-and-gun while relocating. Stuck-replan loop: two
consecutive `BackOffThenRepath` escalations against the same destination block
that goal node for 20 s (`goal_block`), forcing a different destination —
that's what actually breaks the loop when there is no per-waypoint blacklist.

## Sources

- qbots: `brain/src/brains/zb2.rs` (tick else-branch, `goal_block`, `hard_replans`)

---

# Jump-edge landings validated the arc, never the ground (and momentum overshoots)

## Problem

`detect_jump_edges` and `bridge_components_via_jump` validated a ledge-drop by tracing
the launch arc and the fall — never what the bot lands ON or skids ACROSS.
Two compounding holes: (1) the landing down-probe is `MASK_SOLID`-only, so a lava BED
under a channel reads as a landing floor (the nearest dry node still passes the distance
gate, and `launch_yaw` aims at the deadly probe point); (2) a bot lands with horizontal
momentum under 10 Hz control and skids 16–48 u past the landing node — a dry node beside
a lava channel is still a death trap. On q2dm3, a velocity-instrumented soak proved
EVERY lava entry was a fall (vz −240..−690) clustered on these landings — while three
plausible-sounding theories (combat strafing, walkway corner overshoot, rim knockback)
each failed to move the entry count when "fixed". Instrument before theorizing: one
`EVT` with position+velocity settled in one 3-minute soak what six blind soaks couldn't.

## Fix

`landing_strip_deadly(base, travel_dir)`: sample the 0/16/32/48 u overshoot strip at the
landing — in-lava contents OR a floor whose surface is lava/slime → reject the edge.
Applied in both jump paths (cache v23). Keep the `EVT lava_escape x= y= z= vz= hs=`
instrumentation — entry velocity classifies fall-in vs sprint-in vs knockback for free.

## Sources

- qbots: `world/src/navgraph.rs` (`landing_strip_deadly`, `detect_jump_edges`, `jump_down_link`)
- qbots: `brain/src/brains/{main.rs,zb2.rs,q3/mod.rs}` (instrumented escape EVT)

# Displacement-based stuck detectors are defeated by their own strafe recovery
The Eraser-style StuckDetector samples origin displacement per second against a small
deadband (16 u) and escalates Mild→Hard only while displacement stays under it. But its
own Mild remedy — a recovery strafe — slides a wall-pressed bot ALONG the wall at
30–100 u/s, well above the deadband, so every sample looks like "movement", stuck_secs
resets, and the Hard escalation (backoff + replan) never fires. A bot with a committed
route (zb2) then grinds the same wall indefinitely: Plan 51 soaks measured a 97.4 s
full-push stall ending in death, with the bot pinned on one waypoint the whole time.
The same blindness applies to bot-vs-bot hull blocks (player hulls aren't in the
collision model, so wall probes and free-space fans see open air).
Avoid: never measure "stuck" by raw displacement alone when the bot has a nav target —
measure PROGRESS (best distance-to-waypoint must improve by an epsilon per window;
Plan 51 uses 8 u per 2.5 s). Displacement can be gamed by sliding; progress cannot.
Related: euclidean nearest-node route starts project across thin walls, making path[0]
permanently unreachable — replans loop forever since goal-blocking only blocks
destinations. Validate the start node with a hull+floor straight-line test
(`reachable_start`, zb2.rs).
## Sources
- qbots: crates/brain/src/recover.rs (StuckDetector), crates/brain/src/brains/zb2.rs
  (RouteProgress::stalled, reachable_start), context/plans/completed/51_*

# Point-trace floor probes reject V-groove floors the player hull can stand on
`floor_waypoints_multi` found floors with a POINT trace down the column, then validated
with a stationary hull check at `point_floor + 24`. On any non-flat floor — a V-groove
drainage duct, a sloped channel bed, angled trim — the point reaches the groove seam,
deeper than the 32×32 hull can sit, so the stationary check is `startsolid` and the
column emits NO node. base64's drain duct (the ONLY exit from its GL-room spawn) sampled
zero nodes this way, and the connectivity gate blamed the spawn (45/46). A real player
stands there fine: pmove rests the hull ON the slopes, higher than the seam. The failure
is invisible in boundary-pair diagnostics — there is no near-miss edge to inspect,
because the landing surface has no nodes at all. Cross-sectioning the BSP (point-contents
x-z/y-z ASCII slices) is what exposed the un-sampled duct.
Avoid: when a stationary hull check startsolids over a point-found floor, hull-TRACE down
the column and accept the rest position if it lands within ~40 u of the flat-floor origin
(`hull_rest_z`, cache v24). Also: a `spawns not all reachable (N/M)` message names no
spawn — run `qbots nav-debug <map>` first; its spawn table prints exactly which spawn and
component. And REBUILD `target/release` tools before trusting "no fresh cache" errors —
a stale binary with an older cache VERSION rejects a perfectly good cache.
## Sources
- qbots: crates/world/src/navgraph.rs (`floor_waypoints_multi`, `hull_rest_z`)
- qbots: crates/world/src/collision.rs (`v_groove_world` test world)
- qbots: context/plans/completed/52_base64_stranded_spawn_teleporters.md

# Silent handshake rejection — a rejected bot hangs in Connecting forever
The Q2 server refuses a `connect` at `SVC_DirectConnect` (BEFORE `client_connect`, so
before any netchan) by sending a **connectionless** `print\n<reason>\n`
(`sv_conless.c` — `Server is full.`, `Bad challenge.`, `Connection refused.`, protocol/
password). The client FSM's OOB `print` arm was a no-op, so the reason was discarded and
the bot sat in `ConnState::Connecting` forever: no log, no timeout, `bot_task` never
returned, so the supervisor's reconnect/"giving up" logic never ran. Symptom: you ask for
N bots, fewer appear, no error — looks like a qbots roster cap but isn't (qbots is
uncapped; the wall is the server's `maxclients`).
Fix: classify an OOB `print` received while `state == Connecting` as a rejection
(`ConnState::Rejected` + `reject_reason`); `bot_task` returns `ConnectionRefused` on it and
`TimedOut` if it never reaches `Active` within `[fleet].connect_timeout_ms`. The fleet
supervisor treats both as non-retryable join failures: strict (default) records the reason,
fires shutdown, and the run returns `Err` → non-zero exit; `--loose-botcap` downgrades to a
per-bot warning. NOTE the live diagnosis flipped: the server was `maxclients=64` (not the
assumed 18), so making the reason VISIBLE mattered more than the exact cap. Verify the
fail-hard path live without a full server by pointing `--config` at a copy with
`connect_timeout_ms: 0` against the REAL server (its map query passes, bots time out before
Active) — strict → exit 1 with `fleet join failed`, loose → exit 0 with `dropping this bot`.
## Sources
- qbots: crates/client/src/conn.rs (`on_oob` print arm, `ConnState::Rejected`)
- qbots: crates/qbots/src/main.rs (`bot_task` reject/timeout returns)
- qbots: crates/qbots/src/supervisor.rs (`bot_supervisor_loop`, `fleet_join_result`)
- qbots: context/plans/completed/53_fail_hard_botcap.md

# High bot ping is self-inflicted send phase — not the network, not the 10 Hz rate
Our external bots showed 50–80 ms scoreboard ping while real players on the same LAN show
~15 ms. The instinct is "we run at 10 Hz, real clients run at 60 — raise the rate." Wrong
diagnosis. Q2's ping is **not** RTT: `SV_CalcPings` (`server/sv_main.c:131-164`) averages
the last 16 `frame_latency` samples, each `= recv_time_of_the_clc_move_that_acks_frame_N −
frame[N].senttime` (`server/sv_user.c:686-696`, senttime at `server/sv_entities.c:531-533`).
So it **folds in the client's own reply delay**. Our send loop only transmitted on a
free-running 100 ms timer and did nothing on frame arrival, so a freshly-arrived frame
waited ~50 ms on average (0–100 ms uniform) for the next tick — that phase, added to true
RTT, WAS the 50–80 ms.
Fix: ack on frame arrival. In the recv arm, detect a newly-decoded `svc_frame` (compare
`conn.frame.serverframe` before/after `on_recv`) and re-send the last timer-built cmd
immediately; demote the 100 ms timer to a keepalive gated on "no send in ~90 ms". Do NOT
just raise the timer rate: the server emits frames at fixed 10 Hz (`sv_main.c:343-344`), so
acking every frame is already ~10 sends/s — re-phasing, not more packets. The dedupe is
load-bearing: send on BOTH frame arrival and the timer and you double the send rate → 2× the
per-packet `msec` integrated → the bot moves at ~2× speed. Keep msec + rate constant and
movement is byte-identical; the only change is WHEN the packet leaves. Verify: `EVT
send_timing` (self-measured frame-arrival→ack phase, `client::SendTiming`) should read
ema≈0/max≈0 with `sends` climbing ~10/s (≈20/s means you double-send); scoreboard ping
should collapse to true RTT. Live q2dm1: 50–80 ms → 16 ms, phase 0.0 ms.
## Sources
- qbots: crates/qbots/src/main.rs (`bot_task` recv-arm ack + timer keepalive dedupe)
- qbots: crates/client/src/send_timing.rs (`SendTiming` phase-delay measurement)
- qbots: crates/client/src/conn.rs (`run` reference loop, same re-phasing)
- qbots: context/plans/completed/57_ack_on_frame_ping.md

# Safety fixes must land in BOTH nav builders — a private primitive guarantees divergence
Plans 48/50 taught the A* graph builder that `MASK_SOLID` floor probes see a lava bed as
walkable floor, and fixed it at node sampling, walk edges, stair treads, and jump/drop
landings. The navmesh builder (`nm`, and via dispatch `fb`/`race`/`sg`) got NONE of that:
its only liquid check was one `point_contents` at floor+24, so lava ≤24u deep was walkable
mesh and `find_drops` validated nothing — on q2dm6 that produced **273 lava suicides in a
5-minute 32-bot soak (51% of all deaths)**. The root enabler: `floor_is_deadly` and
`landing_strip_deadly` were *private to navgraph.rs*, so the heightfield author literally
could not call them. Fix shape: extract shared primitives to `world::deadly` (navgraph
re-exports keep old import paths alive), call them from BOTH builders, and share the
runtime line predicate (`pursuit::steer_line_safe`) while keeping each driver's *fallback
policy* separate (A*'s graph-node fallback is safe by construction and must stay
unvalidated; the navmesh's funnel vertex must be validated, else hold). When adding any
new world-safety probe, grep for the OTHER builder before calling it done.
## Sources
- qbots: crates/world/src/deadly.rs (the shared primitives)
- qbots: crates/world/src/navmesh/heightfield.rs (`column_floors`, `find_drops`)
- qbots: crates/brain/src/pursuit.rs (`steer_line_safe`)
- qbots: context/plans/63_navmesh_lava_safety.md (all-navmode audit table)

# Q2 self-death obituaries end with a period — exact-match parsers silently read zero
Environmental/self obituaries print as `"%s %s.\n"` (`game/player/client.c:495`) — "qb1
does a back flip into the lava**.**" — while attacker obituaries use the period-less
`"%s %s %s%s\n"` (client.c:586). An exact whole-line matcher built from the message table
(client.c:391-429, no periods in the table) matches NOTHING, and the failure mode is a
plausible-looking zero (our first q2dm6 baseline read env=0 against 533 deaths, ~half of
them lava). Always verify a wire-text parser against LIVE traffic before trusting its
counters: log the raw drained `svc_print` lines at debug (`bot_task` does this now) and
eyeball one real event of each class. Strip a trailing `.` after the name+space prefix;
keep matching the un-punctuated message table.
## Sources
- qbots: crates/brain/src/observed.rs (`classify_env_death`)
- qbots: crates/qbots/src/main.rs (`bot_task` svc_print debug log)
- qbots: vendor/yquake2/src/game/player/client.c:495 (the format string)

# Map changes: two different wire flows, and both will kill a naive fleet (Plan 64)
Yamagi has TWO map-change paths. `gamemap`/fraglimit rotation is SOFT: stufftext
"changing" then "reconnect", the netchan + client slot survive, the client answers with a
reliable `new` (CL_Reconnect_f). rcon `map X` is HARD: SV_InitGame → SV_FinalMessage
(svc_print "Server restarted" + svc_reconnect), every slot is WIPED, and the server drops
packets while the level loads — the client must redo the full getchallenge handshake AND
resend it (~2 s cadence, CL_CheckForResend parity), because the first one is swallowed.
Three traps found live with a 32-bot fleet: (1) bots rejoin in ~20 ms, so the staggered
duplicate FinalMessage copies land AFTER the new netchan is up, get accepted as a big
sequence jump, and the bot obeys a svc_disconnect meant for the DEAD connection —
abandoning a live slot; fix = bind a FRESH local port on the hard path. (2) 32
simultaneous rejoins overflow the server's ~1.4 KB per-client reliable buffer with skin
configstring multicasts ("X overflowed" kicks, bare 1-byte svc_disconnect for cs_connected
victims — the broadcast reason only reaches spawned clients); fix = per-bot 0–8 s
name-hash jitter before re-handshaking (soft path: defer the reliable "new"). (3) reset
ALL per-map state keyed on serverdata.servercount — every SV_SpawnServer bumps it, same-map
restarts included.
## Sources
- qbots: crates/client/src/conn.rs (changing/reconnect stufftext, reset_level_state, resend_connect)
- qbots: crates/qbots/src/main.rs (bot_task: fresh socket, rejoin_hold jitter, servercount reset)
- qbots: context/plans/64_map_change_survival.md

# An all-bot server never leaves intermission — and what happens when it finally does
The fraglimit/timelimit scoreboard freezes every client (pm_type=PM_FREEZE) and the level
only advances when some client presses a button ≥5 s in (game/player/client.c:2122).
Human-less servers therefore hang on the scoreboard FOREVER — bots must detect PM_FREEZE
(skip the brain; the playerstate is frozen anyway) and hold BUTTON_ATTACK|BUTTON_ANY after
~6 s. Beware the second-order effect: code paths that never ran before (EndDMLevel map
rotation) start running. Ours crashed the server on `maps/.bsp` because sv_maplist was
empty — AND the sister-project fix revealed rcon strips double quotes (SVC_RemoteCommand
re-joins argv with spaces), so `set sv_maplist "a b"` NEVER works over rcon; comma-join
instead (`set sv_maplist a,b` — EndDMLevel tokenizes on " ,\n\r").
## Sources
- qbots: crates/qbots/src/main.rs (bot_task intermission branch), crates/q2proto/src/playerstate.rs (PM_FREEZE)
- qctrl: crates/api/src/main.rs (sv_maplist watchdog, comma-join), context/plans/12_sv_maplist_resilience_tracker.md
- yquake2: game/player/client.c:2117-2129, game/g_main.c EndDMLevel

# Long-run fleet attrition: every "impossible" bot loss is a panic or a silent hang, and both are invisible
A 36-bot competition fleet shrank to 16 over an hour of 10-min map rotations (Plan 65).
Two independent mechanisms, neither of which logs a bot-level error you'd grep for:
(1) **Brain panic unwinds the supervisor.** q3/main/xon `set_map` swapped `roam_nodes`
for the new map but kept the old `roam_idx`; `roam_goal` only re-modulos every 50th tick,
so rotating big→small (q2dm1→q2dm3: len 6279, idx 8501) indexed out of bounds on the next
tick. The panic propagated through `bot_supervisor_loop` into its tokio task — bot gone
forever, fleet count −1, process fine. Run-1 arithmetic: 36 − 4 panics = 32 players. Never
`await` fallible per-bot work inline in a supervisor: spawn it as its own task and convert
`JoinError` into a retryable error. And treat any `vec[idx]` where vec and idx are set on
different events (map load vs tick) as a panic waiting for a rotation.
(2) **No watchdog once Active.** The connect deadline is gated to `state != Active`; a bot
that misses every unreliable `svc_reconnect` copy (SV_FinalMessage) on a hard change keeps
sending `clc_move` into a recycled slot the server ignores — zero bytes back, task never
exits, supervisor never retries. An Active Q2 client gets `svc_frame` at 10 Hz always
(intermission included): N seconds without one new serverframe = dead slot; return a
retryable error (`stall_timeout_ms`, default 10 s).
Verification that catches both: poll OOB `status` player-count every 30 s across ≥4
rotations and demand it match the roster; count-vs-panic arithmetic pins the cause.
## Sources
- qbots: crates/brain/src/brains/q3/mod.rs (roam_goal/set_map), main.rs, xon/mod.rs
- qbots: crates/qbots/src/supervisor.rs (bot_supervisor_loop task boundary)
- qbots: crates/qbots/src/main.rs (bot_task frame-stall watchdog)

---

# Axial plane `typ` with negative-facing normal → BSP traversal picks the wrong child

## Problem

`CM_RecursiveHullCheck` (vendor/yquake2/src/common/cmodel.c) uses the fast path
`p[plane->type] - plane->dist` when `plane->type < 3`. That fast path **assumes the
normal is the positive axis** (`[1,0,0]`, `[0,1,0]`, `[0,0,1]`). If you build a test
fixture with `normal = [-1,0,0]` but `typ = 0`, the sign of `t1`/`t2` is flipped:
both endpoints read as "behind" the plane and the trace descends into the wrong
child, never reaching the solid leaf.

In `closet_world` the -x wall slab's planes P6/P7 had `typ = 0` with `normal =
[-1,0,0]`. A horizontal trace from origin toward -x therefore walked straight
through the -x wall into the air leaf (L0) and reported `fraction = 1.0` — a
"wall doesn't exist" failure that looked like a brush/contents bug.

## Fix

In any `mk` closure that constructs `Plane` values, force `typ = 3`
(`PLANE_NON_AXIAL`) when the normal component for the given `typ` axis is negative:

```rust
let typ = if typ < 3 && normal[typ as usize] < 0.0 { 3 } else { typ };
```

This makes `CM_RecursiveHullCheck` fall through to the general `dist_to` path,
which uses the actual normal and is sign-correct.

## Sources
- qbots: crates/world/src/collision.rs (`closet_world`, `recursive_hull_check`)

---

# RecoveryAction match exhaustiveness → compile errors when adding variants

## Problem

When adding a new variant to `RecoveryAction` (e.g., `BoxedIn`), every match arm
across the brain crate must be updated. The compiler enforces exhaustiveness,
but the error surface is spread across 5 files: `recover.rs`, `brains/main.rs`,
`brains/zb2.rs`, `brains/xon/mod.rs`, `brains/runtester.rs`, and `brains/q3/mod.rs`.

## Fix

Add the new variant to the `label()` method, the `evaluate()` function, and
every match arm in all brain files. The `BoxedIn` arm in each brain's match
is a no-op (the bot has no movement to apply when fully enclosed — the
nav system must re-path or the bot is genuinely stuck).

## Sources
- qbots: crates/brain/src/recover.rs (`RecoveryAction`, `evaluate`)
- qbots: crates/brain/src/brains/{main,zb2,xon,runtester,q3}/mod.rs (match arms)
- vendor: yquake2/src/common/cmodel.c (`CM_RecursiveHullCheck`)

---

# `clc_stringcmd` opcode byte missing — "clean disconnect" is a server-side drop

## Problem

`Conn::disconnect()` sent the raw ASCII bytes `disconnect` as the netchan's unreliable
body. Every `clc_*` message must begin with its opcode byte, and `d` (0x64) is not one:
valid opcodes are 1 `nop`, 2 `move`, 3 `userinfo`, 4 `stringcmd`. The server's switch
takes the `default:` arm, prints `SV_ReadClientMessage: unknown command char` and calls
`SV_DropClient` (`sv_user.c:663-666`). So the bot never reaches `SV_Disconnect_f` — what
looked like a graceful leave was a drop with a scolding in the server log — once per bot
shutdown (the fleet's shutdown path sends the packet three times, a scenario twice), on
a server we don't own (AGENTS.md constraint #3). Map changes do NOT hit it: that path
re-handshakes with a reliable `new` on the live netchan.

Nothing caught it: `disconnect()` was the one send path with **no** unit test at all, and
its doc comment *claimed* the correct behaviour (`clc_stringcmd`, ×3), so code and
documentation disagreed and the comment won the review.

## Fix

Build the payload as `[ClcOp::Stringcmd] + b"disconnect"` with **no trailing NUL** —
vendor transmits `strlen(final)`, which excludes the terminator — and send it as three
separate transmits (three sequences), not one packet written to the socket thrice, per
`CL_Disconnect` (`cl_network.c:331-337`). Two habits prevent the class: (a) route every
send through one helper and have it reject an unknown first byte in debug builds. That is
now `Conn::transmit_payload`, the sole caller of `Netchan::transmit`, which asserts the
byte is one of the four opcodes the server's switch actually handles — **not**
`ClcOp::from_u8(b).is_some()`, because `from_u8(0)` returns `Some(ClcOp::Bad)` and
`clc_bad` has no `case` in `SV_ReadClientMessage`, so a 0 byte would satisfy that weaker
predicate and still get us dropped. The assert had to land in the same commit as the
fix: against the unfixed payload it aborts every debug build at shutdown, which would
also poison the scenario runs that are the movement benchmark. It has to be bundled; (b)
treat a `///` describing a wire format as an assertion to verify against vendor, not as
documentation.

## Sources
- qbots: crates/client/src/conn.rs (`disconnect`, `transmit_payload`, `DISCONNECT_TRANSMITS`)
- vendor: yquake2/src/server/sv_user.c (`SV_ReadClientMessage`, default arm; `clc_stringcmd`'s `cs_zombie` return)
- vendor: yquake2/src/client/cl_network.c (`CL_Disconnect`)

---

# `clc_move` sent the same usercmd 3× → packet loss replays the wrong intent

## Problem

Both send sites built `build_clc_move(serverframe, [cmd, cmd, cmd], seq)`. The triple is
NOT a redundancy check: the server replays `oldest`/`oldcmd` **only** when
`netchan.dropped > 0` and always runs `newcmd` (`sv_user.c:727-750`), so it is a
lost-packet recovery window. Filling all three slots with the current cmd means a
recovered slot re-runs the intent the server already had, and the two ticks the server
never received are gone — movement smears forward on the recovery packet, which reads in
the movement logs as an unexplained position jump and gets debugged as a nav/physics bug.

## Fix

Keep a 3-deep window `[oldest, mid, newest]` on `Conn`, shifted exactly once per
transmitted **packet** (not per `clc_move` — an ack-only packet advances
`outgoing_sequence` too, so the window must advance with it). Send
`[window[1], window[2], current]`, matching vendor's `cmds[seq-2..=seq]`
(`cl_input.c:807-819`). Vendor's ring is 256 deep only for client-side prediction, which
qbots doesn't run. Make the sole transmit path take the cmd so the invariant holds by
construction, and don't reset the window on a soft map change — the netchan and its
sequence survive that path.

Corollary (found in review of the fix): once **frames arrive**, never send a cmd-less
packet at all. The immediate reliable-ack in `on_recv` used to fire in every state; vendor
sends a header-only packet only in ca_connected (`cl_input.c:757-761`) and, once active,
acks on the next `clc_move`. A cmd-less packet consumes a sequence with no real cmd behind
it, so if the server misses it, `net_drop` counts one and the filler slot is replayed as a
genuine cmd (`sv_user.c:744`) — one tick of movement executed twice. Delaying the ack to
the next move (≤100 ms) is safe: `Netchan_NeedReliable` resends only when a LATER sequence
is acked without the toggle. The immediate ack now runs until the first frame is parsed
(`Conn::spawned`).

**Trap inside the corollary:** the first version gated on `ConnState::Active` — but that
state is entered on `svc_serverdata`, the START of the reliable configstring/baseline pull,
not on the first frame. It silenced the pull's replies for ~100 ms per step; a lone bot
survived, a 24-bot join did not: the server dropped 10 of 24 while still `cs_connected`
(bare `svc_disconnect`, no print — the `SV_DropClient` shape for an unspawned client).
`ConnState::Active` ≠ `ca_active`; "spawned" is `state == Active && frame.is_some()`.

## Sources
- qbots: crates/client/src/conn.rs (`cmd_window`, `cmd_triple`, `transmit_payload`)
- qbots: crates/q2proto/src/usercmd.rs (`parse_clc_move` — decode your own packets)
- vendor: yquake2/src/server/sv_user.c (`SV_ReadClientMessage`, clc_move arm)

---

# Memoization keyed on a counter the reset itself can reset

## Problem

Fix #5 killed two per-frame costs in the bot tick: a deep `ConfigStrings::clone()`
(~49 KB + a malloc per filled slot, every tick, per bot) and `Worldview::from_frame`
re-deriving the whole modelindex→class lookup every frame. Both want a memo, and a memo
needs an invalidation key — which is where the trap is.

Put the counter ON the cached value (`ConfigStrings.revision`) and a level change
breaks silently: both reset paths do `configstrings = ConfigStrings::default()`, which
resets content AND revision to 0. A caller holding revision 5 sees no bump, and once the
new level has taken five writes its revision is 5 again — equal to the cached one — so
the caller keeps classifying **map B's entities with map A's model table**. On a DM
rotation between two maps with an equal configstring count the false match is permanent,
not transient, and the symptom is "bots ignore items / only spot enemies via the
`modelindex == 255` sentinel", which reads as an AI bug and gets debugged for hours. A
per-`Conn` counter survives the reset, and a process-global one closes the same hole but
leaks invalidation across bots and makes tests order-dependent.

## Fix

Keep the counter beside the OWNER of the data, not the data: `Conn::cs_revision`, bumped
by the two private funnels that are the only mutators (`write_configstring`,
`reset_configstrings`). Bump **on reset too** — that is the whole point, and it is the
bit a reader skims. Make the only-writer invariant compiler-enforced: the field is
private and `configstrings()` returns `&`, so no path obtains `&mut ConfigStrings`
without going through a bump. Then pin it with a test that feeds the exact failure
(write → reset → refill the same index → assert the revision differs from the stale one);
mutation-reverting either bump must fail it. Two habits: (a) a reset that clears the
cache MUST move the key, always, even when the key lives on the thing being cleared —
prefer putting the key where the reset can't reach it; (b) a vendor citation a reviewer
hands you is still your claim once it's in a `///`. The draft of this fix justified the
cache by "`CS_ITEMS` flashes on every pickup (`g_items.c:1163`)"; checking vendor showed
that line sets the `STAT_PICKUP_STRING` *stat*, and `CS_ITEMS` configstrings are written
once by `SetItemNames` at worldspawn. The real mid-match churn is `CS_PLAYERSKINS`
(`client.c:1870`, every spawn/respawn) and `CS_LIGHTS` (`g_misc.c:761`) — all outside the
model range, so the range-scoped `model_revision` is justified, just not for the reason
written down.

## Sources
- qbots: crates/client/src/conn.rs (`cs_revision`, `model_revision`, `reset_configstrings`)
- qbots: crates/brain/src/perception.rs (`ModelTable`, `from_frame_with_models`)
- vendor: yquake2/src/server/sv_init.c (`SV_SpawnServer`, the only model-range writer)
- vendor: yquake2/src/game/player/client.c (`ClientUserinfoChanged` → `CS_PLAYERSKINS`)

---

# A benchmark that prints a confident false number

## Problem

`spawn-to-spawn` reported `0/24 bots reached the goal`, exit 2 — a movement failure —
when the truth was that the server sat in PM_FREEZE intermission and every bot was
frozen solid for its entire 30 s window (`distance=0 mean_speed=0 bumps=0`, `flags=A`
on all 297 samples). A later run returned `13/24` and I nearly A/B'd that as a
regression signal; the server actually had `timelimit 600` and rotated the map
mid-run, which drops the client out of `Active` (server broadcasts `reconnect`,
`sv_init.c:654`, after bumping `svs.spawncount`, `:264`). The harness's Active guard
then silently sent `Usercmd::default()` until the cap: the recorder stopped sampling,
the goal coordinates belonged to a map that no longer existed, and the run reported
"failed to move". Any outcome the benchmark cannot distinguish — never-Active, frozen,
kicked, level-gone, genuinely-stuck — collapses into one exit code and becomes a lie.
The killer detail: a contaminated `0/N` is indistinguishable from a Plan 11–14
regression, so the benchmark actively manufactures bug reports against correct code.

## Fix

Give void measurements their own verdict, exit code, and denominator. `ScenarioVerdict
= Reached | Failed | Deferred(LevelChange | Intermission{t}) | SetupError`, with
`exit=3` meaning "every run deferred: nothing was learned" (never reuse 2, or CI can't
tell broken from unmeasurable). Detect in-loop, cheaply: capture `serverdata.servercount`
at first-Active and void on ANY deviation (`Option` — the level-change path nulls it
before the fresh `svc_serverdata` lands; never order-compare, `svs.spawncount` is
`randk()`-seeded per process, `sv_init.c:495`); void on ANY `PM_FREEZE` frame (a scenario
bot's only freeze source is intermission — death is `PM_DEAD` and respawn restores
`PM_NORMAL`, and unlike the fleet it never presses a button to exit, `client.c:2122`);
void on a post-Active disconnect. Contamination is STICKY and must break before the
reach-settle check, which sits outside the Active guard — otherwise a bot dropped from
the level near its goal gets credited `reached` 0.5 s later. Two verdicts must never be
folded together: a completed `reached` outranks later contamination (the loop breaks on
reach, so the settle was won on live data), and zero-frames stays `SetupError`, never
`Deferred` — that path may be OUR broken client, and blaming the server buries real bugs.
Print the reason in the log FILENAME and a `# RESULT` line, not just the terminal: days
later someone greps archived SUMMARY lines with no terminal, and `reached=0` alone would
permanently poison the archive. General rule: a harness must return "I could not measure"
as a first-class answer.

## Sources
- qbots: crates/qbots/src/scenario.rs (`DeferredReason`, `BatchTally`, contamination poll)
- qbots: crates/brain/src/recorder.rs (`dump` with `# RESULT` line)
- vendor: yquake2/src/server/sv_init.c (`SV_SpawnServer` spawncount++ / broadcast reconnect)
- vendor: yquake2/src/game/player/client.c + hud.c (`PM_FREEZE` sources, intermission teleport)

### Recognising a voided run from the numbers alone

For **pre-verdict archives** (logs with no `# RESULT` line), or when a verdict tag itself
looks wrong. Discriminate on **elapsed-to-cap + zero-vs-nonzero**, never magnitude:

| shape | elapsed | distance | flags |
|---|---|---|---|
| genuine `failed` | at cap | > 0 | mixed `B`/`W`/`H`/`P` |
| frozen intermission | at cap | 0 | all `A` |
| dropped mid-run (rotation / kick / interrupt) | **below cap** | > 0 | mixed |

The third row's elapsed is low *because* `RunSummary::summary()` takes `elapsed` from the
**last sampled frame**, and sampling stops when the run leaves `Active` — so the clock
stops where the level did. Row-count and elapsed are one observation, not two, which is
also why this shape is **not** uniquely a rotation: in this repo's archive 38 pre-verdict
runs are early-with-distance>0-and-`reached=0`, spanning every early-abort cause. Use the
tag when you have one. The frozen row is exact and self-contained: all 28 such pre-verdict
runs are at cap, `distance=0`, flags all `A`, 295–297 rows.

Magnitude is not a signal: the genuine failures of the 2026-09-12 batch spanned bumps
5..53 and distance 1336..5491, so any "bumps in the tens" threshold misclassifies the
bump=5 sample that is unambiguously real locomotion. `distance` is cumulative
*travelled path*, not distance-to-goal — non-zero proves the bot moved, never that it
closed. Verdict-era runs void **at onset** and break on the detecting tick, so their
`elapsed` is early even for a freeze — for those trust `# RESULT … frozen_from_t=` over
this table. Pre-verdict runs idled or stalled to the cap only because nothing detected
them, which is exactly why the table works on them and not on new logs.

Trap that survives verdicts: exit 2 covers ANY failed run — 19 deferred + 2 real
failures still exits 2. Read the aggregate's deferred breakdown before believing one;
exit 3 fires only when nothing at all measured.

Third shape inside `failed`, a different bug: a run flagged `P` (riding a mover) whose
origin stops advancing while its frame counter climbs is a ride that failed to complete
(Plan 43), not a wall-bump and not a link stall — verified: origin `1756 1029 1048` and
velocity `0 0 0` on 185 of 298 rows, from t=11.5 s (frame 36937) to the cap (37118). It
stays `failed`; tagging it `deferred` would hide our bug behind the server's excuse, the
inversion `SetupError` exists to prevent. A frozen *frame counter* is the link-stall
shape; a climbing one with a frozen origin is us.

### Known gap left open (found in review, NOT fixed here)

Every detector above keys on *level identity*; none keys on *frame freshness*. `run_scenario`
re-reads `conn.frame`, which is only overwritten on a successful decode — so if frames stop
arriving while the state stays `Active` and `servercount` is unchanged (lossy link, `rate`
overflow, parser desync) the tick closure re-decides the SAME stale playerstate every tick,
and a stale origin already inside `GOAL_TOL` still wins the settle test: a **false
`Reached`**, which is worse than the false `0/N` this entry is about because it silences a
real regression. Guard: track `last_new_frame_at: Instant` beside `last_serverframe` and
void after >1 s of an unchanged `serverframe`. Also untested by construction: the loop-side
poll and the freeze/settle step are only verifiable against a live server — extracting them
into pure functions (`contamination_tick`, `observe_frame`) makes ~30 lines of table-driven
tests possible without one.

Second sharp edge, deferred with it: exit 3 only protects the **all**-deferred batch. Five
`Server is full.` bounces (a drop after `Active`, tagged `level-change`) alongside 19 real
deferrals exit **2**, which a CI reader reads as a movement regression when the real fault
is slot starvation. The kick reason IS drained and logged at the disconnect site, just not
fed into the tag — classifying reason-text (`full|kick|banned|maxclients`) as `SetupError`
would move those batches from exit 2 to exit `FAILURE`, which is the honest diagnosis.
Until then: read the deferred breakdown on the aggregate line before believing an exit 2.

Third deferral, a triage aid rather than a bug: `SUMMARY` has no goal-distance token, so
"failed at 1336 travelled" cannot be told apart from "stalled 1336 short of goal" without
recomputing per-frame origins against the header `goal=`. The recorder already computes
`dist3(origin, goal)` for its own reach test and discards it; carrying `goal_dist_min` /
`goal_dist_final` into `RunSummary` (hoodie's proposal, endorsed by both reviewers) is
~10 lines and splits ride-stall from dead-end from throttle at a glance. Deferred to keep
the verdict commit single-purpose.

## Sources
- qbots: crates/qbots/src/scenario.rs (`run_scenario` frame re-read, `decide_verdict`)
- qbots: crates/client/src/conn.rs (frame overwritten only on successful decode)

---

# A player's wire `old_origin` always equals its `origin` — velocity is not on the wire

## Problem

a471a2450 derived every entity's velocity as `(origin - old_origin) / velocity_dt()`, on
the reasoning that `old_origin` is the origin as of the delta source frame. That is true
for entities the client fills in itself (`cl_parse.c:159`: `to->old_origin = from->origin`),
but NOT for players: `SV_EmitPacketEntities` writes players as "newentities" on every delta
(`sv_entities.c:99-102`, comment: "players are always 'newentities'"), which forces
`U_OLDORIGIN` (`movemsg.c:348`), so the wire carries the game's own `s.old_origin`. And
`G_RunFrame` sets that equal to `s.origin` (`g_main.c:453`) — after the client's move for
the frame has already run, because `SV_Frame` orders `SV_ReadPackets` (`ClientThink` moves
the player) → `SV_RunGameFrame` (stamp) → `SV_SendClientMessages` (`sv_main.c:411/448/451`).
Net: every player packet says `old_origin == origin`. Projectile velocity (dodge) was real;
enemy-player velocity (lead) was zero, exactly as before the "fix". The regression test
passed because its fixture gave a player a differing `old_origin` — a packet the server
cannot produce.

## Fix

Measure player motion across frames in a per-bot store (`MotionTracker`: entity → last
origin + serverframe + derived velocity), threaded through the bot loop like `ModelTable`,
cleared on level change. Gap ≤ 5 frames, else `None` (out of PVS: the chord is not motion);
same serverframe re-observed → the same answer (ticks and frames are not phase-locked);
the teleport cap applies after. Non-players stay on the wire path. Habit: a test fixture
for a wire format must be a packet the server can emit — when a field is "always sent"
for some entity class, ask what VALUE is sent, not just that the bits are there.

## Sources
- qbots: crates/brain/src/perception.rs (`MotionTracker`, `Worldview::from_frame_cached`)
- qbots: commit `cc7bf5663` (2026-09-12) — combat perception's first real enemy velocity;
  verified live with `QBOTS_VEL_DEBUG`, 101/101 samples wire-zero vs. tracker ~300 u/s
- vendor: yquake2/src/server/sv_entities.c (`SV_EmitPacketEntities`, newentity for players)
- vendor: yquake2/src/game/g_main.c (`G_RunFrame`, `old_origin = origin`)
- vendor: yquake2/src/server/sv_main.c (`SV_Frame`: read → run → send)

---

# Corpses wear `modelindex == 255` — the player sentinel is not a player test

## Problem

Perception classified every entity with `modelindex == 255` (the "use the CS_PLAYERSKINS
skin" sentinel) as `EnemyPlayer`. Corpses carry it too: `CopyToBodyQue` (`client.c:1352`)
copies the dead player's whole `entity_state_t` into a body-queue entity — allocated right
after the client slots, `maxclients + 1 ..= maxclients + 8` (`InitBodyQue`, `client.c:1305`)
— where it lies, still, until the slot is reused. Live on a 64-slot server: entities 66, 70
and 71 read as enemies, the `MotionTracker` dutifully measured them at 0 u/s, and a bot
stood 85 u from one shooting it for five seconds ("shooting at player target=66"). Nothing
in the wire delta distinguishes them; the entity NUMBER does.

## Fix

A player entity is `1..=maxclients`, and the server states `maxclients` in `CS_MAXCLIENTS`
(configstring 30, `shared.h:1200`). Sentinel above that bound ⇒ not a player (`Unknown` for
now; a `Corpse` class is the follow-up if the heatmap wants death sites). A table with no
`CS_MAXCLIENTS` stays unbounded so bare-table tests keep working. General rule: a rendering
hint is not an identity — when the wire gives you an index range that IS the identity, gate
on the range.

## Sources
- qbots: crates/brain/src/perception.rs (`assemble`, `CS_MAXCLIENTS`)
- vendor: yquake2/src/game/player/client.c (`InitBodyQue`, `CopyToBodyQue`)

---

# Biasing one q3 posture input without the other loops `run_fsm` into a non-firing Chase

## Problem

q3's posture inputs are mutually exclusive by construction: `wants_to_retreat` is
`bot_aggression < retreat_threshold`, `wants_to_chase` is `>` the same value (`q3char.rs:380`,
`:385`). `Q3Brain::run_fsm` loops **within one tick** until no transition fires. Any external
bias that forces `wants_retreat = true` but leaves `wants_chase` at its heuristic value creates a
state q3 has never seen. With the enemy visible: Fight → Retreat (`wants_retreat`) → Chase
(`wants_chase`) → Fight (visible) → … until `MAX_NODESWITCHES = 50` trips, warns, and stops in
**Chase** (50 mod 3). Chase path-follows `battle_goal` and never calls `combat_drive`, so a bot
told to *disengage* runs at the enemy without firing, every tick. Plan 72's first-draft merge did
exactly this; reproduced 2026-11-06 by mutation (release build: node `"chase"`, expected
`"retreat"`).

## Fix

Bias both inputs together: a disengage sets `wants_retreat = true` **and** `wants_chase = false`,
and guard the invariant with `debug_assert!(!(wants_retreat && wants_chase))`. General rule: when a
state machine iterates to a fixed point inside one tick, any new input combination needs its own
transition check — feeding it a combination its authors made impossible can oscillate rather
than settle.

## Sources
- qbots: crates/brain/src/brains/q3/mod.rs (`run_fsm`, the posture merge in `tick`)
- qbots: crates/brain/src/brains/q3/policy.rs (`Posture::disengage`)
- qbots: context/plans/completed/72_jev_decision_brain.md (T6; test `disengage_on_a_chase_state_retreats_instead_of_looping_into_chase`)

---

# Decision-model integration (Plan 72/73 `jev`): eleven traps, one entry

## Problem

Wiring a hosted decision model into a 10 Hz bot loop has a family of traps that each looked
harmless on paper:
1. **Per-brain ids restart on reconnect.** `build_brain` runs once per *session*, so a ticket or
   generation counter owned by the brain restarts at 0 and an old answer matches a new ask.
2. **Two clocks.** The brain's time is `Σ dt` from server frames (reproducible tests); deadlines,
   TTLs and buckets need `Instant`. Mixing them makes tests flaky or deadlines lie.
3. **Determinism ⇒ herding.** Identical states get byte-identical answers — N similar bots make
   the same decision at once. There is no sampling to break it.
4. **Flat answers are a property of the question.** 24 meaningless options → top p 0.051; the
   fix is fewer, self-describing options, not a different model.
5. **Permit waits age the snapshot.** A request that waits on a semaphore before its deadline
   starts gets a valid, on-time answer about a dead world.
6. **A hostname that resolves on the dev box is not a contract.** `cosmo.lan` was an
   `/etc/hosts` loopback line; `.lan` is not mDNS (`.local` is).
7. **Symmetric jitter breaks the *provable* budget** (the floor drops to base × 0.7) even though
   the mean is unchanged — use one-sided `× [1, 1.3]`.
8. **`n_eff ≤ 1.5` demands p1 ≥ 0.86 for every n ≤ 3 question** — it rejected an obviously-right
   0.80 binary answer. Gate on the margin p1 − p2.
9. **A parity test that compares a refactor with its own delegate proves nothing**
   (`new()` → `new_with_policy(NullPolicy)`): record a golden from the *pre-refactor* code first.
10. **`serde_json` without `preserve_order` sorts object keys** — serialising the request through
    a `Map` silently reorders the offered options, which changes a deterministic model's answer.
11. **The live state mix is not the test corpus's mix.** A balanced corpus said the posture
    question was 100 % accurate; live, bots respawn with a blaster, "weak weapon, enemies close"
    dominates, and the model said `disengage` 64/69 times.

## Fix

Hub-owned `AtomicU64` tickets/generation (1); deadlines on `tokio::time::Instant` in the hub,
brain time for brain lifetimes (2); per-bot input differences + capped, code-side assignment (3);
≤ 3 labelled moves with a no-op option (4); a pull-model worker pool that checks age at pick time
(5); record the resolver path, refuse to start on failure (6); one-sided jitter (7); margin gate
calibrated on a holdout (8); commit the golden before the seam (9); write the JSON body by hand
in declared order (10); measure the live distribution (decision journal) before trusting corpus
accuracy (11). And always chain `gate && commit` — Plan 73 T5 committed "gate green" over a
failed clippy run because the two were not chained.

## Sources
- qbots: crates/qbots/src/jev/{hub,render,wire,net}.rs, crates/brain/src/jev/{gate,source,state}.rs
- qbots: crates/brain/src/brains/q3/{mod,policy}.rs (golden `testdata/parity_200.txt`)
- qbots: context/plans/completed/72_jev_decision_brain*.md, context/plans/completed/73_jev_lab_and_arena*.md, context/distilled/jev_lab.md

# `EntityClass::ItemWeapon` is mostly ammo — a "weapon pad" needs `MapItem::weapon`

## Problem

`classify_item_classname` puts `weapon_*` **and** `ammo_*` spawns in one class,
`EntityClass::ItemWeapon` (`perception.rs:744`). On q2dm1 that class holds 11 weapon pads and
**35** ammo pads (q2dm3: 8 / 19). Code that sends a blaster-holding bot to "the nearest
`ItemWeapon`" sends it to an ammo box three times out of four — and ammo for a weapon it does
not own is worthless. Two related traps: past the blaster, yquake2 DM does **not** auto-switch
on pickup (`weapon.c:325-330`: only the first copy, only from the blaster), so the *held* weapon
lags the *owned* one until combat sends `use <name>`; and with `DF_WEAPONS_STAY` off (the arena
server runs `dmflags 17424`) a taken weapon pad is empty for 30 s.

## Fix

Use `MapItem::weapon: Option<Weapon>` (Plan 74 T2, from `Weapon::from_classname`): `Some` only
for a `weapon_*` pad. Compare pads by `Weapon::power_tier` against the held weapon, track empty
pads with `ItemMemory`, and treat "held" as a lower bound on what the bot owns.

## Sources
- qbots: crates/brain/src/{items.rs,weapons.rs,brains/core.rs}, crates/brain/tests/map_items_q2dm1.rs
- qbots: context/plans/completed/74_jev_pickup_objective_tracker.md (T1 Evidence)

# An external client's weapon model must follow the view model, never its own requests

## Problem

`use <name>` for a weapon the bot does not own is a **silent server no-op**. q3's combat set
`held_weapon = desired` the moment it requested a switch (Plan 38 baseline), so after one
ignored `use Railgun` it aimed as if holding a hitscan railgun while firing the blaster, and —
believing it already held the best gun — never asked for the rocket launcher it actually
picked up. The parity golden even showed it requesting a railgun it already held. Every
q3-based brain was affected; it surfaced only when Plan 74 measured "time to a strong weapon".

## Fix

Take the held weapon from the view model (`SelfState::held_weapon`) every tick; request switches
through `weapons::Arsenal`, which marks a request not granted within 0.5 s as refused for 8 s
and retries later (a pickup may have happened); reset on death. Kills more than doubled in an
interleaved A/B (Plan 74 X1).

## Sources
- qbots: crates/brain/src/weapons.rs (`Arsenal`), crates/brain/src/brains/q3/mod.rs (`combat_drive`)

# Classify pickups by the models the server really sends (Q2 health is `items/healing/*`)

## Problem

`classify_model` called a model health only if its path contained "health" — but every Q2
health pickup is `models/items/healing/{stimpack,medium,large}` or `models/items/mega_h`, and
powerups are `items/invulner`, `items/enviro`, `items/adrenal`, `items/band`, … — so no brain ever
saw a live health item or most powerups. Nothing failed loudly; bots just never detoured for health.

## Fix

Match the real world-model paths (vendor `g_items.c:2171-2685`) and pin them in a test. When
classifying wire data, test against the vendor's literal strings, not a guessed keyword.

## Sources
- qbots: crates/brain/src/perception.rs (`classify_model`)

# Arena rounds are too noisy to judge a 25 % effect — interleave on/off segments

## Problem

Identical 3 × 10-min q2dm3 rounds gave 127, 112, 85 and 127 lava deaths (±30 %), and a server
that rotates maps silently turns a comparison into a different measurement (Plan 74 B2 ran
entirely on q2dm3 after B1 on q2dm1). Two "improvements" read off round-to-round deltas were
noise in one direction or the other.

## Fix

Park the map (`timelimit 0`) for comparisons, log the map on every journal line, compare arms
**within** a round, and settle keep/drop decisions with an interleaved A/B: an env switch
(`QBOTS_NO_RIM_COST`, `QBOTS_NO_PATROL`) and alternating 5-min on/off segments in one session.

## Sources
- qbots: context/plans/completed/74_jev_pickup_objective_tracker.md (Rounds X1–X3, B2, B6)

# "T8 is blocked — the maps don't exist": a test fixture string mistaken for configuration

## Problem

Plan 75 T8 (regenerate the eight q2dm map caches) read as blocked, twice, and was reported to the
human as blocked twice. The stated reason — `/srv/q2/baseq2` does not exist from this environment —
came from **grep'ing for the string `baseq2` and quoting the first hit**. That hit was a YAML string
literal inside a `#[test]` in `crates/qbots/src/config.rs`; it is fixture data, not configuration.
The real `config.yaml` points `paths.baseq2` at `vendor/baseq2`, a directory that exists and holds
338 BSPs. A second, smaller version of the same error followed: having concluded the stock q2dm
maps were missing, I hand-parsed the PAK format to extract all eight out of `pak1.pak` — work that
was **entirely unnecessary**, because the loader already searches archives.

Two traps inside that. (1) The Q2 PAK directory sits at the **end** of the file: the int32 at offset 4
is the *directory offset*, not an entry count, and the magic is `PACK`, not Quake 1's `PAKK`. Reading
it as a count yields a number close to the file size and no entries. (2) The six `q2dm*.bsp` files in
the 3zb2 archive extraction under `vendor/` are **corrupt** — magic `-\0\0\0`, not `IBSP` — so a
"some maps are available" inventory taken from there is worse than none.

## Fix

Before citing a path or value as a fact about the environment, confirm it came from **configuration**
and not from a test: find the string's *definition*, not its first occurrence. Here, `config.yaml`
(the live config) versus `config.rs`'s test literal.

And before building an expensive workaround, check whether the thing it works around is already
handled. `enumerate_maps` merges loose `maps/*.bsp` with `pak.names()` over `pak0..pak9`, and
`Bsp::load` searches `pak0..pak9` for `maps/<map>.bsp` — so **loose BSPs are never required**. The
stock deathmatch maps live in `pak1.pak` (the expansion pak, not `pak0`). Dropping a Quake II
install's `baseq2/pak*.pak` into `paths.baseq2` is the whole setup. Verified by removing every loose
`q2dm*.bsp` and regenerating from paks alone: still 8/8 ok. `config.example.yaml` already said
"loose files *and* inside pak0..pak9 archives"; the operator-facing version now also sits in the
`justfile` next to `mapcache`, because that is adjacent to the "no maps matched the glob pattern"
error a misconfigured `baseq2` actually produces.

## Sources
- qbots: crates/qbots/src/config.rs (test fixture), config.yaml, crates/world/src/bsp.rs (`Bsp::load`), crates/qbots/src/main.rs (`enumerate_maps`)
- qbots: context/plans/75_reviewed_bugfixes_tracker.md (T8 Deviations, 2026-12-04)

# A hand-rolled duplicate of a shared loop silently lost a heuristic term
`NavGraph::path_excluding_edges` duplicated the ~50-line A\* loop from `path_inner` instead of routing
through it, and its copy omitted the z-penalty `vpen = (goal_z - nb_z).max(0.0) * 3.0`. Every other entry
point — `path`, `path_weighted`, `path_excluding` — went through `path_inner` and had it. The copy's own
empty-blacklist early return called `path()`, which HAS the penalty, so the discontinuity was invisible
from any single call site: an **empty** blacklist and a **one-element** blacklist were routed by two
different heuristics, and adding the first blacklisted item could flip the answer. `vpen`'s comment says
it prevents "catastrophic down-then-up detours that cost 30-40 s of extra travel" — and the
fell-off-ledge reroute is characteristically *downhill*, exactly where it matters most. Nothing in the
workspace tested `path_excluding_edges`, which is why it survived. A sibling trap: `flood_costs_weighted`
is a third loop that honours neither blacklists nor `vpen`, so the xonnav rating session marks routes
ignoring both — do not assume the `path*` family and the flood family behave alike.

Avoidance: **one loop, and a new penalty is a closure, not a fork.** `path_inner` now takes
`add_node(cur)` and `add_edge(cur, nb)`; every `path*` entry point is a thin wrapper, and the contract is
written on the *loop*, because the next person who needs a new penalty will look at the loop and fork it
rather than at the entry points. Deleting a duplicate's early return matters too — here that early return
*was* the mechanism of the discontinuity. Two testing lessons from the same task, both found by mutation
and neither by reading: a **decoy node** is needed to make a blacklist non-empty without changing the
route, otherwise a reroute and a heuristic change are indistinguishable; and two assertions were vacuous —
ignoring `node_bl` entirely passed the whole suite, and refreshing the FRONT edge of a capped LRU list is
indistinguishable from appending a duplicate and popping the front, so the test must refresh a MIDDLE edge.

## Sources
- qbots: crates/world/src/navgraph.rs (`path_inner`, `path_excluding_edges`, `path_weighted_excluding_edges`)
- qbots: crates/brain/src/nav.rs (`plan_path`, `blacklist_edge`)
- qbots: context/plans/75_reviewed_bugfixes.md (T15 + follow-ups T15-a…T15-f), commits `a32678e87`, `7dcbe77a3`

# `half_space` collision fixtures: the normal's sign is ignored, and startsolid never sets fraction
`CollisionModel::half_space(normal, dist)` looks like it orients the solid side by `normal`, but for an
axis-aligned plane (`typ < 3`) the trace fast path (`recursive_hull_check`) keys purely on
`p[axis] - plane.dist` and **ignores the normal's sign**: `half_space([-1,0,0], -35)` and
`half_space([1,0,0], -35)` give the same solid region, `x < dist` (hull-adjusted — the solid LEAF is
`x < dist−16`, empty is `x >= dist+16`). The normal only resurfaces in `clip_box_to_brush`, which pushes
the plane out by `mins`/`maxs`. The trap: a test that wants "solid beyond x=35" and writes
`half_space([-1,0,0], -35)` gets solid at `x < −35` instead — both endpoints land on the EMPTY side, the
fast path routes the whole sweep to the empty leaf, and the trace silently reports no hit
(`fraction=1.0`). To actually block a bot→node trace the fast path must reach the SOLID leaf, which
needs the **node on the solid side** (`node.x < dist−16`) and the **bot on the empty side**
(`bot.x > dist+16`), forcing `bot.x > node.x` (the bot traces in −x) inside the orbit window. Second
gotcha: `clip_box_to_brush` **returns without setting `fraction`** when the start is inside solid
(`!startout`), so a `startsolid` trace keeps `fraction=1.0`; a guard like `!t.startsolid && t.fraction
< 0.9` is therefore **redundant in any single-brush model** and only meaningful for a real multi-brush
BSP. Don't try to test such a guard with a `half_space` fixture — you will chase a mutation that cannot
manifest (Plan 75 T16 mutation M2 slipped for exactly this reason).

## Sources
- qbots: crates/world/src/collision.rs (`half_space`, `recursive_hull_check`, `clip_box_to_brush`)
- qbots: crates/brain/tests/steer.rs (T16 orbit-timeout wall test), crates/brain/src/nav.rs (flat-wall check)
- qbots: context/plans/75_reviewed_bugfixes_tracker.md (T16 Deviations, 2026-12-04), commit `ffe6571a2`

# `CS_PLAYERSKINS` is `name\skin`, not an infostring — and a test that fabricates its own wire format proves nothing

The `CS_PLAYERSKINS` slot (index `1312 + client`) holds `va("%s\\%s", netname, skin)`
(`vendor/yquake2/src/game/player/client.c:1870-1871`) — a bare `name\skin`, parsed by
`CL_LoadClientinfo` (`client/cl_parse.c:982-990`) as everything before the first backslash. It is
**not** a `\key\value\` infostring. qbots' `player_name` parsed it as one (`infostring_value(info,
"name")`), which returns `None` for every real slot — so the heatmap's `known_names` stayed
permanently empty and obituary attribution was dead in production. The bug survived because the unit
test fabricated a matching format (`"name\\Killer\\skin\\male/grunt\\hand\\0"`) and passed against
its own invention; the same fabrication was copy-pasted into a second module's fixture in the
*same crate* (`observed.rs::enemy_skin_configstrings`, alongside `perception.rs`), so fixing the
parser broke that fixture's tests — one loudly, one *silently* (an `assert_eq!(danger, 0.0)` that
then passed for every possible cause). A
green suite meant nothing; the format was never pinned to the wire.

**Avoid:** for any wire format, pin *captured bytes* or *cite the write site* in the test — never
fabricate a plausible payload from the parser's own assumptions. When you change a parser, grep the
whole workspace for fixtures that hand-craft that format (`grep -rn CS_PLAYERSKINS crates/`), and
prefer asserting a positive outcome over a zero one (`danger > 0` catches fixture drift;
`danger == 0` hides it). The server also clears the slot to `""` on disconnect (`client.c:2039`) —
an empty slot must parse to `None`, never `Some("")`.

## Sources
- qbots: crates/brain/src/perception.rs (`player_name`, T18), crates/brain/src/observed.rs (`enemy_skin_configstrings`)
- vendor/yquake2: src/game/player/client.c:1870-1871 (write), :2039 (clear), src/client/cl_parse.c:982-990 (parse), src/client/cl_download.c:317-326 (model-side corroboration)
- qbots: context/plans/75_reviewed_bugfixes.md (T18 / N7), commit `1b0572187`

# svc_print semantics live in the level and the word order, not just the text

**Problem (qbots, Plan 75 T19/F10).** The client buffered `svc_print` as bare strings — `conn.rs`
matched `Print { text, .. }` and dropped the level byte `parse.rs` had already decoded. The heatmap's
obituary parser then guessed grammar: victim = earliest known name in the text. Two live bugs followed,
both reachable the moment T18 made names parse: (1) every PRINT_HIGH join/leave broadcast ("Foe
entered the game", `client.c:1749`) carries a netname at position 0 and read as a death — every
observed enemy's join painted a false death on the danger heatmap (RED-proven: danger 1.0 vs 0.0);
(2) "Stranger was railed by Foe" with only Foe known pinned the KILLER's node as the victim. A third
bug sat under both: `find_name` advanced rejected matches with `from = start + 1`, which slices
inside a multi-byte char and panics ("byte index 2 is not a char boundary") on a non-ASCII netname.

**Fix.** Keep the level (`PrintMsg { level, text }`), gate attribution to PRINT_MEDIUM — the level
every Q2 death rides (`shared.h:194-197`; `client.c:495,586,608`) — equality-not-`<=` so out-of-range
levels drop; require the victim to PREFIX the text (fail closed: a missed death costs one danger bump,
a misattributed one biases A*); step past the whole first CHARACTER of a rejected match. Pin the
constant VALUES in a test next to the cite (`print_levels_match_shared_h`) — a consumer round-trip
test that writes a named constant and asserts equality with it is tautological about the value.

**Avoid.** When a wire field is decoded and then dropped (`..` in a match), the drop is a bug waiting
for a consumer that needs it. And a text parser that assumes word order ("first name = victim") must
be checked against the producer's actual format strings, not its own grammar — three vendor sites,
all victim-first, all PRINT_MEDIUM.

## Sources
- qbots: crates/client/src/conn.rs (`PrintMsg`, T19), crates/brain/src/observed.rs (`parse_obituary`, `find_name`, `is_death_print`), crates/q2proto/src/ops.rs (`PRINT_*`)
- vendor/yquake2: src/common/header/shared.h:194-197 (levels), src/game/player/client.c:495,586,608 (PRINT_MEDIUM deaths), :1518,1523,1749,1816,2023 (PRINT_HIGH join/leave), src/game/g_main.c:349,372 (limits)
- qbots: context/plans/75_reviewed_bugfixes.md (T19 / F10), commits `87c212aeb`, `8fdc1c2dd`, `95b8193ad`

# Two comparisons of the same state in one tick: the second sees the first's write

**Problem (qbots, Plan 75 T20/F22).** A frame loop tracked health in two places: block 1 compared
`last_health` against the frame's health and then wrote `last_health = Some(current)`; block 2
(a different condition gate, ~300 lines later, SAME tick) compared `last_health` again to decide the
heatmap's "under fire here" signal. Because block 1 had already written the same tick's value, block
2's comparison was always equal for a living bot — its damage and heal branches were dead code, and
the heatmap saw damage only on the killing blow (block 1 skips its write when health ≤ 0, so block 2's
branch fired solely then). A third copy of the same predicate sat dead in a lib
(`Worldview::detect_damage`, zero callers) — the copy-paste origin. Unit tests of the predicate could
never catch the ordering bug: both sites looked correct in isolation.

**Fix.** Classify ONCE per tick into a stored event (`health_event(prev, cur) -> HealthEvent`)
computed before the first write and OUTSIDE its guard (so the death tick still classifies Died), and
have the second site consume the stored event — it never touches the mutable state again. Mark the
two load-bearing lines (the guard that keeps fatal damage out of the stall monitor's sample; the
unconditional dead-value write that makes the respawn-exclusion filter work) so neither gets
"simplified" away. Clear the stored event on level change: the reset already booked that life, and a
stale Died would double-record telemetry.

**Avoid.** When two sites in one tick compare the same mutable state, make the comparison happen
once, before the first write, and share the result — a re-read is a bug waiting for the write to land
between them. And grep for siblings before extracting a predicate: the dead third copy tells you the
shape was copy-pasted, not designed.

## Sources
- qbots: crates/qbots/src/main.rs (`health_event`, blocks 1–2, T20), commits `60254467b` / `106b4875f` / `7f4fd528e`
- qbots: crates/brain/src/perception.rs (`detect_damage` — the dead third copy, filed T20-a)
- qbots: context/plans/75_reviewed_bugfixes.md (T20 / F22), tracker Deviations T20

# A timeout that clears a target without recording the failure

**Problem (qbots, Plan 75 T21/F27).** A patrol selector kept a "current target" and, on a give-up
timeout, simply cleared it — but the picker's recency filter only skipped pads in a `visited`
list, and the clear never added one. Result: the same unreachable pad (graph-reachable but
physically blocked) was re-picked immediately, forever; the bot never patrolled anywhere else. A
stall handler had the identical clear-without-record hole. The bug is invisible to unit tests of
the picker (every candidate looks legal) and to a naive timeout test (the target WAS cleared).

**Fix.** Make "gave up" and "stalled" leave the same mark "arrived" leaves, at the same site
(merge the arms). Two consequences to handle in the same change: (1) the mark is now real, so any
stale target becomes a corrupt record — clear target + marks on map change, because item indices
are per-map; (2) test the timeout path in isolation: a stationary test bot tripped the movement
brain's own stuck detector (3.5 s hard-repath, 16 u/s deadband) before the 20 s timeout, so the
"give-up" test was silently exercising the stall hole — walk the fixture above the deadband.

**Avoid.** When a selector skips candidates by recency, every exit path from a target must record
the exit. And when a timeout test runs through a full engine loop, enumerate the OTHER timers that
can fire before it.

## Sources
- qbots: crates/brain/src/brains/jev/policy.rs (`patrol_goal`, `on_stall`, `on_map_change`), commit `0024b87f7`
- qbots: crates/brain/src/brains/jev/pads.rs (`patrol_pad`'s `recent` filter — the only reader of `visited`)
- qbots: crates/brain/src/recover.rs (`DEADBAND` 16 u/s, `HARD_REPATH_SECS` 3.5 — why the test walks)

# State owned by a long-lived executor self-perpetuates unless death/map-change resets it — and audit owners by grep, not memory

**Problem (qbots, Plan 75 T22/N15-N16).** A `TraversalExecutor` (ride/teleporter/lift state) lived
inside every brain and was only mutated by live movement events. A bot killed while boarded
respawned with its ride latch still set: `gates()` reports "riding", movement stays zeroed until
the bot happens to see the train again, and stuck-recovery is suspended — a permanent
post-death freeze invisible to any test that never kills the bot. Same class, two more fields:
`ItemMemory`'s "taken" marks are keyed by item index, so old-map marks hid new-map items after a
rotation; and jev's arrival check was XY-only, so a pad on another floor at the same XY counted
as arrived (three sites, one of them journalled into the objective outcome — fixing two and
missing the third leaves the journal lying). The audit itself had a trap: my first "which brains
own a TraversalExecutor" grep was piped through `head -8`, which truncated away the zb2 hits and
produced a confident false "zb2 owns none" — the plan's file list was right.

**Fix.** One `reset()` on the executor, implemented as `*self = Self::default()` (a hand-written
field list rots the first time a field is added — 7 fields, the plan named 4). Call it from BOTH
`on_death` and `set_map` in every owner — they are belt-and-braces, not redundant: a nav-build
failure can skip `set_map` while the level-change path fires `on_death` unconditionally. Arrival
gained a separate vertical tolerance (NOT a 3-D length check — that would tighten the horizontal
test too) in one predicate used by all three sites. Death clears a surviving patrol target
WITHOUT the give-up mark: death relocates the bot, and leaving the target ages it past give-up on
the first post-respawn tick, burning the pad for a cooldown.

**Avoid.** Any state that only live movement clears must be reset at every lifecycle boundary
(death, map change), or it outlives the body that earned it. Enumerate owners by grepping the
type name UNCROPPED — a `head`-truncated grep is an absence claim you have not earned. And when
adding a predicate for a bug, convert every call site of the old logic in the same commit, or
keep the old behaviour alive somewhere you didn't look.

## Sources
- qbots: crates/brain/src/traverse.rs (`reset`, the `ride_active` fixed point), commit `6aa0b7544`
- qbots: crates/brain/src/brains/jev/policy.rs (`within_arrive_radius`, `on_death`)
- qbots: crates/brain/src/items.rs (`ItemMemory` — taken marks are index-keyed)

# Journal the state you're about to clear — capture the identity before the reset

**Problem (qbots, Plan 75 T23/F9).** A per-map reset block cleared `beacon_map` (the current map
name, cleared deliberately so telemetry stays silent until the new map is known), and *later in
the same block* read it to journal the ended life's map. The read saw the empty string, so every
rotation's life record was journaled `"other"` and per-map death attribution silently died. The
shape is common: a reset block that both (a) erases state and (b) reports on what it just erased.

**Fix.** Capture the identity first — `let ended_map = MapId::from_name(&beacon_map).slug();` —
then clear, then journal the captured value. The slug is `&'static str`, so the capture is
zero-cost and borrow-clean. No unit test is possible or meaningful here (the bug is statement
ordering in an inline loop, not the mapping); the guard is a comment naming the invariant.

**Avoid.** In any reset/clear block, list what the block *reports* before you write what it
*erases* — if a report reads state the block clears, hoist the read above the clear and say why
in a comment. Also: a closed identity table (q2dm1–8 here) makes `"other"`/`"unknown"` the
honest value for unmapped inputs — don't widen the vocabulary to "fix" those.

## Sources
- qbots: crates/qbots/src/main.rs (level-change block, `beacon_map.clear()` + `life.end`), Plan 75 T23
- qbots: crates/brain/src/jev/state.rs (`MapId::from_name`/`slug` — closed table)

# Re-recording a Debug-snapshot golden is not verification

Adding a field to a public, `Debug`-derived struct changed its Debug string and broke a
200-tick behaviour snapshot (`q3_parity_golden` in qbots — `BrainOutput` per tick for the q3
brain, with a built-in `Q3_PARITY_RECORD=1` re-record mode). Re-recording made the test pass,
which proves nothing: if the change had altered *behaviour*, the re-recorded golden would
enshrine the new behaviour and the test would still pass. And checking the re-record against
the old file with a **one-sided** `sed` strip (strip the new field from the new file only)
produced a false alarm — 200/200 lines "differing", because the strip left the field's
preceding comma on every line (`intent_forward: 1.0, }` vs `intent_forward: 1.0 }`).

**Fix / How to avoid.** Normalise **both** files identically before diffing: strip
`, recovery_active: (true|false)` from old AND new, then `diff` — empty means the re-record
is byte-identical apart from the field, i.e. cosmetic. State what the check does NOT prove:
the golden covered q3 only; the other brains were covered by construction-site exhaustiveness
(the compiler) + unit tests. And count the new field's values in the re-record (73/200 true
here) — a golden that never exercises the new signal is weaker than one that does.

## Sources
- qbots: `crates/brain/src/brains/q3/mod.rs` (`q3_parity_golden`, `parity_trace`),
  `crates/brain/src/brains/q3/testdata/parity_200.txt` (Plan 75 T24/F8a, `8d90f78aa`)

# Spawn baselines are the delta source for new entities — clear the table at level reset, and there is no early-out to add

**Problem (qbots, Plan 75 T1/T2).** `svc_spawnbaseline` entities are the reference a
delta-decoded NEW entity is built from. Two holes: (a) the table was not connection-owned — a
reconnecting client decoded level N+1's spawns against level N's baselines; (b) an "optimization"
that early-outs on `event == 0` is not vendor parity — the vendor's carry-through is
`CL_DeltaEntity(newframe, oldnum, oldstate, /*bits=*/0)` (`cl_parse.c:427`, trailing loop
`:528`), and `CL_ParseDelta` with `bits = 0` always takes `else { to->event = 0; }`
(`cl_parse.c:272-279`): **it has no early-out**, so every carry-through zeroes the event.

**Fix / How to avoid.** The client's `Conn` owns `baselines: Baselines` (`conn.rs:115`), cleared
on `ServerData` (`:286`) AND in `reset_level_state` (`:463`) — the ServerData clear is the one
that stops level N's baselines poisoning level N+1's frames. Codec tests must install their OWN
baseline and decode against it (`frame.rs:373-388`); the empty-table control (`:422`) and the
positive case are a PAIR — a test that hands the decoder an empty table proves nothing about the
fix. When porting a delta path, diff it against the vendor line-for-line: a change in WHEN fields
are written is a protocol change.

## Sources
- qbots: `crates/q2proto/src/frame.rs` (:197-201 carry-through comment), `crates/client/src/conn.rs`
  (:112-115, :286, :463) — Plan 75 T1 `e0fdaa3a0`, T2 `a776f3040`
- vendor: `client/cl_parse.c:272-279, :427, :528`

# A node origin sits 24 u above the floor — origin-to-floor "drop" invents jump edges on flat ground

**Problem (qbots, Plan 75 T6/Bug 3).** Nav nodes are sampled at `floor_z + 24.0`
(`navgraph.rs:2016`; `HULL_MINS[2] == -24.0` at `:22`). The jump-edge test computed
`drop = an[2] - floor_z` (node origin minus a down-trace's floor) and checked
`STEP(18)..=MAX_FALL` — on level ground that drop IS 24, so the test passed and flat ground
produced Jump edges. The plan's audit estimated 34,911 of q2dm1's 48,250 jump edges flat —
**an estimate never confirmed and retracted mid-task: T8 measured 3424 post-fix, and no pre-T6
counterpart exists** (tracker T8 row: "Both predicted numbers are wrong"). Do not quote the audit
numbers as findings. The offset is also NOT uniform: swim nodes use `SWIM_HULL_MINS[2] == -12.0`
(`:1755`), teleporter and lift nodes are other origin producers (`:1764-1765`), and hull-rest
nodes sit above `floor_z + 24.0` by `HULL_REST_MAX` (`:2073-2080`) — "floor-to-floor" is a
convention, and T6's water handling (skip water as launch point) leaves a named residual (T6-x,
`:2974-2986`).

**Fix / How to avoid.** Measure the drop floor-to-floor: `(an[2] + HULL_MINS[2]) - floor_z`
(`:1816`). Any z comparison must NAME its reference plane — origin, floor, eye — because the
offsets are invisible at the call site. And the cache bump is load-bearing for a reason: the
fingerprint hashes INPUTS (BSP + `STEP`/`JUMP_SPACING`) but the cache serializes the algorithm's
RESULT (`jump_triples`) — a v26 cache would load cleanly under v27 code with every spurious edge
intact. Any change to what the algorithm COMPUTES must bump VERSION, not just the inputs.

## Sources
- qbots: `crates/world/src/navgraph.rs` (:22, :1755, :1816, :2016, :2073-2080, :2974-2986),
  `crates/world/src/mapcache.rs` (VERSION) — Plan 75 T6 `79cb483dc` + `e7b862e94`, T7/T8,
  tracker T6/T8 rows + Deviations

# The usercmd pitch IS the aim — do not port a gamecode bot's body-tilt clamp

**Problem (qbots, Plan 75 T10/Bug 5).** `aim.rs` and `brains/q3/aim.rs` clamped the usercmd's
pitch to ±15°, ported from Eraser — where `s.angles` is the bot's BODY: Eraser clamps the model's
tilt (`vendor/Quake2BotArchive/extracted/src/Eraser101_SRC_b/Eraser/src/bot_wpns.c:368-369`) and
fires along the UNCLAMPED forward vector (`:364-365` normalize, `:380` fire). qbots is an
external client: the usercmd's `angles[PITCH]` is the aim, so an enemy 23° up was shot at 15°.
The GL lob had the opposite sign: Q2's convention is negative-is-up (`aim.rs:200`:
`(-dir.z).atan2(…)`) and Eraser SUBTRACTS the lob (`bot_wpns.c:1045`); we added it — the grenade
was aimed 15° DOWN at range.

**Fix / How to avoid.** Send the true pitch; the server clamps the view itself
(`MAX_VIEW_PITCH_DEG = 89`, `vendor/yquake2/src/common/pmove.c:1260-1266` — under `common/`;
there is no `game/pmove.c`). Pre-T10 the clamps lived at `aim.rs:96` / `q3/aim.rs:166`; at HEAD
they are `aim.rs:121` / `q3/aim.rs:174`. And the old tests could not have caught any of this:
one asserted an UPPER bound against a lower-side bug and passed with the clamp deleted
(`aim.rs:338-342`), one was vacuous (`q3/aim.rs:224-226`), one asserted the bug under a name
describing the opposite (`aim.rs:385-406`) — see "A `cargo test <filter>` that matches zero
tests exits 0". When porting from vendor bot C, identify what each angle field controls in ITS
context (body vs view vs aim).

## Sources
- qbots: `crates/brain/src/aim.rs`, `crates/brain/src/brains/q3/aim.rs` — Plan 75 T10 `7a7c2995c`
- vendor: Eraser `bot_wpns.c:364-369, :380, :1045` (archive path above — 22 copies exist under
  `vendor/Quake2BotArchive/`, this is the one that matches); yquake2 `common/pmove.c:1260-1266`

# `Ok` is not the only way a real session ends — mark state where it is ENTERED, not where the call returns

**Problem (qbots, Plan 75 T5).** The supervisor's `had_session` was set only on connect's `Ok`
path. A bot that reached `Active` and then got `ConnectionRefused` (server kick/restart mid-run)
was classified "never joined" — and strict mode failed the WHOLE fleet on it. The deeper trap:
`ConnState::Active` is set inside `on_recv`, so the packet that promotes the state marks nothing
at the call site; a mark on the Ok side can never see it.

**Fix / How to avoid.** Three mark sites behind one guarded `note_active` helper (`main.rs:920`,
called at `:1199`/`:1208`/`:1363`) — mark lifecycle flags where the state is ENTERED (event
handlers), not at the return of the operation that starts it; one helper keeps the sites
grep-auditable. `joined: Arc<Mutex<HashSet>>` on `FleetStats`; `classify_session_end` is pure and
carries a `SessionWhy` so the log answers "why wasn't this fatal?". Two deliberate residuals, or
the next reader "fixes" them wrong: `SessionWhy::HadSession` means "the mark is what saved this
bot" (reported only when `had_session` AND the join kind is in the fatal set — plan :602-614),
and the `Ok(())` arm still sets `had_session = true` unconditionally, knowingly loose
(plan :625-629).

## Sources
- qbots: `crates/qbots/src/main.rs` (:920, :1199, :1208, :1363), `supervisor.rs` (:425-426
  guard-is-detector) — Plan 75 T5 `567675eeb` + `c4be3ad5d` + `df02df836`

# `let _ = handle.join()` — a swallowed worker panic deletes results silently and exits 0

**Problem (qbots, Plan 75 T25).** `generate-map-cache` joined its workers with
`let _ = h.join()`. A panicking worker's remaining maps vanished from every count; the command
printed a summary and exited 0 with a missing cache. The hole was wider than "--allow-failures
masks it": `failed` is only bumped on COMPLETING paths, so even without the flag a panicking
worker exited 0 — CI green, cache silently absent. (Honesty flag: the pre-fix behavior is
inferred from the post-fix shape and proven by the exit-code matrix; no live panic was ever
injected — the tracker says so in as many words.)

**Fix / How to avoid.** Never discard a JoinHandle's Result in batch processing. Extract the
payload at the join (`downcast_ref` String/&str); hoist the work chunks outside the scope so each
worker's maps can be NAMED; make the accounting structures poison-resistant (`cache_lock` /
`into_inner().unwrap_or_else(|e| e.into_inner())`) — the accounting must survive the panic it
exists to report; a pure `cache_exit_code(ok, err, allow_failures, worker_panicked)` checks panic
FIRST (a worker can die after its last map); `ok + err != maps.len()` is an `error!` tripwire for
the whole class; and pin the load-bearing std semantics (an explicitly-joined ScopedJoinHandle
consumes the panic; the scope does not re-panic) with a test.

## Sources
- qbots: `crates/qbots/src/main.rs` (`generate_map_cache`, `cache_exit_code`, `cache_lock`,
  `scoped_join_consumes_worker_panic`) — Plan 75 T25 `67524be01`, tracker T25 row + Deviations

# Silent fallbacks in tools lie: an unparseable argument that gets a default inspects the WRONG thing and says nothing

**Problem (qbots, Plan 75 T26).** A family, in one commit: `gridscan`'s `filter_map(parse.ok())`
turned `gridscan b q2dm1 abc` into a table header with zero rows and EXIT 0 — success with an
empty table; `compgaps`' `unwrap_or(24.0)` put `--built` in the spacing slot and silently ran the
built analysis at spacing 24; `navinspect`'s `QBOTS_SPACING` typo silently inspected the DEFAULT
grid; cell/band/step `unwrap_or`s silently inspected the wrong geometry. And the worst one is a
performance lie: a NaN radius disables compgaps' squared-distance filter entirely
(`hd2 > NaN` is false for every pair), turning the gap scan into an O(n²) hull-trace storm with a
wrong count.

**Fix / How to avoid.** One rule: ABSENT → default is fine; PRESENT-but-unparseable-or-invalid →
name the token (and its position), exit non-zero. Validate through a single source of truth
(`world::validate_spacing`) so tools and library speak the same rejection sentence. Exit
vocabulary that makes the rule actionable: **2 = "you called me wrong", 1 = "I ran and found
something wrong"** — run outcomes stay 1 even where usage is 2. Audit CLIs by grepping
`unwrap_or` / `filter_map(...ok())` near parse sites — every silent default is a future
wrong-answer. (A family entry on purpose; the file licenses them — see the Plan 72/73 `jev`
entry.)

## Sources
- qbots: `crates/tools/src/bin/{gridscan,compgaps,navinspect}.rs`, `crates/world/src/build.rs`
  (`validate_spacing`) — Plan 75 T26 `0defdb751`, tracker T26 row + Deviations

# A published count must be computed the way the loop counts — ceil() where the loop floors is a systematic lie

**Problem (qbots, Plan 75 T26).** scan/watermap sample-count headers computed
`ceil((x1-x0)/step) + 1`; the loop `while x <= x1 { x += step }` runs
`floor((x1-x0)/step) + 1` times. Identical on exact multiples — the hand-check used 48/16,
exact, and passed; systematically HIGH on non-clean divisions (span 24, step 16: the loop runs
twice, the header said 3). The count exists to be TRUSTED about stride; over-stating in the
common case defeats it.

**Fix / How to avoid.** A diagnostic count published next to a loop must reuse the loop's formula
(or be derived from the same expression). Verify by hand with a NON-exact division. And
`saturating_add(1)` against the inf-bounds case: `INFINITY as usize` saturates to `usize::MAX`,
and `+ 1` overflow-panics in debug builds — "no panics on bad input" includes the count
arithmetic itself.

## Sources
- qbots: `crates/tools/src/bin/navinspect.rs` (SCAN/WATERMAP headers) — Plan 75 T26 verify-round
  MED-2, `0defdb751`, tracker T26 Deviations

# A single-batch threshold gate on a noisy process fires at its own baseline — count the batches before you quote a band

**Problem (qbots, Plan 75 T9/T17/T20).** AGENTS.md gates movement on a single-batch count
("`effective < 13/24` with 0 deferred is an investigation"). The measured band is a
DISTRIBUTION: HEAD `34083a5e8` = FIVE batches (10, 19, 8, 14, 12 → 12.60 ± 4.22); the on-disk
baseline arm = SEVEN usable n=24 batches (13, 14, 15, 13, 12, 14, 14 → 13.57 ± 0.98, plus two
all-void and two partial batches). A process sitting AT baseline fails the "< 13" gate roughly
45% of the time — the gate measures the server's mood, not the change. Three further traps from
the same wave: (i) "8 clean batches" is the TOTAL across both arms (5 HEAD + 3 T8-gate) — quoting
it for the HEAD arm doubles its apparent weight, the exact error this entry warns about; (ii)
AGENTS.md's prose listed SIX baseline batches ("13, 14, 15, 13 … then 13, 14") while the tracker's
artifacts give SEVEN ("…then 12, 14, 14") — a root file's stated baseline disagreed with its own
evidence (surfaced to the human 2026-12-05 and corrected on their instruction the same day —
seven batches, the 12–15 band, window + exclusions in the prose; the gate-form re-proposal
remains the human's); (iii) the prescribed "bisect T6
against T7" could not answer its own question — it would split a 0.46-SE sum into two
less-resolved halves. Not run; recorded instead of performed.

**Fix / How to avoid.** Compare bands (mean ± spread over ≥5 independent batches under stated
constants), never single-batch counts; quote which arm each number came from. A threshold gate on
a high-variance process needs the variance first — keep an unchanged control in every run, or
gate on a repeatable suite / principle + deterministic tests. Neighbours: "Combat A/B on single
competition runs is noise", the arena-interleaving entry, and "a benchmark that prints a
confident false number". The AGENTS.md gate-form re-proposal is a HUMAN decision (root file) —
proposed, not made.

## Sources
- qbots: `context/plans/75_reviewed_bugfixes_tracker.md` (T8/T9 rows — batch numbers, proposal
  status), AGENTS.md § Movement Testing (prose vs artifacts discrepancy) — Plan 75 T9/T17/T20

# The movement harness cannot see brain changes — know which code path your instrument exercises

**Problem (qbots, Plan 75 T3).** `scenario.rs` pins `goal_override` EVERY TICK for the
`spawn-to-spawn`/`-weapon`/`-item` harnesses (`:757`) — the exact batch the `effective 12–15/24`
band is defined on (the band read 13–15 when this entry was written; AGENTS.md corrected
2026-12-05, decision #2). `fsm_intent.nav_goal` has exactly ONE consumer (`brains/main.rs`), in the
`else if` AFTER the `goal_override` branch — so T3's roam-ladder change was UNREACHABLE in the
band measurement, not merely deprioritised. Anyone "measuring" an FSM/item-goal change with
`spawn-to-*` would conclude it did nothing. Related, filed as T22-e: the harness calls NO brain
event hooks — death/map-change resets never fire on that path.

**Fix / How to avoid.** Before reading a number as evidence about a change, trace the change's
code path through the instrument: is it reachable under the harness's pinned configuration? A
negative band result from an instrument that cannot see the change is not evidence of no effect.
State the instrument's coverage beside the number — the band measures spawn-to-spawn movement with
pinned goals; brain-ladder changes are verified by unit tests and live-fleet observation instead.

## Sources
- qbots: `crates/qbots/src/scenario.rs` (:757), `crates/brain/src/brains/core.rs` (:56-59),
  `brains/main.rs` (fsm_intent.nav_goal consumer) — Plan 75 tracker T3 Deviations, T22-e

# Filter, do not re-weight: zeroed scores still win an argmax when everything is zero

**Problem (qbots, Plan 75 T3).** The item pickers "disabled" unwanted candidates by zeroing their
value — but `max_by` over an all-zero field returns the FIRST candidate, so a health-pad-only
scene still returned `Some((_, ItemHealth))` and its test passed while the bug shipped.

**Fix / How to avoid.** Exclude unwanted candidates with `.filter()` BEFORE the argmax; never
express exclusion as a defaulted weight. And write the test that fails with the bug: a
health-pad-only-at-full-health fixture, red-with-guards-off, pins the exclusion rather than the
ranking.

## Sources
- qbots: `crates/brain/src/items.rs` (pickers), `health_pack_only_at_full_health_is_not_a_goal` —
  Plan 75 T3 `ca4bb7041`, tracker T3 Deviations

# When the plan's expected value is impossible, pin the ACTUAL ranking and name why — don't tune until green

**Problem (qbots, Plan 75 T3).** The plan expected "health 60 → the health pack". Under the
low-health ×2 multiplier, armor (base 4.0) outranks health (base 2.0) at EVERY health value —
the expectation is arithmetically impossible, and the vendor gate it was ported from is
`other->health >= other->max_health` (`game/g_items.c:835-848`), not `>= 100`.

**Fix / How to avoid.** When a prescribed test cannot pass, do not tune fixtures/distances until
it goes green — that "repairs" the test into a lie. Use fixtures where the expectation holds
(health-only), and add a NAMED test pinning the actual invariant
(`armor_outranks_health_at_every_health_value`) so the impossible expectation is on record with
its reason. Also verify the plan's vendor cites: this one pointed at `server/g_items.c`, which
does not exist.

## Sources
- qbots: `crates/brain/src/items.rs`, `armor_outranks_health_at_every_health_value` — Plan 75 T3
  `ca4bb7041`, tracker T3 Deviations
- vendor: `game/g_items.c:835-848`, `game/player/client.c:888`

# A comment that states the bug as fact becomes a lie when the fix lands — and a quiet log is not evidence

**Problem (qbots, Plan 75).** Two evidence-hygiene traps from the same wave. (a) `main.rs`
carried a comment asserting "Brush models … arrive with modelindex=0 (our delta-decode drops it)"
— the moment T1 landed, the comment was false while still being the first thing a reader saw; it
had to be DELETED, not just corrected. (b) The observation log's filter (`moved && nonzero`) meant
a STATIC mover never logged — a quiet log read as "modelindex still 0", but it was absence of
evidence, not evidence.

**Fix / How to avoid.** When a fix lands, grep for comments that ASSERT the bug as fact and
delete or rewrite them in the same commit — a stale comment is a bug report about code that no
longer exists. And when a log's absence is being read as a measurement, check the filter first:
state what a quiet log does NOT prove beside every "the log shows…" claim.

## Sources
- qbots: `crates/qbots/src/main.rs` (modelindex comment), observation-log filter — Plan 75
  tracker pre-T1/T4 Deviations, T1 `e0fdaa3a0`

# A site count from a plan or a first grep is a floor, not a census

**Problem (qbots, Plan 75).** The plan's own Files/After snippets under-counted edit sites four
times in one wave: T2's carry-through needed TWO loops (not one), T3's health guard needed FOUR
sites (the plan said three — `flee()` IS reachable at full health), T5 needed THREE mark sites
(the first audits said two; `ConnState::Active` is set inside `on_recv`), T22 needed FIVE brain
owners (zb2 and runtester found in review) and a 7-field executor reset (the plan's snippet
showed 4). Two greps under-count on their own: `head`-truncated output (T22's "zb2 owns none"
audit was a `head -8` grep) and generics — `impl<P: GoalPolicy + Send> Brain for` defeats a naive
`impl Brain for` pattern (T24's real count was 7 impls / 8 construction sites, not 6/9).

**Fix / How to avoid.** Treat every enumerated site list — the plan's, a reviewer's, your first
grep's — as a floor. Re-derive the census at implementation time with an untruncated,
generic-aware grep, and reconcile the count BEFORE editing (a missed site is a silent partial
fix). Adjacent but distinct: "State owned by a long-lived executor self-perpetuates…" — that
entry is memory-vs-grep; this one is the grep itself under-counting.

## Sources
- qbots: Plan 75 T2/T3/T5/T22/T24 tracker rows + Deviations; `crates/brain/src/brains/*`

# The nav leaf gate is vendor parity, not a gap — do not "fix" it

**Problem (qbots, Plan 75 T7-c).** `trace_to_leaf` returns before scanning brushes when the
leaf's contents don't match the trace mask, and `point_contents` is leaf-only with no mask
parameter. Both mirror the server exactly (`vendor/yquake2/src/common/collision.c:809` — the
`if (!(leaf->contents & trace_contents)) return;` gate — and `CM_PointContents` at `:549`; note
`common/`, not `server/`). Consequence: brush-level clip brushes are invisible to *either* mask
unless the leaf carries the bit, and switching a mask at a `point_contents` site cannot change
that. T7's census: 239/240 target brushes reachable, the one exception a single brush on
`chaosctf_fury`.

**Fix / How to avoid.** Do NOT "fix" the gate by dropping it: `CM_RecursiveHullCheck` applies
the same gate against the same clipmask, so dropping it would make qbots *stricter than the
server* — and parity is non-negotiable. When a mask-related surprise shows up at a
`point_contents` site, check the leaf's contents bits first; the census number is map-dependent,
not universal.

## Sources
- qbots: `crates/world/src/collision.rs` (`point_contents` :201, `trace_to_leaf` :453) —
  Plan 75 T7-c, harvested at T27 per the plan's follow-up table
- vendor: `common/collision.c:809, :549`

# A "bogus" edge may be the only way out — removing wrong data needs a directed reachability check

**Problem (qbots, Plan 76 T1; exposed by Plan 75 T6).** `NavGraph::generate` builds each
direction of a flat edge from its own hull sweep, and a sweep is not symmetric: a hull that
*starts* flush against a wall reports `fraction = 0.0, startsolid = false` for a move the
opposite sweep completes at `1.0` (q2dm5 alcove at (-128,1128,280)). So walk edges existed INTO
some spots and none OUT. Nobody saw it, because the level-ground "jump" edges Plan 75 T6 rightly
removed were, by accident, the exits. After T6 two q2dm5 spawns reached 4 and 6 nodes, three
q2dm3 spawns 122–272; unreachable ordered spawn pairs went q2dm3 20→33/42, q2dm4 0→28/110,
q2dm5 0→39/72. T8's census and the fleet's load gate both said 9/9, 11/11, 7/7: `components()`
groups over the **undirected** view, and A\* does not ignore direction. The band run could not
see it either — it is q2dm1, which was unaffected.

**Fix / How to avoid.** `flat_hull_clear` accepts either sweep direction (only when the forward
one did not start in solid). More generally: before deleting edges or nodes that are "obviously
wrong", measure **directed** reach from every spawn before and after — `directed_spawn_reach`,
pinned by `crates/world/tests/spawn_reach.rs` — on every map, not the benchmark map. Wrong data
that something depends on is still load-bearing. And a gate that answers "is there an edge
chain" is not a gate on "can A\* get there".

## Sources
- qbots: `crates/world/src/navgraph.rs` (`flat_hull_clear`, `generate`),
  `crates/world/src/build.rs` (`directed_spawn_reach`, `check_spawn_connectivity`)

# A mask change at a `point_contents` site changes what the SCAN skips, not what the player hits

**Problem (qbots, Plan 76 T1; introduced by Plan 75 T7).** T7 switched the column exit scans
(`floor_waypoints_multi`, heightfield `column_floors`) to `MASK_PLAYERSOLID`. `point_contents`
answers for the whole leaf, and a leaf carries `PLAYERCLIP` from any detail clip brush inside
it, filled or not. The scan — "step down until we are out of the brush we landed on" — then
walked straight past open cavities whose floor a hull stands on: 59–267 nodes lost per stock
map, and q2dm4's spawns split 7/4. The sibling entry above ("the nav leaf gate is vendor
parity") is about not *loosening* the gate; this is the other half: a leaf bit is a coarse
"something here matches", never "this point is blocked".

**Fix / How to avoid.** Scans that only need "am I out of the solid I hit" stay `MASK_SOLID`;
the decision "does a player fit" belongs to a brush-accurate hull trace under
`MASK_PLAYERSOLID`. Same care for a probe that starts ON a floor located with a narrower mask:
the navmesh headroom trace started inside 8 u clip slabs and dropped 386 q2dm4 cells until it
retried from `STEP` above the floor.

## Sources
- qbots: `crates/world/src/navgraph.rs` (`floor_waypoints_multi`),
  `crates/world/src/navmesh/heightfield.rs` (`column_floors`, `headroom_clear`)

# Fixing perception switches on every consumer that was quietly dead — and fixing data re-tunes every heuristic keyed on it

**Problem (qbots, Plan 76 T2/T3; exposed by Plan 75 T1 and T6).** Two cases of one shape.
(1) Plan 75 T1 made map-placed items decode correctly. Every brain's roam goal is "best visible
item", code that had almost never run. It has no notion of an item that cannot be had: the
server refuses armor when the salvage would not raise the count (`Pickup_Armor` — a Plan 75
comment claimed it has "no max check at all"), and the fleet-built navmesh has no route to most
pads (q2dm3 191/364 spawn→item pairs). Bots parked on pads and paced at unroutable items.
(2) `hybrid-segment` hands a leg to A\* near a jump edge. With ~35k bogus jump edges that was
nearly everywhere, so `sg` was mostly A\* by accident — and topped the marathon on that basis.
T6 removed the edges; `sg` became bare navmesh, pathless on 57 % of main-brain ticks (41 %
before, 7.5 % after the fix). Neither showed in Plan 75's own checks: the band is `runtester`
on `astar`, and the fleet smoke asserted "no panics".

**Fix / How to avoid.** `items::ItemAvoid` judges an item goal from the outside — standing on
it and it is still there, no route, not closing — and `HybridSegment` gives A\* the leg whenever
the navmesh has no plan. Before landing a perception or data fix, grep for every consumer of
the thing being fixed and ask what it does when it finally gets real input; after landing it,
run an **old-vs-new head-to-head in the same match** with the brains and navmodes people
actually field. Count pathless ticks and environment deaths, not just kills — on a lava map
kills alone could not tell these builds apart.

## Sources
- qbots: `crates/brain/src/items.rs` (`ItemAvoid`), `crates/brain/src/fsm.rs` (`transition`),
  `crates/brain/src/hybrid/segment.rs` (`navmesh_or_blind`)
- vendor: `game/g_items.c` (`Pickup_Armor`, `Touch_Item`)

# A "walkable" edge the engine cannot walk: model pmove's step, not a slice of the rise

**Problem (qbots, Plan 76 T6).** `walkable_stair` validates a climb by slicing the rise into
equal sub-steps of at most `STEP` (18). A single 24 u riser passes as two 12 u steps, so the
graph stored a walk edge that `PM_StepSlideMove` cannot do — it lifts the hull 18 u, once —
and 11 of 16 live bots stopped dead at q2dm3's ladder alcove. The same shape of mistake
appeared four more times in this task: reading climb direction from the bot's height instead
of the leg, counting a ladder's top as reached from 22 u below it, a give-up timer sized for
walking applied to rides, and nodes on 65° banks (the hull FITS, but `nz < 0.7` gives no
ground contact and the player slides off).

**Fix / How to avoid.** When a generator or executor rule stands in for an engine rule, port
the engine rule: `step_walk` replays step-slide (forward, else lift ≤ 18, forward, settle)
and the riser edge becomes a hop; ground needs `plane.normal[2] ≥ 0.7`
(`PM_CatagorizePosition`). And a held button does nothing in Q2 (`PMF_JUMP_HELD`) — anything
that "presses jump" every tick must release it on landing (`MovementController::build_cmd`).
Then check it LIVE with several bots at once: four of the nine faults only appeared with a
queue on the same ladder.

## Sources
- qbots: `crates/world/src/navgraph.rs` (`step_walk`, `type_riser_hops`, `hull_rest_z`),
  `crates/brain/src/{move_ctrl,traverse,nav}.rs`
- vendor: `common/pmove.c` (`PM_StepSlideMove`, `PM_CatagorizePosition`, `PM_CheckJump`)

# Ladders that do not reach the floor are mounted — and the queue must form away from them

**Problem (qbots, Plan 76 T6).** `add_ladder_edges` anchored a ladder at "the floor node at
its foot" and skipped ladders with none. Two such ladders were the only way to a spawn tier:
q2dm3's alcove ladder hangs 72 u up (a standing jump reaches it), q2dm7's rises out of a slime
moat (a running jump from the bank). Once mounted, a second problem: players are solid, and a
bot queueing under a hanging ladder occupies exactly the space the mounting bot's jump needs,
so the two deadlock; a follower on the rungs traps the leader against the exit's lintel.

**Fix / How to avoid.** `LadderMount::{Hang, Leap}` on `RideInfo` (serialized; cache v30+).
Leap edges are one-way and added LAST, after the drop passes — those group over the
undirected graph, and an early up-edge made the storey look connected so its way back down was
never built. For execution: one bot on a hanging ladder at a time, and put the leg's START a
safe distance from the ladder so the queue forms there, not underneath.

## Sources
- qbots: `crates/world/src/build.rs` (`hang_mount`, `leap_mount`, `add_ladder_leap_edges`),
  `crates/brain/src/ride.rs` (`ladder_busy`, `mount_spot_taken`), `traverse.rs`
  (`ladder_mount_step`)
