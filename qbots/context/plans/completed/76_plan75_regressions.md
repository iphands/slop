# Plan 76 — Fix what Plan 75 broke or exposed: one-way nav edges, hybrid-segment arbitration, uncollectable item goals

> **Status**: done
> **Created**: 2026-12-04
> **Depends on**: Plan 75 (reviews its commit range `c4bfc3dfe..9f0a8811d`)
> **Goal**: Bots path out of every spawn again, `sg` bots have a route when the navmesh has none, and no brain parks on or paces at an item it cannot reach or collect.
> **Agent**: implementation agent; live A/B on noir.lan (the human asked for the review + fixes in-session)

> **Before writing any code, re-read `context/plans/RULES.md` in full.**

---

## TL;DR

**What**: Review of every Plan 75 change against a pre-Plan-75 build, then fixes for the three
regressions that review found, each measured offline before and after and then live.

**Deliverables**:
1. `world`: flat walk edges accept either sweep direction; column exit scans back to
   `MASK_SOLID`; navmesh headroom tolerates a steppable clip slab; a **directed** spawn
   reachability test; map cache v28 → v29
2. `brain::hybrid::segment`: A\* takes the leg whenever the navmesh has no route
3. `brain::items`: an item-avoid list (no route / refused pickup / no progress) used by every
   brain's item picker and by the FSM's pickup rule; the armor-refusal claim corrected
4. `qbots`: megahealth rot no longer marks the bot's own path as dangerous
5. Live head-to-head (fixed vs HEAD vs pre-Plan-75) recorded in the tracker

**Estimated effort**: Medium (1 day)

---

## Context

### How the review was done

The human reported "the bots suck now" after Plan 75. Three lenses, because Plan 75's own live
checks measured only `runtester` movement on q2dm1 plus a no-panic smoke — never fleet play:

1. **Read** the full source diff `c4bfc3dfe..9f0a8811d` (65 files).
2. **Head-to-head on the live server** (q2dm3, the map it was parked on): a pre-Plan-75 build
   (worktree at `c4bfc3dfe`, its own v26 cache) and HEAD in the same match, same brains.
3. **Offline probes** over the generated graphs and the fleet-built navmesh (scratch crates,
   not committed).

### Pre-Identified Bugs

#### Bug 1 — spawns that A\* cannot leave (Plan 75 T6 exposed, T7 worsened)

`NavGraph::generate` builds each direction of a flat edge from its own hull sweep. A hull that
*starts* flush against a wall can report `fraction = 0.0, startsolid = false` where the
opposite sweep completes at `1.0` (measured: q2dm5 alcove at (-128,1128,280)). So walk edges
exist INTO such spots and none OUT. Until Plan 75 the bogus level-ground jump edges were, by
accident, the way out; T6 correctly removed them.

Directed spawn→spawn pairs with no A\* route (nearest-node snap, stored edge direction):

| Map | pre-Plan-75 | HEAD (v28) | either-direction sweep | + exit scan `MASK_SOLID` |
|---|---|---|---|---|
| q2dm3 | 20/42 | 33/42 | 16/42 | 16/42 |
| q2dm4 | 0/110 | 28/110 | 0/110 | 0/110 |
| q2dm5 | 0/72 | 39/72 | 0/72 | 0/72 |
| q2dm7 | 8/30 | 8/30 | 8/30 | 8/30 |
| q2dm1, 2, 6, 8 | 0 | 0 | 0 | 0 |

At HEAD two q2dm5 spawns reach 4 and 6 nodes; three q2dm3 spawns reach 122–272 of 6,235.
`check_spawn_connectivity` groups over the **undirected** view, so the T8 census and the
fleet's load gate both passed.

T7's column exit scan (`point_contents & MASK_PLAYERSOLID`) is leaf-level, and leaves inherit
`PLAYERCLIP` from detail clip brushes that do not fill them, so it skips whole cavities whose
floor a hull fits on: 59–267 nodes per stock map. The navmesh heightfield has the same line.

The q2dm3 16/42 and q2dm7 8/30 that remain predate Plan 75. They are still our bug (every DM
spawn is mutually reachable) — filed as a follow-up, not fixed here.

#### Bug 2 — `hybrid-segment` lost its A\* (Plan 75 T6 side effect)

`HybridSegment` drives the navmesh and hands a leg to A\* only near a goal-ward **jump** (or
swim) edge. With ~35k bogus jump edges on q2dm1 alone, that hand-off fired almost everywhere:
`sg` was mostly A\* in disguise, which is why it topped the 2026-11 marathon. After T6 it is
mostly navmesh, and the fleet-built navmesh has no lifts, trains or ladders. Live, main brain,
q2dm3, share of ticks with no pursue point ("no nav — steer free heading"): pre-Plan-75 `sg`
27 %, HEAD `sg` 54 %.

#### Bug 3 — item goals nobody can reach or collect (Plan 75 T1 exposed)

Before T1 map-placed items decoded as `modelindex = 0` and were invisible to every brain; the
item pickers were effectively dead code. Now they run every tick:

- **No route.** On the fleet-built navmesh most spawn→item pairs have no path (q2dm3 201/364,
  q2dm2 407/476, q2dm6 387/488). The picker keeps returning the same best item, the navigator
  has no plan, and recovery steers a free heading: the bot paces in place (seen live — HEAD
  `nm` 57 % pathless vs 43 % before).
- **Refused pickup.** T3 guarded health at ≥ 100. Its comment says armor has "no max check at
  all" — false: `Pickup_Armor` returns `false` when the salvage would not raise the count
  (`g_items.c`, anchor "if we're already maxed out then we don't need the new armor"). A
  maxed bot parks on the pad. Weapons under `DF_WEAPONS_STAY` are the same class.
- **FSM.** `transition`'s "item within 64 u → Pickup" outranks "enemy in sight → Engage" and
  was left unguarded by T3 (full-health bot beside a health pack sits in `Pickup`; seen live:
  10 s at a spawn).

### Why an avoid list rather than more per-item rules

Each refusal rule (health, armor salvage, weapons-stay, ammo caps) needs inventory the wire
does not carry. "I am standing on it and it is still there" and "I have no route / am not
getting closer" need none, cover every rule and every nav backend, and are what Q3's
avoid-goal times do. The health guard from T3 stays as the cheap first filter.

### Key Facts

- Head-to-head, q2dm3, 10 min, `astar`, 4 bots/group: main old 50 K / 89 D / 31 env — HEAD
  53 / 74 / 22; q3 old 22 / 103 / 68 — HEAD 34 / 80 / 40. **HEAD is not worse on kills**; the
  regressions above are routing and idling, and most deaths on this map are lava in both.
- The cache fingerprint covers BSP + generation constants, not code: a generator change
  without a `VERSION` bump silently loads stale graphs.
- `Heightfield` + `NavMesh::build` can be constructed in tests without a BSP.

### Reviewed and found sound

Baseline decode (T1) and event zeroing (T2) match `sv_entities.c`/`cl_parse.c`; the pitch
unclamp (T10) is safe for movement (`pmove.c` divides pitch by 3 before the ground move);
dodge changes (T11/T12); `reanchor_prev` (T13); smoothing guard (T14); supervisor session
classification (T5); stats, scenario and CLI changes. Static ammo boxes now classify as
projectiles (model path contains "rocket"/"grenade") but the dodge requires closing velocity,
so they are inert.

---

## Step-by-Step Tasks

> **Rule B: commit at the end of every task** as `task(TN): …`, chained on the gate:
> `just all && git add <paths> && git commit …`. Tests first.

### T1: Nav graph — either-direction flat sweep, exit scans, headroom, directed test, cache v29

**Files**: `crates/world/src/navgraph.rs`, `crates/world/src/navmesh/heightfield.rs`,
`crates/world/src/build.rs`, `crates/world/src/mapcache.rs`

**What to do**:
1. `flat_hull_clear(cm, a, b)`: forward sweep, else the reverse sweep when the forward one was
   blocked without `startsolid`. Use it for the flat branch of `generate`.
2. Column exit scans (`floor_waypoints_multi`, heightfield `column_floors`) back to
   `MASK_SOLID`; the hull stand / headroom tests keep `MASK_PLAYERSOLID`.
3. Heightfield headroom: when the probe starts inside a clip slab, retry from `STEP` above the
   floor — a slab a player can step onto does not remove the cell.
4. `directed_spawn_unreachable_pairs` in `build.rs` + a pak-backed test pinning 0 on
   q2dm1/2/4/5/6/8 and the pre-existing ceilings on q2dm3 (16) and q2dm7 (8).
5. `VERSION` 28 → 29; regenerate the stock maps.

Commit: `task(T1): …`

### T2: `hybrid-segment` hands the leg to A\* when the navmesh has no route

**File**: `crates/brain/src/hybrid/segment.rs`

**What to do**: after the navmesh's `set_goal`, no usable plan → A\* owns the leg, held for
`MESH_BLIND_HOLD` ticks, then re-probed; A\* also keeps a ride edge it is executing. Replace
the test that pinned "empty mesh stays on navmesh" with one over a real mesh.

Commit: `task(T2): …`

### T3: Item-avoid list for every picker and the FSM pickup rule

**Files**: `crates/brain/src/items.rs`, `crates/brain/src/fsm.rs`,
`crates/brain/src/perception.rs`, `crates/brain/src/brains/{main.rs,q3/mod.rs,xon/mod.rs,zb2.rs}`

**What to do**: `items::ItemAvoid` — per-bot, keyed by entity number, time-boxed. An item is
avoided when the bot has stood on it without it vanishing, when the navigator has had no plan
toward it, or when it has been the goal without the bot closing on it. Pickers and the FSM skip
avoided items. Correct T3's armor comment.

Commit: `task(T3): …`

### T4: Megahealth rot is not "under fire"

**File**: `crates/qbots/src/main.rs`

**What to do**: the 1 hp/s decay above 100 health must not call `on_self_damage` (since T20
it does, painting 0.25 danger per second along the bot's own route).

Commit: `task(T4): …`

### T6: q2dm3 and q2dm7 — every spawn reaches every other (added 2026-12-04)

**Files**: `crates/world/src/navgraph.rs`, `crates/world/src/build.rs`,
`crates/world/tests/spawn_reach.rs`, brains as needed

**What to do**: the human asked for the two pre-existing gaps to be fixed in this plan. Find
the route a player actually takes between the disconnected regions on each map, add the edge
kind the generator is missing, make the brains execute it, tighten `spawn_reach.rs` to 0 for
both maps, cache version bump, live check with `spawn-to-point`.

Commit: `task(T6): …`

### T5: Live head-to-head, write down

**What to do**: fixed build vs HEAD vs pre-Plan-75 on the live server, `as` and the human's
`nm`/`sg` roster; record kills/deaths/env and the pathless share; pitfalls entries; SERIES.

Commit: `task(T5): …`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/world/src/navgraph.rs` | either-direction flat sweep; exit scan mask | P0 |
| `crates/world/src/navmesh/heightfield.rs` | exit scan mask; headroom over a clip slab | P1 |
| `crates/world/src/build.rs` | directed reachability measure + test | P0 |
| `crates/world/src/mapcache.rs` | `VERSION` 29 | P0 |
| `crates/brain/src/hybrid/segment.rs` | A\* fallback when the mesh has no route | P0 |
| `crates/brain/src/items.rs` | `ItemAvoid`; pickers take it | P0 |
| `crates/brain/src/fsm.rs` | pickup rule filtered | P1 |
| `crates/qbots/src/main.rs` | rot is not damage | P2 |

## Open Questions / Risks

1. **The reverse sweep could connect something a player cannot walk.** Mitigation: it is only
   consulted when the forward sweep did not start in solid, `segment_has_floor` still applies,
   and the node census + directed test bound the change.
2. **A\*/navmesh flapping in `sg`.** Mitigation: the hold timer; a test drives the round trip.
3. **Avoiding an item that would have been collectable a second later.** Mitigation: short
   avoid windows; the touch rule needs sustained contact.
4. **q2dm3 is a lava map**; kills are a noisy metric there. Mitigation: report the pathless
   share and env deaths alongside kills, and say what one 10-minute match can resolve.

### Follow-ups (not in this plan)

- ~~q2dm3 16/42 and q2dm7 8/30 directed-unreachable spawn pairs predate Plan 75.~~ Pulled
  into this plan as T6 at the human's request.
- `check_spawn_connectivity` should gate on the directed measure once those are fixed.
- The edge blacklist never expires within a map (Plan 75 T15); no live evidence of harm yet.
- Pure `nm` has no lifts/ladders at all; its pathless share was 43 % before Plan 75, ~40 % after.
- q2dm7 basement descent: 14/16 live (two bots fell in the slime); not chased.
- `walkable_stair`'s sub-step slicing is now overridden by `type_riser_hops` for hops; it
  still decides walk edges and may accept other geometry pmove cannot step.
- `classify_model` types ammo boxes as projectiles (inert today).

## Verification Checklist

- [x] T1: directed test green; reach table reproduced from the regenerated v29 caches
- [x] T2: `cargo test -p brain hybrid::segment` green, including the round-trip test
- [x] T3: `cargo test -p brain items` and `fsm` green; refused/unroutable item tests red first
- [x] T4: `cargo test -p qbots health_event` green with the rot case
- [x] T5: live numbers recorded; `just all` green on the pinned toolchain
- [x] T6: `spawn_reach.rs` asserts 0 unreachable pairs on q2dm3 and q2dm7
