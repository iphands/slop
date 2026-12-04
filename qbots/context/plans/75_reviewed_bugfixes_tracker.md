# Plan 75 — Reviewed bug fixes — Tracker

## Overview

- Status: 7% complete (2/27 tasks)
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
| T1 | red→green captures, offline, no server | — (deterministic; the plan marks only test 1 "fails today") | **RED** q2proto `new_entity_decodes_from_baseline`: `modelindex left: 0, right: 7`, 46 passed / 1 failed (delta source temporarily reverted to `EntityState::default()` with the final-API test in place — a 2-arg red could only pin the bug, not the fix). **RED** client, store arm disabled: `baselines_are_stored_and_used_as_the_delta_source` + `serverdata_empties_the_baseline_table`, `left: None, right: Some(7)`, 33 passed / 2 failed. **GREEN** after: q2proto 47 passed, client 35 passed; `just all` exit **0**, **729 passed / 0 failed** on rustc/clippy 1.100.1. |
| T2 | red→green captures, offline, no server | — (deterministic) | **RED ×2**, one per line, so neither is dead code: inner loop only removed → `the INNER carry-through must zero the event (was 1)`, `left: 1, right: 0`; trailing only removed → `the TRAILING carry-through must zero the event (was 2)`, `left: 2, right: 0`. **GREEN** after both: `just all` exit **0**, **730 passed / 0 failed**. The plan's `cargo test -p q2proto carried` matched **zero** tests before this commit (a 0-test run exits 0 — false green); it now matches 1, so that Verify step is meaningful. |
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
