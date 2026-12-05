# Plan 75 — Reviewed bug fixes: spawn baselines, fleet shutdown, nav-graph truth, aim pitch, edge kinds, obituaries

> **Status**: in-progress
> **Created**: 2026-12-04
> **Depends on**: N/A (touches code shipped by Plans 03, 08, 14, 53, 64, 65, 74 — all done)
> **Goal**: Land the bug fixes that survived the 2026-12-04 code review, in an order where each routing or perception change is measured before the next one lands.
> **Agent**: implementation agent (ralph-loop); live tasks (T4, T9, T17) need the human's go-ahead
> **Revised**: 2026-12-04 (pre-T1; its own commit, never an amend) — running the gate falsified
> two entries below. `rust-toolchain.toml` pins `channel = "stable"`, **not** a version, and it
> resolves here to cargo/rustc/clippy **1.100.1** (2026-11-25), not the 1.98.1 the "Gate is green
> today" Key Fact cites. On 1.100.1 `clippy --all-targets --all-features -- -D warnings` fails on
> two lints: `manual_range_contains` (`q2proto/src/frame.rs:132`, introduced by T1) and
> `needless_range_loop` (`q2proto/src/playerstate.rs:142`, pre-existing at HEAD, byte-identical per
> `git show HEAD:`). The second is cleared behaviour-preservingly in `a3ca74417`; the first is fixed
> inside T1. RULES Rule A forbids marking a task done while warnings are outstanding, and W1 is
> gated on `just all` after T4 — so a red gate at T1 reddened all 27 tasks, making this the
> critical path rather than hygiene. **Treat every gate claim in this plan as toolchain-dependent:**
> a "green" measured on a toolchain other than the one `rust-toolchain.toml` pins is not green.
> Same drift class as `completed/72_jev_decision_brain_tracker.md:239-243` (clippy 0.1.98, cleared
> in `8acd93bf4` before Plan 72's T6).

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Fix 26 reviewed defects in seven waves — the client throws away spawn baselines, one
late error kills a whole fleet, flat ground is stored as jump edges, movement traces use the
wrong contents mask, fire pitch is clamped to ±15°, edge kinds are lost after replans, and the
obituary path never fires on a real server — plus a set of small confirmed fixes.

**Deliverables**:
1. `q2proto` + `client`: spawn baselines stored and used as the delta source for new entities
2. `qbots` supervisor: a bot that ever reached `Active` is never treated as "never joined"
3. `world`: jump edges only on real drops; `MASK_PLAYERSOLID` for movement; map cache v27 → v28
4. `brain`: unclamped fire pitch, correct GL lob, dodge that respects traversal, edge kinds that
   survive replans and smoothing, a live edge blacklist, working obituaries
5. Small fixes in the scenario harness, `generate-map-cache` and `crates/tools`
6. Two live 24-bot band runs (after W3 and after W5), each with its prediction written first

**Estimated effort**: Large (4–6 days; three tasks need a live server)

---

## Context

### Where this plan comes from

Two agents reviewed the workspace independently and a third merged their findings into a 50-item
list. On 2026-12-04 every item was re-derived from the Rust source and from
`vendor/yquake2/src/`: 23 held as written, 23 were right about the code but wrong about trigger,
severity or fix, and 4 were false. The review also found 16 bugs none of the three documents
had. The working notes are in `tmp/fixes_reviewed.md`, which is gitignored and local — everything
a task needs is copied into this plan. Item ids (`F13`, `N1`, …) are kept so the notes can be
cross-referenced while they exist.

Nothing in the review was tested against a live server. Counts marked *(audit)* came from
one-off scripts over the BSPs, the map cache and `logs/`; they were not re-run for this plan and
T8 re-measures the ones that matter.

### Pre-Identified Bugs

#### Bug 1 (F13) — spawn baselines are parsed and thrown away

`crates/client/src/parse.rs:166-174` reads each `svc_spawnbaseline` and returns `SvcEvent::Nop`.
`crates/q2proto/src/frame.rs:110-117` then decodes every entity that is new to a frame from
`EntityState::default()`.

The server does not do that. It creates a baseline for every in-use edict with a model, sound or
effect (`sv_init.c:160-186`, after two `RunFrame`s) and sends a new entity as a delta **from its
baseline** (`sv_entities.c:108-113`), so every field equal to the baseline is left off the wire.
The reference client decodes against the stored baseline (`cl_parse.c:501-513`,
`CL_ParseBaseline` at `:956-966`).

Result: a map-placed item, door, plat or train that has not changed since level start arrives
as `modelindex=0, origin=[0,0,0]` on first sight and on every PVS re-entry. Players and
projectiles are not baselined in a useful way (they are created or moved after level start), so
combat works. The repo already recorded the symptom twice without naming the cause:

- `context/pitfalls.md` "func_train deck height" entry (then :807-809) — movers "arrive with **modelindex=0** (our delta-decode drops it)" (superseded 2026-12-05 by T4 — the clause is rewritten; movers DO carry modelindex)
- `context/brain_notes.md:364-365` — "many **null `[0,0,0]` world entities**"

No offline reproduction exists yet; T1 writes it as a red test first.

#### Bug 2 (N2, F2) — a bot that played for hours is "never joined"

*Pre-T5 state — T5 has landed. The citations below are anchors, not line numbers: T5 rewrote the
region they pointed at, so a number would now be a lie.*

`supervisor.rs` set `had_session = true` only when `bot_task` returned `Ok`. A comment above the
session loop already said a real session can end in `Err` (the frame-stall watchdog returns
`ConnectionReset` — anchor in `main.rs`: "server frames stalled while Active"). So: bot plays,
server stalls, the session ends in `Err`, the retry's handshake times out with `TimedOut`,
`!had_session` is still true, and strict mode (the default) took the whole fleet down through the
`if !had_session && matches!(e.kind(), …)` block — `join_failure` plus `shutdown.fire()` — that T5
replaced with `classify_session_end`.

The merged list blamed a stray ICMP packet during the connect stagger. That trigger is nearly
unreachable (preflight refuses a down server) and its proposed fix — make every recv error
retryable — would turn "port closed at start" into an endless retry loop.

#### Bug 3 (N1) — flat ground becomes jump edges

`crates/world/src/navgraph.rs:1656-1658`:

```rust
let floor_z = down.endpos[2];
let drop = an[2] - floor_z;
if !(STEP..=MAX_FALL).contains(&drop) {
```

`an` is a node origin, which sits 24 u above the floor it stands on (`floor_z + 24.0`, `:1832`).
`floor_z` is a floor surface. On level ground `drop` is 24, `STEP` is 18 (`:28`), so the test
passes and a `Jump` edge is added to any node two cells away that has no walk edge. *(audit)*:
34,911 of q2dm1's 48,250 jump edges are flat. Brains press jump on them.

#### Bug 4 (F15) — movement is traced with `MASK_SOLID`

`crates/world/src/collision.rs:22` defines the only solid mask, `CONTENTS_SOLID |
CONTENTS_WINDOW`, and all 107 uses in the workspace share it. The server moves players with
`MASK_PLAYERSOLID` (`shared.h:555-557`, `client.c:1618,2055`), which adds `CONTENTS_PLAYERCLIP`
(`0x10000`). Player-clip brushes are invisible walls and floors to us. *(audit)*: q2dm1 has 27
such brushes, q2dm4 has 125, q2dm3 has 11; on the q2dm1 cache 677 play-component nodes sit
inside one.

#### Bug 5 (N3, F21) — fire pitch clamped to ±15°, GL lob inverted

`crates/brain/src/aim.rs:96` and `crates/brain/src/brains/q3/aim.rs:166` clamp the pitch sent in
the usercmd to ±15°. Eraser clamps the bot **model's** tilt and fires along the unclamped vector
(`bot_wpns.c:364-369` then `:380` — in a gamecode bot `s.angles` is the body, not the aim). For
us the usercmd pitch *is* the aim, so an enemy 23° above is shot at 15°.

`aim.rs:83-89` adds the GL lob with the wrong sign. Our pitch is Q2's convention — negative is
up (`aim.rs:170`: `(-dir.z).atan2(…)`) — and Eraser does `angles[PITCH] -= 15 * …`
(`bot_wpns.c:1045`). We add, so the grenade is aimed 15° **down** at range. The test at
`aim.rs:319-326` asserts the wrong sign.

#### Bug 6 (N5, F19, F44c) — the edge kind is lost after a replan or a smooth

`NavigationDriver` answers "is this a jump / swim / ride / teleport edge?" from
`(prev_waypoint, current_waypoint)` (`crates/brain/src/nav.rs:290-296`). `prev_waypoint` is only
written when a waypoint is reached (`:690`) or the goal is reached (`:696`). `commit_path`
(`:255-281`) and `force_replan` (`:743-747`) do not touch it, so after any replan it names a node
from the old path and the first edge reads as `Walk`. `smooth_path`
(`crates/world/src/navgraph.rs:1015-1038`) checks geometry only and can drop the far node of a
non-Walk edge, with the same effect.

#### Bug 7 (F16) — the edge blacklist is never consulted in a fleet

`nav.rs:214-221` passes `edge_blacklist` to A\* only when there is no risk overlay. The fleet
sets an overlay every tick (`crates/qbots/src/main.rs`, anchor "nav.set_risk_overlay(overlay)"), so the fall-off-ledge edge
recorded at `nav.rs:616` is never used. The set is also unbounded.

#### Bug 8 (N7) — the obituary path is dead on a real server

`crates/brain/src/perception.rs:682-689` reads `CS_PLAYERSKINS` as an infostring and looks for
the key `name`. The server writes `name\skin` (`client.c:1870-1871`). `known_names` therefore
only ever holds our own name and `on_print` never attributes a death. The test at
`perception.rs:1195-1203` pins the invented format.

### Why one plan in waves

The fixes interact: baselines make items visible, which exposes a latent "park on a health pack"
bug; two world fixes and three brain fixes change routes, and the movement band can only say
which one hurt if they are measured apart. One plan with ordered waves and two band runs keeps
that order explicit. The rejected alternative was seven small plans; it would have lost the
ordering between them and spread one cache-version story over three trackers.

### Why the order

1. Baselines first: it is the largest correctness gap and everything item-related sits on it.
2. Fleet shutdown next: small, isolated, and it protects every later live run.
3. Nav-graph truth before any brain routing change, with its own band run.
4. Aim and dodge are independent of routing and can land any time after W1.
5. Edge kinds, blacklist and wall-replan change routing again: second band run.
6. Obituaries, then small fixes.

### Key Facts

Checked 2026-12-04 by reading the cited lines unless marked otherwise.

- **Gate is green — re-measured at T1, and the original measurement did not reproduce.**
  `cargo fmt --check` clean, `cargo test --workspace` **729 passed / 0 failed**,
  `cargo clippy --all-targets --all-features -- -D warnings` exit 0, `cargo build` exit 0 —
  on **rustc/clippy 1.100.1 (2026-11-25)**, which is what `rust-toolchain.toml` resolves to.
  Run 2026-12-04, during T1. The original bullet claimed the same result on cargo **1.98.1**;
  that toolchain is not installed here, and on 1.100.1 the claim was false — clippy flagged two
  lints (see `> **Revised**:` above). 722 was the count before T1's 7 new tests. **Always stamp a
  gate result with the toolchain it ran on.**
- **Baselines**: `MAX_EDICTS` is 1024 (`shared.h:185`). The server passes `NULL` as the delta
  source when `newnum >= sv.numbaselines` (`sv_entities.c:112`), so "no baseline → decode from
  zero" stays correct for those.
- **Level reset**: `Conn::reset_level_state` (`conn.rs:413-418`) runs on the `changing` and
  `reconnect` stufftexts and on `svc_reconnect` (`conn.rs:288,300,334`) — all before the new
  level's baselines arrive.
- **`event`**: the reference client zeroes `event` whenever `U_EVENT` is absent
  (`cl_parse.c:272-279`); our carry-through clones keep the old value (`frame.rs:102-108,128-134`).
- **Health pickup**: the server refuses a health item when `health >= max_health` unless the
  item has `HEALTH_IGNORE_MAX` (`g_items.c:842-848`). `EntityClass` has one `ItemHealth` variant
  (`perception.rs:48-59`), so stimpacks and mega cannot be told apart from medkits today.
- **`bot_task` already tracks `was_active`** (anchor "let mut was_active = false"; consumed at the two "let kind = if was_active" sites) and uses it to pick the
  error kind for a rejected or timed-out *re*-handshake — the two "let kind = if was_active" sites
  named in the line above. It does not
  reach the supervisor.
- **`nav.update(pos, None)`**: `cm` gates exactly one branch in `update`, the flat-wall replan
  (`nav.rs:642`). `main`, `q3` and `xon` pass `None` (`brains/main.rs:461`, `brains/q3/mod.rs:287,
  972,977`, `brains/xon/mod.rs:228`); `runtester` passes `Some(cm)` (`brains/runtester.rs:86`).
- **Scenario runs never call `set_risk_overlay`** (only `main.rs` does — anchor "nav.set_risk_overlay(overlay)"). The harness plans
  unweighted, the fleet weighted.
- **`path_excluding_edges` has diverged from `path_inner`**: it lacks the z-penalty at
  `navgraph.rs:1789-1790` (compare `:955-960`).
- **Cache version** is `26` (`mapcache.rs:90`). The fingerprint covers BSP checksums and
  generation constants, not code, so a generation change without a bump loads stale caches.
- **Map cache and pak are present locally**: `data/mapcache/24/`, `vendor/baseq2/`.
- **Server**: SERIES records the arena server parked on q2dm3 (`timelimit 0`). The band needs
  q2dm1 parked. Not probed for this plan.
- *unconfirmed — confirm in T10*: the exact `pmove.c` line that clamps view pitch to ±89.
- *unconfirmed — confirm in T6*: whether swim, ride or ladder nodes (which do not rest 24 u above
  a floor) reach the loop in `detect_jump_edges`.
- *unconfirmed — confirm in T24*: whether `BrainOutput` already exposes the recovery action.
  **Confirmed 2026-12-04: it did not** — F8a (`8d90f78aa`) adds `recovery_active` and wires it
  from all 7 brain impls (8 construction sites; jev delegates to its inner q3).

### Rejected Claims

Investigated and **not** to be fixed as the merged list describes. Recorded so a later pass does
not redo them.

- **"One lost frame → permanent garbage perception" (was the list's P0).** The server deltas
  from the frame we acked (`sv_user.c:686-690`, `sv_entities.c:406-422`) and we only ack frames
  we stored (`conn.rs:346-347`). Lose frame N and N+1 arrives as a delta from N−1, which we
  hold. The missing `-1` ack when `!valid` is a parity gap with no known trigger — a follow-up.
- ~~**"The clippy gate is red."** It exits 0 here (see Key Facts).~~ **This rejection was itself
  wrong — do not act on it.** On the toolchain `rust-toolchain.toml` pins (1.100.1) the gate WAS
  red on arrival: `needless_range_loop` at `q2proto/src/playerstate.rs:142`, pre-existing at HEAD
  and byte-identical there. Cleared behaviour-preservingly in `a3ca74417`; green since. Re-measure
  and stamp the toolchain rather than trusting either the strike or this line (Key Facts).
- **"Re-baseline the movement band because `farthest_reachable_spawn` falsely reports Reached."**
  The fallback returns the bot's own position (`scenario.rs:1034-1037`) but has never fired:
  *(audit)* across 6,861 archived runs the fastest `reached=1` is 3.12 s.
- **"A stray ICMP packet kills the fleet."** See Bug 2.
- **"`--jobs 0` exits 0."** It panics (`main.rs`, anchor "cs[i % n_jobs].push(m.clone())" — modulo by zero). The glob-matches-
  nothing path already returns `FAILURE`. The real silent success is a worker panic (T25).
- **F18 popularity overlay floors an edge** — needs two enemies on one node for ~17 s under
  default weights. Inert.
- **F30 zb2 stands still with no route** — it wanders on recovery's heading; the proposed fix
  panics at `zb2.rs:451`.
- **F32a jev uses a stale graph after a map change** — unreachable while `nav_driver` is `None`.
- **F49m keyboard clamp** — matches the Xonotic source.
- **"Wire `bridge_components` back in"** — it was removed on purpose (`980056703`).

**Proposed fixes that break something as written** — if these items are picked up later, do not
copy the fix from the merged list: F6 (`.or(cfg.fleet.qport_base)` does not type-check and pins
every fleet to 28000), F17 (a floor check in `connect_node_to_nearby` disconnects lifts), F24
(`<=`/`>=` trips `debug_assert!(!(retreat && chase))`), F44e (strands 18–19 u ledges), F48
(drops rim-hazard avoidance for q3/jev/xon), F50c (a 2048 cap desyncs the stream — return `Err`).

### Relation to Plan 71

Plan 71 is deferred with three open tasks in `recover.rs` and `combat.rs`. This plan does not
touch those functions and does not resume it.

---

## Step-by-Step Tasks

> **Rule B: commit at the end of every task**, as `task(TN): …`, with the tracker row in the same
> commit, chained on the gate: `just all > /tmp/gate.log 2>&1 && git add <paths> && git commit …`.
> Never batch two tasks. Tests are written first and must fail before the fix (say so in the
> tracker note if one cannot).

### Wave 1 — Perception (T1–T4)

### T1: Keep spawn baselines and delta new entities from them (F13)

**Files**: `crates/q2proto/src/frame.rs`, `crates/client/src/parse.rs`, `crates/client/src/conn.rs`

**What to do**:
1. `q2proto`: add `pub struct Baselines` (entity number → `EntityState`; `get`, `set`, `clear`).
   Cite `cl_entities[n].baseline` (`cl_parse.c:956-966`).
2. `parse_packet_entities` and `parse_frame` take `&Baselines`. A new entity decodes from its
   baseline, or from `EntityState::default()` when there is none (`sv_entities.c:112`).
3. `client`: `SvcEvent::Spawnbaseline(EntityState)` replaces the `Nop`; `Conn` owns a `Baselines`,
   stores each one in `on_payload`, passes it to `parse_frame`, and clears it in
   `reset_level_state` **and** when a `ServerData` arrives (the reference client clears state in
   `CL_ParseServerData`).
4. Fix the stale comments at `conn.rs:341-342` and `parse.rs:126-127` that say baselines stop the
   parse loop.

**Before** (`frame.rs:110-117`):
```rust
        // Delta source: the matching old entity, or a null baseline for a new entity.
        let from = if old_idx < old_ents.len() && old_ents[old_idx].number == newnum {
            let e = old_ents[old_idx].clone();
            old_idx += 1;
            e
        } else {
            EntityState::default()
        };
```

**After**:
```rust
        // Delta source: the matching old entity, else this entity's spawn baseline
        // (`sv_entities.c:108-113` sends a new entity relative to `sv.baselines[newnum]`;
        // `cl_parse.c:501-513` decodes against it), else zero when it has none.
        let from = if old_idx < old_ents.len() && old_ents[old_idx].number == newnum {
            let e = old_ents[old_idx].clone();
            old_idx += 1;
            e
        } else {
            baselines.get(newnum).cloned().unwrap_or_default()
        };
```

**Before** (`parse.rs:166-174`):
```rust
        SvcOp::Spawnbaseline => {
            // Parse and discard: the bot gets all entity state from game frames.
            // We still need to advance the cursor so we don't miss the "precache"
            // stufftext that comes after the last baseline batch.
            let null = EntityState::default();
            let (number, bits) = EntityState::parse_bits(r)?;
            EntityState::read_delta(r, &null, number, bits)?;
            SvcEvent::Nop
        }
```

**After**:
```rust
        SvcOp::Spawnbaseline => {
            // `CL_ParseBaseline` (`cl_parse.c:956-966`): a full state, delta'd from zero.
            // The frame decoder needs it — the server omits every field of a new entity
            // that still equals its baseline.
            let null = EntityState::default();
            let (number, bits) = EntityState::parse_bits(r)?;
            SvcEvent::Spawnbaseline(EntityState::read_delta(r, &null, number, bits)?)
        }
```

**Tests** (red first; follow the `Writer` fixtures at `frame.rs:191-243`):
1. `new_entity_decodes_from_baseline`: baseline `{number 5, modelindex 7, origin (100,200,300)}`;
   a packet whose entity 5 carries only `U_OLDORIGIN` decodes with that modelindex and origin.
   **Fails today** (decodes zeros).
2. `new_entity_without_baseline_decodes_from_zero`: same packet, empty table → today's result.
3. `client`: a payload with `svc_spawnbaseline` followed by a frame yields the baseline's fields
   in `conn.frame`; a level reset empties the table.

**Verify**: `cargo test -p q2proto baseline && cargo test -p client baseline`, then `just all`.

**Commit**: `task(T1): keep spawn baselines and delta new entities from them`

### T2: Zero `event` on carried-through entities (N12)

**File**: `crates/q2proto/src/frame.rs`

**What to do**: in both carry-through loops (anchor: "e.event = 0") set `e.event = 0`. The
server omitted the entity, so it has no event this frame (`cl_parse.c:272-279`). Latent today —
nothing reads `event` — but T1 makes item-respawn events reachable.

**Before** (`frame.rs:102-108`):
```rust
        while old_idx < old_ents.len() && old_ents[old_idx].number < newnum {
            let mut e = old_ents[old_idx].clone();
            e.old_origin = e.origin;
            e.old_origin_explicit = false; // client-filled, and a zero delta anyway
            out.push(e);
            old_idx += 1;
        }
```

**After**: the same loop with `e.event = 0; // events last one frame (cl_parse.c:272-279)`
added after the `old_origin_explicit` line, and the same line in the trailing loop.

**Test**: an old entity with `event = 3` carried through an empty delta comes out with `event == 0`.

**Verify**: `cargo test -p q2proto carried`, then `just all`.

**Commit**: `task(T2): events do not survive a carried-through entity`

### T3: Do not walk to health the server will refuse (N6)

**Files**: `crates/brain/src/fsm.rs`, `crates/brain/src/items.rs`

> **Revised at T3** — two more files, because the shared predicate needs a neutral home:
> `crates/brain/src/perception.rs` (gains `DEFAULT_MAX_HEALTH` + `health_wanted`, beside
> `is_low_health`) and `crates/brain/src/brains/jev/pads.rs` (its local `FULL_HEALTH` becomes
> `pub use crate::perception::DEFAULT_MAX_HEALTH as FULL_HEALTH`, so the number exists once;
> `FULL_ARMOR` **stays**, labelled jev policy rather than a server rule). Verified safe to alias:
> `FULL_HEALTH` has zero occurrences outside `pads.rs`.

**What to do**: once T1 lands, health packs are visible. `fsm.rs:147-158` sends a roaming bot to
the nearest `ItemHealth` with no need check, and `items.rs:186-201,213-258` rate health at full
health. The server refuses the pickup (`game/g_items.c:842-848` — **not** `server/`, which has no
`g_items.c`), so the bot stands on the pad. Skip `ItemHealth` when `health >= 100` in all three
pickers. Stimpacks and mega are takeable at full health but share the class; losing them at full
health is accepted here and listed as a follow-up.

> **Revised at T3 (2026-12-04)** — the premise held; four details did not, and all four are
> corrected in the code and the tracker rather than left for a later pass to rediscover:
> 1. **The path** is `vendor/yquake2/src/game/g_items.c`, not `server/`.
> 2. **The threshold is `other->max_health`, not 100** (`g_items.c:844`). It defaults to 100
>    (`game/player/client.c:888`) and is *not* wire-visible; `Pickup_AncientHead` raises it by 2
>    with no deathmatch guard (`:269-276`). So 100 is a documented **proxy**, shipped as
>    `perception::DEFAULT_MAX_HEALTH` + `health_wanted(health)`.
> 3. **It is four guard sites, not three.** `fsm.rs` has three `ItemHealth` sites, and `flee()`
>    (`:184`) *is* reachable at full health: `transition`'s final match is
>    `Self::Flee | Self::Pickup { .. } => {}` with no fallthrough, so `Flee` has no exit rule and
>    persists across ticks. `fsm.rs:74` (transition→Pickup) needs nothing — `BehaviorIntent::
>    should_pickup` is write-only, zero readers.
> 4. **Filter, do not re-weight.** Zeroing `val` still wins `max_by` when every candidate is zero,
>    so a health-pad-only scene would return `Some((_, ItemHealth))` and its test would pass while
>    the bug shipped. `health_pack_only_at_full_health_is_not_a_goal` is the test that catches it.
>
> The accepted loss is real and now precisely sourced: two of the four health items set
> `HEALTH_IGNORE_MAX` — the Stimpack (`item_health_small`, `:2641`) and mega health
> (`item_health_mega`, `:2689`) — and all four classify to the single `EntityClass::ItemHealth`.
> A model-aware skip would need a model string on `PerceivedEntity`, which it does not carry.
> `jev/pads.rs`'s `slot()` (anchor "hp < FULL_HEALTH") already ships the same conservative miss, so T3 aligns `main` with behaviour
> the repo already has rather than regressing it.

**Before** (`fsm.rs:147-153`):
```rust
    fn roam(&self, view: &Worldview) -> BehaviorIntent {
        // Seek nearest roam node or random item
        let goal = view
            .nearest_item(crate::perception::EntityClass::ItemHealth)
            .or_else(|| view.nearest_item(crate::perception::EntityClass::ItemArmor))
            .map(|item| NavGoal::Position(item.origin));
```

**After**:
```rust
    fn roam(&self, view: &Worldview) -> BehaviorIntent {
        // The server refuses health at full health (`g_items.c:842-848`), so a full-health
        // bot sent to a health pack stands on it forever.
        let wants_health = view.self_state().health < 100;
        let goal = wants_health
            .then(|| view.nearest_item(crate::perception::EntityClass::ItemHealth))
            .flatten()
            .or_else(|| view.nearest_item(crate::perception::EntityClass::ItemArmor))
            .map(|item| NavGoal::Position(item.origin));
```

**Tests**: full-health view with a health pack and an armor shard → roam goal is the armor;
health 60 → the health pack; `best_item_goal` and `best_item_goal_weighted` never return
`ItemHealth` at health 100.

> **Revised at T3** — the first two hold for `roam` only, and the third needs a different fixture.
> `roam` is **lexicographic** (`nearest_item(ItemHealth)` first, then armor) with no value model,
> so both orderings hold regardless of distance. The **value pickers cannot express "health 60 →
> the health pack"** against a scene that also holds a shard: `items.rs:194` applies the low-health
> ×2 to `ItemHealth | ItemArmor` *equally* over base values Armor 4.0 vs Health 2.0, so armor wins
> at **every** health value. Asserting it would fail; tuning distances until it passed would write a
> brittle test that proves nothing. Shipped instead — health-only fixtures for the positive cases,
> plus `armor_outranks_health_at_every_health_value` pinning the pre-existing ranking so nobody
> "repairs" the impossible test, and `armor_is_never_refused_at_full_health` pinning that
> `Pickup_Armor` has no max check (`g_items.c:908+`) against someone copying jev's `FULL_ARMOR` pad
> policy in as a server rule.

**Verify**: `cargo test -p brain health`, then `just all`.

> **Revised at T3 — this Verify line is a false green; do not use it.** It is not zero tests (the
> T2 case): `health` matches **8 pre-existing tests, none of which test N6** —
> `powerup_outranks_health`, `low_health_triggers_flee`, `health_armor_value_pins`,
> `hurt_bot_prefers_close_health`, `jev_pads_railgun_holder_gets_no_weaker_weapon_and_full_bot_no_health`,
> `railgun_full_health_presses`, `shotgun_healthy_is_boundary_50`,
> `healthy_blaster_engages_q2_deviation`. It prints `8 passed`, looks like coverage, and T3 could
> ship with zero N6 tests. The worst match, `fsm.rs`'s `low_health_triggers_flee`, was a **tautology**
> — `assert_eq!(BehaviorState::Flee, BehaviorState::Flee)` under *"For now, just verify the state
> exists"* — counted as evidence. Naming tests so they happen to contain "health" is a contract that
> breaks on the first rename, so **run the crate and assert the new tests appear by name**:
> `cargo test -p brain` and check the run lists `health_pack_only_at_full_health_is_not_a_goal`,
> `hurt_bot_still_targets_a_health_pack`, `armor_is_never_refused_at_full_health`,
> `armor_outranks_health_at_every_health_value`,
> `roam_targets_health_only_when_the_server_will_take_it`,
> `flee_stops_pointing_at_health_once_the_server_refuses_it` and
> `armor_is_still_a_roam_goal_at_full_health`. Then `just all`.

**Commit**: `task(T3): full-health bots do not target health packs`

### T4: Confirm baselines on a live server; correct the two notes (live)

**Files**: `context/pitfalls.md`, `crates/qbots/src/main.rs` (the `QBOTS_OBSERVE_MOVERS`
diagnostic comment — anchor: "QBOTS_OBSERVE_MOVERS set, log MOVING"),
`context/brain_notes.md`

**What to do**: needs the human's go-ahead. With the post-T1 binary run
`QBOTS_OBSERVE_MOVERS=1 cargo run -p qbots -- connect-one` for about a minute on a map with
movers (q2dm3 as parked is fine). Then rewrite `pitfalls.md:807-809` (movers do carry a
modelindex; the old note described this bug), fix the `main.rs` comment, and add a dated
`brain_notes.md` entry. Re-read Plan 74's "PVS does not carry a pad" conclusion and note in the
tracker whether it still stands.

**Expected observation** (written 2026-12-04): moving brush entities log `mi > 0` and a model
name `*N` instead of `mi=0` / `*?(brush)`. If they still log `mi=0`, T1 is wrong or the server
sends movers differently than the vendor source says — stop and record it; do not edit the notes.

**Verify**: the log lines pasted into the tracker Evidence table; `just all`.

**Commit**: `task(T4): live check — movers carry their modelindex; notes corrected`

**Landed 2026-12-05** — ran on the human's go-ahead; parked q2dm3, 80 s, server restored + verified.
**599 MOVER samples, three movers (ent 146/147/155 = mi 4/5/11 = `*3`/`*4`/`*10`), every one `mi > 0`
with a resolved `*N` name — prediction confirmed, zero counterexamples.** Evidence rests on the
positive side (the `nonzero` filter would have dropped pre-T1 `[0,0,0]` decodes; `*?(brush)` is the
same predicate as `mi=0`, not a second confirmation). Notes corrected: pitfalls (a)/(b) rewritten
with the measured deltas (x=0/z=9 constant, Y ping-pong [217,265] — the old ≈[0,Y,0]/0..384 predates
T1, recorded as deltas, not "re-confirmed"); `main.rs` diagnostic comment corrected in place;
brain_notes bullet appended to the 2026-12-05 section superseding the 2026-06-19 QUAD REACHED bullet
(dated log not rewritten); `frame.rs` `Baselines` doc anchors re-pointed (it quoted both stale spots
by line number). PVS-pad: re-read, **stands — not re-measured** (T1 client-side; PVS server-side).
F44a resolved. W1 forward clause discharged. Full record: tracker T4 row + Evidence + Deviations.
Plan stands at **26/27** — only the T9 gate-form remains, the human's.

**Wave 1 exit gate**: `just all` green; T4 observed, or T4 marked `blocked` with the reason and
the notes left untouched.

### Wave 2 — Fleet (T5)

### T5: A bot that ever reached Active is not "never joined" (N2, F2)

**Files**: `crates/qbots/src/stats.rs`, `crates/qbots/src/main.rs`, `crates/qbots/src/supervisor.rs`

**What to do**:
1. `FleetStats`: `mark_joined(name)` and `has_joined(name)` (a flag on the per-bot entry).
2. `bot_task`: call `stats.mark_joined(name)` where `was_active` first becomes true — **three**
   sites, not two (revision note 3), all behind one `note_active` helper. Cited by symbol, not by
   line: the helper name localizes all three and a number here would rot on the next insertion.
3. Supervisor: after every task end, `had_session |= shared.stats.has_joined(&name)`. Move the
   fatal/retry/drop decision into a pure function (`classify_session_end(kind, had_session,
   loose_botcap)`) so it can be unit-tested, as `scenario.rs` does for its verdict.
4. Fix the comment that said `Ok` is what marks a session. Done — it now states that `Ok` alone
   was **not** enough and that `had_session` is re-derived from `FleetStats::has_joined` on every
   pass, making it a cache rather than a latch (anchor: "a cache, not a latch").

No separate F2 change is needed: once `had_session` is true, a `ConnectionRefused` from
`sock.recv` (anchor: "res = sock.recv(&mut buf)") falls through to the normal retry. Before
`Active` it stays fleet-fatal, which is Plan 53's intent.

**Before** (pre-T5 — T5 replaced this block, so it carries no line number by design; the snippet
below *is* the anchor):
```rust
        match result {
            Ok(()) => {
                had_session = true;
                tracing::info!(%name, "bot task exited");
            }
```

**After**:
```rust
        // A session is real once the bot reached Active, however the task then ended —
        // the stall watchdog and a server restart both end a genuine session in `Err`.
        had_session |= shared.stats.has_joined(&name);
        match result {
            Ok(()) => {
                had_session = true;
                tracing::info!(%name, "bot task exited");
            }
```

**Tests**: `classify_session_end` — `TimedOut` + never joined + strict → fleet-fatal; `TimedOut`
+ joined → retry; `ConnectionRefused` + joined → retry; never joined + loose → drop this bot;
`ConnectionReset` → retry in every case. `FleetStats::has_joined` false until marked, and it
survives `register` being called again.

**Verify**: `cargo test -p qbots session_end` → **8 passed**, `cargo test -p qbots has_joined` →
**3 passed**, `cargo test -p qbots note_active` → **1 passed**, then `just all`.

> **Revised at T5 (2026-12-04)** — the premise held and the fix was necessary, but seven details
> did not, and all seven are corrected in the code rather than left for a later pass:
> 1. **The Verify line above is a false green.** `session_end` matched **zero** tests in
>    `crates/` before this commit, and a 0-match run prints `0 passed` and still **exits 0**.
>    The looser token `active` is the trap in the other direction — it matches exactly one
>    unrelated test (`beacon.rs:785 the_active_bot_guard_counts_down_on_drop`). Corrected form:
>    `cargo test -p qbots session_end` **must print `8 passed`** and
>    `cargo test -p qbots has_joined` **must print `3 passed`** — the *count* is the assertion,
>    never the exit code, and the test names carry the filter token on purpose.
>    **This is the third occurrence in this plan** (T2's `carried` matched 0, T3's `health`
>    matched 8 unrelated tests including a tautology). T20's `health_event` Verify line and T24's
>    `low_power` Verify line **also match zero today** — both verified, both must be fixed by their
>    own tasks, and T27 should harvest the pattern into `pitfalls.md`.
> 2. **"A flag on the per-bot entry" is ambiguous and the literal reading is wrong.** A `joined`
>    field on `BotTally` would force `totals()` to invent a fleet-wide meaning for a bool (any?
>    all? 24?) and would grow a column into the frag scoreboard nobody asked for. Shipped as a
>    separate `joined: Arc<Mutex<HashSet<String>>>` on `FleetStats` instead. The two key spaces
>    need no reconciliation: a name absent from `joined` reads `false`, which is the correct
>    answer for a registered-but-never-connected bot, so `register` deliberately does nothing here.
>    `stats.rs`'s module doc now states the lock rule that makes three mutexes deadlock-free.
> 3. **Two mark sites are not enough — there is a third, and it is the one that matters.**
>    `ConnState::Active` is set at `client/src/conn.rs:277` **inside** `on_recv`'s
>    `SvcEvent::ServerData` arm, while `main.rs`'s recv arm reads `prev_state` *before*
>    `on_recv`. So the packet that **promotes** us marks nothing, and the next event can be
>    `sock.recv` → `let n = res?;` → `Err(ConnectionRefused)` (ICMP port-unreachable, i.e. a
>    server restart) before the 100 ms ticker fires — a bot that had just joined still classed as
>    never-joined, which is the bug this task exists to close. Marked at the promotion point too.
> 4. **The mark must be guarded, or it is a hot-path regression.** Every writer in `stats.rs`
>    does `entry(name.to_string())`, so an unguarded per-tick mark would be ~480 lock
>    acquisitions *and* String allocations per second across 24 bots on one shared mutex —
>    undoing the memoized per-tick configstring clone in `bot_task` (anchor: "Memoized
>    configstring clone") and breaking
>    `stats.rs`'s stated no-contention invariant. All three sites now go through one
>    `note_active` helper that owns the `!was_active` guard **internally**, so a caller cannot
>    reorder it below a `was_active` write and silently disable it. That guard is the only
>    fragile line in the change, so `FleetStats::joined_count()` is logged in the fleet heartbeat
>    as its detector: `bots=N` with `joined=0` means it stopped firing.
> 5. **`SessionEnd::Retry` carries a `SessionWhy`.** Before T5 the retry branch's only
>    observable difference between "retryable because this bot had a real session" (the N2 case)
>    and "retryable because the kind was never fatal" was the `ErrorKind` buried in the message,
>    so a future "why didn't my fleet fail loudly?" was unanswerable from the log. Existing
>    message strings are kept verbatim so past `rg "failing the fleet"` still hits old archives.
> 6. **`SessionWhy::HadSession` means "the mark is what saved this bot", not "this bot had a
>    session".** The first cut returned `Retry(HadSession)` for *any* kind when `had_session` was
>    true — including `ConnectionReset`, which was never in the fatal set, so the mark did not
>    cause the retry. An operator filtering `why=HadSession` to answer "which of my bots hit a
>    fatal error?" got a list padded with cases that always retried anyway — a wrong answer to
>    the exact question the enum exists to answer. Fixed by hoisting the fatal-set predicate into
>    a `join_kind` local (it decides *both* whether this is fatal and whether `had_session` is the
>    reason for the retry) and reporting `HadSession` only when `had_session && join_kind`.
>    `session_end_connection_reset_retries_when_never_joined` now asserts `Kind` for **both**
>    values of `had_session`; the three genuine N2 tests (`ConnectionRefused`/`TimedOut` + joined)
>    are unaffected because those kinds are in the fatal set. Caught by neckbeard reading the
>    enum's own doc against the call site — the doc and the code disagreed, and the test had
>    pinned the code's version.
> 7. **Visibility and the one offline pin on the helper.** `SessionEnd`/`SessionWhy` are
>    `pub(crate)`, not `pub`: nothing outside the crate can name them in a binary crate, and
>    `pub(crate) enum GroupChar` is the file's existing convention. Added
>    `note_active_marks_only_on_active` — nothing outside `bot_task`'s select loop calls the
>    helper and that loop needs a real socket, so this is the only offline coverage it gets. If a
>    future edit makes the body unconditional, `was_active` is set on a non-Active observation and
>    Plan 64's kind selection changes silently, with no test noticing. The "once per task
>    invocation" property needs no counter: it is structural, because the guard lives inside the
>    helper.
>
> **Not done, deliberately:** the `Ok(())` arm still sets `had_session = true` unconditionally,
> which is knowingly loose (`bot_task` returns `Ok` for a clean `svc_disconnect` that can in
> principle precede Active, and for the shutdown path). Tightening it would move fatality in the
> **opposite** direction of this task's purpose and is not testable through `classify_session_end`,
> which only ever sees `Err`. → Open Question below.

**Commit**: `task(T5): a bot that reached Active is never classed as a failed join`

### Wave 3 — Nav-graph truth (T6–T9)

### T6: Jump edges only where the floor really drops (N1)

**Files**: `crates/world/src/navgraph.rs`, `crates/world/src/mapcache.rs`

**What to do**: compare floor to floor. First confirm which node kinds reach the loop (see Key
Facts); if water or ride nodes do, skip them or document why the 24 u offset holds for them.
Bump `VERSION` to 27 with a comment in the existing style.

**Before** (`navgraph.rs:1656-1660`):
```rust
                    let floor_z = down.endpos[2];
                    let drop = an[2] - floor_z;
                    if !(STEP..=MAX_FALL).contains(&drop) {
                        continue; // not a meaningful downward ledge
                    }
```

**After**:
```rust
                    let floor_z = down.endpos[2];
                    // A node origin sits 24 u above its floor (`floor_z + 24.0` where nodes
                    // are sampled). Compare floor with floor: measured from the origin, level
                    // ground read as a 24 u "drop" and passed the STEP test.
                    let drop = (an[2] + HULL_MINS[2]) - floor_z;
                    if !(STEP..=MAX_FALL).contains(&drop) {
                        continue; // not a meaningful downward ledge
                    }
```

**Tests**: a flat synthetic floor → `detect_jump_edges` returns 0 (**fails today**); a ledge still
yields a jump edge; a water node is skipped as a launch point; a dry node may still land on water.
Use the synthetic-`CollisionModel` style of the existing `detect_jump_edges_adds_ledge_drop` test.

> **Verify revision (2026-12-04, written during T6).** The line below was `cargo test -p world
> jump` with no expected count — the same false-green shape as T3/T5: `jump` matched **1**
> pre-existing test, so it exited 0 with nothing new written. Replaced with a named set and a
> count. `jump_edge` is the tighter token: it excludes a future `jump_down_link` test, which is the
> right exclusion for this task.
>
> **Verify**: `cargo test -p world jump_edge` → **5 passed** —
> `detect_jump_edges_adds_ledge_drop` (pre-existing),
> `detect_jump_edges_flat_floor_adds_none`, `detect_jump_edges_skips_water_nodes`,
> `detect_jump_edges_dry_node_may_land_on_water`,
> `detect_jump_edges_hull_rest_node_still_jumps` (all four new). **Fewer than 5 means a test was
> not written** — the count is the assertion, never the exit code. Then `just all` →
> **753 passed / 0 failed**.

**Verify**: `cargo test -p world jump`, then `just all` (pak-gated tests run when
`vendor/baseq2` is present — it is).

**Commit**: `task(T6): jump edges need a real drop (floor to floor); cache v27`

### T7: Movement traces use `MASK_PLAYERSOLID` (F15)

**Files**: `crates/world/src/collision.rs`, `crates/world/src/navgraph.rs`,
`crates/world/src/navmesh/heightfield.rs`, `crates/world/src/navmesh/polymesh.rs`,
`crates/world/src/build.rs`, `crates/world/src/deadly.rs`, `crates/brain/src/{nav,recover,hazard,
pursuit,stall,recorder,xonnav}.rs`, `crates/brain/src/brains/{zb2.rs,xon/mod.rs}`,
`crates/world/src/mapcache.rs`

**What to do**:
1. Add `CONTENTS_PLAYERCLIP = 0x10000`, `CONTENTS_MONSTER = 0x2000000` and `MASK_PLAYERSOLID`
   (`shared.h:522,555-557`) beside `MASK_SOLID`.
2. Classify each of the 107 `MASK_SOLID` uses with one rule and record the per-file counts in
   the tracker: **"can a player's hull stand or move here?" → `MASK_PLAYERSOLID`**; **sight,
   shot and splash traces → unchanged**. That keeps `los.rs`, `aim.rs`, `brains/q3/aim.rs` on
   `MASK_SOLID`.
3. Include the two `point_contents & MASK_SOLID` loops (`navgraph.rs:1857`,
   `navmesh/heightfield.rs:278`).
4. Bump `VERSION` to 28.
5. `crates/tools` binaries are diagnostics: switch them only where they claim to reproduce
   generation.

**Before** (`collision.rs:21-22`):
```rust
/// Solid + window: the mask for "is this blocking movement?".
pub const MASK_SOLID: i32 = CONTENTS_SOLID | CONTENTS_WINDOW;
```

**After**:
```rust
/// Solid + window (`shared.h:554`): what blocks sight and shots. NOT what blocks a player —
/// use [`MASK_PLAYERSOLID`] for anything a hull stands on or moves through.
pub const MASK_SOLID: i32 = CONTENTS_SOLID | CONTENTS_WINDOW;
/// `CONTENTS_PLAYERCLIP` (`shared.h:522`): invisible brushes that block players only.
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;
/// `CONTENTS_MONSTER` (`shared.h`): never set in a BSP; kept for mask parity.
pub const CONTENTS_MONSTER: i32 = 0x0200_0000;
/// `MASK_PLAYERSOLID` (`shared.h:555-557`): the mask the server moves players with
/// (`client.c:1618,2055`).
pub const MASK_PLAYERSOLID: i32 =
    CONTENTS_SOLID | CONTENTS_PLAYERCLIP | CONTENTS_WINDOW | CONTENTS_MONSTER;
```

**Tests**: a synthetic model with one `CONTENTS_PLAYERCLIP` brush — a hull trace with
`MASK_PLAYERSOLID` stops at it, with `MASK_SOLID` passes through; a constant-pin test against the
vendor values (the style Plan 17 introduced).

> **Verify revision (2026-12-04, written during T7).** `cargo test -p world playerclip` matches
> exactly **1** test — the new one — so unlike T6's `jump` it is not a false green today. It is
> still a bare filter with no count, and the count is the assertion.
>
> **Verify**: `cargo test -p world playerclip` → **1 passed**
> (`playerclip_blocks_hull_but_not_sight`); `cargo test -p world vendor_constants` → **1 passed**.
> Both together prove the mask plumbing and the vendor parity. Then `just all` → **754 passed / 0
> failed**. Neither count is the interesting part — see the census below, which is the only
> evidence that T7 does anything on a real map.

**Verify**: `cargo test -p world playerclip`, then `just all`.

**Commit**: `task(T7): movement traces use MASK_PLAYERSOLID; cache v28`

### T8: Regenerate all eight maps and record what changed (measurement)

**Files**: tracker Evidence only (`data/mapcache/` is gitignored)

**What to do**: `just mapcache`. Record per map: ok/fail, node count, edge count, jump-edge
count, connectivity warnings, spawns connected. For q2dm1 also record the count from the v26
cache (regenerate once from the commit before T6 into a scratch `--out-dir` if the old cache is
gone).

**Expected observation** (written 2026-12-04): 8/8 maps generate with zero connectivity
warnings. q2dm1 jump edges fall from about 48,250 to about 13,000 (the audit's 34,911 flat ones
removed). Node counts fall slightly on q2dm1, q2dm3 and q2dm4 (nodes inside clip brushes).
**If a map loses spawn connectivity, stop**: flat jump edges or clip-blind walk edges were
hiding a missing connection. Record which component split and where; do not loosen a threshold
to get the count back.

**Verify**: the table in the tracker; `cargo test -p world` green.

> **Measurement requirements (written 2026-12-04, during T6).** Three things T8 cannot skip, all
> discovered while implementing T6.
>
> **1. Precondition — the jump-edge count must NOT come from a bot run.** `supervisor.rs` logs
> `jump_edges = built.added_jumps` in its "nav graph ready" line, and that field reads **0 always
> in production**: the supervisor calls `world::cached_map_nav`, which is *load-only* (a cache miss
> is an `Err`, not a regeneration), and the cache-hit branch hardcodes `let added_jumps = 0;`
> because the graph arrives already built. Only `generate_map_nav` computes a real number. So take
> the count from `qbots generate-map-cache` / `nav-debug`, and treat any `jump_edges=0` in a bot
> log as "this line is blind", not "this map has no jump edges". T6 added
> `NavGraph::jump_edge_count()` — correct on both the live and cache-load paths, because
> `jump_triples` is serialized and restored — for exactly this. Wiring it into `nav_debug`'s
> existing `info!` is a T8 change, not a T6 one.
>
> **2. The spawn-connectivity gate is the pass/fail, not the edge count.** Record
> `(in_largest, total_spawns)` per map **before and after**. AGENTS.md is explicit that all spawn
> points on all q2dm\* maps are mutually accessible, so any map whose `in_largest` drops is a
> regression regardless of how the jump count moved. Also record `jump_bridged` and `rescued`
> before/after: if `jump_bridged` rises while `in_largest` falls, the pipeline is *not*
> self-correcting and the regression is otherwise silent — `rescue_stranded_spawns` rescues
> **spawns only**, so a stranded non-spawn node is invisible to that number.
>
> **3. "Jump edges" is not purely `detect_jump_edges`' output.** `build.rs` runs
> `detect_jump_edges` → `bridge_components_via_jump` → `rescue_stranded_spawns`, and the latter two
> insert into the same `jump_edges` set. Any A/B must say which passes it disabled. The honest
> comparison for T6's claim needs no new instrumentation: regenerate q2dm1's cache with the fix
> stashed and with it applied, and compare `edges=`, `in_largest=`, and the movement `effective
> R/C`. (`QBOTS_NO_JUMP` as a permanent knob is optional and is a *different* experiment —
> disabling all three passes is not a walk-only baseline of T6's change.)
>
> **The "Expected observation" numbers above are estimates and T6 disproved one of them.** The
> flat-floor unit test with 4 collinear nodes yields **6** edges under the bug (3 adjacent pairs ×
> 2 directed edges) and 0 after — the `STEP * 2` horizontal gate filters most directions, so a flat
> tile contributes roughly one edge per neighbour pair, not one per direction. Measure; do not
> reconcile against 48,250/13,000 unless the measurement says so.

**Commit**: `task(T8): map cache v28 regenerated — edge counts recorded`

### T9: Movement band after the world fixes (live)

**Files**: tracker Evidence only

**What to do**: needs the human's go-ahead **and q2dm1 parked with no other players** (the
arena server was left on q2dm3 — the human parks the map; an agent rcon was refused before).
Commit the prediction to the tracker first, then run one 24-bot batch:
`cargo run -p qbots --release -- spawn-to-spawn --count 24`. Read `effective R/C` as
`CLAUDE.md` § Movement Testing defines it.

**Expected observation** (written 2026-12-04): effective 13–16 of 24 with 0 deferred, and fewer
`A` (airborne) frames per run than a pre-T6 log, because bots stop hopping on level ground.
Below 13/24 with 0 deferred is an investigation, not a tuning job: re-run once, then bisect T6
against T7 by building each commit. A LOW POWER batch is void — fix the server and re-run.

**Verify**: the batch's summary line and the per-run flag counts in the tracker.

**Commit**: `task(T9): band after nav-graph fixes — <R>/<C>`

**Wave 3 exit gate**: T8 shows 8/8 connected; T9 is inside or above the band, or the regression
is written up and the human has decided whether to continue.

### Wave 4 — Aim and dodge (T10–T12)

### T10: Fire along the real pitch; lob grenades up (N3, F21)

**Files**: `crates/brain/src/aim.rs`, `crates/brain/src/brains/q3/aim.rs`

**What to do**: replace the ±15° clamp with the view-pitch limit the server enforces (±89;
confirm the `pmove.c` line and cite it). Subtract the lob. Three tests pin the old behaviour
(`aim.rs:308-317`, `:319-326`, `:363`; `q3/aim.rs:215`) — rewrite them and say in the commit
message that they asserted the bug.

**Before** (`aim.rs:83-96`):
```rust
    let pitch = if matches!(weapon, Weapon::GrenadeLauncher) {
        let lob = if range >= 384.0 {
            15.0
        } else {
            15.0 * (2.0 * range / 384.0 - 1.0)
        };
        pitch + lob
    } else {
        pitch
    };

    // Eraser clamps aim pitch to ±15° (`:368`). Apply after the GL lob so a
    // maximum lob still respects the cap.
    (yaw, pitch.clamp(-PITCH_CLAMP_DEG, PITCH_CLAMP_DEG))
```

**After**:
```rust
    let pitch = if matches!(weapon, Weapon::GrenadeLauncher) {
        let lob = if range >= 384.0 {
            15.0
        } else {
            15.0 * (2.0 * range / 384.0 - 1.0)
        };
        // Q2 pitch is negative-up (see `vec3_to_angles`); Eraser SUBTRACTS the lob
        // (`bot_wpns.c:1045`) to aim higher at range.
        pitch - lob
    } else {
        pitch
    };

    // Eraser's ±15° (`bot_wpns.c:368`) limits the bot MODEL's tilt; it fires along the
    // unclamped vector (`:364-365`, `:380`). Our usercmd pitch IS the aim, so the only
    // limit is the server's view-pitch clamp.
    (yaw, pitch.clamp(-MAX_VIEW_PITCH_DEG, MAX_VIEW_PITCH_DEG))
```

**Tests**: target 45° above → pitch ≈ −45 (**fails today**, gives −15); GL at 500 u level →
pitch ≈ −15 (up); GL at point-blank → positive (down), as Eraser.

> **Verify revision (2026-12-04, written during T10).** `cargo test -p brain aim` matches **28**
> tests today, so unlike T3/T5/T6 it is not a false green — but it is still a bare filter with no
> count, and the count is the assertion.
>
> **Verify**: `cargo test -p brain` — **no filter**, full crate. Aim is pure arithmetic and the suite
> is cheap, so there is no filter that can silently match nothing. Then `just all` → **755 passed /
> 0 failed**. The load-bearing check is not any single count but the **mutation run**: revert
> `pitch - lob` → `pitch + lob` and `MAX_VIEW_PITCH_DEG` 89 → 15, and exactly **4** tests must fail
> (the three rewritten ones plus `elevated_enemy_is_aimable_up_to_the_server_limit`) with 23 still
> passing. A rewritten test that does not fail on the old code is a tautology, which is the exact
> defect T10 exists to remove.

**Verify**: `cargo test -p brain aim`, then `just all`.

**Commit**: `task(T10): fire along the real pitch; GL lob aims up (tests asserted the bug)`

### T11: Dodge does not override a traversal (F25)

**File**: `crates/brain/src/brains/main.rs`

**What to do**: the dodge at `:813-835` runs after `traverse.apply` with no gate; on a boarded
train any strafe slides the bot off, and the jump fires even when the strafe was hazard-
cancelled. Skip the dodge while the traversal executor owns movement this tick. `gates` is
scoped inside the nav block (`:731`), so either hoist it or keep the result of `apply(..)` in a
local, as `xon` does. Check `q3` and `zb2` for the same shape and fix them in this task if they
have it.

**Before** (`brains/main.rs:813-814`):
```rust
        let dodge = self.danger.evaluate(view, self.skill.combat());
        if dodge.is_active() {
```

**After**:
```rust
        let dodge = self.danger.evaluate(view, self.skill.combat());
        // A ride, ladder or swim leg owns the legs: a strafe on a moving train is a fall
        // into whatever the train crosses (Plan 43's zero-input carry).
        if dodge.is_active() && !traversal_owns_movement {
```

**Test**: a brain tick with an incoming rocket while the executor reports a boarded ride →
`side == 0`, no jump; the same tick without the ride → a strafe.

**Verify**: `cargo test -p brain dodge`, then `just all`.

**Commit**: `task(T11): projectile dodge yields to ride/ladder/swim legs`

### T12: Only rockets trigger the dodge jump (F26)

**File**: `crates/brain/src/danger.rs`

**What to do**: the comment at `:114-116` says "only jump for rockets", but `best` carries
`(score, side)` and `best_is_rocket_jump` (`:131-134`) never sees the threat kind. Carry it.

**Before** (`danger.rs:107-121`):
```rust
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, side));
            }
        }

        match best {
            Some((_, dir)) => {
                // Jump on the dodging frame to clear splash / get off the line.
                // (We don't have a grounded oracle, so only jump for rockets —
                // grenades arc and a jump can be counterproductive; strafe suffices.)
                let jump = best_is_rocket_jump(view);
                DodgeAction {
                    strafe_dir: dir,
                    jump,
                }
            }
```

**After**:
```rust
            if best.is_none_or(|(s, _, _)| score > s) {
                best = Some((score, side, is_rocket));
            }
        }

        match best {
            Some((_, dir, is_rocket)) => {
                // Jump only for a rocket, and only when roughly grounded. Grenades arc:
                // a jump there is counterproductive; the strafe suffices.
                let jump = is_rocket && roughly_grounded(view);
                DodgeAction {
                    strafe_dir: dir,
                    jump,
                }
            }
```

**Test**: a closing grenade → strafe, `jump == false` (**fails today**); a closing rocket →
`jump == true`.

**Verify**: `cargo test -p brain danger`, then `just all`.

**Commit**: `task(T12): grenades no longer trigger the dodge jump`

### Wave 5 — Edge kinds and replanning (T13–T17)

### T13: `prev_waypoint` follows the path it belongs to (N5, F19)

**File**: `crates/brain/src/nav.rs`

**What to do**: `commit_path` sets `prev_waypoint` to the path's first node (the edge being
walked is `path[0] → path[1]`); `force_replan` clears it; `smooth_with_cm` sets it when it
re-anchors to `path[1]` (`:814-820`).

**Before** (`nav.rs:278-280`):
```rust
        self.current_waypoint = Some(first);
        self.goal_age_ticks = 0;
        self.goal_abandoned = false;
```

**After**:
```rust
        self.current_waypoint = Some(first);
        // The edge now being walked is path[0] → path[1]. Left stale, `prev_waypoint`
        // named a node of the OLD path and the first edge of every replan read as Walk —
        // a jump, ride, teleport or swim leg silently became a walk.
        self.prev_waypoint = (self.current_path.len() > 1).then(|| self.current_path[0]);
        self.goal_age_ticks = 0;
        self.goal_abandoned = false;
```

**Tests**: a graph whose first edge is a Jump → `current_edge_is_jump()` is true right after
`set_goal` (**fails today**); plan A, walk two nodes, replan to B whose first edge is Swim →
`current_edge_is_swim()` true and no stale jump.

**Verify**: `cargo test -p brain prev_waypoint`, then `just all`.

**Commit**: `task(T13): prev_waypoint is reset with the path, so first edges keep their kind`

### T14: Smoothing never removes the end of a non-Walk edge (F44c)

**File**: `crates/world/src/navgraph.rs`

**What to do**: in `smooth_path`'s forward scan (`:1018-1038`), stop before skipping over an
edge that is not `Walk`: node `j` may be chosen as "furthest" only if every edge between the
commit index and `j` is `Walk`, and both ends of a non-Walk edge stay in the result.

**Before** (`navgraph.rs:1018-1025`):
```rust
            for (j, &node_idx) in path.iter().enumerate().skip(commit_idx + 1) {
                let candidate = self.nodes[node_idx];
                // Don't smooth across significant elevation changes: the trace
                // may clear staircase interiors even though the bot can't walk there
                // directly (it needs the actual stair geometry underfoot).
                if (candidate[2] - apex[2]).abs() > MAX_SMOOTH_DZ {
                    break;
                }
```

**After**: the same loop with, as its first check,
```rust
                // A jump/swim/ride/teleport edge is an instruction, not geometry: the
                // follower reads its kind from the two nodes it joins. Never shortcut
                // across one, and never drop either end.
                if j > commit_idx + 1
                    && !matches!(self.edge_kind(path[j - 1], path[j]), EdgeKind::Walk)
                {
                    break;
                }
```
and the matching rule that a non-Walk edge leaving `commit_idx` commits exactly `commit_idx + 1`.

**Tests**: a straight, LOS-clear path A–B–C–D where B→C is a Ride edge → smoothed result still
contains B and C adjacent (**fails today**: it collapses to A–D); the existing smoothing tests
at `:2516,2549,2757` stay green.

**Verify**: `cargo test -p world smooth`, then `just all`.

**Commit**: `task(T14): path smoothing keeps both ends of non-walk edges`

### T15: The edge blacklist works under an overlay, and is bounded (F16)

**Files**: `crates/brain/src/nav.rs`, `crates/world/src/navgraph.rs`

**What to do**:
1. `NavGraph`: one weighted A\* that takes a node overlay **and** an edge blacklist. Route
   `path_excluding_edges` through `path_inner` so the two stop diverging (this gives the
   blacklist path the z-penalty it lacks — a small route change, measured in T17).
2. `plan_path`: pass `edge_blacklist` in the overlay branch and in the degeneracy fallback
   (`:246`, which calls `path_excluding` and drops it again).
3. Bound the blacklist with a FIFO cap like `LEDGE_BLACKLIST_MAX`. Do **not** clear it on
   goal-reached: a roaming bot reaches a goal every few seconds and would forget each fall.

**Before** (`nav.rs:224-234`):
```rust
        let path = if bl.is_empty() {
            self.nav_graph.path_weighted(start, target, overlay)?
        } else {
            const PENALTY: f32 = 1_000_000.0;
            let combined: Vec<f32> = overlay
                .iter()
                .enumerate()
                .map(|(i, &v)| if bl.contains(&i) { v + PENALTY } else { v })
                .collect();
            self.nav_graph.path_weighted(start, target, &combined)?
        };
```

**After**: the same block calling the new edge-aware function with `&self.edge_blacklist` in
both arms. Target symbol: `NavGraph::path_weighted_excluding_edges` (new), built on `path_inner`.

> **CORRECTION (2026-12-04, found while implementing T15).** The "Before" snippet above is
> **stale**: it shows only the `bl.is_empty()` branch and omits `plan_path`'s no-overlay
> early return, which *already* passed `edge_blacklist` correctly (`nav.rs:217-221`). So the
> bug was narrower than this snippet implies — the blacklist was honoured in the one arm that
> rarely runs, since `main.rs:1815` installs an overlay at 10 Hz. The instruction below is
> still exactly right; only the snippet was incomplete. RULES.md's honesty rule applies to
> plan snippets, not just commit messages.
>
> Two further corrections found on review, both recorded in the tracker's Deviations:
> - **Step 3's "FIFO cap" became LRU.** Both reviewers argued independently that FIFO evicts
>   the wrong end: the geometry that dropped you does not expire, an old fall is not a stale
>   fall. A repeat fall now refreshes the entry.
> - **Step 1's "route `path_excluding_edges` through `path_inner`" was split into its own
>   commit.** It is the only part of T15 that changes routing on a *working* path, and the
>   z-penalty it gains distorts worst in exactly the fell-off-ledge case. Shipped separately
>   (`a32678e87` = the pure fix, `7dcbe77a3` = the heuristic change) so the two are
>   attributable apart.

**Tests**: with an overlay set and edge (a,b) blacklisted, the plan avoids (a,b) when another
route exists (**fails today**); inserting past the cap evicts the oldest; with an empty
blacklist the weighted path is identical to today's.

**Verify**: `cargo test -p brain edge_blacklist && cargo test -p world path_`, then `just all`.

**Commit**: `task(T15): edge blacklist is honoured under the risk overlay and capped`

### T16: main, q3 and xon replan around a walled-off waypoint (N8)

**Files**: `crates/brain/src/brains/main.rs`, `crates/brain/src/brains/q3/mod.rs`,
`crates/brain/src/brains/xon/mod.rs`

**What to do**: pass the collision model to `nav.update`. `cm` gates only the flat-wall replan
(`nav.rs:642-668`), so nothing else changes. `cm` is an `Option` in `BrainContext`; pass it
through as is.

**Before** (`brains/main.rs:461`):
```rust
            nav.update(pos, None);
```

**After**:
```rust
            // With `cm`, a waypoint that sits behind a wall for the orbit timeout is
            // blacklisted and replanned instead of force-advanced (`nav.rs:642-668`).
            nav.update(pos, cm);
```
The same change at `brains/q3/mod.rs:287,972,977` and `brains/xon/mod.rs:228`.

**Test**: a driver whose waypoint is behind a `half_space` wall, updated for the orbit timeout
with `Some(cm)` → the waypoint is blacklisted and the path cleared; pin that each brain's call
site passes its `cm` (a compile-level check is enough: no `update(pos, None)` left outside tests).

**Verify**: `cargo test -p brain orbit`; `grep -rn "update(pos, None)" crates/brain/src/brains`
prints nothing; then `just all`.

**Commit**: `task(T16): main/q3/xon replan around walled-off waypoints`

> **Deviations + corrections (2026-12-04, found while implementing T16).** Recorded in the
> tracker's Deviations; summarized here so the plan is honest about what actually shipped
> (`ffe6571a2`). RULES.md's honesty rule applies to plan snippets and criteria, not just commits:
> - **Two of the five sites were HELD, not fixed — so the Verify grep above does NOT hold.**
>   `q3/mod.rs` BattleFight/BattleRetreat (the "keep nav warm" sites) keep passing `None`, with a
>   comment saying why. They are not traversing a path; an orbit timeout while strafing an enemy
>   inside ORBIT_RADIUS is a normal combat state, and the wall check would blacklist nodes on
>   false positives mid-fight. The LOS-drop chase they exist for is already covered by `locomote`
>   (the `:287` site, which IS fixed): LOS drops → FSM moves to BattleChase → `other =>` →
>   `locomote(nav, cm, …)`. Two commented `None` sites therefore remain by design. (neckbeard.)
> - **No per-site comment.** The "After" snippet's comment moved to `update()`'s own doc comment
>   (which had none); five copies would drift independently, and after the fix the sites stop
>   differing so there is nothing local to explain. (hoodie.)
> - **Stale line refs.** `main.rs:461` is `:471`; the flat-wall check is at `nav.rs:~746`
>   post-T15, not `:642-668`. The anchor (symbol) wins over the number.
> - **Test.** Shipped in `tests/steer.rs` — positive (wall-blocked → abandon + clear) and
>   negative (clear → force-advance, pinning the branch is conditional) — mirroring the existing
>   force-advance test. The plan's "compile-level call-site check" became a filed follow-up
>   (`StubNav.saw_cm`), not a test in this task; the steer tests drive `NavigationDriver`
>   directly, so they prove the BRANCH, not the five call sites' wiring.

### T17: Movement band and fleet smoke after the routing fixes (live)

**Files**: tracker Evidence only

**What to do**: same conditions and permission as T9. Prediction first, then one 24-bot
`spawn-to-spawn` batch, then a 5-minute 8-bot `run` with the default brain.

**Expected observation** (written 2026-12-04): the band is no lower than T9's result (same
conditions); the fleet smoke shows zero panics, zero fleet shutdowns, and at least one
`orbit-timeout: wall blocks waypoint — replanning` debug line from a non-runtester brain. A drop
of more than two against T9 with 0 deferred → bisect T13–T16, T15's z-penalty first.

**Verify**: both summaries in the tracker.

**Commit**: `task(T17): band after routing fixes — <R>/<C>; 5-min fleet smoke clean`

**Wave 5 exit gate**: T17 no worse than T9, or the regression is written up and decided on.

### Wave 6 — Obituaries (T18–T19)

### T18: Read player names the way the server writes them (N7)

**File**: `crates/brain/src/perception.rs`

**What to do**: `CS_PLAYERSKINS` is `name\skin` (`client.c:1870-1871`). Take the text before the
first backslash. Delete `infostring_value` if nothing else in the crate uses it. Rewrite the test
at `:1195-1203`, which pins a format the server never sends.

**Before** (`perception.rs:686-688`):
```rust
    let idx = CS_PLAYERSKINS + (entity_number - 1) as usize;
    cs.get(idx)
        .and_then(|info| infostring_value(info, "name").map(str::to_owned))
```

**After**:
```rust
    let idx = CS_PLAYERSKINS + (entity_number - 1) as usize;
    // `va("%s\\%s", netname, skin)` (`client.c:1870-1871`) — NOT an infostring.
    cs.get(idx)
        .and_then(|s| s.split('\\').next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
```

**Tests**: `"Killer\\male/grunt"` → `Killer` (**fails today**: `None`); empty slot → `None`; a
name with no backslash → the whole string.

**Verify**: `cargo test -p brain` (the FULL brain suite — the `player_name` substring misses `observed.rs`'s `enemy_skin_configstrings` fixture, which shares the invented format and breaks when the parser changes; T18's 4th edit), then `just all`. *(The plan's line cites `:686-688` / `:1195-1203` / `:161` are stale — the Before/After snippets and the fixture are the anchors; the anchor wins over the number.)*

**Commit**: `task(T18): player names parsed as name\skin (test pinned an invented format)`

### T19: Obituary parsing — print level, victim first, UTF-8 safe (F10)

**Files**: `crates/brain/src/observed.rs`, `crates/client/src/conn.rs`, `crates/qbots/src/main.rs`

**What to do**: T18 makes this code reachable from the network, so harden it in the same wave.
1. Keep the print level: `conn.rs:308` matches `Print { text, .. }` and drops it. Carry
   `(level, text)` to `on_print` (`main.rs`, anchor "obs.on_print(text, name, frame.serverframe)") and attribute deaths only from `PRINT_MEDIUM`.
2. Every Q2 obituary starts with the victim (`client.c:586-589`). Victim = the known name that
   prefixes the text; killer = a second known name later in it. An unknown victim with a known
   killer is no longer misread as the killer dying.
3. `find_name` (`observed.rs:93-112`) advances with `from = start + 1`, which panics on a
   non-ASCII name: step to the next char boundary.

**Before** (`observed.rs:109`):
```rust
        from = start + 1;
```

**After**:
```rust
        // `start` is a char boundary; `start + 1` is not when the match begins with a
        // multi-byte char, and slicing there panics. Names come off the wire.
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
```

**Tests**: ~~`find_name("éé x", "é")`-style inputs do not panic~~ — **DISPROVEN before implementation**
(throwaway rustc probe): `"éé x"`/`"é"` returns `Some(0)` and does NOT panic (its first match is
accepted at a word boundary). The inputs that actually panicked (verified; "start byte index 2 is not
a char boundary; it is inside 'é'"): `"né x"`/`"é"` and `"né é x"`/`"é"` — the tests use those.
`"Stranger was railed by Foe"` with only `Foe` known → no death recorded; with both known → victim
`Stranger`, killer `Foe`. A `PRINT_HIGH` join line ("Foe entered the game", client.c:1749) with the
name observed → ignored, positive control FIRST (the same fixture's MEDIUM death DOES attribute);
out-of-range levels dropped (equality, not `<=`). Plus
`q2proto::ops::print_levels_match_shared_h` pinning
`(PRINT_LOW, PRINT_MEDIUM, PRINT_HIGH, PRINT_CHAT) == (0,1,2,3)` — the consumer
round-trip in `parse.rs` is tautological about the value (it writes the constant
and asserts equality with it), so the value anchor lives next to the cite.

**Verify**: ~~`cargo test -p brain obituary`~~ — matches only 6 of the 9 relevant tests (the gate and
find_name tests don't carry "obituary"); the same false-green class as T3-g2/T18. Fixed:
`cargo test -p brain`, then `just all` (gate **787/0**).

**Commit**: ~~one~~ — landed as **two** (both reviewers, T15 precedent): `87c212aeb` (bug fixes) +
`8fdc1c2dd` (level gate), so a movement-baseline shift bisects to the gate, not the panic fix; plus
polish `95b8193ad`. See tracker Deviations.

### Wave 7 — Small confirmed fixes (T20–T26)

### T20: The damage heatmap sees every hit, not only the last (F22)

**File**: `crates/qbots/src/main.rs`

**What to do**: the first health block (`:1336-1374`) writes `last_health` at `:1374`; the second
(`:1624-1637`) then compares the same tick's health against it and only differs when the bot is
dead (the first block skips at health ≤ 0). `on_self_damage` and the "health restored" branch are
dead code for a living bot. Capture the previous health once, before the first block, and use
that in the second. Pull the comparison into a small pure function so it is testable.

**Before** (in `bot_task`, anchor: "if *prev > 0 && current_health < *prev"):
```rust
                        let current_health = view.self_state().health;
                        if let Some(prev) = last_health.as_mut() {
                            if *prev > 0 && current_health < *prev {
```

**After**: ~~the same branch reading `health_before_tick`~~ — landed as the **stored-event** shape
(both reviewers, hoodie's must-fix #3): `health_ev` is classified ONCE per tick in block 1, BEFORE its
`last_health` write and OUTSIDE the `> 0` guard (so the death tick still records Died), and block 2
consumes the stored event — it never touches `last_health` again. `health_before_tick` snapshots the
pre-write value solely for the Died arm's log fields. Commit 1 could not carry the variable
(`clippy::unused_assignment` with no reader); it calls `health_event` inline — see tracker Deviations.
Target symbol as planned: `health_event(prev, cur) -> HealthEvent { Damaged(i32) | Died | Healed(i32) |
Unchanged }`.

**Test**: `health_event(Some(100), 80)` → `Damaged(20)`; `(Some(80), 0)` → `Died`;
`(Some(60), 85)` → `Healed(25)`; `(None, 100)` → `Unchanged` — PLUS edges by failure mode (three
`health_event_*` fns): dead/first-frame class `(None,0)`, `(Some(0),100)`, `(Some(0),-5)`,
`(Some(-5),100)` → all `Unchanged` (a false Healed inflates pickup telemetry); payloads + i16 extremes
(`(Some(32767),1)` → `Damaged(32766)`, `(Some(32767),-32768)` → **Died** — the draft's
`Damaged(65535)` misclassifies, `cur <= 0` is checked first); megahealth `(Some(100),150)` →
`Healed(50)`. Mutations: all four runnable killed (filter `>0`→`>=0`, `<=0`→`<0`, comparison swap,
payload swap).

**Verify**: `cargo test -p qbots health_event` → **expect `3 passed`** (three `health_event_*` fns —
T3-g2 filed this filter matched ZERO before T20; record the count, never trust the exit code), then
`just all` (gate **790/0**).

**Commit**: ~~one~~ — landed as **three**: `60254467b` (classifier + tests + block 1, behaviour-neutral),
`106b4875f` (block 2 consumes the stored event — the F22 fix; band-risk note in the message),
`7f4fd528e` (verify-round review fixes: level-change clears the stored event, saturating damage,
comment). See tracker Deviations.

### T21: jev gives up a patrol pad for real (F27)

**File**: `crates/brain/src/brains/jev/policy.rs`

**What to do**: on a `PATROL_GIVE_UP_S` timeout (`:505-507`) the target is cleared but not added
to `visited`, so the next pick is the same pad. `on_stall` (`:805-809`) has the same hole. Mark
the pad visited in both before clearing.

**Before** (`policy.rs:501-507`):
```rust
            if arrived {
                self.visited.retain(|&(i, _)| i != p.item);
                self.visited.push((p.item, self.time));
            }
            if arrived || self.time - since >= PATROL_GIVE_UP_S {
                self.patrol_target = None;
            }
```

**After**:
```rust
            let gave_up = self.time - since >= PATROL_GIVE_UP_S;
            // A pad we could not reach is as "done" as one we reached — otherwise the
            // next pick is the same pad and the bot never patrols anywhere else.
            if arrived || gave_up {
                self.visited.retain(|&(i, _)| i != p.item);
                self.visited.push((p.item, self.time));
                self.patrol_target = None;
            }
```

**Test**: ~~two pads, the nearer unreachable → after the give-up time the target is the other pad
(**fails today**); the same after `on_stall`.~~ — landed as **three** `jev_patrol_*` tests (all
match the Verify filter): give-up (RED before the fix: `left: Position(512)`) walks the view at
2 u/tick so q3's stall detector (Hard ≥3.5 s, 16 u/s deadband — recover.rs) never fires and the
give-up path is isolated — a stationary fixture would have tested the STALL hole instead
(neckbeard MED, conflict with hoodie resolved on disk); stall + a second stall for exhaustion
(`patrol_pad` None → q3 roam fallback `Waypoint(4)`); and an arrival guard that passes before AND
after (hoodie — pins the merged block's arrived arm). **Addition neither the plan nor the draft
spec had**: `on_map_change` must clear `patrol_target` + `visited` (neckbeard HIGH) — item
indices are per-map, and the mark this task makes real turns a stale post-map-change target into
a corrupt visited index.

**Verify**: `cargo test -p brain patrol` → **expect `4 passed`** (1 before T21; record the count —
T3-g2), then `just all` (gate **793/0**).

**Commit**: ~~`task(T21): jev patrol give-up and stall move on to another pad`~~ — landed as ONE
commit `0024b87f7` with that message (both reviewers: splitting `patrol_goal`/`on_stall` leaves a
half-fixed, untestable intermediate).

### T22: State that must not outlive a death or a map (N15, N16)

**Files**: `crates/brain/src/traverse.rs`, `crates/brain/src/brains/{main.rs,q3/mod.rs,xon/mod.rs,
zb2.rs}`, `crates/brain/src/brains/jev/policy.rs`

**What to do**:
1. `TraversalExecutor::reset()` clears `ride_boarded`, `active_ride`, `exit_ticks` and the air
   clock (`traverse.rs:99-111`); every brain that owns one calls it from `on_death` and
   `set_map`. Today a bot killed on a train respawns with its movement zeroed until it sees the
   train again (`:142`).
2. `main` and `xon` `set_map` replace `item_memory` with a fresh one (`brains/main.rs:232-245`,
   `brains/xon/mod.rs:340-352`); old-map "taken" marks otherwise hide new-map items.
3. jev `arrived` is XY-only (`policy.rs:446`, `:500`): add a vertical tolerance so a pad on
   another floor does not count.

**Tests**: board a ride, call `on_death`, next `gates()` reports no ride; `set_map` twice →
`item_memory` reports everything available; a pad 200 u above the bot at the same XY is not
`arrived`.

**Verify**: `cargo test -p brain reset && cargo test -p brain arrived`, then `just all`.

**Commit**: `task(T22): ride latch, item memory and pad arrival reset correctly`

**Revised at landing (2026-12-04, `6aa0b7544`)** — three plan facts were short, all found in
review and verified on disk:
1. **Five owners, not four**: zb2 owns a `TraversalExecutor` too (`zb2.rs:294/:321/:511/:659`);
   runtester owns one and its `set_map` was a no-op. All five now call `reset()` from `on_death`
   and `set_map`; sentry is the only clean brain (0 hits).
2. **Seven reset fields, not four**: `reset()` is `*self = Self::default()` — the lift
   de-conflict phase/timer and the EVT flag clear too, deliberately (a hand-written reset rots
   on the next field addition). `EVT traverse reset` is a new debug line; the `EVT traverse
   done` counter drops on death-ended legs (intended — recorded in the tracker's Deviations).
3. **Three XY-only `arrived` sites, not two**: `check_release`, `patrol_goal`, and
   `track_obj_window`'s journalled `ObjectiveOutcome.arrived`. One `within_arrive_radius`
   predicate + `ARRIVE_Z_TOL=64` (separate from `ARRIVE_RADIUS` on purpose — a 3-D check would
   tighten horizontal arrival too). `on_death` clears `patrol_target` without the T21 mark.
   The fix touches the objective-release path, not just patrol (q2dm3's railgun instance 1 at
   (768,816,208) is a same-XY-different-floor pad).

Gate 807/0 (+14 tests; RED captured for the four discriminating ones). Harness gap filed as
**T22-e** (Follow-ups). Full detail in the tracker's Deviations.

### T23: Level-change life records keep their map (F9)

**File**: `crates/qbots/src/main.rs`

**What to do**: `:1412` clears `beacon_map`; `:1437` then reads it for the life record's map
slug, so every rotation is journaled as "other". Take the slug before the clear.

**Before** (anchor: "beacon_map.clear()"):
```rust
                    beacon_map.clear();
```

**After**:
```rust
                    let ended_map = brain::jev::state::MapId::from_name(&beacon_map).slug();
                    beacon_map.clear();
```
and `life.end(…, false, ended_map)` at `:1434-1438`.

**Verify**: a unit test if the block can be reached through an existing seam; otherwise read the
hunk back and say so in the tracker. Then `just all`.

**Commit**: `task(T23): life records at a level change name the map that ended`

**Revised at landing (2026-12-04)** — the plan's line refs (:1412/:1437) predate T20's shifts;
re-anchored on disk: clear at :1529, `life.end` read at :1560, bug live exactly as filed. Landed
as the plan's hunk (slug hoisted before the clear; `&'static str` — zero-cost). Verification:
**read-back per the clause above** — no test seam exists (the bug is statement ordering in the
inline conn loop; a `from_name` unit test would be tautological), and the live-rotation grep
check (`"kind":"life"` + `"died":false` → real slug) is pending in the tracker until the next
server rotation. Review added: the `map_loaded` write set proves the block can't re-enter with a
stale beacon_map; Died arm unaffected; `MapId` is a closed q2dm1–8 table, so non-DM maps journal
`"other"` by design. Gate 807/0. Pitfalls entry filed.

### T24: Scenario batch honesty (F35, F5, F8a)

**Files**: `crates/qbots/src/main.rs`, `crates/qbots/src/scenario.rs`, `crates/brain/src/brains/core.rs`

**What to do** (one commit each is fine):
- **F35** `main.rs`, anchor "crate::default_qport() + i as u16": overflows near 65535 in debug and collides
  between concurrent batches. Use `default_fleet_qport_base().wrapping_add(i as u16)`
  (`main.rs:489-499` explains why the base exists).
- **F5** `main.rs`, anchor "ed * 2 < total": the code warns LOW POWER there; `CLAUDE.md` says "below
  ~16" of 24. Make the doc's rule the code's: a named constant for two thirds, and a message
  that does not hardcode "24-bot".
- **F8a** `scenario.rs:799`: `recovery: false` is hardcoded, so the recorder's `R` flag never
  appears in scenario logs. Report the brain's recovery state (add it to `BrainOutput` if it is
  not there — see Key Facts).

**Tests**: qport for `i = 65535` does not panic; `low_power(15, 24)` is true and `(16, 24)`
false; a `RunTesterBrain` tick in hard-stuck recovery sets the recorder's `R`.

**Verify**: `cargo test -p qbots low_power && cargo test -p brain recorder`, then `just all`.

**Commit**: `task(T24): scenario batch — fleet qport base, LOW POWER matches the doc, R flag live`

**Landed 2026-12-04** — three commits, one per fix: F35 `7e6f2dd21`, F5 `22b2601f7`,
F8a `8d90f78aa` (the subject differs from the single-commit suggestion above; the plan's
"one commit each is fine" governs). Deviations from the prescriptions above: F35 landed as a
`fleet_qport(base, i)` helper + `default_qport()` deletion + four routed call sites (the plan
named only the batch anchor); F5 renamed to `batch_low_power` (name collision) with
fraction-pinning tests and the `ed`-is-the-denominator clarification (no AGENTS.md edit);
F8a's `recovery_active` required a q3 parity-golden re-record, mutation-proven cosmetic.
All recorded in the tracker's Deviations. Verify filters now match: `low_power` → 1 (was 0),
`recorder` → 11. Gate 812/0.

### T25: `generate-map-cache` fails loudly (F4, N10, F41h)

**Files**: `crates/qbots/src/main.rs`, `crates/world/src/navgraph.rs`

**What to do**:
- `--jobs 0` panics on `i % n_jobs` (`:2400-2402`): reject `jobs < 1` at the CLI.
- A worker panic is swallowed by `let _ = h.join();` (`:2485`) and the command exits 0 with maps
  missing: count a failed join as a failure that names its maps.
- `--spacing` is an unchecked `f32`; `generate` loops forever at `spacing <= 0`. Reject below a
  named minimum at the CLI and assert in `generate`.

**Tests**: the pure exit-code decision with a panicked worker → `FAILURE`; CLI parse rejects
`--jobs 0` and `--spacing 0`.

**Verify**: `cargo run -p qbots -- generate-map-cache --map q2dm1 --jobs 0; echo $?` prints a
usage error and a non-zero code; then `just all`.

**Commit**: `task(T25): generate-map-cache rejects jobs 0 / bad spacing and reports worker panics`

**Landed 2026-12-04** — `67524be01`. Deviations from the prescription above: the spacing guard
is a shared `world::validate_spacing` (three-way: NaN / infinite / below-min — `!(v >= MIN)`
alone lets +inf through) behind parsers on all FIVE spacing fields + Err guards at
`generate_map_nav`/`cached_map_nav` + an early return in `generate_map_cache` + an assert in
`NavGraph::generate` (MIN_SPACING = 4.0, neckbeard's cell-count math). Worker-panic accounting is
join-level with payload extraction, poison-resistant locks, and a pure `cache_exit_code` whose
`worker_panicked` leg forces FAILURE regardless of `--allow-failures` (the plan's test line is
only literally satisfiable that way). The spawn-to-* commands cannot hang (`cached_map_nav` is
load-only — neckbeard verified) — T25-a goes to the tools binaries instead. All recorded in the
tracker's Deviations. Gate 819/0; live verify exit 2/2/0.

### T26: Tool binaries do not panic on ordinary input (F45)

**Files**: `crates/tools/src/bin/{bsp_verify,acceptance,navinspect,compgaps,gridscan}.rs`
(expanded from three at the design consult — T25-a's compgaps/gridscan legs are the same
unchecked-spacing family and land here; the repair is recorded in the tracker's Deviations)

**What to do**:
- `bsp_verify.rs:52-53` indexes `spawn_points[3]` with no length check (also `:139-141,162`), and
  prints its success banner after "NO PATH FOUND!".
- `acceptance.rs:251-256,418-421` `drain(pos..=pos+1)` panics on a trailing flag; `:310-320`
  discards `generate-map-cache`'s exit status.
- `navinspect.rs:23,59-61,325-369,391-418` indexes `args[4..11]` past its only length check;
  `scan`/`watermap` loop forever at `step <= 0`.

Each becomes a usage error with a non-zero exit.

**Verify**: run each binary with the bad input and paste the exit codes in the tracker;
`just all`.

**Commit**: `task(T26): tools exit with usage errors instead of panicking`

**Landed 2026-12-05** — `0defdb751`. Deviations from the prescription above: five binaries, not
three (Files line repaired above); navinspect's checks all moved ABOVE the cache/nav load so
rejections are instant (measured 0.001 s), with a MODES table (10 modes — `contents` was missing
from the catalog and would have shipped a live panic) and a FINITE rule on every required
coordinate slot (inf bounds hang the sample loops; NaN prints a silently empty map — a
verify-round extension beyond the plan's `step <= 0`); compgaps gets `validate_radius` (NaN
disables the squared-distance filter → O(n²) hull-trace storm) and `--built` stripped before
positionals; gridscan names ALL bad tokens via a unit-tested `classify_spacings`. bsp_verify's
issues-gated summary keeps run outcomes at exit 1 while its usage exit moves to 2 (suite
uniformity; overrides the reviewer's contrary Q2 preference — recorded in Deviations). Gate
819→**826/0**; 16 live rejection runs, all exit 2 named. T25-a closes here. Full record in the
tracker's Progress row + Deviations.

### T27: Write it down, close

**Files**: `context/pitfalls.md`, `context/brain_notes.md`, `context/distilled.md`,
`context/plans/SERIES.md`, this plan and its tracker

**What to do**:
- `pitfalls.md` (and the cross-cutting one up at `../context/pitfalls.md` where it applies):
  "spawn baselines are the delta source for new entities"; "a node origin is not a floor
  height"; "usercmd pitch is the aim — do not port a gamecode bot's body-tilt clamp"; "`Ok` is
  not the only way a real session ends".
- `brain_notes.md`: one dated section for the brain changes (T3, T10–T16, T18–T22).
- Record the two band results beside the existing band in `CLAUDE.md` § Movement Testing **only
  if** they move the band — and that file is a root file: propose the edit and ask first.
- Close with `/hands-plan close 75`.

**Verify**: every file named in the commit message re-read before committing.

**Commit**: `task(T27): Plan 75 findings in pitfalls and brain notes`

**Landed 2026-12-05** — harvest commit (bookkeeping ships with it). 15 local pitfalls entries (the
four named above + eleven harvested) + 3 upstream in `../context/pitfalls.md` (stale bins after
clippy/test, EPIPE-on-head, the T3-g zero-match test filter) + the T7-c leaf-gate vendor-parity
entry (path corrected to `common/collision.c:809/:549`). brain_notes: dated section, framing +
thematic bullets, T18–T22 as pointers to their during-task entries. distilled: re-topicalized —
new `## Nav-node Z, spacing, and cache invalidation`; pitch clamp → clc_move; delta/event/
max_health → svc_frame; exit convention → Tooling; the CS_PLAYERSKINS bullet DROPPED as a duplicate
of :185-193. The `CLAUDE.md`/AGENTS.md band edit was **proposed, not made** (root file) — together
with the batch-count discrepancy its evidence surfaced (HEAD arm = 5 batches, not 8; AGENTS.md's
six baseline batches vs the artifacts' seven; SERIES corrected in place; AGENTS.md's baseline
paragraph itself corrected on the human's instruction 2026-12-05 — seven batches, 12–15 band). T5-i gate hygiene
seen-and-deferred (own micro-commit). Full record: tracker row 27 + Deviations. Plan stands at
**25/27** — T4 blocked and T9's gate-form are the human's, so no `git mv` and no close.
**(Superseded 2026-12-05: T4 ran on the human's go-ahead — see §T4 Landed; plan at 26/27, only the T9 gate-form remains.)**

---

## Dependency matrix

| Task | Needs | Why |
|---|---|---|
| T2, T3 | T1 | latent until baselines land |
| T4 | T1 | live check of T1 |
| T5 | — | independent; do it before any long live run |
| T7 | T6 | separate cache versions (27, 28) so T9 can be bisected |
| T8 | T6, T7 | measures both |
| T9 | T8, T5 | band on the regenerated cache |
| T10–T12 | — | independent of routing; any time after W1 |
| T14 | T13 | smoothing re-anchors `prev_waypoint` |
| T15, T16 | T13 | same driver; keep the routing changes in one measured wave |
| T17 | T13–T16, T9 | compares against T9 |
| T19 | T18 | T18 makes the parser reachable from the wire |
| T20–T26 | — | independent small fixes |
| T27 | all | close |

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/q2proto/src/frame.rs` | `Baselines`; delta new entities from them; zero carried `event` | P0 |
| `crates/client/src/parse.rs` | `SvcEvent::Spawnbaseline(EntityState)` | P0 |
| `crates/client/src/conn.rs` | own + clear the baseline table; keep print level | P0 |
| `crates/qbots/src/supervisor.rs` | `had_session` from "reached Active"; pure session-end classifier | P0 |
| `crates/qbots/src/stats.rs` | `mark_joined` / `has_joined` | P0 |
| `crates/world/src/navgraph.rs` | jump drop floor-to-floor; smoothing keeps non-walk edges; edge-aware weighted A\* | P0 |
| `crates/world/src/collision.rs` | `MASK_PLAYERSOLID` | P0 |
| `crates/world/src/mapcache.rs` | `VERSION` 27, then 28 | P0 |
| `crates/brain/src/aim.rs`, `brains/q3/aim.rs` | real pitch; GL lob sign | P1 |
| `crates/brain/src/nav.rs` | `prev_waypoint` reset; edge blacklist under overlay, capped | P1 |
| `crates/brain/src/brains/main.rs` | dodge gate; `nav.update(pos, cm)`; item-memory reset | P1 |
| `crates/brain/src/brains/q3/mod.rs`, `brains/xon/mod.rs` | `nav.update(pos, cm)`; resets | P1 |
| `crates/brain/src/danger.rs` | threat kind carried to the jump decision | P1 |
| `crates/brain/src/perception.rs` | `name\skin` | P1 |
| `crates/brain/src/observed.rs` | victim-first, print level, UTF-8 safe | P1 |
| `crates/brain/src/fsm.rs`, `items.rs` | no health goal at full health | P1 |
| `crates/qbots/src/main.rs` | join mark; health event; beacon slug; scenario qport; LOW POWER; cache CLI | P1 |
| `crates/brain/src/traverse.rs` | `reset()` | P2 |
| `crates/brain/src/brains/jev/policy.rs` | patrol give-up; 3D arrival | P2 |
| `crates/qbots/src/scenario.rs` | `R` flag | P2 |
| `crates/tools/src/bin/*.rs` | usage errors instead of panics | P2 |
| `context/pitfalls.md`, `context/brain_notes.md` | corrected notes; new entries | P2 |

---

## Open Questions / Risks

1. **Baselines change what every brain sees.** Items, doors and movers become visible with real
   origins. `main` roams to health and armor (T3 guards the health case), `ItemMemory` starts
   seeing stocked pads, and position-based ride matching keeps working but is no longer the only
   option. *Mitigation*: T4's live check plus the T17 fleet smoke; any K/D comparison against
   Plan 74's numbers is void after T1.
2. **Removing flat jump edges may disconnect something.** They may be standing in for walk edges
   the generator failed to make. *Mitigation*: T8's stop rule; fix the missing walk edge, do not
   restore the bug.
3. **`MASK_PLAYERSOLID` removes nodes and edges bots use today** (clip ramps over stairs are
   real floors, clip walls are real walls — both become correct, but routes move).
   *Mitigation*: separate cache versions and the T9 band.
4. **The band is run-to-run noisy (13–15).** One batch cannot show a one-run change.
   *Mitigation*: the stop rules use "more than two below" and a re-run before any bisect.
5. **Live tasks need a server the agent may not control.** q2dm1 must be parked by the human.
   *Mitigation*: T4, T9 and T17 are `blocked`, not `done`, when it is not available; offline
   waves continue.
6. **Unclamped pitch changes combat everywhere.** Bots now hit targets above and below them.
   Intended; K/D baselines shift for every brain at once.
7. **T15 routes the harness's blacklist path through the z-penalty.** A small route change on a
   path that only runs after a fall. *Mitigation*: first suspect if T17 drops.
8. **Full-health bots skip stimpacks and mega** (one `ItemHealth` class). *Deferred — needs a
   perception class split; listed under Follow-ups.*
9. **A rejoin within `sv_reconnect_limit` (3 s) of the last connect on the same qport is dropped
   silently by the server** (`sv_conless.c:226-242`). The 1 s first backoff can hit it; the
   retry after that succeeds. *Deferred — not a failure mode today; noted for whoever touches
   the backoff.*
10. **`had_session` is still set by `Ok(())` alone, and `Ok` does not imply a session.** T5 added
    the `FleetStats::has_joined` path but deliberately left the `Ok` arm's unconditional
    `had_session = true` in place. `bot_task` returns `Ok` from two places: the shutdown one (only
    reachable via `shutdown.requested()`, where the supervisor returns early on the same shared
    flag, so it is never consulted — harmless) and the `ConnState::Disconnected`
    path, which can in principle arrive **before** Active — a `svc_disconnect` mid-handshake). In
    that second case a bot that never played would be treated as sessioned, making every later
    join failure retryable instead of fleet-fatal, which weakens Plan 53. *Not fixed in T5: it
    moves fatality in the opposite direction of the task's purpose, and `classify_session_end`
    only ever sees `Err`, so the change is not unit-testable. Needs a human decision — either
    gate the `Ok` arm on `has_joined`, or accept it and document `Ok` as "the server acknowledged
    us at some point".*

### Follow-ups (not in this plan)

Real, lower value, or needing a decision. Each was checked in the review.

| Item | What | Why not here |
|---|---|---|
| N4 | Scenario runs plan unweighted; the fleet plans with the rim overlay | Changing it changes what the band measures — the human decides |
| F14 | Ack `-1` when the held frame is `!valid` | Parity gap, no known trigger |
| F12 | Reliable unhandled ops (centerprint, layout, inventory) cost one frame | 100 ms, no desync |
| F44a | Match rides by inline-model `modelindex` | **Resolved by T4 (2026-12-05)**: `mi > 0` + `*N` names are on the wire, but position-matching remains the anchor (the ride mechanism in production since Plan 35/43; x=0/z=9 constant under motion is consistent with a fixed model-relative offset) — switching is an engineering call, not forced |
| N9 | Ctrl-C does not stop a staggering scenario batch | Operator annoyance |
| N11 | Scenario credits Reached across a death/respawn | 0 cases in the current band *(audit)* |
| N13 | `InfoString::set` lacks the vendor ASCII filter (`shared.c:1269-1297`) | Needs a name with a control byte |
| N14 | `XonGoals` strikes are cumulative, not consecutive (`xon/goals.rs:110-113`) | xon tuning |
| F3 | Heartbeat prints the requested bot count | T5's join flag is the start of a live count |
| F23, F24 | Skill ratchet; blaster chase/retreat tie | Behaviour changes that need a decision |
| F38–F43, F46–F50 | Hardening, dead API, stale docs | Fix when next in the file; see Rejected Claims for the fixes not to copy |
| Health classes | Split `ItemHealth` so stimpack/mega are takeable at full health | Risk 8 |
| T1-a | The delta source is cloned twice: `frame.rs` clones the old entity (or the baseline) into `from`, then `read_delta` clones `from` again. Bind a borrow instead — `Baselines::source(n) -> &EntityState` against a `BLANK` const whose field list the compiler rejects if `EntityState` grows — and both the new and the pre-existing clone disappear | Beyond the plan's After snippet; T1 does not regress it (the old-entity path already cloned twice). Reviewer: hoodie |
| T1-b | `from` is computed before the `bits & U_REMOVE` check discards it; hoist the `U_REMOVE` test above the delta-source computation, keeping only the `old_idx += 1` consumption | Pre-existing shape on lines T1 rewrites. Reviewer: neckbeard |
| T1-c | `MAX_STATS` (32) is not tied to the 32-bit `statbits` mask — `1u32 << i` at `i >= 32` is a shift overflow (debug panic, release masking, and bits 32+ cannot be represented in the long at all). A `debug_assert!(MAX_STATS <= 32)` or a sentence on the const | Unrelated to T1; both reviewers said do not widen that diff. T27 harvests |
| T1-d | No runtime signal that a level loaded its baselines. One `tracing::info!` at level load with the count separates "table empty" from "entity genuinely has no model" in a future bug report — the cheapest lever for the seven tasks downstream of T1 | Not in T1's file list, and the home is `qbots`, not `q2proto` (whose only dependency is `bytes`). Reviewers: both |
| T1-e | Two pre-existing merge-loop divergences from the vendor, found while checking T1's parity: (i) the vendor `Com_Error`s on `newnum > MAX_CL_ENTNUM` with an **unsigned** compare, so negatives drop too, where we `DecodeError` on negatives only — same outcome, different mechanism; (ii) the vendor's `U_REMOVE` arm does `oldindex++` **unconditionally**, even when `oldnum != newnum` (it prints a complaint), ours consumes only on a match — ours is the more defensible reading, do NOT "fix" it to match | Not T1's job; a `pitfalls.md` note at T27. Reviewer: neckbeard |
| T1-f | Toolchain drift is systemic, not a one-off: `rust-toolchain.toml` pins `channel = "stable"`, so any stable bump that adds or promotes a lint reddens the gate for everyone with zero code change. It has already done so twice — `8acd93bf4` before Plan 72's T6 (clippy 0.1.98), `a3ca74417` before T1 (clippy 1.100.1). Suggest minor-pinning `channel = "1.100"` and/or a `just` recipe that stamps `rustc -V; cargo -V; cargo clippy -V` before every gate run | Repo-wide, outside Plan 75 — the human decides. Reviewer: hoodie |
| T2-a | One `carry_through(e: &EntityState) -> EntityState` helper for both merge loops in `frame.rs::parse_packet_entities` (clone, stamp `old_origin`, clear `old_origin_explicit`, zero `event`, return). Both reviewers raised the duplication; both said **not inside T2** | The plan's After snippet adds one line to each loop; folding the refactor in makes the commit two logical changes. Hoodie's argument favours it — the vendor has *one* carry-through concept (`CL_DeltaEntity(…, 0)`) we express twice purely because of how the merge terminates — so it is *closer* to the vendor, not further. Reviewer: hoodie |
| T2-b | `EntityState`'s undocumented fields. `event` is now semantically load-bearing ("non-zero means the wire flagged it *this* frame; carry-through zeroes it, `cl_parse.c:272-279`") but so are `number`, `origin`, `angles`, `modelindex`…`sound` — none carry a `///`. Doc them together, with the vendor struct as the citation | Reviewer suggested singling out `event`; that is wrong (see Deviations). T27 harvests |
| T2-c | The vendor consumes `event` **inside** `CL_DeltaEntity` too (`cl_parse.c:311-345`): a teleport event forces `serverframe = -99` (no lerp) and `EV_OTHER_TELEPORT` picks `prev`/`lerp_origin` from `state->origin` instead of `old_origin`. We model no `centity_t` bookkeeping, so T2 loses nothing today — but any future lerp/trail work must read `event` at the **delta** site, not the carry-through site | A note for whoever builds on `old_origin`/lerping next. Reviewer: neckbeard |
| T3-a | `transition`'s final `match self` in `fsm.rs` is `Self::Flee \| Self::Pickup { .. } => {}` — **neither state has an exit rule**. `Flee` therefore persists across ticks unless one of the three priority checks fires, so a bot that flees at 20 and heals on the way stays in `Flee` at any health (T3's guard stops it walking to a refused pad, but the state is still a lie). Write the arm as `Self::Flee => *self = Self::Roam,` — **no** `if !view.is_low_health_with_threshold(30)` guard: `transition` already returned early at `< 30`, so the condition is an established invariant and the guard would be dead code that tells the next reader Flee can be observed here at low health. Placement is right in that final match (Engage and Pickup both preempt it). **When it lands, say in the tracker whether the `flee()` health guard is kept as defense-in-depth or deleted** — it becomes unreachable at ≥ 100. Deferred out of T3 so a behaviour shift stays attributable: it changes what `brain.status()` logs and the `status_trail` records, which is how every log-based measurement here reads the FSM | Behaviour change to a measured state machine, not part of "the server refuses this pickup". Reviewer: neckbeard |
| T3-b | `BehaviorIntent::should_pickup` is **write-only** — `grep -rn '\.should_pickup' crates/` returns zero reads; every occurrence is a construction (`fsm.rs` ×5, `brains/main.rs` ×3 — anchor "should_pickup: None"). So the `Pickup` state's only observable effects are `nav_goal: None` and suppressing the Roam→Engage enemy check by returning early at `fsm.rs:88` — while any health/armor pad is within 64 u the bot never looks for an enemy. Delete the field and the `Pickup` payload, or wire it up | Two defects in one (dead field + combat suppression); neither is N6. Reviewers: both |
| T3-c | jev's `retreat_pad()` (in `brains/jev/pads.rs`, anchor "best[0].or(best[1])") has **no health check**: `EntityClass::ItemHealth => 0`, `ItemArmor => 1`, and it ends `best[0].or(best[1])` — preferring the health slot. A full-health jev bot that retreats walks to a pad it cannot pick up, ~110 lines below the `slot()` guard at `:139` that gets it right. One `hp < FULL_HEALTH` arm is the cheapest fix now that T3 established the predicate | Outside T3's Files list; jev is a learned-policy brain and its retreat path was not in scope. Reviewer: hoodie |
| T3-d | **xon diverges from the server's refusal.** `brains/xon/goals.rs:314` rates `ItemHealth` through `health_armor_value(HEALTH_ARMOR_BASE=5000.0, HA_AMOUNT_EST=25.0, 1, ctx.health, ctx.armor, false)` (`xoncore/rating.rs:67-82`) = `5000 × (25/health).min(2.0)` → **1250 at health 100**, positive, so the `if value <= 0.0 { continue }` at `goals.rs:324` does not fire and xon routes full-health bots to refused pads. Left alone deliberately: xon is a documented port of Quake III Arena's `roles.qc` goal-rating model, and compensating for a class-coarseness *we* introduced would break the port's fidelity. Record it as a known divergence | Changing a ported external algorithm to paper over our own `EntityClass` coarseness is the wrong trade. Reviewer: neckbeard |
| T3-e | `best_item_goal`'s hunger bump is gated on `view.is_low_health()` = `health < 25` (`perception.rs:618-620`), so a bot at 25–99 gets **no** health hunger at all while `best_item_goal_weighted` ramps at 50/80. Two pickers, two unrelated thresholds, and the un-weighted one has a dead zone | Pre-existing; orthogonal to the refusal gate (which is a *filter*, not a multiplier). Do not conflate the two when fixing. Reviewer: neckbeard |
| T3-f | `brains/main.rs` (anchor "let weapon_in_reach = matches!(") computes `weapon_in_reach` as `matches!(best_item_goal_weighted(…), Some((_, EntityClass::ItemWeapon)))` — it reads **which item won** `max_by`, not whether a weapon exists. T3's filter removes health candidates, so at full health the winner can shift and flip that bool from false to true (it feeds `flee_hard`). Probably an improvement, but it means the guard is **not confined to goal choice** | A consequence of T3 worth knowing before T10–T12 change combat gating. Reviewer: hoodie |
| T3-g | **A `cargo test <filter>` that matches unrelated tests is a silent false green.** Plan 75 T3's own Verify line (`cargo test -p brain health`) matched 8 pre-existing tests, none testing N6, and printed `8 passed`. T2's was worse in the other direction: `cargo test -p q2proto carried` matched **zero**, and a 0-test run also exits 0. Neither form is caught by the exit code. T27 should harvest both into `pitfalls.md`: a Verify step must name the tests it expects, and the run must list them | Generalizable verification gotcha, same shape as T1-f/T1-c. T27's scope. Reviewers: both |
| T3-g2 | **The inventory, measured at T5 — three more Verify lines in this plan carry the same trap.** `cargo test -p qbots health_event` (T20's Verify line) → **0 passed**. `cargo test -p qbots low_power` (T24's Verify line) → **0 passed**. (`cargo test -p brain recorder`, the other half of T24's line, → 10 passed and is fine.) So of the plan's five filter-based Verify steps, **four matched zero** (`carried`, `session_end`, `health_event`, `low_power`) and one matched 8 unrelated (`health`). T20's and T24's must be fixed by their own tasks; this row is the evidence for T27's `pitfalls.md` entry | Measured, not assumed — run all five before closing T27. Reviewer: hoodie |
| T5-a | **Alternative storage for the session mark: a per-attempt `Arc<AtomicBool>` created in the supervisor and passed into `bot_task`**, with `had_session` OR'd with `joined.load()` after the task ends. Zero mutex, exact lifetime, no fleet-wide key space, and no `FleetStats` growth. Rejected for T5 because it adds a 17th parameter to a fn that already needs `#[allow(clippy::too_many_arguments)]` and deviates from the plan's letter — but it is the more principled shape if session state ever needs to be per-attempt rather than per-bot-lifetime | Needs a plan amendment, so it is the human's call. Reviewer: neckbeard |
| T5-b | **`context/pitfalls.md` entries T5 earned.** (i) The `res?` → ECONNREFUSED-after-Active path: `bot_task`'s recv arm (`let n = res?;`) propagates raw socket errors from a *connected* UDP socket, which on Linux yields `ECONNREFUSED` after an ICMP port-unreachable (server restart, NAT/session churn) — a genuine session ending in the exact error Plan 53 reserves for "never joined". (ii) The rule it implies: **`had_session` must be derived from lifetime state (`FleetStats`), not from `Ok`**. (iii) `was_active` is per-*task* and `has_joined` is per-*bot-lifetime*; they diverge in exactly one useful combination (`false`/`true`), which is why T5 is not redundant with Plan 64 | `pitfalls.md` is T4's and T27's file and T4 is blocked, so writing it now would collide. T27 harvests. Reviewer: hoodie |
| T5-c | **`joined_count()` is logged but not displayed.** It goes into the fleet heartbeat (`bots=N joined=K`), which is enough to detect the guard stopping. It is *not* in `log_competition_scoreboard`, because that is a per-group aggregate (`ModeScore`, grouped by the `qbots_N` name prefix) and adding a session column there is a report-format change. If per-bot session state ever belongs in a report, the right shape is `FleetStats::joined_names() -> Vec<String>` (one lock, sorted), not a `BotTally` field | Report-format change, outside T5. Reviewer: hoodie |
| T5-d | **`preflight_capacity` is a SECOND way a run fails on capacity, before any `bot_task` starts**, and `classify_session_end` does not cover it. Cited by symbol, because the first cut's numbers were wrong: it cited `supervisor.rs:338` as the *definition* (that line is a **call** site) and `:504`/`:708` as the call sites (`:504` matches nothing). Truth: defined at `async fn preflight_capacity(`, called twice — anchors `preflight_capacity(addr, count, loose_botcap).await?` and `preflight_capacity(addr, total, loose_botcap).await?`. Name it in the plan so nobody over-claims T5's scope: T5 fixes the *post-connect* fatality decision only | Adjacent, not in scope. Reviewer: neckbeard |
| T5-e | **Name aliasing.** `name` keys `bots`, `maps` and the new `joined` set, so two concurrent supervisors sharing a bot name would share a `joined` flag. For a *fatality* decision that matters more than for a kill count. Inherited from the existing tally keying, not a T5 regression | Redesigning the key is not this task's job. → Open Questions if it ever bites. Reviewer: neckbeard |
| T5-f | **The tracker's Deviations section mixes four audiences in one flat list** and is now long enough that the actionable items are invisible. hoodie's diagnosis: length is not the disease, *audience-mixing* is. Split by kind — (a) gate/process history + commit hashes → git historian; (b) design decisions + rationale → next editor of that code, cap at ~5 lines; (c) vendor arguments / refuted claims → `context/distilled.md` / `pitfalls.md` via **T27** (do **not** rewrite them now; T27 is scheduled to harvest them and writing twice is how copies drift); (d) **action items for future tasks** → promote into the owning task row or the Follow-ups table, which is the only kind that changes behaviour. Also: a deviation that contradicts a plan **Key Fact** must be corrected *in the plan*, not just recorded in the tracker — a tracker-only correction leaves the plan lying to T6–T27. Format precedent already in the repo: completed tracker 72 keeps a one-line summary in the table and the detail in the section. The T3 Evidence cell is ~1100 chars with verbatim `left:`/`right:` dumps; trim to the counts and the discriminating assertion name | Docs hygiene, no code impact. Reviewer: hoodie |
| T5-g | **The citation pass found two errors that predate T5 and are not caused by any line shift.** (i) T3-b and T3-f cited bare `main.rs` but meant `brains/main.rs` — the numbers were right, the *path* was ambiguous, and read against `qbots/src/main.rs` they land on CLI arg declarations. Only 5 of 30 citations in the plan were path-qualified. (ii) T5-d's own first cut cited `supervisor.rs:338` as `preflight_capacity`'s **definition** (that line is a *call* site; the def is `async fn preflight_capacity(`) and `:504`/`:708` as the call sites (`:504` matches nothing). Both fixed by moving to symbol anchors. Recorded because (i) is a *class* of error no band arithmetic catches — only a path check does | Fixed in T5's commit. The convention that prevents (i) is now in `RULES.md` → Content Style |
| T5-h | **The historical-citation sweep.** `RULES.md` now separates **live** citations (renumber or convert) from **historical** ones — `Context`/Key-Fact prose and a completed task's `**Before**`, which must be converted to a time-invariant symbol or dated, *never* renumbered. Two confirmed stale historical citations in Plan 75's own Context: `parse.rs:166-174`, cited for "reads each `svc_spawnbaseline`" but now holding configstring reading, and `conn.rs:413-418`, cited for `Conn::reset_level_state` but now holding `oob_line("getchallenge\n")`. Both went stale under already-committed T1–T3, not T5 — and renumbering them would point at **fixed** code while the sentence still describes **the bug**. The T1–T3 Before-snippet numbers have the same property; Tier 3 exempts them from annotation, but a reader who follows one still lands on post-fix code | One docs sweep across the Context section, not T5 — do it as a single pass so the live/historical call is made once per citation. Reviewers: both |
| T5-i | **Warning noise on every `just all`.** The 6 pre-existing cargo *manifest* lints (unused `bytes`/`serde` in the root `Cargo.toml`; unused `brain`/`glam` in `crates/tools/Cargo.toml`) print **12 warning lines** per gate run. They are not gated by `-D warnings`, so the suite is green — but operators learn to skip warning output, and the next real warning gets lost in it | T27 owns gate hygiene and `context/pitfalls.md`. Fix is to drop the unused deps or put them behind a feature. Reviewer: hoodie |
| T6-x | **The hull-rest residual: T6's drop fix is exact for flat ground but not for groove nodes.** `floor_waypoints_multi` has a second push path — `hull_rest_z` — for nodes whose 32×32 hull rests *above* the point-trace floor in a V-groove, 45° channel bed or drain duct, searching up to `HULL_REST_MAX = 40.0`. Their origin is therefore `floor + 24 + up to 40`, so `(an[2] + HULL_MINS[2]) - floor_z` reads a positive residual up to 40 — and since **`HULL_REST_MAX (40) > STEP (18)`**, a groove node resting ≥ 18 u above its point floor still emits an edge after T6. Arguably correct (a bot resting 40 u above a groove bottom *can* drop), but it is a gap, not a decision. **Exact fix:** trace the node's OWN column for its floor (one extra `MASK_SOLID` trace against the 8 already done) and measure `own_floor - floor_z`, which kills the origin-offset question for every node kind at once. `detect_jump_edges_hull_rest_node_still_jumps` pins the boundary and will fail loudly when this lands — note it does **not** track the generator's constant, it hand-builds nodes, so moving `HULL_REST_MAX` alone will not break it | Measure in T8's diff whether any map actually has groove nodes above the threshold before deciding it matters. Reviewers: both |
| T6-y | **T6 filters water at the LAUNCH end only — a dry node can still land in water.** The probe traces *through* liquid to the pool bed (`deadly.rs`: MASK_SOLID traces "pass straight through liquids and stop on the solid *bed*"), `drop` lands inside `STEP..=MAX_FALL`, `landing_strip_deadly` passes because water is not lava, and `nearest(&landing)` can return a tagged swim node. `edge_kind` consults `jump_yaws` **before** `swim_edges`, so the result is typed `Jump` — the same "brain told to jump where it should swim" failure T6 closes on the launch side, with the roles reversed. Pre-existing, not introduced by T6, and deliberately left: falling into a pool is legal and the swim edges take over on arrival. Two candidate guards if telemetry shows bots wedging at pool edges: `if graph.is_water_node(b) { continue; }`, or better, test the landing probe point directly with `cm.point_contents(&[px, py, floor_z + 1.0]) & MASK_WATER != 0` (covers lava/slime too, and does not depend on node tagging). Second-order: the launch policy is now "water never launches a jump" in `detect_jump_edges`, but `bridge_components_via_jump` and `rescue_stranded_spawns` do not check `is_water_node` at all — state the policy in one place if this is ever revisited | Filed, not fixed. `detect_jump_edges_dry_node_may_land_on_water` pins the boundary so an over-broad future fix cannot pass silently. Reviewers: both |
| T7-a | **`mapcache`: tell the operator why the cache missed; never leave a torn `.qnav`** | two small fixes in one file, filed together because v28 makes both urgent (every operator hits the miss path at once). (i) `parse()` returns `None` at the version check, the fingerprint check and on any short read, so **three completely different situations produce one indistinguishable error**; add a `tracing::warn!` naming the reason, since after a version bump *every* cache on the box is stale and "no fresh cache" reads like a missing file. (ii) `save()` uses `File::create`, so a crash mid-write leaves a torn `.qnav` that the next reader silently treats as a miss — write `path.with_extension("tmp")` then `fs::rename`. Also worth one line in the error string: after a bump the right recovery is the **glob** (`--map 'q2dm*'`), not the single map the message currently suggests. Reviewers: both |
| T7-b | **Add a clip census to `bsp_verify`** | so T8 can re-run it per map instead of relying on an out-of-tree script only one person can run. **Trap:** `bsp_verify.rs:59` classifies brushes with `contents & MASK_SOLID != 0`, which is the **wrong predicate** for this — a `CONTENTS_PLAYERCLIP`-only brush scores 0 there, so a census built on it reports zero clip brushes on maps that have them. Test `CONTENTS_PLAYERCLIP` explicitly. Report per map: total brushes, brushes with the clip bit, brushes that are clip-but-not-already-solid, and of those how many sit in a leaf the new mask matches (the leaf-gate count). Reviewer: hoodie |
| T7-c | **`context/pitfalls.md`: the nav leaf gate is vendor parity, not a gap.** | `trace_to_leaf` returns before scanning brushes when the leaf contents don't match the mask, and `point_contents` is leaf-only with no mask parameter. Both mirror the server exactly (`collision.c:809`, `:549`). Consequence: a brush-level clip brush is invisible to *either* mask unless its leaf carries the bit, and switching a mask on a `point_contents` site cannot change that. **Do not "fix" it** by dropping the gate — `CM_RecursiveHullCheck` applies the same gate against the same clipmask, so qbots would become *stricter than the server*. T7's census: 239/240 target brushes reachable, the one exception being a single brush on `chaosctf_fury`. → T27 harvests |
| T8-a | **The jump-edge orientation invariant is structural but unasserted.** `jump_edges` insert sites are not canonicalised: `detect_jump_edges` inserts `(a, b)` in node-INDEX order (`navgraph.rs:1778`), while `bridge_components_via_jump` and `rescue_stranded_spawns` insert `(hi, lo)` in **Z-height** order (`:1432`, `:1567`; the orientation is `if a[2] >= b[2]`). Two guards keep one pair from occupying two keys, and keep `edge_kind` from returning `Walk` for a traversable jump: **(a)** every pass pushes `adj` in exactly the orientation it stores the key in, and A\* traverses `adj`, so a path step can only ever present the inserted orientation; **(b)** the bridge pass seeds its union-find from `components()` computed **after** detect pushed into `adj (`build.rs:169` → `:174`) and skips any candidate with `uf.find(hi) == uf.find(lo)`, so a detect pair is same-component and never re-added reversed. **Neither guard is pinned by a test.** A future pass that pushes `adj` both ways, or seeds the union-find before detect, would silently reintroduce the collapse T14 just closed. Test to write: on a *generated* graph, every key in `jump_edges`/`swim_edges`/`ride_edges`/`teleport_edges` must have a matching directed entry in `adj`. | Found during T8's review and **checked, not filed as a bug** — no live case exists; I and neckbeard independently traced both guards. It is a regression guard for an invariant that two code comments now depend on. Needs a generated graph, so it belongs beside the `world` integration fixtures (`ride_q2dm3.rs`, `water_q2dm1.rs`), not the `from_raw` unit tests — `from_raw_with_jumps` deliberately does not push `adj`. Reviewers: neckbeard |
| T11-a | **The lava-escape override is a second entry point into F25, and T11 does not close it.** `brains/main.rs` runs `hazard::escape_from_lava` immediately after the dodge and stomps `forward`, `side`, `jump`, `up` and `set_view_yaw` unconditionally whenever it returns `Some` — gated only on health > 0. It fires if **either** `pos` or `pos - 20` reads lava/slime (`hazard.rs:195-199`). On a train crossing a lava pool a rider's body normally reads air at both depths, but a deck within ~20u of the surface trips it and shoves the bot off mid-ride — identical symptoms to F25, invisible in the logs. | **Deliberately NOT fixed in T11**, so it is a decision and not an oversight: lava escape is documented as outranking "combat, dodge, and route" by design, and a bot standing *in* lava that does nothing is worse than one that leaps off a train. Decide it on evidence, not intuition — T17's archive can say whether any `P`-flagged frame is followed within a few ticks by `EVT lava_escape`. Reviewers: both |
| T11-b | **q3's random jump/crouch is ungated by traversal, and ranks ABOVE xon.** `brains/q3/mod.rs:797-808` fires `mv.jump()` on `self.roll() < self.ch.jumper` (cooldown- and `rim_near`-gated) after `traverse.apply` at `:388`, which **discards its result** — q3 has no `traversing` binding at all. A personality-roll crouch mid-ladder is the same fall death as F25 with no logic behind it, and q3's ladder branch sets `mv.jump` deliberately (`traverse.rs:348`). | Needs a signature change or a new field, i.e. its own diff. **xon needs nothing** (`:544` already gates on `!traversing`) and **zb2 needs nothing** (no projectile dodge). Bundling three brains would confound the T17 A/B. Reviewers: both |
| T11-c | **The hazard mirror-or-zero ladder is copy-pasted three times, and T11 is the fourth touch.** `brains/main.rs` (dodge), `brains/xon/mod.rs:435-444` and `brains/q3/mod.rs:760-777` each inline `dir_is_hazardous` -> negate -> re-check -> zero. Extracting `hazard::gate_dodge_dir(cm, pos, dir) -> Vec3` is right. | It touches three brains at once for a refactor with no behaviour change, which would confound the T17 A/B the same way T11-b would. Reviewer: neckbeard |
| T12-a | **The dodge score is not comparable across threat kinds, and T12 made that load-bearing.** `score = max_dist - dist` uses 300 for rockets and 256 for grenades (`danger.rs:23,25`), so at equal distance a rocket always outscores a grenade by 44, and a grenade wins only when it is 44u+ closer. Pre-T12 that only picked the strafe DIRECTION; post-T12 the winner's kind also decides whether a jump happens. T12 sidesteps it for the jump (the rule keys on `rocket_in_play`, not the winner) but the direction choice still carries the bias. | A normalised score (`1.0 - dist / max_dist`) is a two-line fix that **changes behaviour**, so per one-task-per-commit it is its own task. Reviewers: both |
| T12-b | **`danger.rs`'s grounded-oracle premise is FALSE — the real bit already exists.** Its doc claimed we lack a cheap oracle for grounding. `PMF_ON_GROUND = 4` is defined at `traverse.rs:41-43`, and `SelfState.flags: u32` already carries `pm_flags` through from `perception.rs:671`. It is one `pub const` away; `danger.rs` cannot name it only because the const is private to `traverse.rs`. The velocity proxy (`\|v.z\| < 40`) is strictly worse — it reads TRUE at a jump's apex. | Swapping the oracle changes WHEN jumps fire, which is not F26 (the comment/code mismatch). Its own task. Reviewer: found during T12, not by review |
| T12-c | **Open Question: should a grenade at very close range earn a jump?** The rule is that grenades never do, because they arc. But a grenade detonating at your feet is the one case where height reduces Q2's radius damage. The honest rule would be distance-gated (`is_grenade && dist < ~96-128`), needing `dist` carried through plus a fuse/bounce check to be meaningful. | **Unmeasurable today, twice over**: the movement band disables combat, and "deaths by grenade" needs the obituary path, which is dead until Bug 8 / N7 lands (`perception.rs:682-689` reads `CS_PLAYERSKINS` as the wrong InfoString format). Do not attempt without both preconditions. Reviewers: both |
| T12-d | **T12 creates a new reachable "do nothing" state.** `main.rs:859-867` can cancel the strafe entirely (`strafe_dir = Vec3::ZERO` when both flanks are hazardous), and `:872` then jumps only `if dodge.jump`. After T12 a grenade with both flanks hazardous means **the bot stands perfectly still**, where today the jump at least did something. The comment at `:856-858` ("the jump still fires either way") is now kind-qualified in a way it isn't. | Standing still is the better answer — jumping into lava is death — but it IS a new state. Tracker line only, no code change. Reviewer: hoodie |
| T15-a | **`path_inner` has no out-of-range guard and panics.** It indexes `self.nodes[start]` immediately, while `flood_costs_weighted` *does* guard (`if from >= n { return g; }`). Today `plan_path` is safe by construction — `nearest()` and `nearest_reachable_from()` return in-range indices — but T15 added a new **public** entry point (`path_weighted_excluding_edges`), and a new public entry point is the first thing someone calls with a stale index. | **Its own commit**, deliberately: adding `if start >= n \|\| goal >= n { return None; }` changes `path()` from panic to `None`, which would falsify the "behaviour-neutral generalisation" claim made for `a32678e87`. Folding it in would make that commit's central assertion unverifiable. Reviewer: hoodie |
| T15-b | **`path_inner` allocates three `Vec`s of size `n` per query** (`g`, `came`, `closed`) — ~24 KB on a 20k-node graph — and a degenerate replan pays it twice. Reusing scratch vectors across calls is a larger win than any closure tuning (mutation E proved the closures are free). | Not measured as a problem. Do it as its own task **if T17 shows replan latency matters**; premature otherwise. Reviewer: hoodie |
| T15-c | **`flood_costs_weighted` honours neither blacklists nor the z-penalty.** T15 unified the `path*` family onto one loop, which makes the asymmetry easy to miss: the xonnav rating session floods the graph once and rates N candidates against per-node costs, so it marks routes while ignoring both the fell-off-ledge blacklist and the down-then-up penalty the `path*` family now shares. | A documentation trap rather than a bug — nobody has asserted symmetry — but the next reader who assumes the families behave alike will be wrong. One `pitfalls.md` line and a doc note. Reviewer: neckbeard |
| T15-d | **After blacklisting a fall edge with a `skip_idx`, the bot resumes on the SAME path.** At `nav.rs:658-664` the skip target is taken from `current_path`, so the new blacklist is not re-queried until the next `plan_path` — and the skip target can re-approach the bad geometry from a *different* predecessor, which is exactly the case the edge blacklist was built to handle ("lets A\* still reach `dest` via other incoming edges"). | Pre-existing and out of T15's scope, but T15 is what makes the blacklist actually reach this code path. **T17 should watch for repeat-falls-with-skip specifically.** Reviewer: hoodie |
| T15-e | **The cap's utilisation is invisible.** `:184-185` already logs `bl_edges`; extending it to log `edge_blacklist.len()` against `EDGE_BLACKLIST_MAX` (or an evicted count) would tell a T17 run showing repeat falls whether the cap was the binding constraint. | One field, saves a guessing session. Nice-to-have, not a correctness issue. Reviewer: hoodie |
| T15-f | **A fell-off-ledge edge is a geometric fact about the MAP, not a per-bot one.** Two bots falling off the same staircase should share the knowledge, so the second avoids it on the first replan instead of the first fall. | **Needs a human decision, not a subagent's.** A process-wide shared structure breaks AGENTS.md's per-bot-isolation rule ("no shared mutable world state across bots — they cannot see each other except through server frames"). Marked out of scope for T15. Reviewer: hoodie |
| T16-a | **The flat-wall condition is now duplicated.** T16 made the orbit-timeout check at `nav.rs:~746` live, but `blacklist_waypoint_if_blocked()` (`:870`, condition at `:902`) is a verbatim copy of the same hull sweep — same `cm.trace(…, HULL_MINS, HULL_MAXS, MASK_PLAYERSOLID)`, same `!t.startsolid && t.fraction < 0.9`, same blacklist push with `GIVEUP_BLACKLIST_MAX` eviction. Two copies of one rule drift the moment `0.9`, the hull or the mask is tuned in only one. | Extract a shared `fn hull_blocks(cm, from, to) -> bool` used by both, leaving the logging at each site (the messages describe different events). A pure refactor, but it touches two live paths, so its own commit. Reviewer: hoodie |
| T16-b | **The `!startsolid` guard is untestable with `half_space`, and an embedded bot force-advances forever.** Mutation M2 (delete the guard) is unobservable in a single-brush model: `clip_box_to_brush` returns WITHOUT setting `fraction` when `!startout`, so a startsolid trace keeps `fraction=1.0` and the guard is redundant there. It only matters for a real multi-brush BSP. Separately (neckbeard MED-4): a bot genuinely embedded in geometry is startsolid every tick, so it never gets a wall replan — and `force_replan()` already exists on the trait. | Needs a BSP fixture (heavy) to test the guard, and a design decision for embedded-bot replan (`if t.startsolid { self.force_replan(); }` vs leaving it). Out of T16 scope; the guard is kept as-is (polarity is correct). Reviewer: neckbeard |
| T16-c | **Call-site wiring is untested (mutation M1).** The steer tests drive `NavigationDriver` directly, so reverting any of the three fixed sites (`main:471`, `q3:287`, `xon:228`) to `None` is caught by NOTHING — the branch just goes dead for that brain again, which is the exact T16 bug. The plan's "grep prints nothing" is a one-time manual check, not a regression guard. | Add `pub saw_cm: bool` to `StubNav` (set in `update`) and assert in a brain test that a `cm: Some` tick sets it. No q3/xon/main test passes `cm: Some` today, so it needs new scaffolding. Cheap (a field + one test) but out of T16 scope. Reviewer: hoodie |
| T16-d | **Edge-vs-node blacklist refinement (nice-to-have).** The flat-wall branch blacklists the waypoint NODE. Verified safe (a blacklisted GOAL is a no-op in `path_inner`), but for an INTERMEDIATE node, blacklisting the specific EDGE (`prev → wp`, the pattern the fell-off-ledge branch uses at `:714`) is more surgical — it lets A* still reach `wp` via other incoming edges instead of excluding the node outright. | Not a safety issue (HIGH-1 refuted), purely routing quality. Needs `prev_in_path` recomputed (it is scoped inside the `dz > LEDGE_DZ` block). Its own commit. Reviewer: neckbeard |
| T16-e | **`wall_blocked = Some(false)` conflates "trace clear" with "trace started inside solid geometry" (embedded bot).** The force-advance log field is `!t.startsolid && t.fraction < 0.9`, so `Some(false)` covers BOTH a genuinely clear path AND a startsolid (embedded) bot — indistinguishable in one field. T17's smoke logged `wall_blocked=Some(false)` on a force-advance and it is impossible to tell from the log which it was. The `nav.rs:763` comment was corrected to say "clear OR embedded" (T17 commit); the FIELD itself still cannot split them. | Give `wall_blocked` a third state (e.g. an enum `Clear \| Embedded \| Blocked`, or log `t.startsolid` alongside), so "did not replan because clear" is separable from "did not replan because embedded — which force-advances forever" (the latter is T16-b's embedded-bot replan concern). Nice-to-have interpretability, not a correctness bug. Reviewer: hoodie |
| T16-f | **The flat-wall branch fires during combat-strafe and now abandons the chase.** `main.rs:471` calls `nav.update(pos, cm)` every tick, including while chasing/strafing — the opposite of the two `q3` keep-warm sites T16 held at `None` because "an orbit timeout during strafing is a normal combat state" (`nav.rs:577-583`). T17's smoke saw 12 wall-replans with 2143 shots fired, so a fraction are combat-strafe timeouts; each sets `goal_abandoned` → `clear_target()` + Roam (`main.rs:477-480`), dropping a chase that may be perfectly normal. | Decide whether the wall branch should be gated on a non-combat state (so a strafing bot keeps its target), or whether dropping the chase on a wall-blocked waypoint is acceptable. This is a behaviour change T16 introduced, surfaced by T17's live smoke — a genuine T18–T26 candidate, not a nice-to-have. Reviewer: neckbeard |
| T18-i | **`sample_presence`'s O(enemies × known) scan + per-enemy `String` clone.** Filed in T18's Deviations as "for T19/T20" — T19's scope was obituary parsing and T20 is `main.rs`-only, so neither picked it up. Fix shape (T18 review, corrected at T19 by hoodie): an O(1) `player_nodes.contains_key(&name)` first-seen check retiring the `known_names.iter().any` scan — **the `player_nodes` insert/update must still happen EVERY frame**: it is the staleness refresh (`on_print`'s TTL gate is `frame - last_frame > PLAYER_NODE_TTL`), so a guard that skips the insert silently breaks staleness while every test that doesn't advance `frame` stays green. The clone retirement is the separate half (move-not-clone where borrowable); `known_names` stays a `Vec` for observation order. | **No task T20–T26 touches `observed.rs`** — if still open at T27, land it as its own micro-commit (behaviour-neutral by construction, band-safe) or hand it to the human. Reviewer: hoodie |
| T20-a | **Retire the dead `Worldview::detect_damage` + `prev_health`** (`perception.rs:131/467/473-516`): zero callers workspace-wide (grep-verified at T20), identical log strings to main.rs's blocks (including the hardcoded `error!(health = 0, ...)` main.rs inherited), `pub` in a lib so the zero-warning gate never flags it. After T20 there is exactly one live health-transition classifier (`health_event` in main.rs) + one dead copy inviting a fourth. | Its own micro-commit (dead-code removal in a lib is public-API surface; no task T21–T26 touches perception.rs's damage path). Reviewer: hoodie |
| T20-b | **Phantom `Healed` on respawn after a death outside block 2's window.** `last_health` resets ONLY on level change; if the bot dies on a non-Active/intermission tick (block 2's unconditional `Some(0)` write never lands) and respawns in the same map, block 1's `prev > 0` filter sees the stale alive value and books `record_health_pickup(respawn − prev)`. Pre-existing; T20's `health_event` inherits it (documented in the enum doc). A one-line close exists (unconditional write in block 1) but it is a STATS behaviour change — both reviewers said do not fold it into a fix task. | File, don't fix (neckbeard MED, hoodie MUST-DECIDE). Needs a decision + its own measurement (pickup telemetry). |
| T20-c | **`on_self_damage` takes no damage amount** — `record_damage` is a fixed bump, so the F22 fix makes danger bumps damage-blind AND more frequent (ten ticks of 3-damage chip heat a node ten times harder than one 30-damage rocket). Scales nav `cost_overlay` inputs. T20's band re-run (14/24, within noise of T17's 16/24) showed no regression; if a future band drops, this is the first suspect. | Touches `observed.rs`/`heatmap.rs` — per the T18-i hand-off note, file, don't do. Needs a bump-scaling design decision. Reviewer: hoodie |
| T20-d | **F22 is not fully closed for damage taken during intermission or non-Active ticks**: block 1 logs them (it runs on every frame tick) but block 2 never runs, so the heatmap is not marked. Pre-existing and arguably correct — a frozen bot isn't "under fire". | Not a bug to fix; a scope note so nobody re-reports it as F22. Reviewer: neckbeard |
| T22-e | **The movement harness calls NO brain event hooks.** `scenario.rs` has zero `.on_*` hits — it builds the brain, calls `set_map` once (:566) and `tick` (:751), so T22's death/map resets (and every other event-hook state: `on_kill`, `on_stall`, …) never fire on the harness path. T22 wired the fleet path fully and gave runtester (the harness brain) the same overrides so nothing is missing the day this is accepted. | Wiring `on_death`/`on_map_change` into scenario.rs **changes the measurement instrument** — band comparability across the whole plan series hinges on the harness not moving mid-series. The human decides when (probably after Plan 75, with a fresh baseline). |

---

## Verification Checklist

- [x] T1: `new_entity_decodes_from_baseline` fails before the change and passes after
      — RED `modelindex left: 0, right: 7` (46 passed / 1 failed), GREEN after (q2proto 47). Tracker Evidence.
- [x] T1: a level reset and a new `ServerData` both empty the baseline table
      — `serverdata_empties_the_baseline_table` + the `changing` assertion inside
      `baselines_are_stored_and_used_as_the_delta_source` (client 35 passed). Tracker Evidence.
- [x] T2: a carried-through entity has `event == 0`
      — RED captured **per line** (inner: `left: 1, right: 0`; trailing: `left: 2, right: 0`), GREEN
      after. One fixture hits both loops + the delta path. Tracker Evidence.
- [x] T3: no picker returns `ItemHealth` at health 100
      — RED captured with all four guards disabled: `health_pack_only_at_full_health_is_not_a_goal`
      → `left: Some(ItemHealth), right: None`; `roam_targets_health_only_when_the_server_will_take_it`
      → `left: Vec3(200,0,0), right: Vec3(500,0,0)`; `flee_stops_pointing_at_health_once_the_server_refuses_it`
      → `left: Some(Position(Vec3(300,0,0))), right: None`. The three control tests passed both ways,
      which is what makes the set discriminating. GREEN after: `just all` exit 0, **737 passed / 0 failed**.
      Tracker Evidence. Verified by test **name**, not by the plan's `health` filter (see the Verify
      revision above — that filter matches 8 unrelated tests).
- [x] T4: live log shows movers with `mi > 0` (599 samples, three movers, all `mi>0` with resolved `*N` names — 2026-12-05); `pitfalls.md` and the `main.rs` comment corrected (+ `frame.rs` anchors re-pointed, brain_notes bullet superseding the 2026-06-19 one)
- [x] T5: `TimedOut` after a joined session retries; before any join it is still fleet-fatal in strict mode
      — `session_end_never_joined_strict_is_fatal`, `session_end_joined_timed_out_retries`, and the
      wiring test `session_end_marked_bot_is_not_classified_as_never_joined` which asserts **both**
      halves in one body (registered-but-never-connected → `FatalJoin`; marked → `Retry(HadSession)`).
      RED captured by neutering `mark_joined`: that test fails `assertion failed: had_session` while
      the other 7 still pass — which is the proof it is the only test pinning the `FleetStats` →
      classifier seam. All 3 `has_joined` tests red on the same neuter. GREEN: `just all` exit 0,
      **748 passed / 0 failed**. Counts verified, not exit codes: `session_end` → 8, `has_joined` → 3.
- [x] T6: flat floor → zero jump edges; a real ledge still gets one; `VERSION == 27`
      — **RED** with the drop formula reverted: `detect_jump_edges_flat_floor_adds_none` →
      `left: 6, right: 0` on 4 collinear nodes (**3 adjacent pairs × 2 directed edges**; the
      2-node fixture read `left: 2`). **MUTATION ×2** so neither new test is vacuous: disabling the
      water skip fails `skips_water_nodes` (`left: 1`) with the drop fix intact; reverting the drop
      fails `flat_floor_adds_none` with the skip intact. **GREEN**: `cargo test -p world jump_edge`
      → **5 passed**; `just all` exit **0**, **753 passed / 0 failed**. The plan's original
      `cargo test -p world jump` matched **1** pre-existing test, so it was a false green — the
      Verify line now names all five and asserts the count. **`VERSION == 27` is set but not yet
      proven to reject a v26 cache on a real map** — that needs a regenerated map and is T8's entry
      condition. Tracker Evidence.
- [x] T7: hull trace stops at a player-clip brush; LOS and shot traces unchanged; `VERSION == 28`;
      per-file switch counts in the tracker
      — `playerclip_blocks_hull_but_not_sight` passes, and is **mutation-proven**: zeroing the
      *leaf* contents (brush stays `CONTENTS_PLAYERCLIP`) makes it fail with `fraction 1`, which is
      the leaf gate in `trace_to_leaf` returning before it scans any brush — the reason the fixture
      sets leaf **and** brush contents. `vendor_constants_pinned` **extended**, not duplicated, to
      pin all three constants plus the property F15 turns on. 25 sites switched across `world/`,
      `brain/` and `tools/`; 4 floor/bed locators and the sight/shot/report sites deliberately not,
      each with an in-code reason. `VERSION == 28`, landed **atomically with the `world/` switch**
      — split, and `mapcache::load` would serve a v27 graph under v28 code with no error.
      **Census** (28 real BSPs, out-of-tree): 18 maps carry clip brushes, 10 carry none, 240 target
      brushes, **239/240 reachable** under the new mask — the one exception being a single brush on
      `chaosctf_fury`, which is **vendor parity, not a gap** (`CM_RecursiveHullCheck` applies the
      same gate). So the fix is real, map-dependent, and not a no-op. Gate: `just all` exit **0**,
      **754 passed / 0 failed**, zero code lints, on all five commits. Tracker Evidence.
- [x] T8: 8/8 maps generate, zero connectivity warnings, counts recorded
      — **8/8 ok, 0 err**, and `in_largest == total_spawns` on every map, so the stop condition
      never triggered. A real pre-T6 A/B was run from a throwaway worktree at `b37956aa2` (the
      direct parent of T6): the world-crate delta across it is **exactly T6 + T7**, four commits,
      nothing else — T8 is logging-only and T10–T13 are brain-side. Nodes **−3.3%**, edges
      **−8.8%**, spawn connectivity **identical on all 8**. Both "Expected observation" numbers
      are wrong; see the Evidence row. Table is now `just mapcache 2>&1 | grep 'ROW '`.
      A reviewer's jump-edge **orientation** finding was checked and **not filed** — it is
      structurally unreachable; see Deviations for the proof.
- [ ] T9: prediction committed before the run; `effective R/C` recorded
- [x] T10: 45° target → 45° pitch; GL lobs up at range; the rewritten tests named in the commit
      — `MAX_VIEW_PITCH_DEG = 89` (`pmove.c:1260-1266`), `pitch - lob`, and 45° up survives at
      exactly −45 (old code: −15). GL lobs **up** at 500u (−15) and **dips down** at 100u (+7.19);
      the old code did the inverse of both. **Mutation-proven**: reverting the sign and the constant
      fails exactly 4 tests, 23 pass. **The plan's test census was wrong in both directions** — it
      said three and listed four; the true figure is **two of five** assert the bug, because
      `pitch_clamped_to_15_deg` was a tautology (upper-bound assert against a −75.96 target) and
      three others were vacuous. Both reviewers found a fifth test I had missed. Gate: `just all`
      exit **0**, **755 passed / 0 failed**, zero code lints.
- [x] T11: no dodge strafe or jump while a ride/ladder/swim leg is active
      — predicate is `apply().is_some()`, not `gates.any()` (`xon/mod.rs:544` already gates on it, so
      this makes `main` match `xon`). **main.rs only**: zb2 has no projectile dodge, xon is *already*
      gated, q3's is a different mechanism filed as T11-b. Suppression logs `EVT dodge_suppressed` so
      T17 can tell "vetoed" from "never threatened". **Mutation-proven**: discarding the `apply` result
      fails the veto case while the dodge-fires case *still passes* — the two-case fixture is what makes
      the veto assertion mean anything, since `side == 0` alone would pass on the unfixed tree.
      Gate: `just all` exit **0**, **757 passed / 0 failed**, zero code lints.
- [x] T12: a grenade never sets `jump`
      — shipped `rocket_in_play`, **not** the plan's "winning threat is a rocket": the argmax compares
      `max_dist - dist` across different maxima (300/256), so keying on the winner would cancel a jump a
      closing rocket earned. Mixed scenes unchanged; the jump is removed only in grenade-only scenes.
      `best_is_rocket_jump` → `roughly_grounded`, plus four doc sites that were lying after the change.
      **Mutation-proven, two mutations two named failures** — the airborne-rocket case is what makes the
      grounded guard testable. Gate: `just all` exit **0**, **760 passed / 0 failed**, zero code lints.
      Filed **T12-a** (score not comparable across kinds), **T12-b** (the "no cheap oracle" premise is
      false — `PMF_ON_GROUND` already exists), **T12-c** (close-grenade open question), **T12-d** (new
      "stands still" state).
- [x] T13: first edge of a fresh plan reports its real kind
      — **four** stale sites, not the one the plan named. One `reanchor_prev()` helper; the
      `filter(|&i| i > 0)` is load-bearing for the single-node branch. `distilled.md` and a
      `segment.rs` comment both asserted the old timing as a gotcha and are updated.
      **Mutation-proven**: removing the `commit_path` reanchor fails exactly the two jump tests,
      12 pass including the teleport gate. Gate: `just all` exit **0**, **763 passed / 0 failed**.
- [x] T14: both ends of a non-walk edge survive smoothing
      — the plan's snippet needed its `j > commit_idx + 1` guard **removed**, not merely added to:
      at `j == commit_idx+1` the entering edge *is* the apex's leaving edge, so guarding it leaves
      the destroying round's edge unchecked. Mutation-proven — 3 tests fail on the plan's version.
      Ladders are `EdgeKind::Ride` + `RideInfo.ladder`, so `!Walk` covers them. Gate **767/0**.
- [x] T15: blacklisted edge avoided with an overlay set; blacklist capped; not cleared on goal-reached
- [x] T16: no `update(pos, None)` left in `crates/brain/src/brains` outside tests
- [x] T17: prediction committed before the run; band and smoke recorded
- [x] T18: `"Killer\\male/grunt"` → `Killer`
- [x] T19: non-ASCII names do not panic; only `PRINT_MEDIUM` attributes a death; victim is the prefix
- [x] T20: `health_event` covers damage, death, heal, unchanged
- [x] T21: a given-up pad is not the next pick
- [x] T22: ride latch cleared on death and map change; item memory fresh per map; arrival is 3D
- [x] T23: the life record at a level change carries the ended map's slug
- [x] T24: scenario qport cannot overflow; LOW POWER at fewer than two thirds; `R` appears in a scenario log — wired + unit-proven (`8d90f78aa`); first REAL-log appearance pending, tracker T24-c
- [x] T25: `--jobs 0` and `--spacing 0` are usage errors; a worker panic is a non-zero exit — live: exit 2 each (RED: panic 101 / timeout 124); panic→FAILURE unit-proven (exit-code matrix + scoped-join pin), no live injection seam
- [x] T26: each tool exits non-zero with a message on the listed bad inputs — 16 live rejection runs, all exit 2 named and instant (REDs: 101/124/silent-0/exit-1); bsp_verify run outcomes stay 1, its usage exit moved to 2; gate 826/0
- [x] T27: pitfalls and brain notes on disk; `CLAUDE.md` change proposed, not made silently — 15 local + 3 upstream entries, brain_notes section, distilled re-topicalization on disk; the band edit is proposed in the final report + tracker (root file, human's call); plan at 25/27, no git mv
- [ ] `just all` green before every commit (Rule A); one commit per task, none batched (Rule B)
- [ ] Rule C: `git mv` plan + tracker to `completed/`; `SERIES.md` marked **done**
