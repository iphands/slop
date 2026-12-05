# Distilled — confirmed protocol & implementation facts

Compact learnings verified against yquake2 source **and** a live server (`noir.lan:27910`).
Read before new work. Append new findings; keep it dense.

## Q2 connect handshake (protocol 34) — VERIFIED LIVE
Reaches "test connected" / "test entered the game" on a real yquake2 server:
1. OOB `getchallenge\n` → server `challenge <N> p=34`
2. OOB `connect <34> <qport> <N> "<userinfo>"` → server `client_connect`
3. netchan up; queue reliable `clc_stringcmd "new"` → server `svc_serverdata`
4. on `svc_serverdata`: queue reliable `clc_stringcmd "begin <servercount>"` → spawn

- **userinfo rides in the `connect` OOB** (argv[4]); no separate `clc_userinfo` at handshake.
- **No `clc_move` needed to stay connected.** An empty netchan transmit (header + qport
  only) refreshes the server's `last_received`; the server keeps a client that never sends
  usercmds. Real movement (`clc_move` + `COM_BlockSequenceCRCByte` checksum) is for
  *moving the player*, not connectivity. → Plan 04.
- **Precache can be skipped.** Sending `begin` right after `serverdata` (no download loop,
  no map assets) → spawn succeeds. External bot needs no `.bsp`/`.pak` to join.

## Netchan framing (`common/netchan.c`)
- Header: `w1 = outgoing_seq | (reliable<<31)`, `w2 = incoming_seq | (incoming_reliable<<31)`,
  then `qport` (short) on **client→server only**; server→client has **no** qport.
- `outgoing_sequence` starts at **1** (`Netchan_Setup`), not 0.
- Reliable ack: when server's `w2` reliable bit == our `reliable_sequence`, the in-flight
  reliable is acked (`reliable_length = 0`).
- Stale/dup: drop if `sequence <= incoming_sequence`.

## Wire codec gotchas (`common/movemsg.c`)
- **coord = `WriteShort × 8`** (fixed-point 1/8 unit), NOT a float. `read = i16 * 0.125`.
- **angle = signed byte** (`ReadChar`); 180° ↔ byte 128 ↔ reads back as −180° (≡180). Don't
  assert round-trip equality at 180.
- `bytedirs` (162 entries) copied verbatim from `movemsg.c` — index 0 doubles as the
  "null direction" fallback.
- `MAX_CONFIGSTRINGS = 2080` for yquake2 (MAX_CLIENTS=256), **not** classic Q2's 1024.

## Tooling
- A connect `--addr` may be a **hostname** (`noir.lan`): resolve with
  `tokio::net::lookup_host`, not `SocketAddr::from_str` (which rejects hostnames). Pass
  the owned `String` into `lookup_host` to avoid a borrow-across-`await` error.
- **Exit-code convention (Plan 75 T26)**: tools binaries — `2` = "you called me wrong" (usage:
  bad/missing/unparseable args, named token + position), `1` = "I ran and found something wrong"
  (run outcomes). EXCEPTION: the movement scenario harnesses keep their own codified `0`/`2`/`3`
  (reached / capped / all-deferred) — do not apply the tools convention to them.

## svc_frame — perception (VERIFIED LIVE)
- `svc_frame` body (`CL_ParseFrame`, cl_parse.c:739): `serverframe`(i32) `deltaframe`(i32)
  `surpressCount`(byte) `areabits`(len-byte + data) `svc_playerinfo` + player_state
  `svc_packetentities` + entity loop.
- Entity-list terminator = `MSG_WriteShort(0)` (sv_entities.c:150) → 2 zero bytes, decoded
  as `bits=0` + `number=0` (not one byte).
- `event` is single-frame: force-cleared to 0 when `U_EVENT` is absent.
- Entity delta field order matters (decoder reads FRAME8 before ORIGIN1, etc.).
- `modelindex == 255` marks "player model" but NOT "player": corpses copy it (`CopyToBodyQue`,
  client.c:1352) into body-queue entities at `maxclients+1..=maxclients+8`. Player entities
  are exactly `1..=maxclients` (`CS_MAXCLIENTS`, configstring 30) — gate on the number.
- Confirmed live: frames stream at ~10 Hz, delta-resolve across the 16-frame ring, `ents`
  tracks the PVS. Bot perceives its own origin + visible world.
- **`old_origin` semantics (VERIFIED LIVE 2026-09-12).** Two different things by entity class:
  - *Non-players*: `U_OLDORIGIN` is sent only for `newentity || RF_BEAM` (movemsg.c:348), so
    the client fills it itself as the DELTA SOURCE's origin (`CL_ParseDelta`, cl_parse.c:159;
    ours `entitystate.rs::read_delta`). `(origin − old_origin) / ((serverframe − deltaframe)
    × 0.1 s)` is a real velocity; divide by the delta's own span, not the tick, or a 2-frame
    gap doubles it. BUT when `U_OLDORIGIN` *was* on the wire (uncompressed frame, entity
    entering the PVS) the value is the server's `s.old_origin` = exactly ONE tick old
    whatever the gap — `EntityState::old_origin_explicit` records the bit and
    `Frame::velocity_dt_for(e)` picks the span per entity. Carry-through entities (omitted
    because unchanged) must be stamped `old_origin = origin` in `parse_packet_entities` or
    a stale delta replays.
  - *Players*: `SV_EmitPacketEntities` passes `newentity = number <= maxclients`
    (sv_entities.c:99-102, "players are always 'newentities'"), so `U_OLDORIGIN` is forced
    every delta and carries the game's `s.old_origin` — which `G_RunFrame` sets `= s.origin`
    (g_main.c:453) AFTER that frame's `ClientThink` already moved the player (`SV_Frame`:
    ReadPackets → RunGameFrame → SendClientMessages, sv_main.c:411/448/451). So a player's
    wire `old_origin == origin` in EVERY packet: 101/101 live samples read `[0,0,0]` while the
    bot ran at ~300 u/s. Enemy-player velocity must be measured across frames by the client
    (`brain::perception::MotionTracker`: last origin + serverframe per entity, gap ≤ 5 frames,
    same-frame re-observation returns the same answer, cleared on level change). The original
    Q2 client never needs this: it lerps `centity.prev → current`, and uses `old_origin` only
    to seed `prev` when an entity (re)appears (cl_parse.c:343).
- **`CL_DeltaEntity(…, 0)` has NO early-out** (Plan 75 T2): the vendor's carry-through passes
  `bits = 0` (`cl_parse.c:427`, trailing loop `:528`) and `CL_ParseDelta` with `bits = 0` always
  takes `else { to->event = 0; }` (`:272-279`) — every carry-through zeroes the event. The story
  lives in pitfalls "Spawn baselines are the delta source…"; distilled carries the fact only.
- **The vendor consumes `event` INSIDE the delta site**: a teleport event forces
  `serverframe = -99` (no lerp) — `centity_t` bookkeeping qbots does not model, so any later
  lerp/trail work must read `event` at the delta site, not from a stored frame.
- **`max_health` is NOT wire-visible** (Plan 75 T3): no `STAT_*` for it; a successful pickup
  clamps to it (`game/g_items.c:835-848` — gate is `>= other->max_health`, NOT `>= 100`;
  default 100 at `game/player/client.c:888`, `Pickup_AncientHead` raises it with no deathmatch
  guard). The only observable is "health stopped moving"; `perception::DEFAULT_MAX_HEALTH = 100`
  is a documented proxy.

## clc_move — movement (VERIFIED LIVE)
- Format (`CL_SendMove`, cl_input.c:786): `clc_move` op + checksum byte + serverframe ack
  (i32, or -1) + **three** delta usercmds (`nullcmd→a, a→b, b→c`).
- Checksum = `COM_BlockSequenceCRCByte(body_after_checksum, len, outgoing_sequence)`
  (crc.c:157). The server validates it strictly — wrong byte → move dropped/kick. Ported
  correctly: **bot walks, no kick.**
- CRC is CRC-16/CCITT-FALSE (poly 0x1021, init 0xffff); check value of "123456789" = 0x29B1.
- `chktbl[1024]` in source has only **960** initializers — C zero-pads; the trailing 64
  bytes (readable at high sequence) must be explicit zeros.
- `sequence` for the checksum = the netchan `outgoing_sequence` that `transmit` will write
  to `w1` (i.e. the pre-increment value).
- Timing: 3 usercmds × `msec=33` ≈ 99 ms per 100 ms heartbeat ≈ realtime. Observed the bot
  walk at ~100 u/s with `forwardmove=400`; yaw 0 ⇒ forward ≈ −X here.
- The triple is a LOSS-RECOVERY window, not redundancy: the server runs `newcmd` always and
  `oldest`/`oldcmd` only when `netchan.dropped > 0` (sv_user.c:727-750). Send the last three
  DISTINCT cmds (`cl_input.c:807-819`, ring slots `seq-2..=seq`), shifted once per transmitted
  packet. Once frames arrive, never send a cmd-less packet (vendor's ca_active acks on the next
  move; a lost header-only packet makes the server replay the filler slot as a real cmd). Until
  then ack reliables immediately — the handshake pull needs it, and `ConnState::Active` is
  entered on `svc_serverdata`, NOT on the first frame (see pitfalls).
- **Aim pitch is sent true; the server clamps the view** (Plan 75 T10): `MAX_VIEW_PITCH_DEG = 89`
  at `common/pmove.c:1260-1266` (clamps to 89 / 271≡−89). A client-side clamp is a gamecode-bot
  BODY-tilt artifact, not wire semantics — see pitfalls "The usercmd pitch IS the aim".

## Ping = reply phase + RTT, not RTT (Plan 57, VERIFIED LIVE)
The scoreboard ping is **not** network RTT. `SV_CalcPings` (`server/sv_main.c:131-164`)
averages the last 16 frames' `frame_latency`, each sampled in `SV_ExecuteClientMessage`
(`server/sv_user.c:686-696`) as `svs.realtime_when_our_clc_move_acking_frame_N_arrives −
frame[N].senttime` (stamped at `server/sv_entities.c:531-533`). `LATENCY_COUNTS = 16`.
- ⇒ the number **includes the client's own reply delay** — how long we sat on a frame
  before our next outgoing packet. The server can't subtract it.
- A **free-running 10 Hz sender that ignores frame arrival adds ~50 ms** (0–100 ms uniform)
  of self-inflicted phase on top of true RTT. This — not the network, not the 10 Hz rate —
  was our 50–80 ms.
- Server accepts commands as fast as sent (no packet-rate cap; only the `commandMsec`
  real-time movement budget, `sv_user.c:606-618`). Server emits frames at fixed 10 Hz
  (`sv_main.c:343-344`), so **acking every frame is still ~10 sends/s** — re-phasing, not
  speeding up. Real clients decouple render/decision fps from the packet frame and send per
  packet-frame (`client/cl_input.c:732-833`, `cl_main.c:899-901`).
- **Fix (Plan 57):** send the `clc_move` the instant a `svc_frame` decodes (ack-on-frame);
  demote the 100 ms timer to a keepalive that fires only if no send in ~90 ms. Keep msec +
  rate constant ⇒ movement byte-identical. **Live q2dm1:** scoreboard 50–80 ms → **16 ms**;
  self-measured frame-arrival→ack phase (`client::SendTiming`, `EVT send_timing`)
  **ema=0.0/max=0.0 ms**, sends ~10/s (no double-send).

## BSP / pak loading (VERIFIED LIVE)
- Q2 BSP = IBSP magic + version **38** + 19 lumps (`dheader_t`, `files.h:294`). Lumps:
  `{i32 fileofs, i32 filelen}`.
- `.pak` format (`files.h:30`): header `[b"PACK", dirofs, dirlen]` + dir of 64-byte
  `dpackfile_t` `[name[56], filepos, filelen]`. Stock DM maps (`q2dm1`…`q2dm8`) are in
  **pak1.pak**; single-player maps in pak0. Loader searches `pak0..9` ascending.
- Collision structs: `dplane_t`(20B) `dnode_t`(28B) `dleaf_t`(28B) `dbrush_t`(12B)
  `dbrushside_t`(4B) `dmodel_t`(48B); `leafbrushes` are `u16`. Node children: leafs encoded
  as `-(leaf+1)`.
- `q2proto::Reader` (LE codec) parses all structs; `Reader` has no `read_u16` — read as
  `i16` then `as u16` (bit-correct for unsigned values).
- Verified counts (real maps): q2dm1 = 2408 planes / 2250 leafs / 960 brushes; base1 =
  8558 planes; 007_facility = 5020 planes.

## Collision trace — `gi.trace()` replacement (VERIFIED LIVE)
- `cplane_t` (`shared.h:578`) adds `signbits` = `signx | signy<<1 | signz<<2` (set when
  `normal[j] < 0`), computed at load (`collision.c:1463`). `type < 3` ⇒ axial fast path
  (`d = p[type] - dist`).
- `DIST_EPSILON = 0.03125` (`collision.c:127`) — nudge for the plane-cross split + brush clip.
- Trace sweeps via `CM_RecursiveHullCheck` (split the ray at each node's plane into near/far
  segments, `frac = (t1 ∓ offset ± EPS)/(t1-t2)`), then `CM_TraceToLeaf` → `CM_ClipBoxToBrush`
  (track enter/leave frac across the brush's planes; `enterfrac < leavefrac` ⇒ hit).
- Node children: leafs encoded `-(leaf+1)`. `BoxOnPlaneSide` (corners method) for the
  position-test leaf gather.
- Brush dedup across adjacent leafs uses a per-trace `HashSet` (the C `checkcount` trick
  would need interior mutability; dedup is an optimization, not correctness).
- **VERIFIED on q2dm1**: bounds [-256,-464,-256]..[2240,1808,1920], center (992,672,832)
  `is_solid=false`; 8 horizontal rays from center hit walls at 288–800 units in every
  direction — the tracer is byte-correct against real geometry.

## PVS — cluster visibility (VERIFIED LIVE)
- Vis lump = `dvis_t` header `[numclusters:i32][bitofs[numclusters][2]:i32]` + RLE
  bitvectors. `bitofs[c][0]` (PVS offset) is at byte `4 + c*8`.
- `CM_DecompressVis`: nonzero byte = 8 literal bits; `0x00 <count>` = skip `count` zero
  bytes. Output is `(numclusters+7)/8` bytes (use `.div_ceil(8)`).
- `cluster == -1` (solid/void) ⇒ nothing visible; missing vis ⇒ everything visible.
- The server only sends entities in the viewer's PVS — so this both explains what we see
  and is a cheap LOS pre-filter. True LOS still needs `trace` (T2) — PVS over-approximates.
- **VERIFIED on q2dm1**: 925 clusters; center (cluster 553) sees 336 of them.

## Danger/popularity heatmap nav overlay (Plan 08)
A per-bot runtime cost overlay on the **static** BSP nav graph (the realistic
external-client analog of Eraser's withheld dynamic-route engine — novel; Eraser
owns the world so has no "observation" to learn from at runtime). Topology is
read-only; only per-node edge weights breathe.

- **Cost model**: A\* edge cost `cur→nb = (base_len + overlay[cur]).max(EPS)`,
  `EPS=1`. Overlay = `W_d·danger − W_p·popularity`. `src`-gated (you pay/credit
  a node's weight to *leave* it). Reachability unchanged → `None` iff unweighted.
- **Signals** (all PVS-honest — we fear/credit only places we've located):
  - self death/damage (health-detected) → our own node, highest confidence. A
    death bumps danger `DANGER_BUMP_DEATH=1.0` and forces a replan.
  - enemy presence → popularity EMA toward 1 at each visible enemy's nearest
    node; cools via uniform `decay`.
  - obituary `svc_print` → victim's last-known node, **only if observed within
    `PLAYER_NODE_TTL` (~2 s)**; self/unobserved/stale victims are no-ops.
- **Decay**: danger `*= exp(-dt/TAU_DANGER)`, `TAU_DANGER=45 s`; popularity `*=
  exp(-dt/TAU_POP)`, `TAU_POP=90 s` (slower — busy-lane vs just-died-here).
  Danger capped `DANGER_MAX=8`.
- **Per-skill weights** (`BotSkill::heatmap_weights`): `W_danger = 30 + skill*12`
  (0→30, 10→150; skilled = risk-averse); `W_pop` = 8/20/40 for
  Conservative/Balanced/Aggressive (aggressive seeks hot lanes).
- **Desperate fallback**: if a weighted path is `>5×` the straight-line distance
  (region all-hot), re-query unweighted (drop `W_d`). Below `256 u` straight-line
  the guard is skipped (ratio meaningless for tiny goals).
- **PVS-honesty**: obituary victim resolution matches known player names at word
  boundaries (`find_name`); names come from `CS_PLAYERSKINS=1312` (derived:
  `CS_MODELS(32)+256·5`; validated vs `MAX_CONFIGSTRINGS=2080`). Each slot is
  **`name\skin`** (`va("%s\\%s")`, `game/player/client.c:1870-1871`), **not** an
  infostring — take the text before the first backslash (`CL_LoadClientinfo`,
  `cl_parse.c:982-990`); the server clears it to `""` on disconnect (`:2039`), so
  an empty slot → `None`. **Obituary attribution was dead against a real server
  until Plan 75 T18 (N7) fixed the parse** — `known_names` never populated before
  that (as of 2026-12-04); T19/T20 build on this newly-reachable code. Self-death
  via health, not the obituary (exact origin, no double-count). **Obituary wire shape
  (T19)**: victim-FIRST — `client.c:586` `"%s %s %s%s\n"` (attacker), `:495`
  `"%s %s.\n"` (env), `:608` `"%s died.\n"` (suicide) — all PRINT_MEDIUM
  (`shared.h:194-197`); join/leave/limits are PRINT_HIGH and carry netnames, so
  they must never be read as deaths. A colliding family exists —
  PRINT_ALL/PRINT_DEVELOPER (`common.h:746-747`, `shared.h:203-204`), PRINT_ALERT
  (`shared.h:205`) — the severity constants live in `q2proto/ops.rs` with a
  value-pin test.
- **Composes with Plan 07 T3** tactical dodge by construction: strategic (this)
  picks path/goal; tactical overrides a frame to dodge an imminent rocket.
- **Verification**: `crates/brain/tests/heatmap_pipeline.rs` deterministically
  proves repeated deaths at a chokepoint flip the route to a detour, decay
  (~TAU_DANGER) restores the direct route, and high-skill detours after one
  death where low-skill does not. Gravitation proven at the pathfinding level
  (`world` `path_weighted` unit test). **Live-server confirmation pending** — the
  server was reachable (UDP) but the running 8-bot fleet used pre-heatmap code, so
  the new overlay wasn't live-exercised; the per-tick `snapshot()` debug log
  (`total_danger`/`max_danger`/`hot_nodes`) is wired to confirm it next time the
  new binary runs against a game.

## Fleet (`qbots` binary — Plan 09, VERIFIED LIVE 8 bots)
- **`qbots status`** is the verification lens: connectionless OOB
  `\xff\xff\xff\xffstatus\n` → server replies `\xff\xff\xff\xffprint\n` +
  `SV_StatusString()` (infostring line, then `<frags> <ping> "<name>"` per
  client). Parser in `qbots/src/status.rs` (unit-tested). Note: this server's
  serverinfo exposes `maxclients` (25) but not `map` — the field is `None`
  though players are clearly mid-game; don't treat a missing `map` as "no map".
- **8-bot fleet verified live** (qb0-qb7, 2026-06-15): all connected over a ~2 min
  run, frags accumulating (4 bots scored in a 40 s window), no kicks, 10/25
  maxclients. Stagger `connect_stagger_ms=250` is enough — no connectionless
  flood / IP ban. qport scheme `qport_base + i` (28000+i) keeps bots distinct.
- **Reconnect**: per-bot exponential backoff 1 s → 15 s cap, `max_reconnects`
  (0=unlimited). Nav graph cached once per map in `NavCache` (built under a lock,
  shared as `Arc`); a build failure degrades a bot to nav-less, not a crash.
- **CPU**: one tokio task per bot; shared read-only `Arc<NavGraph>` is the
  multiplier. Per-tick overlay alloc is `node_count` floats/bot (~few KB at 10 Hz)
  — fine at this scale; reuse a buffer if pushing past ~32 bots.

## Movement-quality root causes (diagnosed 2026-06-15, pre-Plan 10)
Bots move poorly in 3D — bumping walls, facing wrong way while advancing, rotating
in one spot, not chasing players. **NOT** a wire/`delta_angles` bug (that's fixed —
`move_ctrl.rs` subtracts `delta_angles`; combat aim also routes through `build_cmd`
→ `angle_short`, so both axes are corrected). The bugs are in the **steering layer**:

1. **No LOS anywhere.** `view.nearest_enemy(90°)` (`perception.rs:266`) filters by FOV
   cone only — **no BSP trace**. `CombatDriver::select_target_entity` and `FSM::transition`
   both call it, and nav-to-enemy uses the target's raw origin. → bots chase/shoot/walk
   at enemies *through walls*. Fix → Plan 11.
2. **Waypoint orbiting.** `next_waypoint_direction` aims at the raw current node
   (`nav.rs:177`); advance gate is 3D-Euclidean `dist<64` (`nav.rs:195`) — no Z-aware
   threshold, no look-ahead, no arrive. A node the bot can't close to 64u (Z lip, off-edge
   drift) → it circles the node and `atan2(dir)` spins every tick = "rotating in one spot".
   Fix → Plan 12.
3. **No turn-rate limit.** `mv.look_at` snaps yaw each tick (`main.rs:573/631/652`);
   Q2 imposes **no** server-side turn cap (client sends absolute `cmd.angles`,
   `PM_SetAngles` `pmove.c:1255`), so snaps *work* but look inhuman and feed the orbit
   jitter. Eraser uses `M_ChangeYaw` (`yaw_speed` clamp). Fix → Plan 12.
4. **Blind stuck recovery.** `move_forward(-1.0)+jump+replan` (`main.rs:681-687`) reverses
   into whatever's behind; no strafe, no fan-out (Eraser `botRoamFindBestDirection`
   7-dir fan unported). Two divergent stuck detectors: `nav.rs` `<16u`/30t and
   `main.rs` `<1u`/50t. Fix → Plan 13.
5. **Aim-yaw == move-yaw.** One `mv.yaw` couples facing to movement; engaging means
   walking straight at the enemy (view-relative `forwardmove`), can't circle-strafe.
   Fix → Plan 12.
6. **Grid-zigzag paths.** Spacing-64 uniform grid (`main.rs:1007`), no funnel/string-pull
   smoothing → stair-step paths, corner clip, slow elapsed time. Fix → Plan 14 (deferred).

**Measurement gap**: no per-frame telemetry exists. Plan 10 adds `spawn-to-spawn` /
`spawn-to-weapon` harnesses that record pos/yaw/pitch/vel/speed/waypoint/wall-bumps/
wrong-turns/hindered/facing-vs-move-delta/elapsed → `./logs/<scenario>/<ts>.<bot>.log`.
Elapsed time is the headline ability metric. Constraints: no cheating (no clip/overspeed/
wallhack) — bots must achieve speed *through better control*, not physics violation.

**Physics oracle** (`vendor/yquake2/src/common/pmove.c`): `pm_maxspeed=300`,
`pm_accelerate=10`, `pm_friction=6`, `pm_stopspeed=100`, jump `+=270`, air-accel `0`
default; `wishvel=forward*fmove+right*smove`, `wishspeed` clamped to `pm_maxspeed`
(no sqrt(2) diagonal clamp). `forwardmove/sidemove` are ±400-scale but capped by maxspeed.
`STEPSIZE`: Q2 `18` vs Eraser `24` (verify which the live server uses before tuning steps).

## LOS (line-of-sight) trace — Plan 11
Use a **zero-size** (`mins=maxs=[0;3]`) `CollisionModel::trace` from eye to target; `fraction ≥ 1.0`
and `!startsolid` = clear. Eye = `origin + [0,0,22]` (Q2 standing viewheight). Check both chest
(`+12z`) and feet (`-20z`) so partially-covered enemies still register as visible. Gate combat
target acquisition AND nav-goal override on this check. Keep a 2-frame grace after LOS loss so
thin-pillar flicker doesn't cause target thrashing. The server already PVS-filters entities, so
the LOS pass runs only on ≤8 visible candidates — cheap at 10 Hz.

## Water navigation — swim nodes/edges + swim movement (Plans 39–40)
The A* `NavGraph` + brain now traverse water; before, all water positions were discarded so
water-only routes (q2dm1 railgun, reachable ONLY by swimming) were isolated → A* NO PATH.
Fix: sample submerged+surface swim nodes, connect them with 3-D `EdgeKind::Swim` edges (no
STEP gate, `|dz|<=48`, cost ×2, reduced `±12` hull, `CONTENTS_WATER` only), add dry↔water
entry/exit (the exit edge fuses the railgun room), protect swim edges from the prune, bump
mapcache to v13. Brain: recompute `water_level` (it's not on the wire) like
`PM_CategorizePosition`; on a swim edge set sustained `intent.up` (NOT one-shot `jump`) +
pitch toward the 3-D target; climb out with the Q2 water-jump (look up `<=-15` + forward,
`pmove.c:414`); suspend recovery while swimming. Live q2dm1: `astar` reaches the railgun
(~11–27 s). **Full detail in `context/distilled/pathing/water_nav.md`.**

## Hybrid navigation modes — Plan 20
Both nav backends (waypoint-graph A* `astar`, polygon-mesh `navmesh`) implement one
`Navigator` trait (`brain::nav_mode`), so a hybrid is a thin `Navigator` that owns **both**
sub-drivers and delegates per trait call. They share `brain::hybrid::Sub` (astar+navmesh+graph)
and `goal_to_pos`/`goal_key` (navmesh ignores `NavGoal::Waypoint`, so resolve it to the node's
world pos first). Dispatch for both call sites (`bot_task`, movement scenarios) goes through one
`build_navigator` factory in `qbots/main.rs` that builds the mesh lazily (`get_or_build_navmesh`
is cached; skip for pure `astar`). Four modes, by selection strategy:
- **`hybrid-fallback`** (reactive): A* drives; a `force_replan` (raised by the loop's
  `StuckDetector::Hard`) while A* is active = "A* wedged" → switch to navmesh for the rest of
  the goal; a changed goal re-arms A*.
- **`hybrid-race`** (selective): on a changed goal, plan both, score
  `len + 64·jumps + 256·recent_stuck[backend]` (graph: `planned_cost`+`planned_jump_count`;
  navmesh: `planned_len`), run the lower; stuck recovery replans the active backend (no per-tick
  switch — that's fallback's job). `recent_stuck` halves each new goal so old wedges fade.
- **`hybrid-hier`** (cooperative): navmesh plans the corridor; each tick project the bot onto
  `navmesh.path()` and feed A* a sliding sub-goal `point_ahead(LOCAL_HORIZON≈300)`; all
  steering/jump trait calls delegate to A*. No corridor → A* straight to goal.
- **`hybrid-segment`** (ownership): navmesh owns open routing; when the bot is within ~96u of a
  graph node with a goal-ward `EdgeKind::Jump` (cos > 0.26), A* takes the segment to execute the
  launch (navmesh's `current_edge_is_jump` is always false), then control returns to navmesh.

Fixed by Plan 75 T13: `NavigationDriver::current_edge_is_jump` keys on
`(prev_waypoint → current_waypoint)`, and `prev_waypoint` used to stay `None` until the first
waypoint advance — so a jump on the **first** edge of a fresh plan was not reported until the bot
advanced off the start node. `commit_path` now re-anchors `prev_waypoint` via `reanchor_prev()`,
as do `smooth_with_cm` (both branches), `force_replan` and the fell-off-ledge skip. **The flag now
fires immediately after `set_goal`**, so hybrids may rely on it — but note the converse gotcha T13
also closed: a *stale* predecessor could name a real special edge elsewhere in the graph (nodes are
shared across paths), pressing jump on a walk leg. Overwriting on every path change removes that.

## Live mode competition — `qbots competition`
Spawn N bots **per** nav `--mode` in one process to see which backend frags best:
`qbots competition [--count N] [--modes astar,navmesh,hybrid-race] [--qport-base B]`.
One shared `NavCache` across all modes (graph + navmesh built **once**, not per-mode — verified:
1 `nav graph ready` / 1 `navmesh built` for a 6-mode run), one distinct skin per mode (so fleets
are tellable apart), bots named `<mode_tag>_<i>` (`astar,navmesh,fallback,race,hier,segment`).
Prints a per-mode K/D scoreboard every 30 s (live) and on Ctrl-C (FINAL), grouping
`FleetStats::snapshot()` by the name prefix. Reuses the fleet supervisor with a **per-bot**
`NavMode` (moved out of `FleetShared`). Per-mode qport blocks `base + mi*count + i` are disjoint.
Total clamped by `[fleet].max_bots` (server maxclients headroom). In-process (no 6× nav rebuild,
no shell-outs); a panicking bot task is isolated by tokio.

## Custom-map connectivity + teleporters — Plan 52 (base64)

**base64 GL-room geometry**: spawn[26] `(-720,824,-520)` sits in a room whose only exit is
a drop shaft (x −750..−650, y≈1000) into a **V-groove drainage duct** (45° slopes, ~48u wide
at the bottom, z≈−836) running west to the pit. Entry is a drop-in from the window ledges
above. The room + duct is why base64 read 45/46: point-trace floor probing sampled zero duct
nodes (see pitfalls: "Point-trace floor probes reject V-groove floors").

**Diagnosis fast-path for "spawns not all reachable" on any map**:
1. `qbots nav-debug <map>` — the spawn table names the stranded spawn + its component, and
   the component bboxes localize the region.
2. BSP point-contents cross-sections (node/leaf walk over lump 4/8/1; ~30 lines of python)
   render x-z / y-z ASCII slices — the fastest way to see ducts, shafts, and water channels
   the nav graph missed. Entity lump (lump 0) is plain text: grep spawns/teleporters/doors.
3. Check the fix layer in order: floor sampling (nodes exist at all?) → edges (walk/stair)
   → bridges (jump caps) → special movers (plat/train/ladder/teleporter).

**Teleporters (cache v24)**: `misc_teleporter`(origin) / `trigger_teleport`(model bounds
base-center) → `target` matches `targetname` of `misc_teleporter_dest`/`info_teleport_destination`
(`g_misc.c` SP_misc_teleporter). One-way `EdgeKind::Teleport`, pad+dest ground-snapped and
wired to nearby walk nodes, `TELEPORT_COST=32`. Added AFTER the prune (no walkable line to
hull-check) + marked trustworthy in the classifier. Brain-side: the pad's server trigger is
tiny (~16×16u, elevated 8–24u), SMALLER than waypoint reach/advance radii — both followers
steer at the PAD CENTER while pad-side of a Teleport leg (`teleport_pad_target` in nav.rs,
same guard in `Zb2Route::pursue_target`); the server snap lands the bot at the dest node and
normal advance resumes (watchdogs read the jump as instant progress, not a stall).

**Rescue pass**: `rescue_stranded_spawns` (RESCUE_MAX_FALL=384 vs the universal 256) links
ONLY still-stranded spawn-bearing components to the play component, one shortest validated
jump-down each — a no-op on all q2dm*. Dormant on base64 too (hull-rest sampling fixed it),
kept as the safety net for the next custom map.

**Live-run gotcha**: `spawn-to-point --map X` skips the server-map preflight match — if the
server rotates mid-session the bot drives map-X routes on the wrong geometry and wedges at
nonsense coordinates. Check `qbots status` before interpreting a bad run.

## Nav-node Z, spacing, and cache invalidation (Plan 75, VERIFIED)

- **A nav-node origin sits at `floor_z + 24.0`** (`navgraph.rs:2016`; `HULL_MINS[2] == -24.0`) —
  it is NOT a floor height. Every z comparison must name its reference plane (origin / floor /
  eye): the jump-edge drop is measured floor-to-floor as `(an[2] + HULL_MINS[2]) - floor_z`
  (T6). The offset is not uniform: swim nodes `SWIM_HULL_MINS[2] == -12.0`; teleporter
  (`tr.endpos[2] + 24.0`) and lift (`add_lift`) nodes are other origin producers; hull-rest
  nodes sit above by `HULL_REST_MAX`. Story: pitfalls "A node origin sits 24 u above the floor".
- **`world::validate_spacing` is the single source of truth for spacing rejection** (T25):
  three-way (NaN / infinite / below-min — `!(v >= MIN)` alone lets +inf through), `MIN_SPACING =
  4.0` (cell-count math: 1.0 on an 8k map ≈ 64M columns ≈ 1 GB). CLI parsers, library guards,
  and the tools binaries all route through it so every door speaks the same sentence. Same
  shape as the "safety fixes must land in BOTH nav builders" / "hand-rolled duplicate lost a
  heuristic term" pitfalls.
- **Cache invalidation is a RESULT rule, not an input rule**: the mapcache fingerprint hashes
  INPUTS (BSP + `STEP`/`JUMP_SPACING`/etc.) but the cache serializes the algorithm's RESULT
  (`jump_triples`, node positions…). A v26 cache loads cleanly under v27 code with every spurious
  edge intact — any change to what the algorithm COMPUTES must bump `VERSION` (v27: jump drop
  floor-to-floor; v28: `MASK_PLAYERSOLID` movement traces), and regeneration must be re-measured
  per map, not assumed from the version delta.
