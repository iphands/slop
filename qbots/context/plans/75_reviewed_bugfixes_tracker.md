# Plan 75 — Reviewed bug fixes — Tracker

## Overview

- Status: 11% complete (3/27 tasks)
- Start date: 2026-12-04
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
| 1 | T1: Keep spawn baselines; delta new entities from them (F13) | `q2proto/src/frame.rs`, `client/src/{parse,conn}.rs` | done | red captured twice (see Evidence); `Baselines` capped at `MAX_EDICTS`; accessor is `#[cfg(test)]`; 7 new tests |
| 2 | T2: Zero `event` on carried-through entities (N12) | `q2proto/src/frame.rs` | done | both carry-through loops; exact vendor parity; 1 test covering **both** loops + the delta path |
| 3 | T3: No health goal at full health (N6) | `brain/src/{fsm,items,perception}.rs`, `brains/jev/pads.rs` | done | **four** guard sites, not three; `health_wanted()` + `DEFAULT_MAX_HEALTH` in `perception.rs`; jev re-exports; stimpack/mega loss accepted |
| 4 | T4: Live — movers carry their modelindex; correct the notes | `context/pitfalls.md`, `qbots/src/main.rs` comment, `brain_notes.md` | **blocked** | Needs the human's go-ahead (spec: "needs the human's go-ahead"). A server *is* available — the spec accepts "q2dm3 as parked" for T4, unlike T9/T17 which need q2dm1 — so this is one approval away, not a map change. **Notes left untouched** per the W1 gate. Prediction already written (plan `:Expected observation`): moving brush entities log `mi > 0` and `*N`, not `mi=0` / `*?(brush)`; if they still log `mi=0`, T1 is wrong and the notes must NOT be edited. W1 is closed on the `blocked` branch — see Gates. |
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
| W1 | T4 | `just all` green; T4 observed, or `blocked` with notes untouched | **met 2026-12-04 on the `blocked` branch.** `just all` exit **0** — fmt-check, clippy `--all-targets --all-features -D warnings`, **737 passed / 0 failed**, build — on rustc/clippy 1.100.1, after T3 (`ca4bb7041`). T4 is `blocked` on the human's go-ahead and `pitfalls.md`, `brain_notes.md` and the `main.rs:1543-1548` comment are **untouched**, which is exactly what this gate's second branch allows. W2 proceeds; T4 stays open and must be re-run before W3's band means anything about movers. |
| W3 | T9 | T8: 8/8 maps connected. T9: inside or above the band, or the regression written up and decided | |
| W5 | T17 | no worse than T9 (same conditions), or written up and decided | |

## Evidence

Numbers and live checks. Predictions go in **before** the run.

| Task | What | Prediction (written first) | Result |
|---|---|---|---|
| T1 | red→green captures, offline, no server | — (deterministic; the plan marks only test 1 "fails today") | **RED** q2proto `new_entity_decodes_from_baseline`: `modelindex left: 0, right: 7`, 46 passed / 1 failed (delta source temporarily reverted to `EntityState::default()` with the final-API test in place — a 2-arg red could only pin the bug, not the fix). **RED** client, store arm disabled: `baselines_are_stored_and_used_as_the_delta_source` + `serverdata_empties_the_baseline_table`, `left: None, right: Some(7)`, 33 passed / 2 failed. **GREEN** after: q2proto 47 passed, client 35 passed; `just all` exit **0**, **729 passed / 0 failed** on rustc/clippy 1.100.1. |
| T2 | red→green captures, offline, no server | — (deterministic) | **RED ×2**, one per line, so neither is dead code: inner loop only removed → `the INNER carry-through must zero the event (was 1)`, `left: 1, right: 0`; trailing only removed → `the TRAILING carry-through must zero the event (was 2)`, `left: 2, right: 0`. **GREEN** after both: `just all` exit **0**, **730 passed / 0 failed**. The plan's `cargo test -p q2proto carried` matched **zero** tests before this commit (a 0-test run exits 0 — false green); it now matches 1, so that Verify step is meaningful. |
| T3 | red→green captures, offline, no server | — (deterministic) | **RED**, all four guards disabled at once (two `let wants_health = true;` in `fsm.rs`, two `.filter(\|_e\| true)` in `items.rs`), 361 passed / 3 failed: `health_pack_only_at_full_health_is_not_a_goal` → `left: Some(ItemHealth), right: None` (**the assertion that catches a "zero the val instead of filter" implementation**); `roam_targets_health_only_when_the_server_will_take_it` → `left: Vec3(200,0,0), right: Vec3(500,0,0)`; `flee_stops_pointing_at_health_once_the_server_refuses_it` → `left: Some(Position(Vec3(300,0,0))), right: None`. The three control tests (`hurt_bot_still_targets_a_health_pack`, `armor_is_never_refused_at_full_health`, `low_health_triggers_flee`) passed **with the guards off**, which is what makes the set discriminating rather than a blanket-filter detector. **GREEN** after restore: `just all` exit **0**, **737 passed / 0 failed** on rustc/clippy 1.100.1. Verified by test **name**, not by the plan's `health` filter — see Deviations. |
| T4 | `QBOTS_OBSERVE_MOVERS=1 connect-one`, ~1 min | movers log `mi > 0` and `*N`, not `mi=0` / `*?(brush)` | |
| T7 | `MASK_SOLID` uses switched / kept, per file | — | |
| T8 | per map: ok, nodes, edges, jump edges, warnings, spawns connected (v26 → v28) | 8/8 ok, 0 warnings; q2dm1 jump edges ≈ 48,250 → ≈ 13,000 | |
| T9 | 24-bot `spawn-to-spawn`, parked q2dm1: `effective R/C`, deferred, `A` frames/run | effective 13–16/24, 0 deferred; fewer `A` frames than a pre-T6 log | |
| T17 | same batch + 5-min 8-bot `run` | band ≥ T9 − 2; 0 panics, 0 fleet shutdowns; ≥ 1 wall-replan line from a non-runtester brain | |
| T25, T26 | exit codes on the listed bad inputs | all non-zero with a message | |

## Deviations

- **2026-12-04, pre-T1 — the gate was red on arrival, and the plan said it was not.** `just all`
  failed on `clippy --all-targets --all-features -D warnings` with two lints:
  `manual_range_contains` at `q2proto/src/frame.rs:132` (T1's own cap guard) and
  `needless_range_loop` at `q2proto/src/playerstate.rs:142` (pre-existing at HEAD, byte-identical
  per `git show HEAD:`). The plan's Key Fact claimed clippy exit 0 on cargo **1.98.1**;
  `rust-toolchain.toml` pins `channel = "stable"`, not a version, and it resolves here to
  **1.100.1** (2026-11-25) — 1.98.1 is not installed. Rule A forbids marking a task done with
  warnings outstanding and W1 is gated on `just all` after T4, so this reddened all 27 tasks:
  critical path, not hygiene. The pre-existing lint is cleared in **`a3ca74417`** as its own
  non-task commit, mirroring **`8acd93bf4`** (the same class of failure before Plan 72's T6,
  recorded at `completed/72_jev_decision_brain_tracker.md:239-243`). The falsified Key Fact and
  the Rejected Claim that instructed later passes *not* to fix it are corrected in **`c4bfc3dfe`**.
- **`playerstate.rs:142` allowed, not rewritten.** Clippy's `iter_mut().enumerate()` form is
  behaviour-identical today (`MAX_STATS = 32`, `stats: [i16; MAX_STATS]`) but moves the loop bound
  from the protocol constant to `stats.len()`; a future reshape of `stats` would then silently
  change how many `read_i16()` calls are consumed off the wire — a desync surfacing many frames
  later, not a compile error. Kept the transcription of `cl_parse.c:670-679` with a scoped
  `#[allow]` and the citation. Precedent for the allow: `world/src/navmesh/heightfield.rs:84`.
- **`Baselines` capped at `MAX_EDICTS = 1024` (`shared.h:185`), not 4096 and not unbounded.**
  Parity-exact rather than merely safe: `sv.numbaselines` never exceeds the protocol limit and
  `sv_entities.c:112` passes `NULL` as the delta source above it, so ignoring a number at or above
  the cap reproduces what the server sends. Bounds a malformed stream's growth at ~94 KB per
  `Conn` instead of ~3 MB (`parse_bits` yields a signed 16-bit number). Backed by a lazily grown
  `Vec`, like the reference client's own `Z_Realloc(NextPow2gt(entnum))` (`cl_main.c:137-144`) —
  *not* a fixed `[Option<EntityState>; MAX_EDICTS]`; the plan's `MAX_EDICTS` Key Fact is the
  server's bound, the client's is `MAX_CL_ENTNUM == SHRT_MAX` (`client/header/client.h:342`).
  Declined the suggested `tracing::warn`: q2proto's only dependency is `bytes`, and adding tracing
  to a pure codec crate is not this task's call. → Follow-up T1-d.
- **Reviewer claim refuted — recorded so it is not relitigated.** "The baseline batch ends with a
  `MSG_WriteShort(0)` sentinel, so the terminator arrives as a `Spawnbaseline` with `number == 0`
  and stores a phantom baseline that makes `is_empty()` permanently false." There is no sentinel:
  `SV_AddBaselines` (`sv_user.c:168-221`) writes **one `svc_spawnbaseline` opcode byte per
  baseline** (`:194`) and then a `svc_stufftext` — `precache N`, or `cmd baselines N i` when the
  buffer ran out (`:213-220`). The cited `sv_entities.c:150` sentinel ends
  `SV_WriteEntitiesToClient`, the *packetentities* merge loop, which `frame.rs:91` already models.
  Index 0 is never sent either: `SV_CreateBaseline` starts at `entnum = 1` (`sv_init.c:161`),
  leaving `sv.baselines[0]` zeroed so the `modelindex || sound || effects` filter skips it.
  `CL_ParseBaseline` adds no guard, so adding one would break parity to handle a case the vendor
  cannot produce. (The related transient-gap reasoning was also corrected: a buffer-full break is
  *not* a permanent gap — `cmd baselines N i` resumes the pull and `on_payload`'s generic `"cmd "`
  forward already handles it. The airtight argument for `None → default` is `sv_entities.c:112`.)
- **`Conn::baselines()` is `#[cfg(test)]`**, following the `cmd_window` precedent at `conn.rs:529`.
  No consumer outside `client` reads baselines yet; promote it when one appears.
- **`Baselines` lives in `frame.rs`**, per the plan's Critical Files, not a new `baselines.rs`
  despite the crate's one-type-per-module convention.
- **Declined as scope creep** past the plan's explicit After snippet, recorded as Follow-ups
  T1-a and T1-b: both clone observations on the delta-source path. T1 does not regress them —
  today's old-entity path already clones twice — but the plan's snippet adds a third clone site.
- **T4 will need `main.rs:1545-1546` deleted**, not just corrected: that comment states the bug as
  fact ("Brush models … arrive with modelindex=0 (our delta-decode drops it)"), so it becomes a
  lie the moment T1 lands. Also note its filter (`moved && nonzero`) means a *static* mover never
  logs — a quiet log is not evidence that `mi` is still 0.
- **2026-12-04, T2 — the plan's vendor citation understates it, and two review claims were wrong.**
  The mechanism is stronger than "the server omitted the entity": the carry-through *is*
  `CL_DeltaEntity(newframe, oldnum, oldstate, /*bits=*/0)` at `cl_parse.c:427` (inner) and `:528`
  (trailing), `CL_DeltaEntity` has **no early-out** (`:292-355` calls `CL_ParseDelta`
  unconditionally at `:308`), and `CL_ParseDelta` with `bits = 0` always takes
  `else { to->event = 0; }` at `:272-279`. So the vendor zeroes `event` on **every** carry-through
  and no path leaves a non-zero one — T2 is exact parity, not a behaviour change, and cannot
  over-zero. Two reviewer claims corrected rather than copied: `entity_event_t` (`shared.h:1218-1228`)
  makes EV_ITEM_RESPAWN **1** and EV_FOOTSTEP **2** (3 is EV_FALLSHORT), and `event` is **not** the
  only undocumented field on `EntityState` — `number`, `origin`, `angles`, `modelindex`…`sound` are
  undocumented too, so documenting it goes to a Follow-up rather than singling out `event`.
- **T2 is parity hygiene, not load-bearing for T3+.** No production code in the workspace reads
  `EntityState::event` (grep: only the decode path, the test-only `encode()`, and my own
  `client/src/parse.rs` assertion). Item respawn is modelled from pad presence + per-class timers
  (`brain/src/items.rs`), damage/death from health deltas (`perception.rs:471`), and T20's
  `health_event` is playerstate-derived — same word, unrelated. If a future plan wants
  `EV_ITEM_RESPAWN` as a respawn signal, T2 is a **prerequisite for trusting that reader** (a
  carry-through replaying a stale event would double-fire), not for today's tasks. Also note
  neckbeard's forward-looking find: the vendor consumes `event` *inside* `CL_DeltaEntity` too
  (`:311-345`) — a teleport event forces `serverframe = -99` (no lerp) — logic in `centity_t`
  bookkeeping we do not model, so any later lerp/trail work must read `event` at the **delta** site.
- **Both reviewers independently said: do not refactor the two carry-through loops into a helper
  inside T2.** The duplication is a sync obligation (T1 already had to add a line to both) but there
  are exactly two sites, 25 lines apart, with matching comments — folding it into the fix commit
  makes T2 two logical changes and muddies the red-first story. → Follow-up T2-a. Hoodie's
  counter-argument is on record and I did not adopt it here: the vendor has **one** carry-through
  concept that we express twice purely because of how the merge terminates, so a
  `carry_through(e: &EntityState) -> EntityState` helper is *closer* to the vendor, not further.
  Worth doing, just not here.
- **T2 slightly mitigates Follow-up T1-e rather than interacting with it**, and the two stay
  separate. A `U_REMOVE` whose old slot does not match leaves `old_idx` pointing at the entity, so
  a later carry-through loop emits it; before T2 that clone could carry the previous frame's
  `event`, after T2 it is zeroed. When T1-e lands its test must be a `U_REMOVE` with
  `oldnum != newnum` — the vendor only prints a complaint there (`cl_parse.c:452-455`).
- **2026-12-04, T3 — four guard sites, not the plan's three, and my unreachability proof was
  wrong.** I argued `flee()` (`fsm.rs:184`) could never see full health because `Flee` is only
  *entered* at `health < 30`. The hole is `transition`'s final `match self`:
  `Self::Flee | Self::Pickup { .. } => {}` with **no fallthrough to Roam**, so `Flee` has no exit
  rule of its own and persists across ticks unless one of the three priority checks fires. A bot
  that flees at 20, heals on the way and sees no enemy stays in `Flee` at any health, and an
  unguarded `flee()` keeps walking it to refused pads. Guarded. The missing `Flee => Roam` exit is
  the real defect and is deferred to **Follow-up T3-a** — deferred, not skipped, so a behaviour
  shift to a measured state machine stays attributable. `fsm.rs:74` (transition→Pickup) needs
  nothing: `BehaviorIntent::should_pickup` is **write-only**, zero readers (Follow-up T3-b).
- **The plan's vendor citation and threshold are both wrong.** It is
  `vendor/yquake2/src/game/g_items.c:835-848`, not `server/` (there is no `server/g_items.c`), and
  the gate is `other->health >= other->max_health`, **not** `>= 100`. `max_health` defaults to 100
  (`game/player/client.c:888`), is not wire-visible, and `Pickup_AncientHead` raises it by 2 with no
  deathmatch guard (`g_items.c:269-276`) while `Pickup_Adrenaline`'s `+= 1` is `!deathmatch` only
  (`:250-253`). Shipped as `perception::DEFAULT_MAX_HEALTH` + `health_wanted(health)` with the proxy
  documented; do not try to infer `max_health` from the wire — there is no `STAT_*` for it and a
  successful pickup clamps to it, observable only as "health stopped moving".
- **Armor is deliberately NOT guarded**, though `FULL_ARMOR` sits one line under `FULL_HEALTH` and
  jev guards both. `Pickup_Armor` (`g_items.c:908+`) has **no max check at all** — it always takes
  the item, upgrading or replacing and salvaging the worse one. Guarding armor would be a behaviour
  change with no vendor justification. `armor_is_never_refused_at_full_health` pins it.
- **Filter, do not re-weight.** Zeroing `val` still wins `max_by` when every candidate is zero, so a
  health-pad-only scene would return `Some((_, ItemHealth))` and its test would pass while the bug
  shipped. Both `items.rs` pickers `.filter()` the iterator; `health_pack_only_at_full_health_is_not_a_goal`
  is red-with-guards-off precisely on this.
- **The plan's Verify line is a false green, and fixing the test names would not have fixed it.**
  `cargo test -p brain health` matches **8 pre-existing tests, none testing N6**, and prints
  `8 passed`. The worst match, `fsm.rs`'s `low_health_triggers_flee`, was a tautology
  (`assert_eq!(BehaviorState::Flee, BehaviorState::Flee)` under *"For now, just verify the state
  exists"*) counted as evidence. Given a real body this commit; the plan's Verify line is revised to
  run the crate and assert the seven new tests **by name**. Same class as T2's zero-test filter —
  Follow-up T3-g for T27 to harvest into `pitfalls.md`.
- **The plan's positive test is impossible for the value pickers.** "health 60 → the health pack"
  holds for `roam` (lexicographic, no value model) but not for `best_item_goal`: its low-health ×2
  applies to `ItemHealth | ItemArmor` **equally** over base Armor 4.0 vs Health 2.0, so armor wins at
  *every* health value. Positive cases therefore use **health-only** fixtures, and
  `armor_outranks_health_at_every_health_value` pins the pre-existing ranking so nobody "repairs"
  the impossible test by tuning distances until it goes green.
- **Reviewers disagreed on the predicate's shape; neckbeard's form won.** hoodie proposed
  `Worldview::wants_health()`; neckbeard proposed a free `health_wanted(health: i32)`. Decided for
  the free function because `best_item_goal_weighted` takes `health` as an **argument** and derives
  `health_mult` from it (`items.rs:229`) — a method reading `self_state().health` would give that one
  function two sources of truth for the same quantity. hoodie identified the same hazard as a "trap"
  and prescribed "use the argument here", which concedes the method has a call site that must not
  use it. The filter in that picker reads the **parameter**.
- **`FULL_HEALTH` renamed at its new home; jev re-exports under the old name.** Moved to
  `perception.rs` as `DEFAULT_MAX_HEALTH` because "worth topping up" (`pads.rs:30`, policy) and
  "refused at `max_health`" (fact) are different justifications sharing one number — and the shared
  name is what nearly made me guard armor. `pads.rs` keeps `pub use … as FULL_HEALTH`, so its
  `[`FULL_HEALTH`]` doc link and any external path still resolve; verified safe (`FULL_HEALTH` has
  zero occurrences outside `pads.rs`). **`FULL_ARMOR` stays in `pads.rs`**, now labelled *jev policy,
  not a server rule — do not promote*, so a future DRY pass does not "fix" the asymmetry.
- **T3 cannot move the T9 band — do not list it as a T9 confound.** `goal_override` means "the brain
  drives to this goal **instead of its own FSM/item/roam ladder**" (`brains/core.rs:56-59`), and
  `scenario.rs:757` pins it every tick for `spawn-to-spawn`/`-weapon`/`-item` — the exact batch the
  `effective 13–15/24` band is defined on. `fsm_intent.nav_goal` has exactly **one** consumer,
  `main.rs:474`, in the `else if` *after* `goal_override` at `:472`, so T3's `roam` change is
  **unreachable** under a pinned goal, not merely deprioritised. `fsm.tick` still runs every tick, so
  the net band effect is a *removed* O(n) `nearest_item` scan at full health. T3 changes **live-fleet**
  routes only (`main.rs:1796`, `goal_override: None`) — `connect-one`, the deathmatch fleet, T17's
  smoke, and any K/D. Risk 1 already voids K/D after T1; T3 extends that void to its own landing and
  creates no new invalid comparison. **No measurement added** — T3 is a correctness fix verified by
  the unit tests above.
- **T3's blast radius is wider than the Files list implied.** `best_item_goal` is called from `q3`
  three times (`brains/q3/mod.rs:251,467,988`) and `xon` once (`brains/xon/mod.rs:151`);
  `best_item_goal_weighted` from `main` three times (`:160,351,476`) and `zb2` once (`:363`, filtered
  to `ItemWeapon`, so unaffected). So T3 changes routes for **main, q3 and xon**. `items.rs`'s doc
  implied `q3` only; corrected.
- **xon left diverging on purpose (Follow-up T3-d).** `brains/xon/goals.rs:314` rates `ItemHealth`
  through `health_armor_value(5000.0, 25.0, 1, health, armor, false)` (`xoncore/rating.rs:67-82`) =
  `5000 × (25/health).min(2.0)` → **1250 at health 100**, positive, so xon does route full-health
  bots to refused pads. xon is a documented port of Quake III Arena's `roles.qc` rating model;
  compensating for a class-coarseness *we* introduced would break the port's fidelity.
- **jev is not immune to N6 — only its objective path is (Follow-up T3-c).** `slot()` guards
  correctly (`pads.rs:139`) and `patrol_pad()` considers weapons/armor only, but `retreat_pad()`
  (`pads.rs:249-276`) has no health check and ends `best[0].or(best[1])`, preferring the health
  slot. So a K/D comparison across brains at any point in this plan measures a different bug
  distribution until that lands.
