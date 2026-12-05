# Plan 75 — Reviewed bug fixes — Tracker

## Overview

- Status: 96% complete (26/27 tasks done: T1, T2, T3, T4, T5, T6, T7, T8, T10, T11, T12, T13, T14, T15, T16, T17, T18, T19, T20, T21, T22, T23, T24, T25, T26, T27. **T4 ran 2026-12-05 on the human's go-ahead — prediction confirmed, notes corrected.** Only the T9 band gate-form proposal remains — the human's call. NO `git mv` until the plan is at 100%)
- Start date: 2026-12-04
- Plan: `context/plans/75_reviewed_bugfixes.md`
- Source: the 2026-12-04 code review (local notes in gitignored `tmp/fixes_reviewed.md`; the plan
  is self-contained and does not depend on that file surviving).
- Map cache: v26 at plan start → v27 (T6) → v28 (T7).
- Live tasks: T4, T9, T17 — all resolved (T4 observed 2026-12-05; T9/T17 measured 2026-12-04). Offline tasks: all others.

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
| 4 | T4: Live — movers carry their modelindex; correct the notes | `context/pitfalls.md`, `qbots/src/main.rs` comment, `brain_notes.md`, `q2proto/src/frame.rs` doc | **done** | Ran 2026-12-05 on the human's go-ahead; parked q2dm3 (rotation toggle off + `timelimit 0`; restored + verified after), `QBOTS_OBSERVE_MOVERS=1 connect-one`, 80 s: **599 MOVER samples, three movers (ent 146/147/155 = mi 4/5/11 = `*3`/`*4`/`*10`), every one `mi > 0` with a resolved `*N` name — prediction confirmed, zero counterexamples.** Evidence rests on the POSITIVE side: pre-T1 default-decode zeroed origin too and the `nonzero` filter drops those entities, so absence of `mi=0` lines proves nothing either way (`*?(brush)` is the same predicate, not a second confirmation). `*10` wire origin x=0/z=9 constant across 117 samples (z=9 constant under Y motion ⇒ fixed model-relative offset; BSP mins not consulted); logged Y band [217,265] is the PVS-visible slice — 40/72-frame gaps between logged lines (their dorigins don't chain) reconstruct reversals at ≈1/≈385, consistent with the pre-T1 note's 0..384; the old z≈0 remains an unexplained delta. Notes corrected: pitfalls (a)/(b) rewritten, `main.rs` comment corrected in place (:189 directive said "deleted" — resolution in Deviations), brain_notes bullet appended to the 2026-12-05 section superseding the 2026-06-19 QUAD REACHED bullet (dated log not rewritten), `frame.rs` `Baselines` doc anchors re-pointed (it quoted both stale spots by line number). PVS-pad: re-read, **stands — not re-measured** (T1 client-side; PVS server-side). EntityClass::Unknown clause verified still true (`classify_model` no `*N` branch → perception.rs:403). F44a resolved. W1 forward clause discharged. See Evidence T4 + Deviations. |
| 5 | T5: Reached-Active bots are never "never joined" (N2, F2) | `qbots/src/{stats,main,supervisor}.rs` | done | pure `classify_session_end` + `SessionWhy`; **three** mark sites behind one guarded `note_active` helper, not two; `joined: Arc<Mutex<HashSet>>` on `FleetStats`, not a `BotTally` field; 11 new tests |
| 6 | T6: Jump edges need a real drop (N1) | `world/src/{navgraph,mapcache}.rs` | **done** | cache **v27**; water skipped as launch only → **T6-x**, **T6-y** filed |
| 7 | T7: `MASK_PLAYERSOLID` for movement (F15) | `world/src/collision.rs` + movement trace sites | **done** | cache **v28**; LOS/shot/bed probes stay `MASK_SOLID`; 5 commits (4 + 1 review follow-up); census in Evidence |
| 8 | T8: Regenerate 8 maps, record counts | Evidence | **done** | **8/8 ok, 0 err, `in_largest == total_spawns` on every map** — the plan's stop condition never triggered. Plus a real pre-T6 A/B from a throwaway worktree: nodes −3.3%, edges −8.8%, spawn connectivity identical on all 8. |
| 9 | T9: Band after world fixes | Evidence | **measured — one decision left for the human** | **live**, run 2026-12-04, server restored. 8 clean batches (0 deferred): HEAD 12.60 ± 4.22 vs on-disk baseline 13.57 → **−0.97 ± 1.89 SE, indistinguishable**. The "<13" gate fired on 3/5 batches but **fires ~45% of the time on a process sitting AT the baseline** at σ=4.22. Prescribed T6-vs-T7 bisect shown **underpowered and not run** (it would split a 0.46-SE sum). The world-fix band is already measured by the T8-gate arm (**+0.76 ± 1.67**). `A`-frame clause **UNTESTED** — no pre-T6 log on disk. **Proposed, not made:** re-form the single-batch gate in AGENTS.md (root file — needs the human). See Evidence T9 + Deviations. |
| 10 | T10: Real fire pitch; GL lob up (N3, F21) | `brain/src/aim.rs`, `brains/q3/aim.rs` | **done** | `MAX_VIEW_PITCH_DEG=89` (server limit, `pmove.c:1260-1266`); lob subtracted; **only 2 of 5 tests asserted the bug**, 3 were vacuous — see Evidence |
| 11 | T11: Dodge yields to traversal (F25) | `brain/src/brains/main.rs` | **done** | predicate `apply().is_some()`, not `gates.any()`; **main.rs only** — zb2 has no projectile dodge, xon is **already gated** (`:544`), q3 filed as T11-b |
| 12 | T12: Only rockets trigger the dodge jump (F26) | `brain/src/danger.rs` | **done** | rule is `rocket_in_play`, **not** the plan's "winning threat" (the argmax compares across different maxima, 300 vs 256); `DodgeAction` carries `rocket_in_play` so the log can name the threat |
| 13 | T13: `prev_waypoint` reset with the path (N5, F19) | `brain/src/nav.rs` | **done** | **four** stale sites, not one (the plan named one): `commit_path`, `smooth_with_cm` (both branches), `force_replan`, and the fell-off-ledge skip `:625` found in review. One `reanchor_prev()` helper. `smooth_with_cm` fixed but **untested** — see Deviations |
| 14 | T14: Smoothing keeps non-walk edge ends (F44c) | `world/src/navgraph.rs` | **done** | The plan's snippet was **insufficient** — its `j > commit_idx + 1` guard leaves the one edge the destroying round never consults. Mutation B proves it (3 tests fail on the plan's version). 4 new tests, all fixture-sanity-asserted first. Gate **767/0**. |
| 15 | T15: Edge blacklist under overlay, capped (F16) | `brain/src/nav.rs`, `world/src/navgraph.rs` | **done** | Two commits: `a32678e87` (the pure F16 fix + the cap, **zero heuristic change**) and `7dcbe77a3` (the blacklist reroute gains the z-penalty). Split on review so the behaviour change carries its own attribution. **Deviated from the plan's step 3: FIFO → LRU.** Gate 778/0, +11 tests, 7 mutations run. `path_excluding_edges` had **zero test coverage workspace-wide** — that is why F16 survived. See Deviations for the LRU argument, the two reviewer-caught regressions, and the mutation-I coverage gap. |
| 16 | T16: `nav.update(pos, cm)` in main/q3/xon (N8) | `brains/{main.rs,q3/mod.rs,xon/mod.rs}`, `nav.rs`, `tests/steer.rs` | **done** | Fixed 3 traversal sites (main:471, q3:287, xon:228); HELD 2 q3 combat "keep-warm" sites with comments — a deviation from the plan's "all five", so its Verify grep does NOT go to zero. Added `update()` doc + `cm_loaded`/`wall_blocked` force-advance log for T17 interpretability. Gate 780/0, +2 tests; mutations M3/M5 caught, M2 (startsolid guard) untestable in half_space. See Deviations. |
| 17 | T17: Band + 5-min fleet smoke after routing fixes | Evidence | **done** | **live**, run 2026-12-04, server restored + verified two ways. Two labelled findings: **band** (runtester) effective **16/24**, 0 deferred, gate passes, +0.81σ — within noise, no regression, improvement not demonstrated; **smoke** (main brain) 0 panics/aborts, **T16 live: 12× `orbit-timeout: wall blocks waypoint`** over 11 distinct waypoints, 14/14 orbit-timeouts accounted. See Evidence T17 + Deviations. |
| 18 | T18: Player names as `name\skin` (N7) | `brain/src/perception.rs`, `brain/src/observed.rs` | **done** | `player_name` parsed `CS_PLAYERSKINS` as a `\key\value\` infostring; the server writes `va("%s\\%s", netname, skin)` (`client.c:1870-1871`), so a real `"Killer\\male/grunt"` returned `None` and obituary attribution was **dead in production**. Fixed to split at the first backslash + `.filter(!is_empty)` (disconnect clears the slot to `""`, `:2039`); deleted the now-dead `infostring_value`. **A 4th edit hoodie caught as blocking:** `observed.rs`'s `enemy_skin_configstrings` fixture had the same invented format → confirmed empirically (one test FAILED, one went tautological) before fixing it. Test split into two by failure mode. Gate **781/0**. See Deviations + `pitfalls.md`. |
| 19 | T19: Obituaries — level, victim first, UTF-8 (F10) | `brain/src/observed.rs`, `client/src/conn.rs`, `qbots/src/main.rs` (+6 ripple files) | **done** | Three commits: `87c212aeb` victim-first `parse_obituary` (earliest known name is the victim only if it PREFIXES the text, else None — fails CLOSED on mod/color prefixes) + UTF-8-safe `find_name` (steps past the whole first char of a rejected match). `8fdc1c2dd` level gate: PRINT_LOW/MEDIUM/HIGH/CHAT in q2proto/ops.rs, `PrintMsg` buffer, `is_death_print`, gate-first `on_print(level, text, …)` — RED proved a PRINT_HIGH "Foe entered the game" (client.c:1749) false-attributed a full death bump (danger 1.0 vs 0.0). `95b8193ad` review polish: silent gate (level rides main.rs's `svc_print` debug! line), `known=?names`, q2proto value-pin test. 7 on_print test call sites carry the level (4 pre-existing updated, 3 new). Gate **787/0** (+6 tests). Plan's UTF-8 example `"éé x"` DISPROVEN — real panickers in Deviations. |
| 20 | T20: Heatmap sees every hit (F22) | `qbots/src/main.rs` | **done** | Three commits: `60254467b` pure `health_event(prev, cur) -> HealthEvent` classifier + 3 failure-mode tests + block 1 rewired (behaviour-neutral); `106b4875f` block 2 consumes the STORED event (classified once per tick BEFORE block 1's write, outside the `>0` guard) — `on_self_damage` now fires on every living hit, not only the killing blow; `7f4fd528e` review fixes (level-change clears the stored event — neckbeard's LOW-MED verify find; saturating damage in the Died log; comment fix). Arm split: block 1 owns health-transition logging + stats, block 2 owns side effects; the Died arm is the documented exception (keeps "being hit" — block 1 is gated `> 0`). Mutations: all four runnable caught. Verify `cargo test -p qbots health_event` → **3 passed** (T3-g2 closed for T20 — it matched ZERO before). Gate **790/0**. Band re-run (hoodie's requirement): **effective 14/24**, 0 deferred, 0 contamination/LOW POWER, clean; within noise of T17's 16/24 (σ=4.22), gate ≥13 passes, no improvement claimed (n=1); server parked→run→restored + verified two ways. Damage-blind-bump band risk did NOT materialize as a regression. See Deviations + Follow-ups T20-a…d. |
| 21 | T21: jev patrol give-up moves on (F27) | `brains/jev/policy.rs` | **done** | `0024b87f7` — one commit (both reviewers: splitting leaves a half-fixed intermediate): `patrol_goal` merges arrived/give-up into one mark-then-clear block; `on_stall` marks before clearing; `on_map_change` clears `patrol_target`+`visited` (neckbeard HIGH — per-map indices vs the now-real mark). 3 tests: give-up (walked at 20 u/s to dodge q3's stall detector — neckbeard MED, conflict resolved on disk), stall + exhaustion → `Waypoint(4)`, arrival guard (hoodie; passes pre/post). RED captured (`left: Position(512)`). Verify `cargo test -p brain patrol`: 1→**4 passed**. Gate **793/0**. No tracing (jev log-free by convention). Residual: legit >20 s trips cost a 30 s slot elsewhere (accepted; a shorter tier is Plan-76-shaped). See Deviations. |
| 22 | T22: Resets on death / map change (N15, N16) | `brain/src/traverse.rs`, brains, `jev/policy.rs` | **done** | `6aa0b7544` — one commit. `TraversalExecutor::reset()` = `*self = Self::default()` + `EVT traverse reset` debug line; the plan named 4 fields, default clears **all 7** (ride latch, `exit_ticks`, lift phase/timer, air clock, EVT flag — a hand-written reset rots on the next field). Called from `on_death` **and** `set_map` in **all five owners** (main, q3, xon, **runtester**, zb2 — zb2 was the fifth owner found in review; my first "zb2 owns none" audit was a `head -8`-truncated grep, the plan's file list was right). main/xon `set_map` also replaces `ItemMemory` (old-map taken marks hid new-map items; jev's `set_map_facts` already did — `ItemMemory::new()` precedent). jev `arrived` was XY-only at **three** sites, not two (plan said `:446`/`:500`; the third is `track_obj_window`'s journalled `ObjectiveOutcome.arrived`) — one `within_arrive_radius` predicate + `ARRIVE_Z_TOL=64`, deliberately separate from `ARRIVE_RADIUS` (a 3-D check would tighten horizontal too). `on_death` clears `patrol_target` **without** the T21 mark (death relocates; marking burns the pad 30 s; `visited` stays). 14 new tests, RED captured for the 4 discriminating ones; gate **807/0**. Verify filters: `reset` 13→24, `arrived` 0→2, `patrol` 4→6. Fleet-path only — harness calls no `on_death` (**T22-e** filed). See Deviations. |
| 23 | T23: Life record keeps the ended map (F9) | `qbots/src/main.rs` | **done** | One commit (code + bookkeeping, per hoodie's verify-round condition). The plan's line refs (:1412/:1437) predate T20's shifts — re-anchored on disk: clear at :1529, `life.end` read at :1560, bug live exactly as filed. Fix = plan's hunk: `let ended_map = MapId::from_name(&beacon_map).slug();` hoisted before the clear (slug is `&'static str` — zero-cost, borrow-clean); `life.end(…, false, ended_map)`. Review found: the `map_loaded` write set closes the double-rotation worry (block can't re-enter with a stale/empty beacon_map; `"maps/.bsp"`→empty is the only pathological case, honest, not special-cased); all six beacon_map sites accounted; Died arm (:1785) unaffected — no clear before it. **Verification: read-back per the plan's clause** (no test seam — the bug is statement ordering in the inline conn loop, and a `from_name` unit test would be tautological). **Read-back of a live rotation is PENDING until the next server rotation** — the specific check: grep the journal for `"kind":"life"` lines with `"died":false` and assert `"map"` is a real slug, not `"other"`. Note: `MapId` is a closed q2dm1–8 table (state.rs:229-241), so non-DM maps journal `"other"` on every life end by design — not a re-report. Gate **807/0** (no new tests). Journal-visible change: `life_report`'s `arm@<map>` rows split per map instead of pooling rotation-ended lives under `@other`; no consumer keys on `"other"` (hoodie grep). See pitfalls.md. |
| 24 | T24: Scenario batch honesty (F35, F5, F8a) | `qbots/src/{main,scenario}.rs`, `brains/core.rs`, all brains | **done** | Three commits, one per fix (the plan: "one commit each is fine"). **F35** `7e6f2dd21`: `pub(crate) fn fleet_qport(base, i) = base.wrapping_add(i)` — two-arg so the test is deterministic — `default_qport()` deleted, all **four** derivations routed through the helper (batch loop, single-scenario base, `supervisor.rs:389`, competition `:769`; the plan named only the batch anchor). Honest 1/256 residual-tradeoff comment at the helper; `config.rs` `qport_base` doc corrected to "seed only". **F5** `22b2601f7`: `batch_low_power(ed, total)` = `ed > 0 && ed*3 < total*2`, named `LOW_POWER_NUM/DEN` — the doc's two-thirds **denominator floor**, not the old half-rule; renamed from `low_power` (`jev/journal.rs` has a private same-named fn). Message keeps concrete `{ed}`/`{total}` + the AGENTS.md pointer, drops the hardcoded "24-bot". Tests pin the **fraction**: (15,24)/(16,24) per the plan **plus** (7,12) true / (8,12) false — a hardcoded `ed < 16` regression passes the 24-pair and fails the 12-pair (neckbeard verify find); arithmetic RED: (7,12) is false under the old `ed*2 < total`. **`ed` is the denominator** (usable runs, scenario.rs:217) — a clean 13–15/24 batch has ed=24 and never warns; **no AGENTS.md edit needed** (neckbeard's MED retracted on disk; my own "T20's 14/24 would now warn" note was wrong for the same reason). **F8a** `8d90f78aa`: `BrainOutput.recovery_active` — scenario.rs:799's hardcoded `false` + stale "no recovery in scenario mode" comment deleted (recovery ran every tick; the `R` flag was a dead input). Wired from every Brain impl: **7 impls, 8 construction sites** (jev delegates to inner q3; a naive `impl Brain for` grep undercounts — q3 is `impl<P: GoalPolicy + Send> Brain for`, main is `impl crate::brains::core::Brain for`). zb2 uses `action.is_active()` — the same predicate as the other brains (hoodie: a `label()`-derived variant is guarded only by a cross-file comment invariant). Field doc states the S/P/L exclusion invariant (verify-round find: the first draft had the `R`+`L` direction **backwards** — a ladder is a `RideInfo` kind, so `L` ⇒ `ride_active` ⇒ recovery suspended on the same frame; hoodie's caveat, resolved against scenario.rs:782-785 + traverse.rs:165). Tests: `recovery_maps_to_r` (renderer leg); `hard_stuck_tick_reports_recovery_active` (behavior leg — fixture trap: `StubNav::default()` has `pursue: None`, which short-circuits `Recovery::evaluate` before the StuckDetector ticks, so `pursue: Some(...)` is load-bearing; asserts first-tick false, true-within-80, **clears again** — per-tick signal not a latch, neckbeard MED, mechanism confirmed at recover.rs:296-299 — and replans>0 with the BoxedIn-can't-fire-in-open_cm reasoning); `no_nav_early_return_reports_no_recovery` (early-return leg). **q3 parity golden re-recorded**: the field changed `BrainOutput`'s Debug string → `q3_parity_golden` failed → re-recorded via `Q3_PARITY_RECORD=1`, proven cosmetic by sed-stripping `, recovery_active: (true|false)` from **both** goldens → byte-identical 200/200 (a one-sided strip false-alarms on the residual comma); 73/200 ticks now report true — the golden carries recovery signal it never had. Gate **808→809→812/0** across the three commits. Verify: `low_power` → 1 (was 0), `recorder` → 11, `recovery_active` → 1, `no_nav` → 1. Follow-ups **T24-a** (recovery_frames SUMMARY counter — hoodie), **T24-b** (gated swim/ride suspension leg untested — neckbeard), **T24-c** (R/H co-occurrence — first real scenario log — hoodie). See Deviations. |
| 25 | T25: `generate-map-cache` fails loudly (F4, N10, F41h) | `qbots/src/main.rs`, `world/src/{build,navgraph,lib}.rs` | **done** | `67524be01` — one commit. **F4**: `--jobs 0` was a raw divide-by-zero panic (RED: exit 101 at the old `cs[i % n_jobs]`); now `jobs_parser` rejects `< 1` at parse time (clap usage block, exit 2) + the handler floors `.max(1).min(maps.len())` (release-safe; no empty chunks for --jobs 64 on 8 maps). **N10**: `let _ = h.join()` swallowed worker panics → exit 0 with missing maps — and the hole was **unconditional**: `failed` only bumps on completing paths, so even WITHOUT `--allow-failures` a panic exited 0 (hoodie). Fix: payload extraction via `downcast_ref` at the join, chunks hoisted outside the scope (names each worker's maps; the `is_empty` skip is gone — it would desync chunks↔handles), post-scope done-set accounting (poison-resistant `into_inner`; `cache_lock` at all four worker sites — a worker dying under a guard no longer takes the accounting with it), `ok+err != maps.len()` as an `error!` tripwire, and pure `cache_exit_code(ok, err, allow_failures, worker_panicked)` with **panicked checked first** (the plan's test line is only literally satisfiable that way; a worker can die after its last map). `scoped_join_consumes_worker_panic` pins the load-bearing std semantics. **F41h**: `spacing: f32` unchecked — ≤0 hung the grid loop (RED: timeout 124), NaN silently cached an empty graph, +inf degenerated to one column. Fix: `world::MIN_SPACING = 4.0` (neckbeard's cell-count math: 1.0 on 8k ≈ 64M columns ≈ 1 GB — a hang that looks identical from outside) + three-way `validate_spacing` (NaN / infinite / below-min — `!(v >= MIN)` alone lets +inf through) as the single source: parsers on **all five** spacing fields, Err guards at `generate_map_nav` + `cached_map_nav` (pre-`spacing_subdir` — the NaN orphan-dir hole closed at the load door; the spawn commands can't hang anyway: `cached_map_nav` is load-only), early return in `generate_map_cache`, assert in `NavGraph::generate` (with `is_finite`). Tests +7 (gate 812→**819/0**): CLI rejections **with positive controls** (`--jobs 1`, `--spacing 4/24`), 9-combination exit-code matrix, scoped-join pin, validate_spacing three-way, two `should_panic` generate tests. Test-first find: separate-arg `--spacing -1` is eaten by clap's flag parsing — equals-form exercises the validator (comment records it). Live verify: jobs-0/spacing-0/nan/inf → exit 2 with the named sentences; happy path `--spacing 24 --jobs 1` → exit 0, `maps=1` on the completion line, ROW `jump_edges=3424` = T8's recorded q2dm1 count. Verify-round: neckbeard's fmt MED **refuted with evidence** (`fmt --check` EXIT 0; flagged spots pre-date T25 at HEAD — rustfmt's own output); his two LOWs + hoodie's two nice-to-haves landed. See Deviations + T25-a/b/c. |
| 26 | T26: Tools exit with usage errors (F45) | `tools/src/bin/{bsp_verify,acceptance,navinspect,compgaps,gridscan}.rs` | **done** | `0defdb751` — one commit, FIVE binaries (the plan's Files line listed three; neckbeard's design consult required the expansion — T25-a's compgaps/gridscan legs land here, and the Files line is repaired in bookkeeping). **REDs captured live**: acceptance trailing flag → panic 101; navinspect `linetrace 1 2 3` → index-out-of-bounds 101 (after a full nav load); `scan step 0` → hang 124; gridscan `abc` → **silent exit 0, empty table** (worst UX in the catalog); gridscan/compgaps `0`/`nan` → T25 assert panic 101; `contents` panic code-level (neckbeard's find — the mode was missing from my catalog). **GREENs**: 16 rejection runs, all **exit 2**, named, and **instant** (checks moved above the cache/nav load — `linetrace a b c d e f` measures 0.001 s); happy paths all produce normal output (gridscan table, compgaps `--built 16` now honors spacing 16 — was silently 24; bsp_verify q2dm1 exit 0 with a three-hunk diff: manifest noise, the honest hull-probe label 482→472 + allsolid EXPECTED clause, reworded summary). navinspect: MODES table (10 modes), unknown-mode naming, required slots parse-checked **and finite** in preflight (my verify-round extension — inf bounds hang the sample loops, NaN prints an empty map), step guards scan+watermap, `opt_num` ×8 + QBOTS_SPACING/QBOTS_ERODE strict through `validate_spacing` (**closes T25-a**), floor+1 sample counts (both reviewers caught my ceil). bsp_verify: zero-spawn hard error, structural `.get(3)` skips reappearing in the summary, Test 7 last-spawn fallback (q2dm1 bit-identical), issues Vec gating the banner (both `nearest`-None legs — the old `if let` had no else), usage exit 1→2 (suite uniformity; run outcomes stay 1). acceptance: `try_take_flag` pure + wrapper at all 7 sites, regen status surfaced three layers + durable table note + PASS-headline caveat, filter-naming. compgaps: `--built` stripped before positionals, `validate_radius` (NaN disables the squared-distance filter → O(n²) storm), mode-gated where the header says unused. gridscan: `classify_spacings` pure (position math unit-tested), ALL bad tokens named. Tests +7 (gate 819→**826/0**). Verify rounds: neckbeard FIX-BEFORE-SHIP (MED-1 `?`-path, MED-2 ceil, 4 LOWs — all landed) + hoodie SHIP (PASS-caveat, filter-naming, prefix, usage-exit-2 — all landed; his INVALID-stamp deferred as a follow-up). Observed out of scope: piping any tool to `head` panics on EPIPE (pre-existing Rust behavior). See Deviations + T26-a/b/c. |
| 27 | T27: Findings written down; close | `context/pitfalls.md`, `../context/pitfalls.md`, `brain_notes.md`, `distilled.md`, SERIES + plan/tracker | **done** | Harvest commit (this row ships with it). **15 local entries**: the plan's four named (baseline delta source; node origin +24u with the RETRACTED audit numbers labeled never-confirmed; usercmd pitch = aim with HEAD-current cites + corrected vendor paths; `Ok` ≠ session end with both deliberate residuals) + swallowed-join (with the unit-proven-not-live-injected honesty flag), silent-fallbacks family, published-count arithmetic, band-gate/batch-count (corrected: HEAD arm = 5 batches, AGENTS.md six-vs-seven baseline discrepancy surfaced to the human), harness blind spot, filter-not-reweight, impossible-test, comment-as-fact/quiet-log, site-count-floor, leaf-gate vendor parity (T7-c assignment, path corrected to `common/collision.c:809/:549`) + the `:880` blank-line drive-by. **3 upstream**: stale bins after clippy/test, EPIPE-on-head, the zero-match test filter (T3-g assignment). **brain_notes**: dated section — framing paragraph + thematic bullets per the :842 precedent, T18–T22 as POINTERS to their during-task entries, band line with the harness-coverage caveat, T17 labeled SMOKE. **distilled**: re-topicalized — new `## Nav-node Z, spacing, and cache invalidation`; pitch clamp → `## clc_move`; delta-no-early-out + event-consumed-in-delta + max_health-not-wire-visible → `## svc_frame`; exit convention (with the harness 0/2/3 exception) → `## Tooling`; CS_PLAYERSKINS bullet DROPPED as a duplicate of :185-193. Band edit: **PROPOSED, NOT MADE** (root file — human's call), together with the batch-count discrepancy. T5-i gate hygiene seen-and-deferred (own micro-commit; not gated). Plan at **25/27** — no git mv (T4 blocked, T9 gate-form awaits the human). |

## Gates

| Gate | After | Condition | Result |
|---|---|---|---|
| W1 | T4 | `just all` green; T4 observed, or `blocked` with notes untouched | **met 2026-12-04 on the `blocked` branch.** `just all` exit **0** — fmt-check, clippy `--all-targets --all-features -D warnings`, **737 passed / 0 failed**, build — on rustc/clippy 1.100.1, after T3 (`ca4bb7041`). T4 is `blocked` on the human's go-ahead and `pitfalls.md`, `brain_notes.md` and the `main.rs` (anchor: "QBOTS_OBSERVE_MOVERS set, log MOVING") comment are **untouched**, which is exactly what this gate's second branch allows. W2 proceeds; T4 stays open and must be re-run before W3's band means anything about movers. **[2026-12-05] superseded: T4 ran on the human's go-ahead and is done (see T4 row) — the forward clause is discharged; the movers claim it gated is confirmed.** |
| W3 | T9 | T8: 8/8 maps connected. T9: inside or above the band, or the regression written up and decided | **met 2026-12-04 on the measurement; the gate-form adjudication is deferred to the human (T27).** T8: 8/8 ok, `in_largest == total_spawns` on every map (Evidence T8). T9: 8 clean batches, HEAD 12.60 ± 4.22 vs baseline 13.57 ± 0.98 → 0.51 SE, **indistinguishable** — no regression to write up, but the single-batch "<13" gate fires ~45% of the time on a process sitting AT baseline, so the gate-form re-proposal is the human's call (Evidence T9 + Deviations). |
| W5 | T17 | no worse than T9 (same conditions), or written up and decided | **met 2026-12-04.** Band 16/24 vs T9's HEAD mean 12.60 (sd 4.22): the plan gate "≥ T9 − 2" (10.60) passes, AGENTS.md "<13" not fired; 16 is +0.81σ — within run-to-run noise, so **no regression, improvement not demonstrated** (n=1 cannot resolve a <2-point delta). Fleet smoke: 0 panics/aborts; T16's wall branch fired 12× over 11 distinct waypoints. Confounds filed, not hidden: combat-strafe timeouts may contribute to the 12 (→ T16-f), `Some(false)` conflates clear-vs-embedded (→ T16-e; the T16 comment claiming "genuinely clear" was wrong and is corrected). See Evidence T17 + Deviations. |

## Evidence

Numbers and live checks. Predictions go in **before** the run.

| Task | What | Prediction (written first) | Result |
|---|---|---|---|
| T1 | red→green captures, offline, no server | — (deterministic; the plan marks only test 1 "fails today") | **RED** q2proto `new_entity_decodes_from_baseline`: `modelindex left: 0, right: 7`, 46 passed / 1 failed (delta source temporarily reverted to `EntityState::default()` with the final-API test in place — a 2-arg red could only pin the bug, not the fix). **RED** client, store arm disabled: `baselines_are_stored_and_used_as_the_delta_source` + `serverdata_empties_the_baseline_table`, `left: None, right: Some(7)`, 33 passed / 2 failed. **GREEN** after: q2proto 47 passed, client 35 passed; `just all` exit **0**, **729 passed / 0 failed** on rustc/clippy 1.100.1. |
| T2 | red→green captures, offline, no server | — (deterministic) | **RED ×2**, one per line, so neither is dead code: inner loop only removed → `the INNER carry-through must zero the event (was 1)`, `left: 1, right: 0`; trailing only removed → `the TRAILING carry-through must zero the event (was 2)`, `left: 2, right: 0`. **GREEN** after both: `just all` exit **0**, **730 passed / 0 failed**. The plan's `cargo test -p q2proto carried` matched **zero** tests before this commit (a 0-test run exits 0 — false green); it now matches 1, so that Verify step is meaningful. |
| T3 | red→green captures, offline, no server | — (deterministic) | **RED**, all four guards disabled at once (two `let wants_health = true;` in `fsm.rs`, two `.filter(\|_e\| true)` in `items.rs`), 361 passed / 3 failed: `health_pack_only_at_full_health_is_not_a_goal` → `left: Some(ItemHealth), right: None` (**the assertion that catches a "zero the val instead of filter" implementation**); `roam_targets_health_only_when_the_server_will_take_it` → `left: Vec3(200,0,0), right: Vec3(500,0,0)`; `flee_stops_pointing_at_health_once_the_server_refuses_it` → `left: Some(Position(Vec3(300,0,0))), right: None`. The three control tests (`hurt_bot_still_targets_a_health_pack`, `armor_is_never_refused_at_full_health`, `low_health_triggers_flee`) passed **with the guards off**, which is what makes the set discriminating rather than a blanket-filter detector. **GREEN** after restore: `just all` exit **0**, **737 passed / 0 failed** on rustc/clippy 1.100.1. Verified by test **name**, not by the plan's `health` filter — see Deviations. |
| T4 | `QBOTS_OBSERVE_MOVERS=1 connect-one`, ~1 min | movers log `mi > 0` and `*N`, not `mi=0` / `*?(brush)` | **OBSERVED 2026-12-05 — prediction CONFIRMED.** Parked q2dm3, 80 s, 599 MOVER lines. Three movers: `0001.049 I [name=qb-t4 qport=23808] MOVER sf=164 ent=155 mi=11 model="*10" origin=[0, 217, 9] dorigin=[0, 6, 0]` / `0002.748 … MOVER sf=181 ent=146 mi=4 model="*3" origin=[-126, 37, 9] dorigin=[-5, 2, 0]` / `0002.849 … MOVER sf=182 ent=147 mi=5 model="*4" origin=[41, -19, 9] dorigin=[0, -6, 0]`. All `mi > 0` with resolved `*N` names — the positive evidence the prediction rests on (the `*?(brush)` fallback is the same predicate as `mi=0`, main.rs:1685-1689, NOT independent confirmation; the `nonzero` filter would have dropped pre-T1 `[0,0,0]` decodes, so absence-of-lines proves nothing either way). Reconciliation (hoodie MUST-FIX, then neckbeard verify-round HIGH — the sign-split ×6 arithmetic exceeded the logged band): ent 155 = x 0 and z 9 constant across all 117 samples; logged Y ping-pong [217,265] at ±6/frame — but logged lines are separated by 40/72-frame PVS gaps and EVERY re-entry's dorigin implies an old_origin one step beyond the logged leg (271 after up-legs, 211 after down-legs — never logged as an origin), so the deltas do NOT chain and the 54/63 sign split is not a displacement. Gap length at 6 u/frame reconstructs reversals at ≈1/≈385 (cycle ≈130 frames ≈ two 384-u sweeps) — CONSISTENT with the old note's 0..384: [217,265] is the PVS-visible slice, not a refutation. The old z≈0 remains an unexplained delta (predates T1). ent 146 last origin [113,106,9], ent 147 [-86,-33,9] — both moved, z=9 throughout. Server restored + verified (timelimit 900, rotation on). |
| T5 | red→green captures, offline, no server | — (deterministic) | **RED**, by neutering `FleetStats::mark_joined` to a no-op (the precise failure mode "the mark never fires"): `session_end_marked_bot_is_not_classified_as_never_joined` → `assertion failed: had_session`, **7 passed / 1 failed** — the other 7 still pass, which is the proof that test is the only thing pinning the `FleetStats` → classifier seam. All 3 `has_joined` tests red on the same neuter (0 passed / 3 failed). **GREEN** after restore: `just all` exit **0**, **749 passed / 0 failed** on rustc/clippy 1.100.1. Counts verified by running them, not inferred: `cargo test -p qbots session_end` → **8 passed**, `cargo test -p qbots has_joined` → **3 passed**, `cargo test -p qbots note_active` → **1 passed**. The plan's own `session_end` filter matched **zero** tests before this commit and a 0-match run exits 0. **Coverage boundary, stated rather than implied:** `classify_session_end`, `FleetStats::{mark,has}_joined` and `note_active`'s body are unit-tested; the **three call sites inside `bot_task`'s select loop are not** — there is no fake/mock server harness anywhere in `crates/` (grep: zero), and `bot_supervisor_loop` needs a `FleetShared` with a BSP-derived `NavCache` plus a real `SocketAddr` and spawns tasks. That layer is verified by **code review only**, and **T4 is its live proof**. Do not read the green gate as covering it. **And the `!*was_active` guard itself has zero failing-test coverage by construction:** `cargo test -p qbots note_active` printing `1 passed` looks like coverage of it and is not — `joined_count()` is a name-keyed `HashSet::len()`, so it reads 1 whether the guard fired once or a thousand times. The guard's once-per-task property is *structural* (the check lives inside `note_active`), which is precisely why no assertion can fail if a caller reordered it. When `joined=0` shows up in a heartbeat, read `note_active`, not that filter count. |
| T6 | red→green + mutation captures, offline, no server | — (deterministic) | **RED**, drop formula reverted to `an[2] - floor_z`: `detect_jump_edges_flat_floor_adds_none` → `left: 6, right: 0` on the final 4-collinear-node fixture (**3 adjacent pairs × 2 directed edges**; the original 2-node fixture read `left: 2`). Both non-zero, so the test is not a tautology. **MUTATION ×2**, because a test that passes both ways proves nothing: (a) water skip disabled (`if false && graph.is_water_node(a)`) → `skips_water_nodes` **FAILED** `left: 1`, other 4 pass; (b) drop reverted → `flat_floor_adds_none` **FAILED**, other 4 pass. After (a)+(b) each test fails for exactly the reason its assert message names — the first cut of `skips_water_nodes` failed under *both* mutations because node 1 probed −X onto node 0, so it got a pre-existing walk edge (`vec![(0, 1.0)]`) to suppress that confound. **GREEN**: `cargo test -p world jump_edge` → **5 passed**; `just all` exit **0**, **753 passed / 0 failed** on rustc/clippy 1.100.1. The plan's own `cargo test -p world jump` matched **1** pre-existing test before this commit, so it exited 0 with nothing new written — the count is the assertion. **Cache invalidation is NOT yet proven on a real map**: VERSION 26→27 is load-bearing (the cache serializes `jump_triples`, the algorithm's *result*, and the fingerprint hashes BSP + `STEP`/`JUMP_SPACING`/etc., none of which T6 changes — so a v26 cache would load cleanly under v27 code with every spurious edge intact), but demonstrating rejection needs a regenerated map, which is **T8's entry condition**. |
| T7 | `MASK_SOLID` uses switched / kept, per file | — | |
| T7 | constants pinned, clip-wall fixture, and a census proving the fix reaches real geometry | — (deterministic) plus an out-of-tree BSP census | **Tests**: `vendor_constants_pinned` EXTENDED (not duplicated) to pin `CONTENTS_PLAYERCLIP == 0x10000`, `CONTENTS_MONSTER == 0x0200_0000`, both composites, and the property F15 turns on — playerclip is in the player mask and **not** in the sight mask. `playerclip_blocks_hull_but_not_sight` on a new `clip_wall_world` fixture, **MUTATION-PROVEN**: zeroing the *leaf* contents (brush stays PLAYERCLIP) makes it fail with `fraction 1` — the trace passes straight through. That is the leaf gate in `trace_to_leaf` (`collision.rs:434`, faithful to `collision.c:809`) returning before it scans any brush, and it is why the fixture sets leaf **and** brush contents. **CENSUS** (the only evidence T7 does anything on a real map; method below): **28** unique baseq2 BSPs parsed out-of-tree with the repo's own lump layouts (leaf 28 B, brush 12 B, `LUMP_LEAFS=8`, `LUMP_BRUSHES=14`, table at offset 8 × 8 B). **18** maps carry `CONTENTS_PLAYERCLIP` brushes, **10** carry none, **240** target brushes in total (playerclip AND NOT already `MASK_SOLID` — i.e. F15's actual population). Of those 240, **239 sit in a leaf the new mask matches**; the single exception is one brush on `chaosctf_fury`. `clip+solid = 0` on **every** map, so every clip brush is clip-only and F15 is real everywhere it exists. Largest populations: `ztn2dm3` 37, `ztn2dm4` 29, `ztn2dm2` 28, `q2ctf1` 27, `ztn2dm5` 34, `chaosdm7` 21. **Conclusion: the leaf-gate concern both reviewers raised is real but rare (1/240), the fix is not a no-op, and the observable diff is map-dependent — a null diff on a map with no clip geometry is not a failed fix.** Gate: `just all` exit **0**, **754 passed / 0 failed** on rustc/clippy 1.100.1, zero code lints, on all five commits. |
| T8 | per map: ok, nodes, edges, jump edges, warnings, spawns connected (pre-T6 → v28) | 8/8 ok, 0 warnings; q2dm1 jump edges ≈ 48,250 → ≈ 13,000; node counts fall slightly on q2dm1/q2dm3/q2dm4 | **8/8 ok, 0 err** and **`in_largest == total_spawns` on every map** — the stop condition never triggered. **Both predicted numbers are wrong.** q2dm1 measures **3424** jump edges, not ≈13,000, and the plan retracted its own estimate mid-task ("T6 disproved one of them … do not reconcile against 48,250/13,000 unless the measurement says so"). Node counts fell on **all eight** maps, not three, and q2dm3 fell the **least** (−1.0%) of any. Full A/B in Deviations. Gate `just all` exit **0**, **763 passed / 0 failed**. |
| T9 | 24-bot `spawn-to-spawn`, parked q2dm1: `effective R/C`, deferred, `A` frames/run | effective 13–16/24, 0 deferred; fewer `A` frames than a pre-T6 log. **Addendum committed BEFORE the run.** (i) This is not the pure world-fix band the plan intended: T9 is the Wave 3 gate, but T10–T14 landed while it was blocked, so this measures **HEAD after T14** — world fixes *and* brain fixes T10–T14. If the band is bad I cannot attribute it from this run alone; bisect by building each commit, the method T8's A/B already proved works. (ii) **T14's expected delta on q2dm1 is ~zero**, and that is a falsifiable claim, not a comfort: `smooth_with_cm` commits only when the smoothed path is **strictly** shorter (`nav.rs:854`), so T14 can never lengthen a path — worst case the bot follows the raw A\* path. q2dm1 has essentially no trains or teleporters, so the new guard should almost never fire. **If `effective R/C` moves on q2dm1, T14 is wrong** (an off-by-one in the scan, or a `break` that became a `continue`) — not "legitimately longer". (iii) Conditions verified live before the run: `map=q2dm1`, `players=0`, `timelimit=0`, qctrl rotation `enabled=false`; `timelimit` 900→0 and rotation on→off via the qctrl API, to be restored after. | **Measured 2026-12-04 — 8 clean batches, 0 deferred / 0 contamination / 0 `servercount` change throughout, denominator 24 every time (not LOW POWER).** HEAD `34083a5e8` (T1–T14): 10, 19, 8, 14, 12 → mean 12.60, sd 4.22. T8 gate `3eaea745d` (world fixes T6/T7/T8 only, no T10–T14; throwaway worktree): 16, 11, 16 → mean 14.33, sd 2.89. Interleaved to control for drift. **(i) The gate fired by its own letter** — 3 of 5 HEAD batches below 13 with 0 deferred. **(ii) But HEAD is statistically indistinguishable from baseline:** −0.97 ± 1.89 SE = **0.51 SE**, 95% CI [−6.2, +4.3]. **(iii) The baseline was reconstructed from its own artifacts**, not from AGENTS.md's prose: seven usable n=24 batches on 2026-09-12 = 13, 14, 15, 13, 12, 14, 14 (mean 13.57, sd 0.98), plus two all-`distance=0` **VOID** batches (05:41Z, 05:44Z) and two partials (n=2, n=14). AGENTS.md's prose says "13, 14, 15, 13 … then 13, 14"; the artifacts give 13, 14, 15, 13 … then **12**, 14, 14 — minor, and the 12–15 band is confirmed. **(iv) The T8-gate arm IS the pure world-fix band the plan originally wanted** (T8 = after T6/T7/T8, before T10–T14): **+0.76 vs baseline at SE 1.67** — the world-fix wave measures neutral-to-slightly-up. **(v) The prescribed "bisect T6 against T7" cannot answer its own question** — it would split a 0.46-SE sum into two halves, each less resolved than the sum. Not run; recorded instead of performed. **(vi) The `A`-frame clause is UNTESTED, not met**: A/run is 32.0 (HEAD) vs 33.0 (T8 gate) — identical, as expected, because T6/T7 are in *both* arms; the clause compares against a **pre-T6** log and none exists on disk (June/July/Sept logs predate Plans 11–46). **(vii) Server restored after the batch** — `timelimit` 0→900, rotation off→on — verified from the qctrl status cache **and** the server's own RCON (`"timelimit" is "900"`). Full reasoning, the retracted claim, and the discriminator's logical error are in Deviations. |
| T17 | same batch + 5-min 8-bot `run` | **Pre-run prediction, committed BEFORE the run (2026-12-04).** Plan gate: band ≥ T9 − 2; 0 panics, 0 fleet shutdowns; ≥ 1 wall-replan line from a non-runtester brain. Concretely: **BAND** (24-bot `spawn-to-spawn`, runtester — T16 does NOT touch runtester, it already passed `Some(cm)`; only T15's z-penalty on the blacklist reroute can move this, and that fires only on fell-off-ledge reroutes, rare on q2dm1): effective 11–16, consistent with T9's mean 12.60 / sd 4.22. At σ=4.22 one batch cannot resolve a <2-point delta, so the honest prediction is "within T9's noise", NOT a provable improvement or regression. **FLEET SMOKE** (8-bot `run`, `main` brain = the default, 5 min, `RUST_LOG=brain=debug`): 0 panics, 0 fleet shutdowns. The wall-replan line is a genuine hypothesis, not a certainty: if zero, the `orbit-timeout:` denominator disambiguates — nonzero timeouts + zero wall-replan = branch live but no wall-blocked waypoint met in 5 min; zero timeouts = not exercised, honest "untested". | **Measured 2026-12-04 — binary built from T16 code at a clean tree; prediction committed BEFORE the run (`f4d642fbb`, docs-only, no code commit after it). TWO LABELLED FINDINGS: the band and the smoke are different brains, and the 12 replans cannot explain 16/24.** **BAND** (`spawn-to-spawn --count 24 --map q2dm1`, **runtester** brain, spacing 24 = the default, q2dm1 parked): **effective 16/24 (67%)**, 16 reached / 8 failed, exit **2** (expected — "≥1 valid run hit the cap"). Clean: **0 deferred, 0 contamination/servercount, 0 LOW POWER, denominator 24.** Gate ≥ T9−2 (10.60) **passes** by a wide margin; AGENTS.md "<13 → investigate" **not fired**. **n=1: 16 is +0.81σ over T9's HEAD mean 12.60 (sd 4.22), t≈0.7 — within run-to-run noise.** Do NOT write "improvement": AGENTS.md "≥16" fired by its letter, but T9's own arms produced 19, 16, 16 without being called improved — one batch cannot resolve a <2-point delta. Use σ=4.22 (current process), NOT the September baseline's 0.98 (T9 retracted that comparison). **Verdict: no regression vs T9; improvement not demonstrated** (would need ≥3–4 batches or an interleaved A/B, T9's T8-arm method). **FLEET SMOKE** (`run --count 8`, **main** brain = the default and a T16-fixed brain, 300 s, `RUST_LOG=brain=debug`, `timeout -s INT 300` → exit **124** = timeout's "signal sent" code, NOT qbots'): **0 panics** (stderr, level-independent), 0 join failures / botcap aborts, combat active (2143 "shooting at player", 7217 enemy-visible lines). **0 ERROR / 0 WARN lines, but SCOPED TO `brain`** — no bare level, so `RUST_LOG=brain=debug` admitted only `brain::*` (0 qbots/client/world/q2proto lines); a `client`/`world` ERROR would have been invisible. Future runs: `RUST_LOG=info,brain=debug`. **Shutdown claim, qualified: 0 unsolicited fleet shutdowns/aborts within the 300 s window; the graceful path was NOT exercised (external SIGINT) and the log's missing shutdown line is NOT evidence of a clean stop** — `spawn_signal_listener` (supervisor.rs:224-236) installs SIGINT/SIGTERM so `timeout -s INT` drove the graceful path, but its teardown logging is not in this log. **T16 demonstrated: `orbit-timeout: wall blocks waypoint — replanning` fired 12×** (main, non-runtester). Denominator, closing **all five** orbit-timeout categories (nav.rs:633/678/719/781/803): 12 "wall blocks waypoint" + 1 "bot above waypoint" (bot_z 1048 / wp_z 472; branch 1 fires before the dz>96 check) + 1 "force-advancing" (`cm_loaded=true wall_blocked=Some(false)`) + **0 false-bridge + 0 fell-off-ledge** = **14/14 accounted for**. **11 DISTINCT waypoints in the 12** (7125 twice, rest once; clustered 7122-8, 8540-2, 9742-4) — real geometry, **not a livelock**. **BackOff contamination: NONE** — counted with the `orbit-timeout:` prefix (=12); bare `wall blocks waypoint` also 12; `BackOff: wall blocks` (=the pre-T16 `blacklist_waypoint_if_blocked` path) =**0**, because the main brain does not call it. Reachability confirmed by reading nav.rs:616-805: the wall string has exactly one emission site and requires `cm.is_some()`. **The band's T15 firing is UNOBSERVABLE this run** — the band ran with no `RUST_LOG` (0 debug lines), so fell-off-ledge/false-bridge/blacklist = 0 because none were logged, not because none happened; "T15 fires only on fell-off-ledge" stays an assumption here, not a measurement. **Server restored after BOTH runs** — timelimit 0→900, rotation off→on — verified from the qctrl status cache **and** the server's own RCON (`"timelimit" is "900"`). |
| T25, T26 | exit codes on the listed bad inputs | all non-zero with a message | **T25 measured 2026-12-04** — RED first: `--jobs 0` → panic exit 101 at the old `cs[i % n_jobs]`; `--spacing 0` → timeout exit 124; no mapcache side effects. GREEN: `--jobs 0` → clap usage error **exit 2**; `--spacing=0/nan/inf` → validate_spacing's three sentences, **exit 2** each; happy path `--spacing 24 --jobs 1` → **exit 0** with `maps=1` on the completion line and ROW `jump_edges=3424` = T8's recorded q2dm1 count. Worker-panic → FAILURE is unit-proven (9-combination `cache_exit_code` matrix incl. both `(·,·,true,true)` cases + the `scoped_join_consumes_worker_panic` pin); **no live panic-injection seam** — stated, not implied. **T26 measured 2026-12-05** — 16 live rejection runs across the five tools binaries, every one **exit 2 with a named message and instant** (REDs: 101 panics ×4, hang 124 ×2, silent exit 0 ×1, exit-1 float errors ×2 — all re-confirmed on the pre-fix binary where the stale-binary slip allowed it); happy paths re-run clean (gridscan table exit 0, compgaps `--built` exit 0 to a file, bsp_verify q2dm1 exit 0, navinspect default/linetrace/contents/scan/watermap/navquery normal output with corrected sample counts); the bsp_verify q2dm1 diff vs the pre-change baseline is exactly the three intended hunks. Gate **826/0**. |

### T8 — pre-T6 → v28 A/B (the measurement the plan asked for)

Baseline from a throwaway `git worktree` at **`b37956aa2`** (direct parent of T6), built into a scratch
`CARGO_TARGET_DIR`, run through `nav-debug` with **zero source edits**. Head tip **`bad09dee3`**, read from
`just mapcache 2>&1 | grep 'ROW '` (sorted, determinism-verified). Both sides at **spacing 24**
(`GRID_SPACING = 24.0` in both trees). `QBOTS_NO_PRUNE` unset on both. Counts re-run twice per side
before any delta was trusted.

| map | nodes | edges | components | spawns (largest/total) | jump_bridged |
|---|---|---|---|---|---|
| q2dm1 | 15923 → 14385 (**−1538**) | 786446 → 677939 (**−13.8%**) | 8 → 10 | 10/10 → 10/10 | 7 → 3 |
| q2dm2 | 9263 → 9061 (−202) | 474113 → 443362 (−6.5%) | 5 → 8 | 7/7 → 7/7 | 8 → 9 |
| q2dm3 | 6301 → 6235 (−66) | 204275 → 190878 (−6.6%) | 4 → 3 | 7/7 → 7/7 | 1 → 3 |
| q2dm4 | 23650 → 22975 (−675) | 1182408 → 1098259 (−7.1%) | 12 → 17 | 11/11 → 11/11 | 15 → 20 |
| q2dm5 | 15073 → 14812 (−261) | 771599 → 724014 (−6.2%) | 4 → 9 | 9/9 → 9/9 | 3 → 3 |
| q2dm6 | 11881 → 11219 (−662) | 387375 → 330216 (**−14.8%**) | 13 → 14 | 8/8 → 8/8 | 13 → 13 |
| q2dm7 | 6454 → 6405 (−49) | 212543 → 192826 (−9.3%) | 5 → 5 | 6/6 → 6/6 | 3 → 3 |
| q2dm8 | 16287 → 16268 (−19) | 526307 → 486558 (−7.6%) | 3 → 3 | 6/6 → 6/6 | 6 → 9 |
| **total** | **104832 → 101360 (−3.3%)** | **4545066 → 4144052 (−8.8%)** | — | **all 8 hold** | **56 → 63** |

v28 jump-edge counts (`jump_edges` / `added_jumps`, distinct-key measure — see the units caveat above):
q2dm1 3424/3421, q2dm2 467/458, q2dm3 2496/2492, q2dm4 4266/4246, q2dm5 1485/1482, q2dm6 5213/5200,
q2dm7 569/566, q2dm8 3529/3520. **No pre-T6 counterpart exists** — see Deviations.

**Read this table as three findings, not one.**

1. **No regression.** `in_largest == total_spawns` on **both** sides, all eight maps. AGENTS.md is explicit
   that all spawn points on all q2dm\* maps are mutually accessible, and they still are. The plan's stop
   condition — "if a map loses spawn connectivity, stop" — never fired, so no threshold was loosened.
2. **The plan's node-count prediction was directionally right and specifically wrong.** It predicted falls on
   q2dm1, q2dm3 and q2dm4. Nodes fell on **all eight**, and q2dm3 fell the **least** of any (−1.0%) while
   q2dm1 fell the most in absolute terms (−1538, −9.7%). Any map-level claim needs all eight rows.
3. **Components rose on five maps while spawn connectivity held.** q2dm5 4 → 9 and q2dm4 12 → 17 are the
   large jumps. That is the expected signature of T7 removing clip-blind walk edges: the graph stops
   connecting through solid geometry, so pockets that were previously reachable *through a clip brush*
   become separate — and the spawn component still contains every spawn. `rescued` firing once on q2dm3
   (and never pre-T6) is the rescue pass doing its job on exactly such a case.

**Not a finding:** `edges` is not independent of the jump change — `bridge_components_via_jump` and
`rescue_stranded_spawns` push into `adj` as well (`navgraph.rs:1431`, `:1566`), so the −8.8% mixes T6/T7's
walk-edge removal with movement in the jump passes. The connectivity signal is `in_largest`/`total_spawns`,
not the edge delta.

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
- **T4 will need the `main.rs` comment below it deleted** (anchor: "arrive with modelindex=0"), not just corrected: that comment states the bug as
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
  `perception.rs` as `DEFAULT_MAX_HEALTH` because "worth topping up" (the `FULL_HEALTH` re-export in `pads.rs`, policy) and
  "refused at `max_health`" (fact) are different justifications sharing one number — and the shared
  name is what nearly made me guard armor. `pads.rs` keeps `pub use … as FULL_HEALTH`, so its
  `[`FULL_HEALTH`]` doc link and any external path still resolve; verified safe (`FULL_HEALTH` has
  zero occurrences outside `pads.rs`). **`FULL_ARMOR` stays in `pads.rs`**, now labelled *jev policy,
  not a server rule — do not promote*, so a future DRY pass does not "fix" the asymmetry.
- **T3 cannot move the T9 band — do not list it as a T9 confound.** `goal_override` means "the brain
  drives to this goal **instead of its own FSM/item/roam ladder**" (`brains/core.rs:56-59`), and
  `scenario.rs:757` pins it every tick for `spawn-to-spawn`/`-weapon`/`-item` — the exact batch the
  `effective 13–15/24` band is defined on. `fsm_intent.nav_goal` has exactly **one** consumer,
  `brains/main.rs` (anchor: "fsm_intent.nav_goal"), in the `else if` *after* `goal_override`, so T3's `roam` change is
  **unreachable** under a pinned goal, not merely deprioritised. `fsm.tick` still runs every tick, so
  the net band effect is a *removed* O(n) `nearest_item` scan at full health. T3 changes **live-fleet**
  routes only (anchor: "goal_override: None") — `connect-one`, the deathmatch fleet, T17's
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
  correctly (`pads.rs`'s `slot()`, anchor "hp < FULL_HEALTH") and `patrol_pad()` considers weapons/armor only, but `retreat_pad()`
  (`retreat_pad()`, anchor "best[0].or(best[1])") has no health check and ends `best[0].or(best[1])`, preferring the health
  slot. So a K/D comparison across brains at any point in this plan measures a different bug
  distribution until that lands.
- **2026-12-04, T5 — the two reviewers contradicted each other on the fix, and both were
  needed.** hoodie proposed guarding the mark on `!was_active` at the plan's **two** sites;
  neckbeard showed those two sites **do not close the bug** and a **third** site is required.
  Verified: `ConnState::Active` is set at `client/src/conn.rs:277` **inside** `on_recv`'s
  `SvcEvent::ServerData` arm, while `main.rs`'s recv arm reads `prev_state` *before* `on_recv` —
  so the packet that **promotes** us marks nothing. The two existing sites are also in different
  arms of the *same* `tokio::select!` (anchors "res = sock.recv(&mut buf)" and "_ = ticker.tick()"),
  so the recv arm can be selected repeatedly and the 100 ms ticker may never fire between. Sequence:
  promoted by packet N → next event is `sock.recv` → `let n = res?;` → `Err(ConnectionRefused)`
  (ICMP port-unreachable, i.e. a server restart) → `has_joined` still false → strict mode fires
  `shutdown.fire()`. **T5 as written would have shipped the bug it exists to close.** Shipped:
  three sites, all through one `note_active` helper that owns the `!was_active` guard
  *internally*, so a caller cannot reorder it below a `was_active` write and silently disable it —
  hoodie flagged that guard as the only fragile line in the change, and one place to break beats
  three. The same helper also fixes `bot_task`'s own retry-vs-fatal choice at its two
  "let kind = if was_active" sites, which read the same stale `was_active`.
- **The guard is a correctness-and-cost requirement, not a micro-optimisation.** Every writer in
  `stats.rs` does `entry(name.to_string())`, so an unguarded per-tick mark would be ~480 lock
  acquisitions *and* String allocations per second across 24 bots on one shared mutex — undoing
  the memoized per-tick configstring clone in `bot_task` (anchor: "Memoized configstring clone") and breaking `stats.rs`'s stated
  no-contention invariant. `stats.rs`'s module doc now states the per-EVENT rule and the
  three-mutex lock rule explicitly.
- **Storage deviates from the plan's letter, on both reviewers' independent advice.** The plan
  says "a flag on the per-bot entry"; a `joined` field on `BotTally` would force `totals()` to
  invent a fleet-wide meaning for a bool (any? all? 24?) and would grow a column into the frag
  scoreboard. Shipped as `joined: Arc<Mutex<HashSet<String>>>` on `FleetStats`. No reconciliation
  is needed between the key spaces: a name absent from `joined` reads `false`, the correct answer
  for a registered-but-never-connected bot, so `register` deliberately does nothing there — which
  is why the plan's "survives `register`" test passes for free. A more principled alternative (a
  per-attempt `Arc<AtomicBool>` threaded into `bot_task`: zero mutex, exact lifetime) was rejected
  for adding a 17th parameter and deviating from the plan → Follow-up T5-a, the human's call.
- **`SessionEnd::Retry` carries a `SessionWhy`, which the plan did not ask for.** Without it the
  retry branch's only observable difference between "retryable because this bot had a real session"
  (the N2 case T5 creates) and "retryable because the kind was never fatal" was the `ErrorKind`
  buried in the message, so "why didn't my fleet fail loudly?" was unanswerable from the log.
  Existing message strings kept verbatim so past `rg "failing the fleet"` still hits old archives.
  Deviation from hoodie's own diff: he logged `?why` **and** `had_session`; on the Retry branch
  `why` fully determines `had_session`, so logging both is a derivable field — `?why` only.
- **A reviewer was overruled in my favour of the status quo: do NOT tighten the `Ok(())` arm.** I
  had flagged that `Ok` does not imply a session (the `ConnState::Disconnected` path in `bot_task` can precede
  Active) and was leaning toward gating it. neckbeard: that moves fatality in the **opposite**
  direction of the task's purpose, is untestable through `classify_session_end` (which only ever
  sees `Err`), and needs a human decision. Adopted — `had_session = true` stays, the comment says
  why, and it is recorded as **Open Question 10**.
- **T5 is not redundant with Plan 64, and the divergence is the point.** `was_active` is declared
  inside `bot_task` (anchor: "let mut was_active = false") so it is **per task invocation** and resets on every reconnect;
  `has_joined` is **per bot lifetime**. They disagree in exactly one useful combination —
  `was_active=false, has_joined=true` — a bot that had a session in an earlier task and now fails
  to rejoin. Plan 64's kind-encoding cannot see that; only `FleetStats` can. A fourth combination,
  `was_active=true, has_joined=false`, should be unreachable and means the guard stopped firing —
  which is what `joined_count()` in the heartbeat detects.
- **Offline coverage has a hard boundary, stated rather than implied.** `classify_session_end` and
  `FleetStats::{mark,has}_joined` are fully unit-tested. The **mark call site in `bot_task`'s
  select loop is not**: there is no fake/mock server harness anywhere in `crates/` (grep: zero),
  and `bot_supervisor_loop` needs a `FleetShared` with a BSP-derived `NavCache` plus a real
  `SocketAddr` and spawns tasks. That layer is verified by code review only, and **T4 is its live
  proof**. The plan must not claim offline coverage it does not have.
- **hoodie's "no archive to mine" was wrong in premise, right in conclusion.** `logs/` exists with
  **10,126** files (movement archives under `logs/spawn-to-spawn/`, plus Plan 63 debug logs) — but
  **zero** of them carry `failing the fleet` or `join failed`, so N2 has no *observed* evidence.
  What exists is a code-level argument: `bot_task`'s recv arm is `let n = res?;`, propagating raw socket
  errors from a *connected* UDP socket, which on Linux yields `ECONNREFUSED` after an
  ICMP port-unreachable. Recorded so T4 knows what to look for, and so nobody cites the archive as
  if it had shown the bug.
- **The Verify-line false green is systemic, and three more instances were measured.** Beyond T2's
  `carried` (0 matches) and T3's `health` (8 unrelated, one a tautology): `cargo test -p qbots
  session_end` matched **0** before this commit, and `cargo test -p qbots health_event` (T20) and
  `cargo test -p qbots low_power` (T24) **also match 0 today**. So four of this plan's five
  filter-based Verify steps match zero and the fifth matches 8 unrelated. T20's and T24's were left
  for their own tasks and both are now fixed there (`health_event` → **3 passed** at T20,
  `low_power` → **1 passed** at T24 — the count is the assertion); → Follow-up T3-g2 for the
  inventory, T3-g for T27's `pitfalls.md` entry.
- **`ErrorKind::Uncategorized` is not nameable on stable 1.100.1** (`io_error_uncategorized`), so
  the panic-path test obtains it the way the caller does — `std::io::Error::other(...).kind()` —
  rather than naming the variant. Worth knowing for any future test that wants it.
- **2026-12-04, T5 — the commit split, and why docs land separately.** Three commits, docs-first:
  (1) `docs(plans): citation convention …` — `RULES.md` only; (2) `task(T5): …` — the three `.rs`
  files; (3) `docs(plans): T5 bookkeeping + the citation pass it forced` — plan, tracker, SERIES.
  Docs-first because T5-g asserts the convention "is now in `RULES.md`", which has to be true at the
  moment it lands — the 2026-07-18 `cache` incident shape. Commits (1) and (3) are **docs-only and
  cannot move the gate**; Rule A's "before every commit" is satisfied by (2)'s `just all`, re-run
  after the comment-only edits that followed review (exit 0, **749/0**, zero code lints).
  Whole-file staging throughout: the plan/tracker edits are interleaved and cannot be hunk-split
  reliably, so commit (3) carries T5's own bookkeeping **and** the pre-existing citation errors the
  pass turned up (T3-b/T3-f paths, `pads.rs`, the table-cell escape). Recorded here rather than
  hidden in a commit message. Plan 75 is **not** complete — T6–T27 remain — so there is no `git mv`
  to `completed/` and SERIES.md stays `in-progress`.
- **A citation-convention pass found that fixing citations can itself create lies.** hoodie's point,
  verified rather than assumed: `plan:67` cites `parse.rs:166-174` for "reads each
  `svc_spawnbaseline`", but those lines now hold configstring reading (T1 rewrote them); `plan:195`
  cites `conn.rs:413-418` for `Conn::reset_level_state`, which now holds `oob_line("getchallenge\n")`.
  Renumbering either would point at **fixed** code while the sentence still describes **the bug** —
  a new lie, not a fix. Neither was caused by T5; both went stale under already-committed T1–T3. The
  rule is now in `RULES.md` (**live vs historical — never renumber a historical citation**); the
  remaining sweep is Follow-up T5-h. T5's own edit to `plan:89` already used the correct treatment —
  marked pre-T5 and converted to a time-invariant symbol — so this pass introduced no new lies of
  this class.
- **2026-12-04, T6 — the VERSION bump was the difference between a fix and a no-op, and only a
  reviewer found it.** I had the diagnosis, the water analysis and the node-kind table before asking,
  and still missed that `mapcache` serializes `jump_triples` — the algorithm's **result**, not the
  algorithm. The 52-byte fingerprint hashes the BSP plus generation *constants* (`STEP`,
  `JUMP_SPACING`, `STAIR_MAX`, `PRUNE_MAX_HD`, `CONNECT_RADIUS`, `SWIM_*`), **none of which T6
  changes**. So a graph cached by the old code would load cleanly under the new one — `just all`
  green, T8's regeneration looking clean, the live fleet keeping every spurious edge. `VERSION`
  26→27 is the only invalidation mechanism available for an algorithm-only change. Recorded because
  the failure mode is *silent green*, the same shape as the Verify-line false greens in T2/T3/T5.
- **2026-12-04, T6 — both reviewers independently found a gap I had left: water is filtered at the
  LAUNCH end only.** A dry ledge can still emit a `Jump` edge whose *target* is submerged — the
  probe traces through liquid to the pool bed, `landing_strip_deadly` passes because water is not
  lava, `nearest()` returns a tagged swim node, and `edge_kind` consults `jump_yaws` **before**
  `swim_edges`, so the result is typed `Jump`. That is the same "brain told to jump where it should
  swim" failure T6 closes on the launch side, with the roles reversed. **Filed as T6-y, not fixed:**
  it is pre-existing, and closing it would change edge sets beyond T6's claim. But the boundary is
  now stated in the code and pinned by `detect_jump_edges_dry_node_may_land_on_water`, because
  otherwise the next reader closes the ticket believing the whole class is dead. Second-order, also
  filed: `bridge_components_via_jump` and `rescue_stranded_spawns` never check `is_water_node`.
- **2026-12-04, T6 — a test comment of mine made a claim the test demonstrably does not have, and
  neckbeard caught it before commit.** The hull-rest test's first doc said "a test that tracks the
  constant should break when the constant moves." False: the test builds nodes with `from_raw` and
  never calls `floor_waypoints_multi`/`hull_rest_z`, so its `40.0` is an independent literal and two
  independent literals cannot drift-detect each other in Rust. Moving the generator's
  `HULL_REST_MAX` 40→20 leaves the test passing (20 is still above `STEP`). Corrected to say what it
  actually pins — the `STEP..=MAX_FALL` boundary and the existence of the T6-x residual. AGENTS.md's
  honesty rule covers doc and commit claims, not just code; an inaccurate comment in a test is the
  same violation as an inaccurate commit message.
- **2026-12-04, T6 — hoodie's premise about the log was wrong and its conclusion was right.** I
  corrected "added_jumps is never logged" — it *is* logged, `supervisor.rs`, "nav graph ready", as
  `jump_edges = built.added_jumps`. But that line reads **`jump_edges=0` always in production**: the
  supervisor calls `world::cached_map_nav`, which is **load-only** (a cache miss is an `Err`, not a
  regeneration), and the cache-hit branch hardcodes `let added_jumps = 0;` because the graph arrives
  already built. Only `generate_map_nav` computes a real number. So the count T8 needs is not
  observable from a bot run at all. Added `NavGraph::jump_edge_count()` — correct on both paths,
  since `jump_triples` is serialized and restored through `from_raw_with_jumps` — and wrote T8's
  measurement requirements into the plan so this is not rediscovered mid-measurement. The misleading
  `seeded=0` beside it is pre-existing and out of T6's scope.
- **2026-12-04, T6 — the plan's expected jump-edge count is an estimate, and the unit test disagrees
  with its shape.** Both reviewers reasoned from "~8 spurious edges per node" toward q2dm1's
  48,250 → 13,000. The flat-floor test says otherwise: 4 collinear nodes yield **6** edges under the
  bug (3 adjacent pairs × 2 directed edges) and 0 after, because the `STEP * 2` horizontal gate
  filters most directions — a flat tile contributes roughly one edge per *neighbour pair*, not one
  per direction. T8 must measure and must not reconcile against those numbers unless the measurement
  supports them. This is the second time in Plan 75 that a prediction written before the run was
  wrong in a way only the run revealed.
- **2026-12-04, T6 — two reviewer suggestions declined, with reasons.** (i) A `pub const
  FEET_TO_ORIGIN` to name the ±24 offset: a local `origin_z` binding fixes the drift hoodie actually
  described (two expressions computing `floor_z - HULL_MINS[2]` that could diverge) without adding
  public API for one call site. (ii) `QBOTS_NO_JUMP` as a walk-only baseline: `detect_jump_edges` is
  **not** the only jump pass — `bridge_components_via_jump` and `rescue_stranded_spawns` insert into
  the same `jump_edges` set — so disabling one is not a walk-only baseline, and T6's claim needs no
  knob at all (stash the fix, regenerate, compare). Written into T8's requirements as the honest A/B.
- **2026-12-04, T7 — I measured instead of arguing, and the measurement reframed the task.** Both
  reviewers independently found that `trace_to_leaf` gates the per-brush scan on the **leaf**
  (`collision.rs:434`, faithful to `collision.c:809`), so a `CONTENTS_PLAYERCLIP` *brush* in an
  air leaf is never tested under **either** mask — meaning widening the mask might reach nothing
  and T7 would be a no-op that invalidates eight caches for zero diff. Rather than take either
  side, I parsed 28 real BSPs out-of-tree. Result in Evidence: the gate bites on **1 of 240**
  target brushes. The concern was correct about the mechanism and wrong about the consequence.
  Recorded because the failure mode of *not* measuring was a confidently-shipped no-op.
- **2026-12-04, T7 — the leaf gate is vendor parity, not a gap, and must not be "fixed".** The
  obvious next thought after seeing `chaosctf_fury`'s unreachable brush is to make the trace
  stricter and scan all brushes regardless of leaf contents. That would make qbots **stricter
  than the server**: `CM_RecursiveHullCheck` applies the same gate against the same clipmask, so
  the server running `gi.trace` with `MASK_PLAYERSOLID` skips that same brush. Our divergence
  risk is therefore **zero**, not one brush. Widening or removing the gate would make us see
  geometry the server does not — the opposite of physics parity. → T27 harvest for
  `context/pitfalls.md`; stated in the `mapcache.rs` v28 comment now so T8's census does not
  re-litigate it.
- **2026-12-04, T7 — `59de08445` and `49a6c6073` are a PAIR and must be reverted together.**
  Commit 2 switches the generator to `MASK_PLAYERSOLID`; commit 3 switches the runtime. Between
  them the tree is *internally* inconsistent — `world/` places nodes with the clip-aware mask
  while `brain/` still probes with `MASK_SOLID`. Harmless (fewer vetoes, no crash) and it compiles
  and tests green, but bisecting a movement regression in that window is misleading, and either
  commit reverted alone lands in the silent half-state. Given the append-only / no-`git revert`
  rule the mitigation is this note: **revert them together, forward.**
- **2026-12-04, T7 — measurements do not belong in code comments.** The census numbers first landed
  in the `mapcache.rs` v28 comment; review was right to object. A comment asserting a census
  nobody can re-run is an unbacked claim waiting to become a lie, and this repo's honesty rule
  covers doc claims. The comment now carries only the method and date; the per-map table lives
  here in Evidence, where the row already promised per-file counts. Same reasoning as the
  citation rules in `RULES.md`: a claim whose verification cannot be re-run decays silently.
- **2026-12-04, T7 — the plan's rule was under-specified in a third dimension, and that is where
  every judgment call landed.** It answers "sight/shot vs hull" but the 110 sites split into a
  third class: **point-extent floor and bed probes** (`&zero,&zero`), which are neither. Those
  carry the load-bearing comments ("MASK_SOLID traces pass straight through liquids and stop on
  the solid *bed*"). The line I settled on and applied: **switch probes that decide *can the hull
  be here / can it climb / is there headroom*; stay on probes that decide *where is ground /
  what kills me*.** Two consequences worth recording. (i) `hazard.rs` splits *within one function*
  — occupancy probes switch, bed probes do not — because "can the bot be here" and "what is under
  here" are different questions and must not share a mask; one reviewer argued for staying on all
  four and was wrong on that specific point. (ii) Staying on the floor *locators* means a clip
  column's floor is found beneath the brush and the node is rescued onto the clip top by
  `hull_rest_z`, rather than the node vanishing — so the plan's "node counts fall slightly" is
  probably wrong in **direction** for grooved/clip columns. T8 measures; do not assert.
- **2026-12-04, T7 — four things deliberately NOT done, with reasons.** (i) The `mapcache`
  atomic-write and cache-miss-reason fixes are real — `save()` uses `File::create`, so a crash
  mid-write leaves a torn `.qnav`, and `parse()` returns `None` indistinguishably for a version
  mismatch, a fingerprint mismatch and a short read, so three different situations produce one
  error. Both are made *urgent* by v28, since every operator hits the miss path at once. Filed as
  **one** T8 ticket, not two, because splitting them means two people in the same file. (ii) The
  `bsp_verify` clip census is worth adding as a follow-up so T8 can re-run it per map — but note
  `bsp_verify.rs:59` classifies brushes with `contents & MASK_SOLID != 0`, which is **the wrong
  predicate** for it: a playerclip-only brush scores 0 there, so the census must test
  `CONTENTS_PLAYERCLIP` explicitly or it reports zero clip brushes on maps that have them. (iii)
  `CONTEXT`-wide generation may get slightly slower on clip-heavy maps — a wider mask admits more
  leafs through the gate, so more brush clips per hull check. If `generate-map-cache` regresses
  after T8, that is the mechanism and **not** a regression to chase. (iv) The per-spacing fan-out:
  caches live in `data/mapcache/<spacing>/`, so a v28 bump invalidates every spacing separately and
  T8's "8/8 ok" is not one command for anyone running two spacings.
- **2026-12-04, T10 — the plan's test census was wrong in BOTH directions, and the error was mine to
  make.** It said "three tests pin the old behaviour" then listed four; I checked four, found one
  genuinely bug-asserting, and reported "one of four". Both reviewers independently found a **fifth**
  test (`grenade_lob_uses_true_range_not_leaded_distance`) that baked in the `+lob` sign and would
  have failed silently. True count: **two of five** assert the bug. Lesson for the rest of the plan:
  a test *named* after a behaviour is not evidence it tests it — `pitch_clamped_to_15_deg` asserted
  an UPPER bound (`pitch <= 15.001`) against a target producing −75.96, so it passed with the clamp
  deleted. Same family as the T2/T3/T5/T6 false-green Verify lines, one layer in.
- **2026-12-04, T10 — the mutation run is the assertion, not the pass count.** Reverting the sign and
  the constant makes exactly 4 tests fail and leaves 23 passing. That single run is worth more than
  every count in the Verify block, because it is the only thing that distinguishes a rewritten test
  from a tautology. Standing practice for the rest of Plan 75 wherever a task rewrites a test.
- **2026-12-04, T10 — widening a bound can WEAKEN a test that points at the constant.** The jitter
  loop asserted `pitch.abs() <= PITCH_CLAMP_DEG`, which was already slack (geometric ceiling 10.98°,
  worst case acc1 at 64u: x pulls back to 12.8u while z sits at −10.24u). Pointing it at a widened
  89 would have made it vacuous as well as slack. It now carries a literal `12.0` with the
  derivation in the comment. General rule: a regression guard on arithmetic belongs to that
  arithmetic, never to a shared clamp constant.
- **2026-12-04, T10 — a reviewer claim that a file does not exist is itself a claim to check.**
  neckbeard reported no Eraser source anywhere under `vendor/` and on that basis told me to drop
  every `bot_wpns.c` citation. hoodie cited specific line numbers from the same file. Rather than
  split the difference I looked: the source IS on disk at
  `vendor/Quake2BotArchive/bin/Quake2BotArchive/extracted/Eraser101_SRC_b/Eraser/src/bot_wpns.c`
  — three levels deeper than the search reached. Reading it settled the argument outright: `:366`
  clamps `self->s.angles[PITCH]` (the model) and `:378` fires along the unclamped `forward`;
  `:1045` is `angles[PITCH] -= 15 * (...)`. The declining-a-reviewer call is recorded here rather
  than silently, per the protocol.
- **2026-12-04, T10 — the misport's origin was a NOTE, not the code.** `context/distilled/eraser.md`
  said "**Clamp pitch ±15°** … bots never aim steeply up/down" as part of *aim construction*, and its
  GL-lob note glossed the signs backwards ("+15° up", "−15° downward"). `aim.rs` faithfully ported
  both. Both notes are now rewritten with a warning block, and `docs/BRAINS.md`'s constant table is
  corrected. A distilled note is a claim about vendor source with no test behind it — it decays the
  same way an unbacked code comment does, and it is worse, because the next reader trusts it more.
- **2026-12-04, T10 — M1 closed with arithmetic instead of a speculative test.** Review flagged that
  widening pitch to ±89 might break `angle_short`'s delta compensation. It does not: the encoding
  round-trips −89 and +89 at `delta_angles` −1000/0/+12345 to −88.99/+88.99 in every combination,
  because `angle_short` subtracts the delta and the server adds it back. Recorded so nobody
  re-investigates it; no new test, since a test would only re-derive the same identity.
- **2026-12-04, T11 — I claimed a bug from a partial read, twice, in the same session.** I reported
  that xon's projectile dodge was ungated. It is gated: `xon/mod.rs:544` reads
  `if dodge_vec != Vec3::ZERO && !traversing`. I had read the *computation* site (`:434`) and never
  followed the value to its *consumption*. That is the same failure as the Eraser search earlier the
  same day — I stopped three levels short of the file and concluded it did not exist. Two instances
  in one day is a pattern, not a slip: **when a value is produced in one place and consumed in
  another, the review is not finished until the consumption site is read.** Recorded because the
  wrong claim would have widened T11 to three brains for no reason.
- **2026-12-04, T11 — a reviewer inverted my reasoning about the predicate, and was right.** I argued
  `.is_some()` preserves dodging "mid-approach to a train". It does not: `current_edge_is_ride()` is
  `edge_kind(prev,cur) == Ride`, true for the **whole approach leg**, not just once boarded. So the
  veto starts at the approach walk. That is still the correct behaviour — the hop onto the deck and
  the dismount jump have the identical failure mode — but my *reason* was wrong, and a test written
  from it would have asserted something false. Corrected before writing, not after.
- **2026-12-04, T11 — checked the degenerate case instead of hedging against it.** Both reviewers
  flagged `ride_active && no RideInfo` as a possible hole. Rather than add a belt-and-braces clause I
  traced every writer of `ride_edges`: `add_ride_edge` (`:608`) writes `ride_info` for **both**
  directions and `set_rides` writes both, so the maps never diverge through the public API. Better
  still, in that state there is no `RideInfo` — no train geometry to be carried by — so the executor
  correctly declines and dodging is *right*. The predicate is semantically correct, not merely cheap.
- **2026-12-04, T11 — `side == 0` is not a falsifiable assertion.** The plan's test wanted
  "boarded ride → `side == 0`, no jump". But `apply_swim` leaves `mv.side = steer_side`, not 0, and a
  stub that never enters a traversal also yields `side == 0`. Asserting it alone would pass on the
  unfixed tree. The test now runs **two cases on one fixture**: case 1 proves the dodge fires at all
  (`forward == 0.0`, `jump`), case 2 proves the veto (`forward != 0.0`, `!jump`). Mutation run:
  discarding the `apply` result fails case 2 while **case 1 still passes** — which is precisely what
  makes case 2 mean something. The swim leg stands in for a ride because `StubNav.swim_edge` already
  exists and `apply_swim` returns `Some` unconditionally: no stub plumbing, and the suppression is
  leg-independent by construction.
- **2026-12-04, T11 — an invisible veto is an unverifiable veto.** The suppression logs
  `EVT dodge_suppressed` with the traversal kind, matching `traverse.rs:151-156`. Without it, T17
  cannot distinguish "vetoed" from "never threatened", and the whole verification story for the fix
  is a log that looks identical either way. Standing rule for any future override-gating: **gate and
  log in the same commit.**
- **2026-12-04, T11 — declined three reviewer suggestions, each with a reason recorded rather than
  silence.** (i) **Lava escape** (`:840-861`) is a second, unclosed entry point into F25 — filed as
  **T11-a** rather than fixed, because lava escape is documented as outranking combat/dodge/route and a
  bot standing *in* lava that does nothing is worse than one that leaps off a train. Decide on T17
  evidence, not intuition. (ii) **q3's random dodge** filed as **T11-b**: different mechanism, needs a
  signature change, and bundling it confounds the T17 A/B. (iii) **The hazard mirror-or-zero ladder**
  is copy-pasted three times — filed as **T11-c**, same A/B reason. (iv) No `boarded: bool` on
  `TraversalApply` to recover approach-dodging: `TraversalApply` already carries `flag`, so it is a
  nice-to-have, not T11.
- **2026-12-04, T12 — the plan's rule was wrong in a way review caught, and the correction is the
  SMALLER diff.** The plan keyed the jump on "the winning threat is a rocket". The argmax compares
  `max_dist - dist` across two *different* maxima (300 rocket, 256 grenade), so a grenade even 44u closer
  outscores a rocket: rocket@280 scores 20, grenade@100 scores 156. Keying on the winner would cancel a
  jump a closing rocket genuinely earned — mixed-scene behaviour the comment never argued about. Shipped
  `rocket_in_play` instead, set after the combat gate so a low-skill bot's filtered-out rocket doesn't
  count. Mixed scenes are then **unchanged**, and the jump is removed only in grenade-only scenes, which
  is exactly F26's claim. Verified the arithmetic rather than taking the review's word.
- **2026-12-04, T12 — a log field derived from a proxy is a lie waiting to be read.** The first attempt at
  naming the threat in the dodge log derived it from `dodge.jump`: "not jumping" logged as "grenade". But
  a rocket that is *airborne* also leaves `jump` false, so the field would have mislabelled rockets as
  grenades — recreating F26's exact defect (a field whose meaning doesn't match its label) one commit after
  fixing it. `DodgeAction` now carries `rocket_in_play` explicitly. **Rule: if a log line needs a fact the
  payload doesn't carry, carry it — don't infer it from a correlated flag.**
- **2026-12-04, T12 — two mutations, two named failures.** `let jump = roughly_grounded(view)` (today's
  bug) fails exactly `grenade_dodge_strafes_without_jumping`; `let jump = rocket_in_play` (grounded guard
  dropped) fails exactly `rocket_dodge_does_not_jump_while_airborne`. The airborne case is what makes the
  second meaningful — without it, dropping the `&&` ships green with every other test passing. This is the
  second task in a row where the mutation run found a hole the test suite alone would not have.
- **2026-12-04, T12 — I broke the follow-up table's markdown twice, and the second time I found it by
  counting rather than eyeballing.** The table's header is `| Item | What | Why not here |` — three columns,
  four pipes per row. I wrote seven rows with two columns, and one carried unescaped `|v.z|` inside a code
  span, which breaks rendering as well. Both fixed; every row now has exactly four separators and the two
  code-span pipes are escaped. **The check that caught it is `awk -F'|'` counting pipes per row and bucketing
  them — run it after touching any table in this repo, not after rendering it.** An earlier instance of the
  same mistake (T7-a/b/c) was caught the same way; that is two, so it is a habit gap, not a slip.
- **2026-12-04, T12 — a stale comment is in scope when the rename creates it.** `best_is_rocket_jump` →
  `roughly_grounded` required updating `main.rs:985`, a comment inside the T11 falsifiability anchor's
  fixture. Left alone it becomes a dangling reference to a function that no longer exists, in a block the
  next reader is explicitly told to trust — the same defect class as F26. Three further doc sites (module
  bullet list, `DodgeAction.jump` field doc, the renamed fn's own docstring) were already lying after the
  change and are fixed in the same commit.
- **2026-12-04, T12 — filed four things rather than folding them in.** T12-a (the score isn't comparable
  across kinds; T12 made it load-bearing but sidestepped it), T12-b (**`danger.rs`'s "we lack a cheap
  oracle" premise is false** — `PMF_ON_GROUND` exists at `traverse.rs:41-43` and already rides on
  `SelfState.flags` via `perception.rs:671`; the velocity proxy is strictly worse because it reads true at
  a jump's apex), T12-c (open question on close-range grenades, unmeasurable until Bug 8/N7 revives the
  obituary path), T12-d (a new reachable "stands perfectly still" state). None are F26; each is its own
  task or a decision.
- **2026-12-04, T13 — I reported a finding to the human that was not one, and a reviewer caught it.** I
  told you the plan was "wrong three times" because `force_replan` and `smooth_with_cm` do not touch
  `prev_waypoint`. The section I read is titled **"What to do"** — those clauses are a *list of fixes to
  make*, not a description of current behaviour. I read them as descriptions, found two that did not match
  the code, and reported a plan defect. **That is the fourth partial-read conclusion this session** (the
  Eraser source, xon's dodge gate, this, and earlier a test census). The first two I caught by checking;
  this one only a reviewer did. The rule that would have caught it: **before calling a document wrong,
  establish what kind of document it is.** A "What to do" section prescribes; it does not describe.
- **2026-12-04, T13 — `edge_kind` returning `Walk` for any unknown pair makes fixtures unfalsifiable by
  default.** A graph that silently lost its jump edge and the bug produce *byte-identical* `false` answers,
  so the plan's test could not distinguish "the fix works" from "the fixture never had the edge". The
  antidote is a **fixture-sanity assert before touching the code under test** —
  `assert!(matches!(g.edge_kind(0, 1), EdgeKind::Jump{..}))`. This is the same lesson as T10's tautologies
  and T12's vacuous strafe, arrived at from the other side: it is not only about assertions that are too
  loose, but about fixtures whose failure is indistinguishable from the bug.
- **2026-12-04, T13 — I wrote an unfalsifiable test, noticed, and deleted it instead of shipping it.** The
  `smooth_with_cm` test I drafted could not fail: a plain walk graph lights no predicate either way and
  `prev_waypoint` has no accessor, so every assertion was a tautology. It is recorded in the commit message
  as a **known gap** rather than papered over with a green test. A falsifiable version needs `prev_waypoint`
  observable, or an `update()` advance into the keep-old branch. Shipping a test that cannot fail is the
  exact defect T10, T12 and T13 each exist to remove.
- **2026-12-04, T13 — the plan named one stale site; there are four.** `commit_path`, `smooth_with_cm`
  (**both** branches), `force_replan`, and the fell-off-ledge skip at `:625` — the last found only in
  review. Two consequences worth keeping: (i) `smooth_with_cm`'s keep-old branch is broken too, because
  corner-cutting can change a waypoint's predecessor while the waypoint itself survives, and it is reachable
  since `set_goal` early-returns on an unchanged goal while smoothing runs every tick; (ii) the hazard is
  **bidirectional** — a stale node can name a *real* special edge elsewhere (nodes are shared across
  paths), producing a false positive such as a jump pressed on a walk leg. Both are in the doc comment
  because both invite a future "simplification".
- **2026-12-04, T13 — dropped the plan's Swim-replan test on evidence.** There is no `add_swim_edge` in the
  world crate; swim edges fall out of 3-D water connectivity inside `from_raw`. The fixture would have been
  real setup cost for a mechanism the Jump tests already cover. Replaced with a replan-to-Jump case, which
  also exercises the false-positive direction the Swim case never would have.
- **2026-12-04, T13 — T13 must stay sequenced ahead of T14.** T14 fixes `smooth_path` preserving the ends of
  non-Walk edges; the smoothed chord's `edge_kind` may not exist in the graph at all. T13 fixes the
  *predecessor*, T14 fixes the *graph*. Reversed, T14's result would be read through a predicate that T13
  has not yet made trustworthy.
- **2026-12-04, T8 — I reported a false blocker to the human twice, and the cause was a fixture string.** I told
  you T8 was blocked because `/srv/q2/baseq2` does not exist. That path is hardcoded in a **unit-test
  fixture** inside `config.rs` (a YAML string literal in a `#[test]`). The real `config.yaml` points at
  `vendor/baseq2`, which exists with 338 BSPs. **This is the fifth partial-read conclusion of the session and
  the first one that cost you time rather than mine** — I asserted it in a summary, you had to ask, and I
  repeated it. The rule that would have caught it: *before citing a path or value as a fact about the
  environment, confirm it came from configuration and not from a test.* Grep for the string's definition,
  not its first occurrence.
- **2026-12-04, T8 — and then I did unnecessary work on top of the false blocker.** Having concluded the
  maps were missing, I found all eight in `vendor/baseq2/pak1.pak` and parsed the PAK format by hand to
  extract them (the directory sits at the **end** of the file; the int32 at offset 4 is the directory
  offset, not a count — I first assumed Quake 1's `PAKK` + leading count and got two wrong answers before
  testing the hypothesis against the file size). The extraction was **entirely unnecessary**: `enumerate_maps`
  merges loose files with `pak.names()`, and `Bsp::load` searches `pak0..pak9` for `maps/<map>.bsp`. Verified
  by moving every loose `q2dm*.bsp` out and regenerating from paks alone — still **8/8 ok**. A reviewer
  guessed this from reading `bsp.rs` while I was mid-extraction. Lesson: when a workaround is expensive,
  spend ten minutes checking whether the thing it works around is already handled.
- **2026-12-04, T8 — the six BSPs I offered to run T8 on were corrupt, and I offered them anyway.** All six
  `q2dm*.bsp` in the 3zb2 archive extraction under `vendor/` have a magic of `-\0\0\0`, not `IBSP`. I
  proposed running T8 on "the six available maps" before checking their headers. The justfile's comment
  "q2dm3 is a known-broken exception" was about *those files*, not the map — q2dm3 generates clean from
  `pak1` in 1039 ms with 7/7 spawns connected. Corrected in `155246091`.
- **2026-12-04, T8 — my own commit shipped two false statements and a colliding grep anchor; reviewers found all three.**
  `86742ec0c` asserted `jump_edges` counts "UNDIRECTED pairs". It does not: the insert sites are **not
  canonicalised** — `detect_jump_edges` and `rescue_stranded_spawns` insert `(a, b)` / `(from, to)`
  (`navgraph.rs:1778`, `:562`) while `bridge_components_via_jump` and the rescue path insert `(hi, lo)`
  (`:1432`, `:1567`) — so `jump_edges.len()` counts **distinct keys** and one pair can occupy two. Orientation
  is *functional*, not cosmetic: `edge_kind` looks `jump_yaws` up by exact key, so a reversed key reads back
  as `Walk`. **Filed as T8-a**, not fixed here. Second: a comment clause said `added_jumps` "is 0 on the
  cache-load path" — true, but sitting in a comment about a line the cache-load path never emits, while
  every row shows `added_jumps ≈ jump_edges − 3`. Replaced with the invariant that is actually useful
  (`added_jumps` is detect-alone, so always `<= jump_edges`). Third: `grep ' cached'` also matches the
  `--allow-failures` summary `"{ok} cached, {err} failed"` (`main.rs:2597`), so the first partial-failure
  run would have injected a non-map row. Re-anchored on `ROW`.
- **2026-12-04, T8 — I claimed the table was "diffable across cache versions" when its rows were unordered.**
  The `cached` lines are emitted from `n_jobs` concurrent threads over chunks assigned `i % n_jobs`, so their
  order is nondeterministic run-to-run: two runs over identical graphs `diff` as a reshuffle. Added a sorted
  `ROW` list mirroring the existing `failures` pattern and verified **two consecutive `just mapcache` runs
  produce byte-identical output**. A claim about a tool's output is a claim about the tool; check the emitter.
- **2026-12-04, T8 — the A/B is real, and "pre-T6" is NOT "the v26 baseline". Do not conflate them.** The
  on-disk v26 caches are from **Jul 12**; T1–T5 landed **Dec 4**, and three further world-crate commits
  (`19a8bb8a3`, `dabc6a7bf`, `f078ae1e8`) sit between. They are also unreadable by v28 code (version gate at
  `mapcache.rs:343`) and no tool extracts counts from a `.qnav`. So the baseline was taken from a throwaway
  `git worktree` at **`b37956aa2`**, the direct parent of T6, built into a scratch `CARGO_TARGET_DIR`.
  Attribution is clean: `git diff --stat b37956aa2..HEAD -- crates/world/` shows the delta is **exactly
  T6 + T7** (`79cb483dc`, `491add808`, `59de08445`, `e0b0fcd65`) — T8 is logging-only and T10–T13 are
  brain-side. Spacing parity verified first (`GRID_SPACING = 24.0` in both trees, equal to the justfile
  default), and **determinism verified on both sides** by re-running before trusting any delta.
- **2026-12-04, T8 — the pre-T6 jump-edge count is unobtainable, and that is recorded rather than estimated.**
  Pre-T6 has no `jump_edge_count()` (T6 added it) and `nav_debug` never logged `added_jumps`, so the only
  zero-edit source is passes 2 and 3, which *are* logged: `jump_bridged` **56 → 63** and `rescued` **0 → 1**
  (q2dm3 only; the line fires solely when non-zero). The plan's own Measurement Requirements #3 names the A/B
  columns as `edges`, `in_largest` and movement `effective R/C` — **not** jump edges — so nothing required is
  missing. Movement R/C is T9 and stays blocked on a parked q2dm1.
- **2026-12-04, T8 — a reviewer finding that I checked and did NOT file, because it is unreachable.** neckbeard
  observed that the `jump_edges` insert sites are not canonicalised — `detect_jump_edges` inserts `(a, b)` in
  *node-index* order (`navgraph.rs:1778`) while `bridge_components_via_jump` and `rescue_stranded_spawns`
  insert `(hi, lo)` in **Z-height** order (`:1432`, `:1567`; the orientation is `if a[2] >= b[2]`), so one
  physical pair could occupy two keys and `edge_kind` — which looks `jump_yaws` up by exact key — could return
  `Walk` for a jump the bot paid for. **Both consequences are blocked by structure, and the reason is worth
  keeping:** (i) every pass pushes `adj` in *exactly the orientation it stores the key in* (`adj[a].push((b,…))`
  with `(a,b)`; `adj[hi].push((lo,…))` with `(hi,lo)`), and A\* traverses `adj`, so a path step can only ever
  present the orientation that was inserted — a misread needs a hand-reversed pair, which only a test can
  build; (ii) `bridge_components_via_jump` seeds its union-find from `self.components()` computed **after**
  detect has pushed into `adj` (`build.rs:169` detect → `:174` bridge), and skips any candidate with
  `uf.find(hi) == uf.find(lo)`, so a pair detect already linked is same-component and can never be re-added in
  the other orientation. `rescue_stranded_spawns` is guarded the same way via `rescued_comps`. **Filed nothing.**
  What survives is only a naming caveat — the keys follow two different ordering conventions — and that is now
  written into the three comments that assert it. This is the first reviewer finding this session I declined
  after checking rather than after being told, and the check cost four greps.
- **2026-12-04, T14 — the plan's snippet was insufficient, and the mutation run is what proves it.** The plan
  guards the new check with `j > commit_idx + 1`. At `j == commit_idx + 1` the *entering* edge
  `(path[j-1], path[j])` **is** the apex's own leaving edge `(path[c], path[c+1])` — so the guard suppresses
  the check in exactly the round whose commit destroys it. Removing the guard makes one condition cover the
  whole run: every scanned `j` is tested, and the not-LOS-clear `else` branch already implements "commit
  exactly `c+1`", which is what keeps both ends of a non-Walk leaving edge. **MUTATION B re-adds the guard
  and 3 of 7 tests fail**; A (remove the check) and C (`break`→`continue`) each fail 4 and 3. A pass count
  could not have shown any of this.
- **2026-12-04, T14 — I predicted the Red values wrong, and running Red first is why that cost nothing.** I told
  you the Ride fixture "collapses to `[A,B,D]`". It collapses to `[A,D]` = `[0,3]`, because A→D is 112u and
  inside the 120u `MAX_SMOOTH_HDIST` cap — the same geometry the existing `smooth_path_l_shape_open_collapses`
  already pins. The all-special-edge fixture gave `[0,2,3]`, not the path intact, so even "every edge is
  special" was unsafe today. A reviewer said "verify your collapse claim before writing it" and that one
  instruction turned two wrong predictions into measured ones.
- **2026-12-04, T14 — ladders ARE on the `EdgeKind` path; the plan's framing and my own review premise were both
  wrong.** A ladder is `EdgeKind::Ride` with `RideInfo.ladder: true` (`navgraph.rs:135-138`), and `traverse.rs`
  branches on `info.ladder` to pick the `'L'` climb. So `!matches!(.., Walk)` covers ladders — safe, but for a
  reason nobody had written down. Without the note in the code, the next reader will "fix" it by adding a
  ladder branch that can never fire. Related correction: `edge_kind` is **one `HashMap` get** (`jump_yaws`)
  plus three `HashSet` contains, not four HashSets, and it short-circuits.
- **2026-12-04, T14 — the plan's test line cites are worse than stale.** It says "the existing smoothing tests
  at `:2516,2549,2757`". Those lines land inside an unrelated swim/A\* test, inside the `diamond_graph()`
  fixture, and inside `detect_jump_edges_adds_ledge_drop` — offsets +83/+72/+219, not one insertion, so the
  triple came from a different revision. The real smoothing tests are `smooth_path_straight_run_collapses`,
  `smooth_path_l_shape_open_collapses`, `smooth_path_short_path_unchanged`. Re-derive by symbol. This is the
  citation convention earning its keep: the anchor wins over the line number.
- **2026-12-04, T14 — `smooth_path`'s doc comment described a trace the code does not perform.** It claimed a
  "zero-size (point) trace" while the call passes `SMOOTH_MINS`/`SMOOTH_MAXS` = ±16/±24 under
  `MASK_PLAYERSOLID` — a hull, and the inline comment at the constant says so. A point trace clears an inside
  corner the bot's body cannot, which is exactly the wall-bumping the hull sizes exist to prevent. Corrected
  while adding the T14 contract, because leaving a contradiction next to new text is worse than either.
- **2026-12-04, T14 — T8's commit shipped two statements I had already disproved, and I fixed them here.**
  `86742ec0c`'s comment said one jump pair "can therefore occupy two keys" and "(Filed separately.)". I had
  since verified neither: every pass pushes `adj` in the orientation it stores the key in, and the bridge pass
  seeds its union-find from `components()` computed *after* detect ran, so a detect pair is never re-added
  reversed — and I filed nothing. Both comments now state the guards and say plainly that **neither is pinned
  by a test**. That gap is **T8-a**, filed as a regression guard rather than a bug.
- **2026-12-04, T14 — the risk to T9's band is structurally nil, and it is worth writing down before the run.**
  `smooth_path` has exactly one production caller (`nav.rs:853`) and `smooth_with_cm` commits the result only
  when `smoothed.len() < current_path.len()` (`nav.rs:854`). T14 can only make `smoothed` longer or equal, so
  on a path with a special edge the assignment is skipped and the bot follows the raw A\* path — the worst case
  is "revert to the unsmoothed path", which A\* already certified reachable. **T9 on q2dm1 should therefore
  show ~zero delta; if the band moves there, the fix is wrong, not "legitimately longer".** That is the
  discriminator to use before bisecting anything.
  **[CORRECTED 2026-12-04 after T9 — see the Deviations entry "T9 — the discriminator was wrong in its
  logic, not merely under-powered". "Certified reachable" is not "certified fast". Reverting to the
  unsmoothed path is a *speed* risk, so both "structurally nil" and "not legitimately longer" above are
  wrong: T14 has a legitimate mechanism to lower the band. The code property itself survives — it was the
  inference from it that failed.]**
- **2026-12-04, T14 — T13's Progress row pointed at an Evidence row that does not exist.** Fixed to "see
  Deviations". The Evidence table only carries rows for tasks the plan gives a prediction (T1–T9, T17,
  T25/T26); deterministic code tasks record their Red/Green/mutation evidence in the Progress row and here.
  Worth knowing before adding rows, or the table's shape looks arbitrary.
- **2026-12-04, T9 — the discriminator was wrong in its *logic*, not merely under-powered.** The addendum
  (`ee3d8c39a`, committed before any run) said: if `effective R/C` moves on q2dm1, T14 is wrong — "not
  'legitimately longer'". Two faults. **(a) Its premise was factually wrong:** "q2dm1 has essentially no
  trains or teleporters, so the new guard should almost never fire" — T8 measured **3424 jump edges** on
  q2dm1, and T14's check covers `Jump` as well as Swim/Ride/Teleport, so the guard fires there constantly.
  **(b) Its inference was wrong, and this is the part worth keeping:** the T14 entry argued the worst case is
  "revert to the unsmoothed path, which A\* already certified **reachable**". Reachable ≠ fast. T14 makes
  `smooth_path`'s forward scan `break` earlier when a candidate's *entering* edge is non-`Walk`, so
  `furthest` lands nearer, so there are **more, shorter commits** and `smoothed.len()` can only grow or
  hold; a larger `smoothed` makes the strictly-shorter gate at `nav.rs:854` fire **less** often, so the bot
  follows the **raw A\* path** more often — tracking every waypoint instead of cutting corners. That is a
  *legitimate* mechanism for a lower band, and it is the intended price of not destroying special edges. The
  addendum pre-dismissed the exact outcome the code property predicts. **Lesson: a code property bounds what
  a change can do to a data structure; it does not bound what it does to a wall-clock outcome.** "T14 cannot
  lengthen the committed path in node count" is true and unit-testable. "T14 cannot lower the band" does not
  follow from it, and routing a unit-testable invariant through a 24-bot live instrument was the actual
  mistake — not the instrument's noise.
- **2026-12-04, T9 — RETRACTED: "the world fixes widened movement variance."** I claimed September's sd 0.82
  against today's 4.22 showed T6/T7 made movement variable. The premise is **impossible**: `effective R/C` is
  a count of 24 binary outcomes, whose irreducible sampling sd is √(24·p·(1−p)) ≈ **2.44** at p=0.55 (2.40 at
  p=0.60 — the floor is flat across the plausible range). The on-disk baseline's sd is **0.98, i.e. 40% of
  the floor**; six or seven independent batches cannot reliably produce that. AGENTS.md timestamps four of
  them at 14:07–15:43 UTC, and the artifacts put **all seven usable batches inside 14:07Z–17:55Z — one
  3 h 48 m afternoon window**. So 0.98 is a **within-window spread**, not a population sd, and comparing it
  to today's across-window spread is apples-to-oranges. Against the correct floor HEAD's variance ratio is
  3.00 at n=5 — not significant at p<0.10. The claim is withdrawn. The band is **not** being retired.
- **2026-12-04, T9 — the single-batch "<13/24 → investigate" gate is unsound at the observed σ, proposed
  not changed.** With HEAD's own σ=4.22 and the baseline mean 13.57, **P(a single batch < 13) ≈ 45%** on a
  process sitting exactly *at* the baseline; three of five HEAD batches tripped it. No single-batch threshold
  holds a false-fire rate under ~5% without a mean ≥ 19.9. Separately, the 24-bot batch is **structurally
  incapable** of resolving the effect anyone would want to measure: the binomial floor is ~2.4 points, and
  resolving a 1.7-point arm gap needs ~77 batches/arm (~2 h of batch time). Buying more power cannot work.
  The leverage is dropping σ, not raising n — a continuous per-run statistic (time-to-reach, distance-at-cap)
  carries far more information per run than a right-censored count. **AGENTS.md § Movement Testing is a root
  file and the band did not demonstrably move, so this is recorded as a proposal for the human, not made.**
  Two cheaper determinate instruments exist and should be preferred for graph/brain changes: a **T14
  guard-fire census** over q2dm1 (zero fires ⇒ T14 cannot affect the q2dm1 band by construction), and a
  **`planned_cost()` smoothed-vs-raw diff on a pinned graph** (`nav.rs:826`, already consumed at
  `race.rs:106`). Both are offline, sub-second, and free of the 30 s cap. Note `crates/tools/src/bin/
  acceptance.rs` already exists for exactly this class of problem — built after the Plan 30 incident where a
  control group's K/D swung 1.00 → 0.86 → 2.60 on identical code — and `context/pitfalls.md` already carries
  the lesson ("we nearly reverted a principled change based on one run"). **It should have been read before
  the runs, not after.**
- **2026-12-04, T9 — three proxy reads in one analysis; the field itself is the assertion.** Reconstructing
  the baseline from `logs/spawn-to-spawn/` produced three wrong claims in a row, all from reading a *proxy*
  instead of the data: (1) clustering batches at a 180 s gap **merged adjacent 24-bot batches** into n=26
  and n=38, producing a false "the band's denominator isn't 24"; (2) matching the verdict tag
  `verdict=(\w+)` read the **pre-verdict archives** as "100% deferred / void", when those batches carry real
  runs — only `reached=` is reliable across both schema generations, exactly as AGENTS.md warns; (3) a
  quote-requiring `distance="(\d+)"` regex matched **nothing** on September's bare `distance=3553` lines, so
  every batch read as zero-distance VOID. All three were caught only by printing the underlying lines. This
  is the same family as this session's earlier partial-read errors: **before a number goes into a record,
  print the raw line it came from.** A 0-match or None-result parse is not a finding.
- **2026-12-04, T15 — the plan's "Before" snippet was stale, and the bug was narrower than it implied.**
  The snippet showed only `plan_path`'s `bl.is_empty()` branch, omitting the no-overlay early return at
  `:217-221` which *already* passed `edge_blacklist` correctly. So F16 was not "the blacklist is dropped
  everywhere" but "it is honoured in the one arm that rarely runs" — and since `main.rs:1815` installs an
  overlay at 10 Hz, that arm is the rare one. The plan's *instruction* was still right; only the snippet
  lied by omission. Corrected in the plan with a dated note. RULES.md's honesty rule applies to plan
  snippets, not just commit messages, and a stale one is worse than none because it frames the bug.
- **2026-12-04, T15 — DEVIATION: the cap is LRU, not the FIFO the plan asked for.** Plan step 3 said "a
  FIFO cap like `LEDGE_BLACKLIST_MAX`". Both reviewers argued independently that FIFO evicts the wrong end,
  and hoodie's version of the argument is the one to keep: **the geometry that dropped you does not expire
  — an old fall is not a stale fall, it is just an old fall.** What should expire is an edge the bot has
  stopped falling off, because it has demonstrably found another way. So `blacklist_edge()` does
  `retain(|k| *k != key)` then `push_back`, making a repeat fall refresh the entry. `EDGE_BLACKLIST_MAX = 64`
  is its own const rather than a reuse of `LEDGE_BLACKLIST_MAX`: `GIVEUP_BLACKLIST_MAX`(32) and
  `LEDGE_BLACKLIST_MAX`(64) are already separate per-policy consts, and coupling two policies that will
  diverge is how they end up wrong together. Mutation F (LRU downgraded to FIFO) now fails the bounded test,
  so the deviation is pinned rather than merely asserted.
- **2026-12-04, T15 — two regressions caught by review BEFORE any code was written.** Both were in my own
  design, and both would have shipped. **(1)** My "collapse `plan_path` to ONE call" would have put the
  no-overlay arm behind the degeneracy guard — today it returns at `:217-221` *before* the guard — so every
  no-overlay query would run a **second, identical A\*** (the "desperate re-query with W_d=0" re-query is the
  same query when the overlay is already empty) and log `"risk-weighted path degenerate"` for a path with no
  overlay to blame. Keeping the early return resolves it without needing a guard condition at all.
  **(2)** `HashSet::insert` is idempotent and `VecDeque::push_back` is not. The edge list had no dedup guard
  *only because* the HashSet made it moot; porting to `VecDeque` without adding one would let repeated falls
  on a single edge consume up to 64 slots with duplicates and evict **distinct** dangerous edges — a new bug
  introduced by the bound meant to prevent leaks. `retain` is the guard.
- **2026-12-04, T15 — mutation I found a coverage gap that no amount of reading would have.** With
  `node_bl` ignored in `path_weighted_excluding_edges`'s `add_node` closure, the whole suite still passed
  (world 69/0, brain 377/0). Every test I had written passed an **empty** `node_bl`, yet `plan_path` passes
  a non-empty one from both the overlay arm and the degeneracy fallback. Two tests added; I now fails both,
  in *opposite* directions (`[0,1,2]` vs `[0,3,2]` and back), which is what shows the node and edge penalties
  bind independently rather than one masking the other. Related: mutation C (dedup guard removed) also
  slipped my **first** version of the bounded test, because refreshing the *front* edge is indistinguishable
  from "appended a duplicate and the cap popped the front" — the duplicate lands at the back while the
  oldest, the same edge, leaves at the front. The test now refreshes a **middle** edge. Two vacuous
  assertions, both found by mutation and neither by reading the test.
- **2026-12-04, T15 — the plan's step 1 was split into its own commit, and the reason is a measurement
  argument, not a style one.** Routing `path_excluding_edges` through `path_inner` is the only part of T15
  that changes routing on a *currently-working* path, and `vpen` distorts worst in exactly the F16 case: a
  fell-off-ledge reroute is characteristically downhill, and `vpen` penalises nodes below the goal at 3×.
  So `a32678e87` is the pure fix with the no-overlay arm bit-for-bit unchanged, and `7dcbe77a3` is the
  isolated heuristic change. My own "risk: standard" pre-screen was refuted on exactly this point.
  **Measuring the second commit through the movement band would have been the wrong instrument** — T9 put
  HEAD at −0.97 ± 1.89 SE against baseline, so a ±1.89 SE band cannot resolve a heuristic tie-breaker.
  Compare node sequences and `path_len` directly instead.
- **2026-12-04, T15 — the discontinuity was real, unprompted, and worth more than the bug it came from.**
  `path_excluding_edges` hand-rolled its own A\* loop whose heuristic was plain Euclidean, while its own
  empty-blacklist early return went through `path()`, which has the z-penalty. So adding the *first*
  blacklisted item flipped the heuristic under the search: empty and populated cases were routed by two
  different functions. `an_empty_and_a_populated_blacklist_must_agree_on_the_route` was RED at `[0,2,3]` vs
  `[0,1,3]` and is GREEN after. The fixture needs a **decoy node** to make the blacklist non-empty without
  changing the route, otherwise a reroute and a heuristic change are indistinguishable. Mutation D (delete
  `vpen`) now fails it, so the z-penalty — which had **no test anywhere in the workspace** — is finally pinned.
- **2026-12-04, T16 — DEVIATION: two of five call sites HELD, so the plan's Verify grep does NOT go to zero.**
  The plan asked to pass `cm` at all five `nav.update(pos, None)` sites and verify "grep prints nothing."
  I fixed the three that traverse (`main:471`, `q3:287`, `xon:228`) and **held** the q3 BattleFight /
  BattleRetreat "keep nav warm" sites with comments. Reason (neckbeard, verified not assumed): those two
  are not traversing — the BattleFight comment says "keep nav warm … for an instant chase if LOS drops."
  An orbit timeout while strafing an enemy inside ORBIT_RADIUS (48u) for ORBIT_FRAMES (2.5s) is a **normal
  combat state**, not a stuck signal; enabling the wall check there blacklists nodes on false positives
  and churns the blacklist mid-fight. The LOS-drop case they exist for is already covered: LOS drops →
  FSM → BattleChase → `other =>` (`:985`) → `locomote(nav, cm, …)` (`:1004`), the fixed `:287` site. So
  holding loses nothing. hoodie said "all five" on consistency grounds; neckbeard's correctness mechanism
  wins. **The grep now prints two lines (`q3/mod.rs:978`, `:986`), each commented.** This is the deviation
  to weigh first — it is why the plan's acceptance criterion was not met as written.
- **2026-12-04, T16 — the stranding risk neckbeard raised (HIGH-1) was REFUTED by reading, not argument.**
  Concern: the flat-wall branch blacklists the waypoint **node**; if that node is the **goal**, A* could
  fail → empty path → replan every tick → the bot "stops and stares." Read `path_inner`: it returns on
  `cur == goal` **before** computing `add_node(cur)`, and the blacklist is passed only as that closure —
  so a blacklisted goal node is never penalised, `plan_path` still succeeds, and the stranding chain
  cannot fire. That also means neckbeard's "blacklist the edge not the node" refinement is unnecessary
  for safety here (filed separately as a nice-to-have, not a fix).
- **2026-12-04, T16 — the half_space geometry was a trap, and the first test draft was silently wrong.**
  For an axis-aligned plane the trace's fast path (`recursive_hull_check`) keys on `p[axis] - plane.dist`
  and **ignores the normal's sign** (the normal only affects `clip_box_to_brush`'s extent push-out). So
  `half_space([-1,0,0], -35)` makes solid = `x < -35`, NOT `x > 35` — my first draft put both bot and
  node on the EMPTY side, the fast path routed the whole sweep to the empty leaf, and the trace was
  silently unblocked (the wall branch never fired; the test failed its abandon assertion). The correct
  shape: the fast path reaches the SOLID leaf only when the **node** is on the solid side
  (`node.x < dist−16`) and the **bot** on the empty side (`bot.x > dist+16`), forcing `bot.x > node.x`
  (the bot traces in −x) with a gap in (32,48) — WP_REACH_HORIZ floors it, ORBIT_RADIUS caps it. Final
  geometry: bot x=90, node x=50, `half_space([1,0,0], 70)` → enterfrac ≈ 0.1. Both reviewers warned the
  fixture was a trap; one of them was right about the mechanism, and the plan's own `wall_at_x50_model`
  suggestion carries the same trap.
- **2026-12-04, T16 — mutation M2 (delete the `!startsolid` guard) is unkillable with half_space, and
  that is a fact about the fixture, not a gap to paper over.** `clip_box_to_brush` **returns without
  setting fraction** when `!startout` (start inside solid), so a startsolid trace keeps `fraction = 1.0`
  and `!startsolid && fraction < 0.9` is **equivalent** to `fraction < 0.9` for any single-brush model —
  deleting the guard changes nothing observable. The guard is purely defensive for real multi-brush BSPs
  (startsolid on brush A + clip on brush B can yield startsolid ∧ fraction<0.9). Testing it needs a BSP
  fixture, so it is filed as a follow-up with the embedded-bot replan (neckbeard MED-4: an embedded bot
  force-advances forever; a separate concern). M3 (threshold `<0.05`) and M5 (always-fire) ARE caught by
  the positive / negative tests respectively.
- **2026-12-04, T16 — the plan's line refs were stale again, and the call-site wiring stays untested (M1).**
  Plan said `main.rs:461` (actually 471) and the flat-wall check at `nav.rs:642-668` (actually ~746 after
  T15); the anchor wins over the number. Also: the steer tests drive `NavigationDriver` directly, so
  reverting any of the three fixed call sites to `None` (mutation M1) is caught by **nothing** — the plan's
  "compile-level check that no `update(pos, None)` remains" was the right idea, but a grep is a one-time
  manual check, not a regression guard. The behavioural version (`StubNav.saw_cm` asserted in a `cm: Some`
  brain test) is filed as a follow-up; no q3/xon/main test passes `cm: Some` today, so it needs new
  scaffolding and was out of T16's scope.
- **2026-12-04, T17 — the band and the smoke are different brains, so the Evidence cell is split on
  purpose.** Band = `runtester` (24 bots, `spawn-to-spawn`); smoke = `main` (8 bots, `run`). T16's
  wall-replan fires only in `main` — `runtester` already passed `Some(cm)` before T16
  (`runtester.rs:86`). A single "T17: 16/24, T16 works" line would invite the conflation that the 12
  replans explain the band number, which is impossible. Two labelled findings, two denominators.
- **2026-12-04, T17 — the `Some(false)` = "genuinely clear" comment I wrote in T16 was WRONG, and
  hoodie caught it before it propagated to the tracker.** `wall_blocked = !t.startsolid && t.fraction
  < 0.9`, so `Some(false)` also covers **startsolid** (a bot embedded in geometry), not just "clear".
  Fixed the `nav.rs:763` comment in this commit (comment-only — exempt from review). The code fix (a
  third state separating clear from embedded, so the field is unambiguous) is filed as **T16-e**. This
  is the same family as the T9 lesson: a comment / verify-line that reads as a guarantee it does not
  carry is a false green waiting to be trusted.
- **2026-12-04, T17 — combat-strafe confound: some of the 12 wall-replans may be combat timeouts, not
  nav-route fixes (neckbeard MED).** `main.rs:471` updates nav **every tick including while
  chasing/strafing** — unlike the two `q3` keep-warm sites T16 deliberately held at `None` precisely
  because "an orbit timeout during strafing is a normal combat state" (`nav.rs:577-583`). With 2143
  shots fired, a fraction of the 12 are almost certainly combat-strafe timeouts, and each now sets
  `goal_abandoned` → `clear_target()` + Roam (`main.rs:477-480`). The branch firing is still genuine
  T16 behaviour, but "12 wall replans" ≠ "12 nav-route improvements", and dropping a chase because a
  wall blocked a waypoint is a behaviour change. Filed as **T16-f**, a T18–T26 candidate.
- **2026-12-04, T17 — "0 ERROR / 0 fleet shutdown" is brain-scoped, and the shutdown path was not
  exercised.** `RUST_LOG=brain=debug` (no bare level) admits only `brain::*`; a `client`/`world`/
  `q2proto` ERROR would have been invisible (0 non-brain lines in the smoke log). Panics are on stderr
  and level-independent, so "0 panics" IS valid. The external `timeout -s INT 300` means the
  graceful-shutdown path was triggered from outside and its teardown logging is absent — the log's
  missing shutdown line is **expected**, not evidence of a clean stop. Recorded as a scope limit, not a
  clean bill of health. Future smokes: `RUST_LOG=info,brain=debug`.
- **2026-12-04, T17 — the "T15 fires only on fell-off-ledge reroutes" prediction is UNFALSIFIABLE in
  this run.** The band ran with no `RUST_LOG`, so 0 debug lines; fell-off-ledge / false-bridge /
  blacklist all read 0 because none were logged, not because none happened. A 0-match parse is not a
  finding (T9's Deviations lesson, verbatim). The prediction survives as an **assumption**, not a
  measurement — if T15's band effect matters, it needs a re-run with `brain=debug`.
- **2026-12-04, T18 — the plan scoped this as a 3-edit file-local fix; it is a 4-edit fix across two
  crates, and hoodie caught the 4th as BLOCKING.** The plan named only `perception.rs`. But
  `observed.rs:529-534`'s test fixture `enemy_skin_configstrings` had the *same* invented format
  (`format!("name\\{name}\\skin\\male/grunt")`), and once `player_name` switched to split-at-first-
  backslash that fixture parses to the literal `"name"`. Consequence, confirmed empirically (not just
  argued): `presence_seeds_player_node_then_obituary_attributes` FAILED at `observed.rs:461`, and
  `obituary_ignores_stale_player` — which asserts `danger == 0` — passed **for the wrong reason**, a
  silent tautology a real staleness regression would not trip. The plan's own Verify line
  (`cargo test -p brain player_name`, plan `:1211`) would have shipped it: that substring does not
  match the observed tests. **Verified with `cargo test -p brain` (full), not the substring.** The
  fixture is now `format!("{name}\\male/grunt")`.
- **2026-12-04, T18 — the empty-slot case is a SET `""`, the sharp case is `"\male/grunt"`, and the
  test is split by failure mode.** The disconnect path writes `""` (`client.c:2039`), so the empty
  case is `cs.set(idx, "")` (exercises `get → Some("") → .filter → None`), not an unset slot (which
  exercises the rarer `slots.get() → None`). Added `"\male/grunt"` → `None`: the one case that catches
  a filter-BEFORE-first impl (`split('\\').filter(|s| !s.is_empty()).next()`), which would return
  `Some("male/grunt")` — attributing a skin as a player name. Added `"name\\male/grunt"` → `Some("name")`
  and `"skin\\female/cyborg"` → `Some("skin")`: the cases where the old key-matcher returned the *skin*
  (or `None`). Split `player_name_from_skin_infostring` into
  `player_name_parses_name_before_first_backslash` (parse cases) +
  `player_name_rejects_out_of_range_entity_numbers` (index guard) — different failure modes, both
  still matching the `player_name` filter. Named after the invariant, not the storage, so a grep for
  the bug finds it.
- **2026-12-04, T18 — `player_name` going live is the real event; the fix unblocks dead code.** Before
  T18, `player_name` returned `None` for every real server slot (the infostring parser never found a
  `name` key in `name\skin`), so `HeatmapObserver`'s `known_names` stayed empty and
  `on_print`'s obituary attribution early-returned at `observed.rs:288` **always** — the path had
  never run against a real server. Two things follow, both deferred to keep one-logical-change-per-
  commit: (i) `observed.rs:268`'s `known_names.iter().any(...)` is an O(enemies × known) scan per
  tick that was dead until now — the O(1) `player_nodes.contains_key(&name)` guard is equivalent; `known_names` stays a `Vec` for observation order, but the tiebreak
  rationale is conservatism, not necessity — hoodie could not construct a *reachable* same-offset tie
  under word-boundary matching (a strict prefix fails `after_ok`; otherwise the longer name cannot
  match there), so a hash-backed cache is not ruled out on correctness. Filed for T19/T20 (target the
  per-enemy allocs, not just the scan).
  (ii) T19 (obituaries) and T20 (heatmap) now build on code that is reachable from the wire for the
  first time — `distilled.md`'s PVS-honesty bullet says so. The `Some("")`-vs-`None` distinction is
  cache hygiene, not attribution safety: `parse_obituary`/`find_name` already skip empty names.
- **2026-12-04, T19 — the plan's UTF-8 example does not panic; the real inputs do.** The plan's Tests
  line said `find_name("éé x", "é")` "panics today". Empirically false (throwaway rustc probe):
  `"éé x"`'s first match is ACCEPTED at a word boundary (start=0, `after_ok` sees `0xC3`, not a
  name char) → `Some(0)`, no panic. The inputs that actually panicked (verified; message "start byte
  index 2 is not a char boundary; it is inside 'é'"): `"né x"`/`"é"` and `"né é x"`/`"é"` — there the
  first match is REJECTED after an ASCII name-char, then `from = start + 1` lands mid-`é`. Tests use
  the real inputs; the plan's Tests/Verify/Commit lines are revised in the plan.
- **2026-12-04, T19 — ripple: 9 files, not the plan's 3.** `drain_prints` has a THIRD caller the plan
  never mentioned — `scenario.rs:653` (kick-reason extraction) — plus `q2proto/{ops,lib}.rs` (the
  PRINT_* constants + re-export), `client/src/lib.rs` (PrintMsg), `client/src/parse.rs` (value-pin
  test), `brain/src/lib.rs` (is_death_print re-export), and 4 pre-existing test call sites. The
  kick-reason log stays a clean `Option<String>` via `.pop().map(|p| p.text)` (neckbeard: `.pop()`
  says what `.into_iter().next_back()` means).
- **2026-12-04, T19 — TWO commits, not the plan's one** (both reviewers, T15 precedent): bug fixes
  (`87c212aeb`) land first so the next observation session measures fixed attribution; the level gate
  (`8fdc1c2dd`) is the commit that can move the movement baseline (fewer prints attributed ⇒ fewer
  danger bumps ⇒ different routing), so a band shift bisects to the gate, not the panic fix. Plus
  review polish (`95b8193ad`).
- **2026-12-04, T19 — PRINT_* home: q2proto/ops.rs over client::parse.** Reviewer split: neckbeard
  (AGENTS.md puts wire constants in q2proto; ops.rs holds PROTOCOL_VERSION/CM_*) vs hoodie (next to
  `SvcEvent::Print`, where the level is decoded). Sided q2proto — and neckbeard's final verify added
  the deciding fact: a SECOND, colliding PRINT family exists (PRINT_ALL/PRINT_DEVELOPER at
  `common.h:746-747` + `shared.h:203-204`, PRINT_ALERT at `shared.h:205`) with overlapping values;
  the ops.rs module note ("live in
  `shared.h`, not `common.h`") + the `print_levels_match_shared_h` value-pin test preempt the
  confusion. Hoodie's preference recorded here. `PRINT_LOW`/`PRINT_CHAT` are re-exported but unused
  in-tree — correct for a wire-constants module (`pub const` draws no dead-code warning).
- **2026-12-04, T19 — `on_print` stays positional `(level, text, our_name, frame)`** with the
  `PrintMsg { level, text }` struct as the BUFFER (hoodie's Q5 struct reconciled with hoodie's own
  positional test example). Neckbeard's note on the failure mode: transposing `text`/`our_name` is
  SILENT — the victim resolves to *self* and the early return looks like correct behavior — so the
  doc warning at the signature is the only guard; both runtime call sites verified right.
- **2026-12-04, T19 — `classify_env_death` deliberately NOT level-gated** (neckbeard's MED, his
  documented option). Comment at the main.rs loop: exact-match vanilla strings + closed table, and
  `env_suicides` feeds stats/report lines only (verified: stats.rs + supervisor.rs, no routing).
  Vanilla chat residual CHECKED, not assumed: say broadcasts are `"<netname>: <text>\n"`
  (`g_cmds.c:1216` format, `:1244` appends `"\n"`, `:1248` PRINT_CHAT broadcast). The load-bearing
  fact is that the leftover `": "` contaminates the remainder for EVERY netname — the classifier's
  table is six BARE strings, so a remainder carrying `": "` cannot equal one. (neckbeard's
  correction: the first wording said the space-strip "always fails on `\": \"`", which is not
  universal — a netname ending in a space changes WHICH strip fires; the contamination invariant
  holds regardless.) The residual is also NARROWER than "a mod's say format": `classify_env_death`
  is called with OUR OWN name, so only a line prefixing our netname is even a candidate — a mod
  would have to drop the colon AND start with our netname AND leave a remainder exactly matching a
  table string (unverified; stats-only, no routing).
- **2026-12-04, T19 — review polish (`95b8193ad`): the gate's debug! was the volume problem.** Both
  reviewers independently worried about debug volume; neckbeard's final analysis inverted the draft's
  — the no-victim path is LOW volume (self/unobserved/stale return silently AFTER parse), while the
  GATE fired on every non-MEDIUM print, and vanilla PRINT_HIGH is not rare (join/leave, limits, ~30
  `gi.cprintf(ent, PRINT_HIGH, …)` sites in g_cmds.c, ×24 bots) — on top of duplicating main.rs's
  per-print `svc_print` debug! text. The gate is now SILENT; the level rides main.rs's line instead.
  The no-victim debug! gained `known = ?names` (splits "we know nobody" — the common PVS case — from
  "nothing prefixed" — the rare F10 case; they logged identically). Deferred as scope creep (both
  reviewers agree): a reason-enum out of `parse_obituary`, and per-level print counters on the
  snapshot.
- **2026-12-04, T20 — TWO commits, not one; and commit 1 could not carry the stored event.**
  Hoodie's Q6 split (classifier behaviour-neutral / F22 fix), for his dead_code reason: an unwired
  private fn is a warning → gate-red. Commit 1 also could not carry the stored `health_ev` variable:
  with block 2 untouched its initializer has no reader and `clippy::unused_assignment` fires (observed
  live — the first gate run failed on it). Commit 1 calls `health_event(...)` INLINE in block 1's
  match; commit 2 adds the declaration + assignment + block 2's read, and clippy goes silent on the
  initializer (verified: `clippy --all-targets -D warnings` exit 0). Hoodie's stored-event shape
  survived — one commit later.
- **2026-12-04, T20 — hoodie's test-example arithmetic error, caught before it hit the record.**
  `(Some(32767), -32768) → Damaged(65535)` misclassifies: `cur <= 0` is checked FIRST → Died. The
  test asserts Died; the widest reachable real Damaged payload is `(Some(32767), 1) → Damaged(32766)`.
  Wire health is i16 (`[i16; MAX_STATS]`, playerstate.rs:70), so `saturating_sub` is defensive only —
  the fn is total regardless.
- **2026-12-04, T20 — the Died-arm log is the exception to "block 1 owns health logging".** Neckbeard's
  MED: block 1's damage branch is gated `current_health > 0`, so on the death tick block 1 logs
  NOTHING — block 2's "being hit" is the only damage-magnitude line. The Died arm keeps it (fields
  from `health_before_tick`); the Damaged arm drops it (block 1's same-frame log is a byte-identical
  duplicate — identity chain verified: same `frame_opt` → `from_frame_cached` → `self_state`; the only
  mutation between is `&mut motion`, which feeds entity velocities, not self_state; and block 1 runs
  pre-Active too — a strict superset). Healed: block 1's EVT pickup owns it; block 2 silent (a second
  line under different field namings is schema noise, hoodie Q3).
- **2026-12-04, T20 — neckbeard's verify round found a behaviour delta neither draft review covered:
  the level-change Died arm.** The reset block runs BETWEEN block 1 and block 2 and sets
  `last_health = None`; old block 2 saw `None` and skipped death handling, but the stored event was
  classified BEFORE the reset — so a frame carrying a changed servercount AND health ≤ 0 ran the full
  Died side effects on a life the reset had already booked (second `record_death`/`on_death`/`life.end`
  — telemetry-only; `heatmap_obs`/`nav_driver` are `None` by then). Fixed in `7f4fd528e`: the reset
  clears `health_ev` too. Plus two LOWs in the same commit: saturating damage in the Died log (the one
  plain subtraction in the feature), and block 1's comment overclaiming "block 2 owns the death tick"
  (only when Active && !intermission — the filed F22 residual). The always-true `if let Some(prev)`
  guard in the Died arm stays as harmless defence (neckbeard: don't read it as a live branch).
- **2026-12-04, T20 — band re-run: effective 14/24, 0 deferred.** Hoodie's requirement (damage-blind
  + more-frequent bumps shift `cost_overlay` inputs). Parked (timelimit 0, rotation off, verified) →
  `spawn-to-spawn --count 24 --map q2dm1` → exit 2 (expected) → restored + verified two ways
  (rotation on, timelimit 900, q2dm1, 0 players). 0 contamination/LOW POWER/panics. Vs T17's 16/24:
  −2, within noise (σ=4.22); vs T9 baseline mean 13.57: +0.43. AGENTS gate: ≥13 → no investigation;
  <16 → no improvement claimed (n=1, same evidence weight as T17). The band risk did NOT materialize
  as a regression; if a future run drops, damage-scaled bumps (T20-c) is the first suspect. Gate
  counts (790/0 ×3, `3 passed`) are MY measurements — both reviewers verified from the tree without
  shell access (hoodie's recording condition).
- **2026-12-04, T20 — THREE copies of one predicate existed; T20 leaves one live classifier + one dead
  (filed).** Hoodie's find: `Worldview::detect_damage` + `prev_health` (perception.rs:131/467/473-516)
  — a full damage/heal/death classifier with the identical log strings (including the hardcoded
  `error!(health = 0, ...)` main.rs inherited), ZERO callers workspace-wide (grep-verified), `pub` in
  a lib so the zero-warning gate never flags it. Almost certainly the copy-paste origin of both
  main.rs blocks. Retirement filed as T20-a; after T20, "being hit" has exactly one live producer per
  tick class (block 1) + the Died-arm exception.
- **2026-12-04, T21 — reviewers conflicted on the test design; the disk broke the tie.** Hoodie: a
  stationary give-up test was clean ("nothing else interferes"). Neckbeard (MED): q3's stall
  detector fires `on_stall` every ~4 s for a stationary bot (`HARD_REPATH_SECS` 3.5, 16 u/s
  deadband — recover.rs; q3/mod.rs:336-347), so the drafted test would exercise the STALL hole,
  and post-fix repeated stalls could mark BOTH pads → fallback ≠ the asserted goal. Verified on
  disk; the give-up test walks the view at 2 u/tick (20 u/s > deadband) to x=380 over 190 ticks —
  past the 20 s timeout, never arriving, never inside the 512 pad's 128 u trust range. `BoxedIn`
  cannot fire in the fixture (needs `!has_nav_target && cm.is_some()`; the fixture has a nav
  target and `cm: None`). Hoodie's arrival-guard test adopted (pins the merged block's arrived
  arm — passes before AND after); neckbeard's exhaustion assertion folded into the stall test as
  phase 2 (both recent → `patrol_pad` None → q3 roam fallback `Waypoint(4)`, the shape the
  patrol-off test pins). RED captured before the fix: both F27 tests failed `left:
  Position(512)`.
- **2026-12-04, T21 — the `on_map_change` guard was a PRECONDITION of the fix, not scope creep.**
  Neckbeard (HIGH): `on_map_change` cleared decisions but not `patrol_target`/`visited`; today a
  stale target was benign because `on_stall` cleared without marking — this task makes the mark
  real, so a stall after a map change would mark an OLD-map item index against the new map's item
  table. main.rs fires `on_map_change` (:1587) right before `set_map` (:1599), but `set_map` sits
  inside `if let Some(map_nav)` — a nav-build failure skips it — so the guard belongs in
  `on_map_change` itself (target cleared + `visited.clear()`).
- **2026-12-04, T21 — fixture constraints found while writing, in neither review.** ItemMemory
  marks an unobserved pad TAKEN inside its 128 u trust range, and `roam_view` pushes the rocket
  pad's (stocked) entity only once x>0. T-a's walk therefore caps at x=380 — 4 u short of the
  grenade pad's trust range; T-c starts at x=300 (outside trust at pick time, first pick = the
  grenade pad on flood cost 256 < 512) and its walk crosses trust at x=384 — the held target
  ignores that (patrol checks only arrived/gave_up) and the post-arrival repick excludes the pad
  twice over (visited + taken).
- **2026-12-04, T21 — no tracing, deliberately.** Hoodie (Q5): `jev/` is log-free by convention
  (zero tracing calls in the directory); the journal records asks, and the mark is observable
  through pad selection — which the tests assert. Non-addition recorded here so it isn't
  "missing" later.
- **2026-12-04, T21 — residual cost of "as done as reached" (neckbeard Q1), accepted.** On a real
  map a legitimate >20 s trip to a pad now costs it a 30 s slot elsewhere (`PATROL_COOLDOWN_S`).
  The alternative is infinite retry of one pad — strictly worse. `visited: Vec<(usize, f32)>`
  carries no reason; a shorter give-up cooldown tier is a Plan-76-shaped change (a second clock).
  Noted in pitfalls.md.
- **2026-12-04, T22 — the plan's field list and owner list were both short; reviews caught both.**
  The plan named 4 reset fields (`ride_boarded`, `active_ride`, `exit_ticks`, air clock) and 4
  brains. Reality: `TraversalExecutor` has **7** fields — `reset()` is `*self = Self::default()`,
  so the lift de-conflict phase/timer and the EVT flag clear too (intended: a hand-written reset
  rots the first time a field is added). And **zb2 is the fifth owner** (`traverse.rs` is at
  :294/:321/:511/:659 there) — my first audit said "zb2 owns none" because a `head -8`-truncated
  grep hid the hits; **the plan's file list was right, my memory was wrong. Audit owners by
  grepping the type, uncropped.** sentry is the only clean brain (0 hits). The plan also named
  **two** XY-only `arrived` sites (`policy.rs:446`, `:500`); there are **three** —
  `track_obj_window`'s journalled `ObjectiveOutcome.arrived` (:321-326) feeds the objective
  journal and would have kept lying about vertical pads after the other two were fixed. One
  predicate (`within_arrive_radius`), three callers. `ARRIVE_Z_TOL=64` is a **separate** constant
  from `ARRIVE_RADIUS` on purpose — a 3-D length check would also tighten horizontal arrival
  (64 u out + 10 u up would stop counting). Name collision to remember: `steer.rs` has its own
  `ARRIVE_RADIUS = 80.0` (nav throttle) — unrelated constant, same name.
- **2026-12-04, T22 — `set_map` resets item memory in main/xon; the residual gap stays.**
  `set_map` runs inside `if let Some(map_nav)` in main.rs — a nav-build failure skips it, so
  old-map taken marks survive that path. Moving the reset to `on_death` was considered and
  **rejected**: it would re-route bots toward pads seen empty seconds earlier (marks are keyed
  by item index, and the new map's items at those indices are unseen until observed). The gap
  is one nav-build failure per rotation, self-heals on the next successful `set_map`; recorded
  here, not fixed. Both hooks carry "belt-and-braces — do not delete either" comments.
- **2026-12-04, T22 — combat/FSM state is deliberately NOT reset in `set_map`.** The
  level-change path always fires `on_death` (main.rs:1553-1554, unconditional), which resets
  each brain's combat state where it belongs; `set_map` only owns per-**map** state (traversal
  latch, item memory, roam cursor). q3 discards `BrainMap.items` entirely (`items: _` — its own
  PVS picker, Plan 30), so its reset is traversal-only by design, not an oversight.
- **2026-12-04, T22 — the harness gap is T22-e, a human decision, not a code fix.**
  `scenario.rs` calls NO brain event hooks (zero `.on_*` hits; only `build_brain`, `set_map`
  once, `tick`), so death/map resets never fire on the movement-harness path — wiring it
  changes the measurement instrument mid-plan-series. Filed as **T22-e** in the plan's
  Follow-ups. Fleet path (main.rs) is fully wired; runtester's new overrides are the harness
  brain getting the same hooks so the day T22-e is accepted, nothing is missing.
- **2026-12-04, T22 — band-visibility notes for the commit (hoodie's list, all four carried).**
  (1) `EVT traverse done` counter **drops** on death-ended legs (`last_flag` cleared by reset —
  intended honesty; log-diff tools should expect the delta, and `EVT traverse reset` is a NEW
  debug line, one per death per bot — no in-repo parser matches it, external analytics may).
  (2) `R`-flag counts can move: recovery was suspended post-respawn by a stale latch; now it
  can fire (that is the fix, but it is band-visible in archived-comparison logs). (3)
  `ARRIVE_Z_TOL` touches the **objective-release** path, not just patrol: same-XY-different-floor
  pads (q2dm3's `weapon_railgun` instance 1 at (768,816,208)) release `"timeout"` (up to a 30 s
  commitment) instead of false-`"arrived"`, and the obj-window journal's `arrived`/
  `secs_to_arrive` shift for vertical pads. (4) item-memory reset is visible only for batches
  spanning a level change. All fleet-path only; the harness is expected a no-op (T22-e).
- **2026-12-04, T22 — verify-round polish, all three reviewers' asks landed before commit.**
  (a) hoodie: the death-clear test's state pins (`patrol_target_item_for_test` /
  `pad_marked_for_test`, `#[cfg(test)]` accessors per the `set_rim` precedent) — "cleared
  WITHOUT marking" is now asserted as STATE, with the 1.0 s timing margin of the integration
  walk as a secondary proof and its four coupled constants named in the comment; the walk's
  trust margin is 132 u vs the 128 u range (4 u) — fails loudly if it ever changes, never
  silently. (b) neckbeard: the traverse test's air asserts must run BEFORE the `gates()`
  precondition (gates ticks air with `eyes_under=false` → clears the clamp) — fixed with a
  comment; the post-reset `!must_surface` assert is non-vacuous and runs before the trailing
  gates() call. (c) both: the fixture collision — `two_pad_map` was NEVER edited in place
  (T21's tests pin `Position(512,0,0)` goals); added `two_pad_map_with_grenade_z(gz)` +
  `two_pad_answered_brain_with(x0, gz)` wrappers; the `two_pad_map` wrapper was deleted as
  dead code in the same commit. (d) hoodie: `respawn_time` coupling commented at both
  item-memory tests (now=5.0 is under armor's 20 s — the SMALLEST timer; a future class under
  5 s would stale the guard) and at both `ItemMemory::new()` sites (mirror the constructor's
  trust range if it ever becomes custom — jev uses `with_trust_range(128)`). (e) The perl
  incident: a repo-wide `let mut nav` → `let nav` for clippy `unnecessary_mut_passed` hit three
  PRE-EXISTING goal_override tests whose nav IS passed mutably to `BrainContext` — E0596 caught
  exactly those 3, restored by context-anchored edits, both reviewers read all three back as
  semantically original. Exhaustive by mechanism: unneeded `mut` = `unused_mut` (clippy, gated),
  needed `mut` removed = E0596 (compile, gated) — no third outcome exists.
- **2026-12-04, T24 — three deviations from the plan's inline prescriptions, all recorded.**
  (1) **F35 landed as a helper, not the plan's inline expression.** The plan said
  `default_fleet_qport_base().wrapping_add(i as u16)` at the batch anchor; landed as
  `pub(crate) fn fleet_qport(base, i)` + deletion of `default_qport()` + **four** routed call
  sites (batch loop, single-scenario base, `supervisor.rs:389`, competition `:769`) — grep found
  derivations the plan didn't name, and the helper is the one shape where the deterministic test
  and the residual-tradeoff comment live together. (2) **F5's rule is the denominator floor and
  no AGENTS.md edit is needed.** neckbeard's verify-round MED claimed a clean 14/24 batch would
  now warn; retracted on disk — `ed` is the DENOMINATOR (usable runs, scenario.rs:217), so a
  clean batch has ed=24 and never trips `ed*3 < total*2`. My own "T20's 14/24 would now warn"
  note was wrong for the same reason. (3) **F8a's record corrections came from the verify
  rounds, not the first draft.** Site count is **7 impls / 8 construction sites**, not "6 brains
  / 9 sites" (two impls are spelled differently — a naive `impl Brain for` grep undercounts by
  two; jev delegates, zero sites). The parity golden proves **q3 Debug-snapshot parity only** —
  five of the six recovery brains have zero golden coverage; theirs is construction-site
  exhaustiveness (the compiler) + unit tests. And the field-doc's first draft claimed `R`+`L`
  "structurally can" co-occur — **backwards**: a ladder is a `RideInfo` kind, `L` ⇒
  `ride_active` ⇒ gates suspend recovery on the same frame (hoodie's caveat, resolved against
  scenario.rs:782-785 + traverse.rs:165; fixed before commit).
- **2026-12-04, T24 — verify-round fixes landed before the F8a commit (both reviewers' lists).**
  neckbeard MED: the behavior test pinned only "true at some tick" — added `false_after_true`
  (a latch regression, e.g. a future struct-field hoist, now fails; the mechanism is real —
  `Recovery::evaluate` resets the detector on Hard when `!engaging`, recover.rs:296-299).
  neckbeard LOW: the replans comment overclaimed BackOffThenRepath (BoxedIn also calls
  `force_replan`) — rewritten with the open_cm exclusion reasoning; the no-nav early return is
  now pinned by `no_nav_early_return_reports_no_recovery`. hoodie: zb2's `label().is_some()` →
  `action.is_active()` (one predicate across all brains); the field doc gained the S/P/L
  exclusion invariant. Timing note resolved: StuckLevel docs (recover.rs:28-31) confirm ~1 s /
  ~5 s; the 8 s window is ~8× the Hard threshold — margin note added to the test comment.
  Follow-ups: **T24-a** recovery_frames SUMMARY counter (hoodie; mirrors `hindered_frames`
  exactly; pre-check done: zero SUMMARY parsers in `crates/tools` — key=value readers unaffected,
  no line-exact golden exists there; its own task per RULES.md, not folded into T24).
  **T24-b** the gated swim/ride suspension leg has no test (a brain could set R while S/P hold
  and nothing would notice — the leg a traversal refactor would break first; neckbeard).
  **T24-c** whether R and H co-occur is UNVERIFIED, not broken (runtester writes
  `intent_forward` only in the movement chain's third branch, which backoff ticks skip) — check
  on the first real scenario log, not from a unit test (hoodie).
- **2026-12-04, T25 — the design consult changed the plan twice; both reviewers' corrections landed.**
  (1) **The scope premise was wrong in BOTH directions.** The plan implies the spacing bug is
  generate-map-cache's; hoodie read it as "all five spacing fields can hang"; neckbeard verified
  `cached_map_nav` is **load-only** (miss → Err "Generate it first", never generates — build.rs),
  so the four spawn-to-* commands fail loudly today and cannot hang. Resolution: parsers on all
  five fields anyway (consistency + earlier rejection, one attribute each through the shared
  validator), library guards at the three doors that matter (`generate_map_nav`, `cached_map_nav`
  pre-`spacing_subdir`, `NavGraph::generate` assert), and **T25-a against the tools binaries**
  (navinspect/compgaps/gridscan) — the real remaining unchecked-spacing→generate paths.
  (2) **MIN_SPACING is 4.0, not 1.0** — neckbeard's cell-count math: 1.0 on an 8k map is ~64M
  columns ≈ 1 GB for `columns` alone (navgraph.rs materialises it sequentially before rayon
  starts) — "a hang that looks identical from the outside" to the bug being fixed. 4.0 sits below
  every deliberate grid in the codebase (gridscan 24/16/12, navmesh 8, GRID_SPACING 24).
  (3) **`!(v >= MIN)` does not reject +inf** (`inf >= MIN` is TRUE) — the validator is three-way
  (NaN / infinite / below-min) and both the parser and the generate assert carry `is_finite`.
  (4) **The seam question**: neckbeard offered per-map `catch_unwind` or join-level detection +
  a semantics test; join-level won on diff size, and `scoped_join_consumes_worker_panic` pins
  the load-bearing std behaviour (an explicitly-joined ScopedJoinHandle consumes the panic; the
  scope does not re-panic at drop). Mutex poisoning is recovered everywhere via `cache_lock` /
  poison-resistant `into_inner` — the accounting survives the panic it exists to report.
  (5) **A verify-round MED was refuted with evidence, not compliance**: neckbeard flagged two
  main.rs spots as "hand-editing that skipped the formatter"; `cargo fmt --all -- --check` exits
  0 and both spots pre-date T25 at HEAD (the col-37 `spacing,` is in the T24 commit) — they are
  rustfmt's own output. The gate claim stood; nothing was reformatted.
  (6) **Test-first find**: separate-arg `--spacing -1` never reaches the value parser (clap:
  "unexpected argument '-1'" — it looks like a flag), so the first cut of the negative test was
  silently vacuous for negatives; the equals-form `--spacing=-1` exercises the validator. The
  comment in `cli_rejects_bad_spacing` records why.
  Follow-ups: **T25-a** tools binaries' unchecked spacing (navinspect `QBOTS_SPACING`, compgaps/
  gridscan argv — navinspect's `step <= 0` loop is already F45/T26); **T25-b** capacity preflight
  (named max columns + the suggested spacing IN the message — strictly better UX than a floor;
  hoodie); **T25-c** a `MISS ` machine-readable prefix for every non-success row (one grep for CI
  instead of three shapes; T26/T27 territory per hoodie).
- **2026-12-05, T26 — the design consult and the verify round both changed the work; T25-a closes here.**
  (1) **The catalog was incomplete in a way that would have shipped a live panic**: neckbeard found
  the `contents` mode (navinspect `:376-377`, indexes `args[4..7]` with no count check) missing from
  the six-mode list — both reviewers independently re-caught it in the verify round. The MODES table
  is the structural answer: one place for the counts, a unit test pins all ten entries.
  (2) **compgaps radius is hang-shaped, not cosmetic** (neckbeard's correction): the filter compares
  SQUARED distances, so a negative radius is silently identical to the positive one, and NaN
  *disables* the filter entirely (`hd2 > NaN` is false for every pair) → an O(n²) hull-trace storm
  with a wrong count. Hence `validate_radius` — deliberately NOT `validate_spacing` (a 2u radius is
  legitimate here; different semantics) — and it is mode-gated because the header says radius is
  unused in `--built` mode (neckbeard LOW-6: rejecting a parameter you just called unused
  contradicts the note).
  (3) **The `--built` trap** (hoodie): `compgaps b m --built 16` put `--built` in the spacing slot —
  silently re-defaulted spacing to 24 and ran the built analysis on the wrong grid. Strip the flag
  before positionals; verified live (header now shows `spacing=16`).
  (4) **Verify-round MEDs, both in navinspect**: MED-1 — the T26 rule had landed on mode keywords,
  optional nums, and step, but the 26 REQUIRED coordinate tokens still `?`-propagated to
  `ParseFloatError` exit 1 *after* the multi-second nav load (the same defect class as the
  unknown-mode fallthrough, one token later); fixed with a parse-check loop in the preflight.
  MED-2 — my sample-count headers used `ceil` where the loop counts `floor`
  (`while x <= x1 { x += step }` runs `floor((x1-x0)/step)+1` times): systematically high on
  non-clean divisions, and my hand-check had passed only because 48/16 is exact. Both reviewers
  caught it independently. Fixed + `saturating_add` against the inf-bounds overflow-panic (LOW-4).
  (5) **My own verify-round extension — the FINITE rule**: while re-running the `--built` case I
  found `timeout 300 … | head -3` reporting exit 101. Not a radius bug: `head` closing the pipe
  makes `println!` panic on EPIPE (confirmed — a VALID radius piped to head panics identically;
  file-redirect exits 0). Pre-existing Rust behavior, out of scope, filed as T26-c. But the
  investigation exposed a real hang in the same family: **infinite coordinates** (`scan -inf inf …`)
  loop forever (`x += step` never passes `x1 = inf` — the step guard correctly allows an inf STEP,
  which exits after one sample, but inf BOUNDS never do), and NaN bounds print a silently empty
  map. The preflight parse-check now requires `is_finite` — one rule for all coordinate slots,
  named exit 2, live-verified for scan/linetrace/default modes.
  (6) **Exit codes**: bsp_verify's usage exit moved 1→2 (hoodie Q4.1) — OVERRIDING neckbeard's Q2
  "keep 1 throughout": the surgical version keeps "2 = you called me wrong" suite-wide, which was
  the premise of the question; run outcomes (zero-spawn, issues) stay 1 — "I ran and found
  something wrong" is a different sentence. Nothing scripts either code (both reviewers grepped).
  (7) **The regen FATAL abort now says what it costs** (LOW-5): rows for earlier maps already ran
  against a good cache — the message carries the discarded-row count. And the `ALL ROWS PASS`
  headline itself carries the regen caveat (hoodie Q2) — a skimming operator or CI gate reads the
  headline and stops; the durable WARNING above it is not enough for a PASS claim.
  Follow-ups: **T26-a** optional-slot preflight (`opt_num`/`check_step` still run inside mode
  branches, after the cache read — fast, but "instant" holds only for count/mode/required-value
  checks; hoodie explicitly deferred it); **T26-b** the INVALID-row stamp for stale-cache verdicts
  (hoodie's Q2 — changes verdict vocabulary + gate math, its own reviewed change); **T26-c**
  EPIPE-graceful stdout (every tool panics when piped to `head`; standard Rust CLI fix). T25-a
  (tools spacing) is CLOSED by this task: navinspect `QBOTS_SPACING`, compgaps, gridscan all route
  through `world::validate_spacing`. T25-b (capacity preflight) and T25-c (`MISS ` marker) remain.
- **2026-12-05, T27 — the harvest is a negotiation between two reviewers' verdicts; both shapes landed.**
  (1) **Local vs upstream split**: neckbeard corrected my premise — the root `../context/pitfalls.md`
  already carries Q2 entries (:294-:488) AND cross-cutting toolchain entries (node/vite :439, bash
  `set -e` :555/:594) — so the stale-bin, EPIPE-on-head, and test-filter entries (the tracker's own
  T3-g assignment) went UP; everything Q2/wire/plan-specific stayed local (15 entries).
  (2) **Band-gate entry placement — facts beat form**: hoodie wanted the lesson as an amendment to
  the :884 combat-A/B entry; neckbeard showed :884/:1767/:1442 each own a DIFFERENT diagnosis and
  none covers "a threshold gate on a single batch of a high-variance process firing at its own
  baseline" — new local entry, cross-referencing all three, with hoodie's gate-form sentence in its
  Avoid. The AGENTS.md re-proposal itself stays a human decision (proposed, not made).
  (3) **neckbeard's fact-check rewrote numbers I had drafted from plan prose**: the 34,911/48,250
  audit figures are RETRACTED (tracker: "Both predicted numbers are wrong"; T8 measured 3424
  post-fix, no pre-T6 counterpart) — the entry labels them never-confirmed estimates; "8 clean
  batches" is the TOTAL across both arms (HEAD = 5: 10,19,8,14,12 → 12.60 ± 4.22; baseline = 7
  usable: 13,14,15,13,12,14,14 → 13.57 ± 0.98) and AGENTS.md's prose listed SIX baseline batches
  where the artifacts give SEVEN — surfaced to the human, not silently edited (SERIES corrected in
  place; AGENTS.md itself corrected 2026-12-05 on the human's instruction — decision #2, see the
  Deviations entry at the tail); the four pre-T10 Rust cites were replaced with HEAD-current ones and the vendor paths
  corrected (`common/pmove.c`, the Eraser archive path — 22 copies exist); the swallowed-join
  entry carries the honesty flag (unit-proven, no live panic injected).
  (4) **hoodie's dedup caught a real one**: the CS_PLAYERSKINS `name\skin` bullet drafted for
  distilled duplicates :185-193 complete with the Plan 75 annotation — DROPPED (two homes for one
  wire format is the drift :1884-1888 documents). Distilled re-topicalized per the file's
  convention: new `## Nav-node Z, spacing, and cache invalidation` section; clamps appended to
  `## clc_move`; the delta/event/max_health facts to `## svc_frame` (including the two
  tracker-stranded candidates — event-consumed-in-delta :211-213 and max_health-not-wire-visible
  :237-244); exit convention to `## Tooling` with the harness 0/2/3 exception.
  (5) **brain_notes**: framing paragraph + thematic bullets per the :842 precedent; T18–T22 are
  POINTERS to their during-task pitfalls entries (the harvest habit beat the section to the field —
  retelling would create a second source of truth); mechanisms over counts; the band line carries
  the harness-coverage caveat and labels T17's numbers a SMOKE.
  (6) **Assignments honored**: T3-g (test-filter, upstream), T7-c (leaf-gate vendor parity — path
  corrected to `common/collision.c:809/:549`), T5-f category (c) (vendor arguments harvested via
  the filter/impossible-test/node-origin entries; the Deviations section SPLIT itself remains a
  docs-hygiene follow-up — "do not rewrite them now" still holds).
  (7) **Seen and deferred**: T5-i gate hygiene (12 manifest-warning lines per run) — needs its own
  reviewed micro-commit (Cargo.toml dependency surgery), is NOT gated, and the plan's T27 section
  doesn't include it. The plan's Key-Fact/toolchain lesson (:141-152, gate red on arrival) was
  considered for an entry and SKIPPED — already recorded three times (tracker Deviations, SERIES
  row, `a3ca74417`), and a fourth home is the drift pattern.
  (8) The plan reaches **25/27** — T4 blocked, T9's gate-form the human's call — so NO `git mv`;
  `/hands-plan close 75` stays with the human.
- **2026-12-05, T4 — the live check ran; the review round caught two cross-references and four overclaims before any of it hit disk.**
  **Run**: human go-ahead received; parked q2dm3 (rotation toggle OFF via `POST /api/rotation/toggle` —
  the PUT route sets maps+mode only, `enabled` is a separate toggle — plus `map q2dm3` and
  `timelimit 0` via `/api/rcon/execute`), `QBOTS_OBSERVE_MOVERS=1 connect-one` 80 s, server restored
  + verified (timelimit 900, rotation on). Two detours: `connect-one` takes no `--map` (autodetects;
  usage exit 2), and the first grep for "MOVING" found nothing because the tracing token is `MOVER`
  (main.rs:1702) — my grep error, reported as such; the corrected comment names the real token.
  **Result**: 599 MOVER samples, three movers, all `mi > 0` with resolved `*N` names — prediction
  confirmed. Evidence rests on the POSITIVE side only (neckbeard Q1): pre-T1 default-decode zeroed
  origin too, and the `nonzero` filter drops `[0,0,0]` entities, so absence of `mi=0` lines cannot
  discriminate; `*?(brush)` is the same predicate as `mi=0` (main.rs:1685-1689), not a second
  confirmation. **Reconciliation** (hoodie MUST-FIX, `[0,Y,9]` vs the note's `[0,Y,0]`, then
  neckbeard's verify-round HIGH — the sign-split ×6 arithmetic (+54) exceeded the logged band (48)):
  full-log analysis — ent 155 (*10): x=0 and z=9 constant across 117 samples; logged Y ping-pong
  [217,265] at ±6/frame, but logged lines are separated by 40/72-frame PVS gaps and EVERY
  re-entry's dorigin implies an old_origin one step beyond the logged leg (271 after up-legs, 211
  after down-legs — never logged as an origin, grep-verified), so the logged deltas do NOT chain
  and the conversion is invalid; all three numbers stand. Gap length at 6 u/frame reconstructs the
  reversals at ≈1/≈385 (cycle 40+9+72+9 ≈ 130 frames ≈ two 384-u sweeps) — CONSISTENT with the old
  note's "0..384": [217,265] is the PVS-visible slice, not a refutation. A BSP path-corner dump
  would settle the endpoints permanently (hoodie's future-work item). The old z≈0 remains an
  unexplained delta (predates T1). ent 146/147 moved to [113,106,9]/[-86,-33,9], z=9 throughout.
  **Review fixes landed**: frame.rs `Baselines` doc quoted BOTH stale spots by line number — anchors
  re-pointed by heading text (HIGH); brain_notes 2026-06-19 QUAD REACHED bullet is a dated log —
  superseded by a new bullet in the 2026-12-05 section, not rewritten (HIGH); "non-player" claim
  replaced with the mechanism (players drop out because the wire's old_origin always equals origin
  for them); "standable top" reworded to "whether the bbox top is the deck at all (it is not for
  *10)" and "with the logged model name (→ model bounds)" (the MOVER line prints no bounds); mi>0
  claim scoped to three moving brush entities (the MOVER line carries no classname — train/plat/door
  not distinguished; *10 is the quad train; doors unsampled — neckbeard verify-round MED); motion-key blind spot added (a mover whose
  delta never changes origin logs nothing). **Directive resolution**: the :189 Deviations entry said
  the main.rs comment must be "deleted, not just corrected" — resolution: CORRECTED IN PLACE (the
  diagnostic still earns its comment; the false clause is rewritten; the old anchor "arrive with
  modelindex=0" disappears from main.rs, so future rows citing that anchor must quote the new text).
  **PVS-pad** (plan :494-495): re-read — jev_lab.md:273 ("PVS absence ⇒ taken" released trips at
  pads behind walls) and 74 tracker :125 ("PVS absence is only a proxy for taken") — **stand, NOT
  re-measured**: T1 changed the client's delta SOURCE for fields the server already sent; PVS
  absence is server-side visibility, untouched. T4 was not a pad-arrival measurement (kills=0,
  map_changes=0). **F44a resolved** (plan follow-ups): mi>0 + `*N` are available on the wire, but
  position-matching remains the anchor (the ride mechanism in production since Plan 35/43; x=0/z=9
  constant under motion is consistent with a fixed model-relative offset — neckbeard verify-round
  LOW replaced the x=0 non-sequitur) — switching to modelindex-matching is an engineering call,
  not forced by T4. **Bookkeeping**: W1 gate's forward
  clause discharged by bracketed append (not rewrite); SERIES both places 26/27 + the arena-server
  line now reads q2dm3 (post-T4, timelimit 900, rotation on); plan :1560 T27 Landed note carries a
  superseding parenthetical.
- **2026-12-05, decision #2 (human-approved) — AGENTS.md baseline paragraph corrected.** The six-vs-seven
  discrepancy surfaced at T27 item (3) above was ruled on by the human: the prose now reads SEVEN usable
  batches (13, 14, 15, 13, 12, 14, 14), the artifacts-confirmed **12–15** band (the floor moved 13→12
  because the seventh batch is 12), the 14:07–17:55Z within-window clause (the retraction's point: the
  0.98 sd is a within-window spread, not a population sd — stated without the dangling number), and the
  exclusions in the tracker's own vocabulary (two all-`distance=0` VOID batches 05:41Z/05:44Z + two
  partials n=2/n=14 — NOT AGENTS.md's :360-364 "void" = all-deferred sense). One pointer clause added to
  the blockquote: the single-batch `<13` gate is a reform proposal pending the human (decision #1) — the
  gate sentences themselves are byte-untouched. Ripples in the same commit (present-tense carriers):
  pitfalls E10 clause, pitfalls E12 band cite (living doc; the entry was written when the band read
  13–15), T27 Deviations item (3), SERIES plan-75 note, plan T27 Landed parenthetical. LEFT as dated
  history per the 24/24 precedent: tracker :283 + :64 band cites, plan :1641 risk register, the T9
  Evidence row's quote of the old prose (historical — it says what the prose SAID at reconstruction
  time, not a live discrepancy), completed/72 tracker. No code ripple: nothing hardcodes the band
  (`main.rs` points at the section by reference; LOW_POWER is denominator-based).
