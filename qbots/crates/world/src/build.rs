//! Consolidated BSP → collision model → nav graph build pipeline (Plan 18 T1).
//!
//! Before this, `scenario.rs` and `supervisor.rs` each duplicated the
//! `Bsp::load` → `CollisionModel::from_bsp` → `NavGraph::generate` → `seed_spawns` →
//! `detect_jump_edges` → `spawns_in_largest_component` sequence with independently
//! drifting spacing literals. One function, one set of constants.

use std::path::Path;
use std::sync::Arc;

use crate::bsp::{Bsp, BspEntity};
use crate::collision::CollisionModel;
use crate::mapcache::{self, Fingerprint};
use crate::navgraph::NavGraph;

/// Grid spacing (units) for `NavGraph::generate`'s waypoint sampling.
pub const GRID_SPACING: f32 = 24.0;
/// Max probe distance (units) for `NavGraph::detect_jump_edges`'s ledge-drop search.
pub const JUMP_SPACING: f32 = 64.0;
/// Smallest grid spacing [`NavGraph::generate`] will accept (Plan 75 T25/F41h). Two
/// reasons, both load-bearing:
///  - **Hull scale:** a player hull is ~32 units wide; a grid finer than a few units
///    samples the same walkable floor into cells the movement code can never tell
///    apart — pure combinatorial cost, zero behavioral gain.
///  - **Cell count:** the column loop materialises `(Δx/s)·(Δy/s)` entries. At 1.0 on
///    an 8k-unit map that is ~64M columns ≈ 1 GB for `columns` alone plus 64M floor
///    probes — a hang that looks identical from the outside to the infinite loop this
///    floor exists to prevent. 4.0 (~4M columns, ~64 MB, minutes) sits BELOW every
///    deliberate grid in the codebase (gridscan 24/16/12, navmesh heightfield 8,
///    [`GRID_SPACING`] 24), so no diagnostic use is broken by it.
pub const MIN_SPACING: f32 = 4.0;
/// Max horizontal distance (units) for `NavGraph::bridge_components` to stitch two
/// disconnected-but-walkable fragments. Must be large enough to span the widest
/// inter-component staircase gap in q2dm* maps. q2dm1 has at least one winding
/// staircase whose endpoints land in different grid columns ~160–200u apart —
/// BRIDGE_HDIST=128 misses that gap, leaving 2 major components disconnected.
/// 256u bridges the real winding staircase while the floor-existence check inside
/// `walkable_stair` still rejects false long-range cross-floor shortcuts.
/// Must stay in the cache fingerprint so changing it auto-invalidates stale caches.
pub const BRIDGE_HDIST: f32 = 256.0;
/// Max horizontal span (units) for a hull-blocked edge to survive
/// `NavGraph::prune_long_blocked_edges`. Real q2dm1 staircase flights are climbed via
/// short hull-blocked edges (hd ≲ 136); longer hull-blocked edges are false bridges
/// that `walkable_stair` accepted by sampling surfaces across open space — the bot
/// cannot follow them with straight-line steering. 144u keeps real flights, drops the
/// node-10300-style false hubs (hd 187-255). In the cache fingerprint.
pub const PRUNE_MAX_HD: f32 = 144.0;
// The old `ELEVATOR_PENALTY` (5000u A* cost on every lift edge) is DELETED (Plan 31): the
// traversal executor now waits clear of an occupied shaft, backs off a pinned lift, and steps
// off promptly — so lifts carry their honest travel cost and A* uses them like a human would.

/// Everything a caller needs after building a map's nav graph: the parsed BSP
/// (for spawn points / entity lookups), the collision model (for traces/LOS),
/// the finished graph, and the seeding/connectivity counters for logging.
pub struct MapNavBuild {
    pub bsp: Bsp,
    pub cm: Arc<CollisionModel>,
    pub graph: NavGraph,
    pub spawn_origins: Vec<[f32; 3]>,
    pub seeded: usize,
    pub added_jumps: usize,
    pub in_largest: usize,
    pub total_spawns: usize,
    /// Nodes in the largest connected component — used for bot roaming.
    pub largest: Vec<usize>,
}

/// Subdirectory name for a given grid spacing, so each spacing keeps its own cache
/// (`data/mapcache/12/q2dm1.qnav`). Lets us flip `--spacing` without clobbering or
/// re-version-bumping. Formats `12.0` as `"12"`, `22.5` as `"22.5"`.
pub fn spacing_subdir(spacing: f32) -> String {
    let s = format!("{spacing}");
    s.trim_end_matches(".0").to_string()
}

/// Validate a grid spacing before ANY path derives from it (Plan 75 T25/F41h).
///
/// Three distinct rejections, so the operator is never told "invalid value" about
/// input that parsed perfectly fine as an f32: NaN and ±inf — which [`spacing_subdir`]
/// would happily turn into an orphan `NaN/`/`inf/` cache dir, and which slip past a
/// bare `>= MIN` comparison because `inf >= MIN` is TRUE — and finite-but-below
/// [`MIN_SPACING`]. The qbots CLI parser and the library doors ([`cached_map_nav`],
/// [`generate_map_nav`], and [`NavGraph::generate`]'s assert for direct callers) all
/// route through here so the rejection sentence is one.
pub fn validate_spacing(spacing: f32) -> Result<(), String> {
    if spacing.is_nan() {
        return Err(format!(
            "spacing is NaN; must be a finite number >= {MIN_SPACING}"
        ));
    }
    if spacing.is_infinite() {
        return Err(format!(
            "spacing is infinite; must be a finite number >= {MIN_SPACING}"
        ));
    }
    if spacing < MIN_SPACING {
        return Err(format!(
            "spacing {spacing} is below the minimum {MIN_SPACING}: a non-positive or \
             sub-minimum spacing leaves the grid sample loop unable to advance sanely \
             (a hang, or a silently-degenerate graph)"
        ));
    }
    Ok(())
}

/// Like `generate_map_nav` but checks `cache_dir/<spacing>/<map>.qnav` first. On a cache
/// hit, graph generation is skipped entirely — BSP load + CM build still happen
/// (needed for collision traces at runtime). On a miss or a stale fingerprint,
/// generates live, saves the cache, and logs a one-liner either way.
///
/// `cache_dir` is typically `./data/mapcache`; pass `None` to skip cache I/O. `spacing` is
/// the grid spacing the graph is generated at (use `GRID_SPACING` for the default 24u).
pub fn cached_map_nav(
    baseq2: &Path,
    map: &str,
    cache_dir: Option<&Path>,
    spacing: f32,
) -> Result<MapNavBuild, String> {
    // Plan 75 T25/F41h: before anything derives a path from `spacing` — a NaN spacing
    // would otherwise look up (or create) an orphan `data/mapcache/NaN/` dir, and this
    // door is load-only: on a cache miss it returns Err without ever reaching
    // NavGraph::generate's assert, so the guard has to live here too.
    validate_spacing(spacing)?;
    let bsp = Bsp::load(baseq2, map)?;
    let cm = Arc::new(CollisionModel::from_bsp(&bsp));
    let spawn_origins: Vec<[f32; 3]> = bsp.spawn_points().iter().map(|s| s.origin).collect();
    let fp = Fingerprint::from_bsp(&bsp, spacing);

    // Try the disk cache if a directory was provided (per-spacing subdir).
    if let Some(dir) = cache_dir {
        let cache_path = dir
            .join(spacing_subdir(spacing))
            .join(format!("{map}.qnav"));
        if let Some(cached_graph) = mapcache::load(&cache_path, &fp) {
            let seeded = 0; // graph already has spawn nodes baked in from the prior run
            let added_jumps = 0;
            let (in_largest, total_spawns) =
                cached_graph.spawns_in_largest_component(&spawn_origins);
            let largest = cached_graph.largest_spawn_component(&spawn_origins);
            tracing::info!(
                map,
                nodes = cached_graph.node_count(),
                edges = cached_graph.edge_count(),
                "nav graph: loaded from cache"
            );
            return Ok(MapNavBuild {
                bsp,
                cm,
                graph: cached_graph,
                spawn_origins,
                seeded,
                added_jumps,
                in_largest,
                total_spawns,
                largest,
            });
        }
    }

    // Load-only: nav graphs are generated AHEAD of time with `generate-map-cache`, NEVER on
    // demand. A scenario runs `run_scenario` once per bot, so generating here meant N
    // concurrent regenerations of the same graph plus a cache-file write race. Instead, fail
    // with a clear instruction so the user generates the cache once, up front.
    let sp = spacing_subdir(spacing);
    Err(format!(
        "no fresh nav-graph cache for '{map}' at spacing {sp}. Generate it first:\n  \
         qbots generate-map-cache --map {map} --spacing {sp}"
    ))
}

/// Run the full build pipeline for `map` under `baseq2`: load the BSP, build the
/// collision model, sample the nav graph, seed DM spawns as nodes, and detect
/// ledge-drop jump edges. Returns `Err` only on load/parse failure or a BSP with
/// no models — never partial output.
pub fn generate_map_nav(baseq2: &Path, map: &str, spacing: f32) -> Result<MapNavBuild, String> {
    // Plan 75 T25/F41h: this fn already has a Result channel and its caller names the
    // map — bad spacing returns Err here rather than tripping generate's assert, so a
    // bad spacing in a batch is a reported failure, not a panic (neckbeard's design
    // review). The assert in NavGraph::generate stays for its DIRECT callers.
    validate_spacing(spacing)?;
    let bsp = Bsp::load(baseq2, map)?;
    let cm = Arc::new(CollisionModel::from_bsp(&bsp));

    let bounds = {
        let model = bsp
            .models
            .first()
            .ok_or_else(|| format!("BSP for '{map}' has no models"))?;
        (model.mins, model.maxs)
    };

    let spawn_origins: Vec<[f32; 3]> = bsp.spawn_points().iter().map(|s| s.origin).collect();

    let mut graph = NavGraph::generate(&cm, bounds, spacing);
    let seeded = graph.seed_spawns(&cm, &spawn_origins);
    add_elevator_edges(&mut graph, &cm, &bsp);
    add_train_edges(&mut graph, &cm, &bsp);
    let ladders = add_ladder_edges(&mut graph, &cm, &bsp);
    tracing::info!(map, ladders, "added ladder climb edges");
    graph.bridge_components(&cm, BRIDGE_HDIST);
    // `QBOTS_NO_PRUNE=1` skips the false-edge prune — a diagnostic for connectivity work
    // (Plan 35): if a map's spawn fragmentation persists with the prune off, the cause is in
    // generation/bridging, not the prune. (q2dm3: still 3-way split with it off.)
    let pruned = if std::env::var("QBOTS_NO_PRUNE").is_ok() {
        tracing::warn!(
            map,
            "QBOTS_NO_PRUNE set — skipping false-edge prune (diagnostic)"
        );
        0
    } else {
        graph.prune_long_blocked_edges(&cm, PRUNE_MAX_HD)
    };
    tracing::info!(map, pruned, "pruned long hull-blocked false edges");
    // Teleporter edges AFTER the prune: a teleport is a server-side snap with no
    // walkable line, so it must never face the hull-line prune (it is also marked
    // trustworthy in the classifier as a second line of defense). Plan 52.
    let teleporters = add_teleporter_edges(&mut graph, &cm, &bsp);
    if teleporters > 0 {
        tracing::info!(map, teleporters, "added teleporter edges");
    }
    let added_jumps = graph.detect_jump_edges(&cm, JUMP_SPACING);
    // Fuse vertically-stacked floor components that connect only by a drop-off (q2dm3's
    // floors + the quad ledge) — a near-vertical jump-down detect_jump_edges' short probe
    // misses (Plan 42). Tight horizontal radius so only genuine vertical drops link.
    let jump_bridged =
        graph.bridge_components_via_jump(&cm, JUMP_BRIDGE_HDIST, JUMP_BRIDGE_MAX_FALL, 6);
    tracing::info!(
        map,
        jump_bridged,
        "bridged stacked floors via jump-down links"
    );
    // Deep-drop rescue for spawn-bearing components the normal cap couldn't reach
    // (Plan 52, base64). Self-gating: returns 0 when every spawn already connects.
    let rescued =
        graph.rescue_stranded_spawns(&cm, JUMP_BRIDGE_HDIST, RESCUE_MAX_FALL, &spawn_origins);
    if rescued > 0 {
        tracing::info!(
            map,
            rescued,
            "rescued stranded spawn components via deep jump-down links"
        );
    }
    // Leap-mounted ladders LAST: a one-way edge up must not make a storey look connected
    // to the undirected passes above before they have added its way down (Plan 76 T6).
    let leaps = add_ladder_leap_edges(&mut graph, &cm, &bsp);
    if leaps > 0 {
        tracing::info!(map, leaps, "added leap-mounted ladder edges");
    }
    let hops = graph.type_riser_hops(&cm);
    tracing::info!(map, hops, "typed uphill walk edges that need a jump");
    let (in_largest, total_spawns) = graph.spawns_in_largest_component(&spawn_origins);
    let largest = graph.largest_spawn_component(&spawn_origins);

    Ok(MapNavBuild {
        bsp,
        cm,
        graph,
        spawn_origins,
        seeded,
        added_jumps,
        in_largest,
        total_spawns,
        largest,
    })
}

/// Parse `func_plat` (elevator) entities from the BSP and add nav nodes at the
/// platform's top and bottom travel positions. Each elevator gets two nodes (top
/// and bottom of its travel path) wired together and connected to nearby walkable
/// nodes so the pathfinder can plan "ride the elevator" routes.
///
/// Q2DM maps that have no walkable staircase between two floor levels use
/// `func_plat` as the ONLY vertical connector. Without this, the lower indoor
/// areas are permanently disconnected from the upper outdoor areas.
///
/// Returns the number of elevator edge-pairs added (each pair = 1 top↔bottom edge
/// plus however many edges connected those nodes to their local nav graphs).
pub fn add_elevator_edges(graph: &mut NavGraph, cm: &CollisionModel, bsp: &Bsp) -> usize {
    let mut added = 0;
    // `func_plat`: auto-lowering platform, rests at top, travels down.
    for entity in bsp.find_class("func_plat") {
        if let Some(n) = try_add_plat(graph, cm, bsp, entity) {
            added += n;
        }
    }
    // `func_door` used as a vertical lift (angle -1 = up, -2 = down). Geometrically
    // identical to a plat for nav: the brush's top surface occupies two z-levels.
    // Horizontal doors are skipped — their doorway floor lives in world model 0 and
    // is already sampled, so they never fragment the graph.
    for entity in bsp.find_class("func_door") {
        if let Some(n) = try_add_vertical_door(graph, cm, bsp, entity) {
            added += n;
        }
    }
    added
}

/// Resolve an entity's `"model" "*N"` field to its inline BSP model.
fn entity_model<'a>(bsp: &'a Bsp, entity: &BspEntity) -> Option<&'a crate::bsp::Model> {
    let model_idx: usize = entity
        .fields
        .get("model")
        .and_then(|s| s.strip_prefix('*'))
        .and_then(|s| s.trim().parse().ok())?;
    bsp.models.get(model_idx)
}

/// Resolve an entity's `"model" "*N"` field to the inline-model index `N` (Plan 42).
fn entity_model_index(entity: &BspEntity) -> Option<u32> {
    entity
        .fields
        .get("model")
        .and_then(|s| s.strip_prefix('*'))
        .and_then(|s| s.trim().parse().ok())
}

/// Horizontal radius (units) within which a moving-platform path endpoint connects to
/// existing walkable nodes (the board / dismount ledges). Plan 42. In the cache via VERSION.
pub const TRAIN_BOARD_RADIUS: f32 = 144.0;
/// Max vertical offset (units) between a candidate ride-surface height and the boarding-ledge
/// node ([`nearest_ground`], Plan 43/35) — you board at the platform-top height. In cache via VERSION.
pub const TRAIN_RIDE_DZ: f32 = 44.0;
/// Max height difference (units) between a train ride's board and dismount ledges — the platform
/// top is one level as it travels, so a pair straddling two heights isn't one ride. In cache via VERSION.
pub const TRAIN_SURFACE_DZ: f32 = 48.0;
/// Max horizontal offset (units) for a vertical jump-down floor bridge
/// ([`NavGraph::bridge_components_via_jump`], Plan 42). Tight — only near-vertical drops
/// between stacked floors link, never a horizontal false bridge. In the cache via VERSION.
/// 80 → 104 (Plan 35 T3): q2dm6's spawn-floor ↔ pit junction sits at 96u horizontal; the
/// launch/fall traces (now hop-height-aware) still validate every candidate.
pub const JUMP_BRIDGE_HDIST: f32 = 104.0;
/// Max fall height (units) for a vertical jump-down floor bridge (Plan 42). q2dm3's largest
/// stacked-floor drop (mid floor → lower) is ~144; the quad ledge drop is larger. 256 covers
/// them while staying within a survivable Q2 fall. In the cache via VERSION.
pub const JUMP_BRIDGE_MAX_FALL: f32 = 256.0;
/// Max fall height (units) for the **spawn-rescue** jump pass
/// ([`NavGraph::rescue_stranded_spawns`], Plan 52). Deeper than [`JUMP_BRIDGE_MAX_FALL`]
/// (minor fall damage), so it is used ONLY to link a spawn-bearing component that is still
/// stranded after normal bridging to the play component — a no-op on maps whose spawns
/// already connect (all q2dm*). base64's grenade-launcher room exits via a ~288u floor
/// shaft; 384 covers it with margin while staying well within a survivable Q2 fall.
/// In the cache via VERSION.
pub const RESCUE_MAX_FALL: f32 = 384.0;

/// Follow a `func_train`'s `path_corner` chain from its `target`, returning corner origins
/// in path order. Stops when the chain loops back on itself or a corner is missing; caps
/// iterations so a malformed map can't loop forever. (`g_func.c` train_next, `target` →
/// `targetname` links; the corner origin is the train's MIN-corner destination — see
/// `try_add_train`.)
fn train_corners(bsp: &Bsp, entity: &BspEntity) -> Vec<[f32; 3]> {
    use std::collections::{HashMap, HashSet};
    let mut by_name: HashMap<&str, &BspEntity> = HashMap::new();
    for e in &bsp.entities {
        if e.classname == "path_corner" {
            if let Some(tn) = e.fields.get("targetname") {
                by_name.insert(tn.as_str(), e);
            }
        }
    }
    let mut corners = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut cur = entity.fields.get("target").map(String::as_str);
    while let Some(name) = cur {
        if !seen.insert(name.to_string()) {
            break; // loop closed
        }
        let Some(c) = by_name.get(name) else { break };
        if let Some(o) = c.origin() {
            corners.push(o);
        }
        cur = c.fields.get("target").map(String::as_str);
        if corners.len() > 64 {
            break;
        }
    }
    corners
}

/// Add `EdgeKind::Ride` edges for every `func_train` moving platform (Plan 42).
///
/// A `func_train` carries a player along a `path_corner` loop. For nav we place a
/// platform-top "stand" node at each corner and link consecutive corners with ride edges
/// (the carry), then wire each stand node to nearby walkable ground (the board / dismount
/// ledges). The standable top is derived from Q2's positioning rule: `train_next` sets the
/// train so its **min corner** sits at the path_corner (`g_func.c:2310`, "targets origin
/// specifies the min point of the train"), so when the train rests at corner `C` the
/// brush spans `[C, C + size]` and its walkable top is `C.z + size.z`; the bot origin is
/// that `+ 24` (hull mins.z = −24), and the XY center is `C.xy + size.xy/2`.
///
/// Returns the number of edges added (ride + board/dismount walk edges).
pub fn add_train_edges(graph: &mut NavGraph, cm: &CollisionModel, bsp: &Bsp) -> usize {
    let mut added = 0;
    for entity in bsp.find_class("func_train") {
        added += try_add_train(graph, cm, bsp, entity).unwrap_or(0);
    }
    added
}

fn try_add_train(
    graph: &mut NavGraph,
    _cm: &CollisionModel,
    bsp: &Bsp,
    entity: &BspEntity,
) -> Option<usize> {
    use crate::navgraph::RideInfo;
    let model = entity_model(bsp, entity)?;
    let model_index = entity_model_index(entity)?;
    let size = [
        model.maxs[0] - model.mins[0],
        model.maxs[1] - model.mins[1],
        model.maxs[2] - model.mins[2],
    ];
    let corners = train_corners(bsp, entity);
    if corners.len() < 2 {
        return None;
    }

    // Per corner, the platform's wire entity origin when it rests there is `corner - mins`
    // (Q2 train_next, `g_func.c:2310`) — the brain matches the live entity against this.
    let ent_origin: Vec<[f32; 3]> = corners
        .iter()
        .map(|c| {
            [
                c[0] - model.mins[0],
                c[1] - model.mins[1],
                c[2] - model.mins[2],
            ]
        })
        .collect();

    // The standable DECK of a func_train differs by map and is NOT always the brush bbox top:
    //   - q2dm3 loop trains (*3/*4): deck = brush top (`corner.z + size.z` ≈ z9 — solid platforms
    //     rising out of the lava).
    //   - q2dm3 central quad train (*10): deck = CORNER level (`corner.z` ≈ z216) — the brush is a
    //     deck with TALL rails whose bbox top is z≈410, but you walk on the deck at the corner.
    // The model bbox top alone can't tell these apart, so we try BOTH heights and keep whichever
    // finds reachable ground adjacent to the path. (User-confirmed *10 route: board from the z216
    // spawn ledge at the far corner, ride sitting still, jump off onto the quad ledge z224. So the
    // corner-level edge for *10 is REAL — board z216 → quad z224 — not the bbox-top z424 ledges.)
    let mut rides = 0;
    for top_mode in [false, true] {
        // Surface offset above the corner: 0 = deck at corner level, size.z = deck at brush top.
        let surf = if top_mode { size[2] } else { 0.0 };
        // Constant offset from the train's live wire origin (`corner - mins`) to its standable
        // top-center, used by the brain to track the moving top (Plan 43): for a corner `c`,
        // top-center = `[c.x+sx/2, c.y+sy/2, c.z+surf+24]` and wire origin = `c - mins`.
        let stand_offset = [
            size[0] / 2.0 + model.mins[0],
            size[1] / 2.0 + model.mins[1],
            surf + 24.0 + model.mins[2],
        ];
        // (corner index, ground node) for corners with adjacent ground at this ride height.
        let board: Vec<(usize, usize)> = corners
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let probe = [
                    c[0] + size[0] / 2.0,
                    c[1] + size[1] / 2.0,
                    c[2] + surf + 24.0,
                ];
                nearest_ground(graph, probe, TRAIN_BOARD_RADIUS, TRAIN_RIDE_DZ).map(|n| (i, n))
            })
            .collect();

        for a in 0..board.len() {
            for b in (a + 1)..board.len() {
                let (ci_a, na) = board[a];
                let (ci_b, nb) = board[b];
                if na == nb || graph.neighbors(na).iter().any(|&(x, _)| x == nb) {
                    continue; // same ledge, or already (walk/ride)-connected → skip
                }
                // Board & dismount must sit at a consistent height — the platform top is one
                // level as it travels, so a pair straddling two heights isn't one ride.
                if (graph.nodes[na][2] - graph.nodes[nb][2]).abs() > TRAIN_SURFACE_DZ {
                    continue;
                }
                let cost = dist3(graph.nodes[na], graph.nodes[nb]);
                graph.add_ride_edge(
                    na,
                    nb,
                    cost,
                    RideInfo {
                        board: graph.nodes[na],
                        far: graph.nodes[nb],
                        dismount: graph.nodes[nb],
                        model_index,
                        vertical: false,
                        board_ent: ent_origin[ci_a],
                        far_ent: ent_origin[ci_b],
                        ladder: false,
                        mount: crate::navgraph::LadderMount::Walk,
                        stand_offset,
                    },
                );
                rides += 1;
            }
        }
    }

    tracing::info!(
        model = model_index,
        corners = corners.len(),
        ride_edges = rides,
        "func_train ride edges added"
    );
    Some(rides)
}

/// Nearest existing walkable node to `pos` within `max_h` HORIZONTAL and `max_dz` vertical
/// (Plan 43). Minimizes horizontal distance within the dz gate — used to anchor a train's
/// board/dismount to the pit-edge ledge at platform height.
fn nearest_ground(graph: &NavGraph, pos: [f32; 3], max_h: f32, max_dz: f32) -> Option<usize> {
    let mut best = None;
    let mut best_d2 = max_h * max_h;
    for (i, n) in graph.nodes.iter().enumerate() {
        if (n[2] - pos[2]).abs() > max_dz {
            continue;
        }
        let dh2 = (n[0] - pos[0]).powi(2) + (n[1] - pos[1]).powi(2);
        if dh2 < best_d2 {
            best_d2 = dh2;
            best = Some(i);
        }
    }
    best
}

/// Like [`nearest_ground`] but minimizes **3-D** distance within the gates (Plan 35). Used to
/// anchor a ladder's base/top to the floor at the RIGHT HEIGHT — a ladder top must snap to the
/// top-floor ledge, never a horizontally-closer mid-height node (which makes the bot top out early).
fn nearest_ground_3d(graph: &NavGraph, pos: [f32; 3], max_h: f32, max_dz: f32) -> Option<usize> {
    let mut best = None;
    let mut best_d2 = f32::MAX;
    for (i, n) in graph.nodes.iter().enumerate() {
        let dz = n[2] - pos[2];
        if dz.abs() > max_dz {
            continue;
        }
        let dh2 = (n[0] - pos[0]).powi(2) + (n[1] - pos[1]).powi(2);
        if dh2 > max_h * max_h {
            continue;
        }
        let d2 = dh2 + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best = Some(i);
        }
    }
    best
}

/// `CONTENTS_LADDER` (`files.h:368`) — a climbable brush volume.
const CONTENTS_LADDER: i32 = 0x2000_0000;
/// Horizontal radius (units) to find the floor node adjacent to a ladder's base/top. In cache via VERSION.
pub const LADDER_RADIUS: f32 = 96.0;
/// Vertical tolerance (units) when matching a ladder's base/top to a floor node. In cache via VERSION.
pub const LADDER_DZ: f32 = 56.0;

/// Axis-aligned bounding boxes of every `CONTENTS_LADDER` brush (Plan 35). A brush is an
/// intersection of half-spaces; the six axial planes give the AABB (`normal` ±1 on an axis →
/// `dist` is that face). Non-axial (bevel) planes are ignored.
fn ladder_aabbs(bsp: &Bsp) -> Vec<([f32; 3], [f32; 3])> {
    let mut out = Vec::new();
    for b in &bsp.brushes {
        if b.contents & CONTENTS_LADDER == 0 {
            continue;
        }
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for s in b.firstside..(b.firstside + b.numsides) {
            let Some(side) = bsp.brushsides.get(s as usize) else {
                continue;
            };
            let Some(pl) = bsp.planes.get(side.planenum as usize) else {
                continue;
            };
            for ax in 0..3 {
                if pl.normal[ax] > 0.99 {
                    mx[ax] = pl.dist;
                } else if pl.normal[ax] < -0.99 {
                    mn[ax] = -pl.dist;
                }
            }
        }
        if mn.iter().all(|v| v.is_finite()) && mx.iter().all(|v| v.is_finite()) {
            out.push((mn, mx));
        }
    }
    out
}

/// Add ladder climb edges (Plan 35). Each `CONTENTS_LADDER` brush connects a lower floor to an
/// upper one; our nav otherwise ignores ladders, leaving the upper level (q2dm3's comp0, the
/// quad/railgun overlook) cut off from the spawn floors. For each ladder, find the walkable
/// floor node adjacent to its base and to its top, and add a vertical **ladder** ride edge
/// (the brain hugs the ladder + presses `up` to climb). Returns the number of edges added.
pub fn add_ladder_edges(graph: &mut NavGraph, cm: &CollisionModel, bsp: &Bsp) -> usize {
    let mut added = 0;
    for (mn, mx) in ladder_aabbs(bsp) {
        let cx = (mn[0] + mx[0]) / 2.0;
        let cy = (mn[1] + mx[1]) / 2.0;
        let bottom = nearest_ground_3d(graph, [cx, cy, mn[2] + 24.0], LADDER_RADIUS, LADDER_DZ);
        let top = nearest_ground_3d(graph, [cx, cy, mx[2] + 24.0], LADDER_RADIUS, LADDER_DZ);
        let Some(top) = top else {
            continue;
        };
        let center = [cx, cy, (mn[2] + mx[2]) / 2.0];
        let cost = (mx[2] - mn[2]).abs();
        let info = |board: [f32; 3], far: [f32; 3], mount| crate::navgraph::RideInfo {
            board,
            far,
            dismount: far,
            model_index: 0,
            vertical: true,
            board_ent: center,
            far_ent: center,
            ladder: true,
            mount,
            stand_offset: [0.0; 3],
        };
        let Some(bottom) = bottom else {
            // No floor node at the ladder's foot. Before Plan 76 T6 that meant "no edge" —
            // and two such ladders were the only way up to a spawn tier.
            // A LEAP mount is tried later, by `add_ladder_leap_edges`, once the drop passes
            // have run — see there for why.
            if let Some(m) = hang_mount(graph, cm, mn, mx, top) {
                let far = graph.nodes[top];
                let board = m.spot;
                graph.add_ride_edge(m.board, top, cost, info(board, far, m.mount));
                added += 1;
                tracing::info!(
                    center = ?[cx as i32, cy as i32, center[2] as i32],
                    z = ?[mn[2] as i32, mx[2] as i32],
                    board = ?[board[0] as i32, board[1] as i32, board[2] as i32],
                    mount = ?m.mount,
                    "ladder climb edge added (jump mount)"
                );
            }
            continue;
        };
        if bottom == top || graph.neighbors(bottom).iter().any(|&(x, _)| x == top) {
            continue;
        }
        let (board, far) = (graph.nodes[bottom], graph.nodes[top]);
        graph.add_ride_edge(
            bottom,
            top,
            cost,
            info(board, far, crate::navgraph::LadderMount::Walk),
        );
        added += 1;
        tracing::info!(
            center = ?[cx as i32, cy as i32, ((mn[2] + mx[2]) / 2.0) as i32],
            z = ?[mn[2] as i32, mx[2] as i32],
            "ladder climb edge added"
        );
    }
    added
}

/// Player jump launch speed and gravity (`vendor/yquake2/src/common/pmove.c`, the
/// `pml.velocity[2] += 270` in `PM_CheckJump`; `sv_gravity` 800, `game/g_spawn.c`) and the
/// ground speed cap (`pm_maxspeed = 300`). Used only to sanity-check a ladder leap's arc.
const JUMP_SPEED: f32 = 270.0;
const GRAVITY: f32 = 800.0;
const RUN_SPEED: f32 = 300.0;
/// Standing-jump apex at the 33 ms command step the bots send (gravity is applied before the
/// move each frame, so the apex is lower than the continuous 45.6 u): ~41 u.
const JUMP_APEX: f32 = 41.0;
/// How far outside the ladder face the hanging-mount spot stands (face → hull edge). Under
/// the brush a jump only bumps its underside; flush against the face leaves no room to rise.
const HANG_STANDOFF: f32 = 6.0;
/// Distance band (units) from a hang spot to the node its ladder leg starts at — far enough
/// out that a bot waiting there is clear of the ladder.
const HANG_QUEUE_MIN: f32 = 56.0;
const HANG_QUEUE_MAX: f32 = 128.0;
/// Hull half-width.
const HULL_HALF: f32 = 16.0;
/// A leap's board node may be at most this far from the ladder face, along its normal.
const LEAP_MAX_ALONG: f32 = 176.0;
/// ... and the walk from the board node to the lip at most this long.
const LEAP_MAX_RUN: f32 = 64.0;

/// Where and how to get onto a ladder that has no floor node at its foot.
struct JumpMount {
    board: usize,
    mount: crate::navgraph::LadderMount,
    /// Where the mount itself happens: the standing spot of a hang, the board node of a leap.
    spot: [f32; 3],
    /// Centre of the climbing face (XY) — where the hull's front meets the ladder.
    face: [f32; 2],
}

/// The ladder's climbing faces: `(outward normal, face centre)` for each vertical face that
/// looks AWAY from the exit ledge at `exit` — the executor climbs facing the exit with the
/// ladder in between — most squarely-away first.
fn climbing_faces(mn: [f32; 3], mx: [f32; 3], exit: [f32; 3]) -> Vec<([f32; 2], [f32; 2])> {
    let c = [(mn[0] + mx[0]) / 2.0, (mn[1] + mx[1]) / 2.0];
    let to_exit = [exit[0] - c[0], exit[1] - c[1]];
    let mut faces: Vec<([f32; 2], [f32; 2], f32)> = [
        ([1.0, 0.0], [mx[0], c[1]]),
        ([-1.0, 0.0], [mn[0], c[1]]),
        ([0.0, 1.0], [c[0], mx[1]]),
        ([0.0, -1.0], [c[0], mn[1]]),
    ]
    .into_iter()
    .map(|(n, f)| (n, f, n[0] * to_exit[0] + n[1] * to_exit[1]))
    .filter(|&(_, _, toward_exit)| toward_exit < 0.0)
    .collect();
    faces.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    faces.into_iter().map(|(n, f, _)| (n, f)).collect()
}

/// A **hang** mount for the ladder `mn..mx` whose top anchors at node `top` (Plan 76 T6): the
/// floor just outside a climbing face is close enough below the ladder's foot that a standing
/// jump lifts the hull into it.
fn hang_mount(
    graph: &mut NavGraph,
    cm: &CollisionModel,
    mn: [f32; 3],
    mx: [f32; 3],
    top: usize,
) -> Option<JumpMount> {
    use crate::collision::{MASK_PLAYERSOLID, MASK_SOLID, MASK_WATER};
    use crate::navgraph::{LadderMount, HULL_MAXS, HULL_MINS};
    let _ = mx;
    let zero = [0.0f32; 3];
    for (n, f) in climbing_faces(mn, mx, graph.nodes[top]) {
        let reach = HULL_HALF + HANG_STANDOFF;
        let (x, y) = (f[0] + n[0] * reach, f[1] + n[1] * reach);
        // Floor under the mount spot, searched from just above the ladder's foot.
        let from = [x, y, mn[2] + 8.0];
        let to = [x, y, mn[2] - (JUMP_APEX + 32.0 + 24.0 + 8.0)];
        let down = cm.trace(&from, &to, &zero, &zero, MASK_SOLID);
        if down.startsolid
            || down.fraction >= 1.0
            || crate::deadly::floor_is_deadly(cm, &down.endpos)
        {
            continue;
        }
        let origin = [x, y, down.endpos[2] + 24.0];
        // How far the hull top (origin + 32) sits below the ladder's foot.
        let gap = mn[2] - (origin[2] + HULL_MAXS[2]);
        // ≤ 0 would be a walk-in ladder (and would have had a foot node); the upper bound
        // leaves the hull a few units of overlap with the brush at the jump's apex.
        if gap <= 0.0 || gap > JUMP_APEX - 5.0 {
            continue;
        }
        if cm.point_contents(&origin) & MASK_WATER != 0 {
            continue;
        }
        let stand = cm.trace(&origin, &origin, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        let apex = [x, y, origin[2] + gap + 8.0];
        let rise = cm.trace(&origin, &apex, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        if stand.startsolid || rise.fraction < 1.0 {
            continue; // no room to stand, or no headroom to jump
        }
        // The leg starts at an existing node a little way off, with a clear straight walk to the
        // spot — NOT at the spot. Where a leg starts is where bots queue for it, and a bot
        // queueing under the ladder blocks the one trying to jump onto it.
        let entry = (0..graph.node_count())
            .filter_map(|i| {
                let p = graph.nodes[i];
                let d = ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt();
                let t = cm.trace(&p, &origin, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
                ((HANG_QUEUE_MIN..=HANG_QUEUE_MAX).contains(&d)
                    && (p[2] - origin[2]).abs() <= 4.0
                    && !t.startsolid
                    && t.fraction >= 1.0
                    && crate::deadly::segment_has_floor(cm, p, origin))
                .then_some((d, i))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let Some((_, board)) = entry else {
            continue; // a spot nothing walks to is no mount
        };
        return Some(JumpMount {
            board,
            // Push in as soon as the hull top is above the foot: the jump peaks ~41 u up and
            // air control is weak, so every 100 ms tick of forward counts.
            mount: LadderMount::Hang { rise: gap + 1.0 },
            spot: origin,
            face: f,
        });
    }
    None
}

/// A **leap** mount for the ladder `mn..mx` whose top anchors at node `top` (Plan 76 T6): an
/// existing dry node out along a climbing face's normal, from whose lip a running jump
/// reaches the face while the hull still overlaps the ladder. The nearest such node wins.
fn leap_mount(
    graph: &NavGraph,
    cm: &CollisionModel,
    mn: [f32; 3],
    mx: [f32; 3],
    top: usize,
) -> Option<JumpMount> {
    use crate::collision::MASK_PLAYERSOLID;
    use crate::navgraph::{LadderMount, HULL_MAXS, HULL_MINS, STEP};
    let mut best: Option<(f32, usize, f32, [f32; 2])> = None; // (along, node, run, face)
    for (n, f) in climbing_faces(mn, mx, graph.nodes[top]) {
        // Tangent along the face, and the half-width the board node may be off-centre by.
        let t = [-n[1], n[0]];
        let half_w = ((mx[0] - mn[0]) * t[0].abs() + (mx[1] - mn[1]) * t[1].abs()) / 2.0;
        for i in 0..graph.node_count() {
            if graph.is_water_node(i) {
                continue;
            }
            let p = graph.nodes[i];
            let v = [p[0] - f[0], p[1] - f[1]];
            let along = v[0] * n[0] + v[1] * n[1];
            let lateral = v[0] * t[0] + v[1] * t[1];
            if !(HULL_HALF + 24.0..=LEAP_MAX_ALONG).contains(&along) || lateral.abs() > half_w {
                continue;
            }
            // The hull must overlap the ladder somewhere on the way: not below its foot, not
            // above its head.
            if p[2] + HULL_MAXS[2] < mn[2] || p[2] > mx[2] - 32.0 {
                continue;
            }
            if best.is_some_and(|(a, _, _, _)| a <= along) {
                continue;
            }
            // Walk toward the face until the hull is no longer supported: that is the lip.
            let mut run = 0.0f32;
            let supported = |d: f32| {
                let q = [p[0] - n[0] * d, p[1] - n[1] * d, p[2] + 1.0];
                let below = [q[0], q[1], p[2] - STEP];
                let tr = cm.trace(&q, &below, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
                !tr.startsolid && tr.fraction < 1.0
            };
            while run + 4.0 <= LEAP_MAX_RUN && supported(run + 4.0) {
                run += 4.0;
            }
            if run + 4.0 > LEAP_MAX_RUN {
                continue; // no lip within reach: the floor carries on (not a gap)
            }
            // Ballistics from the lip at full speed until the hull's front meets the face.
            let air = along - run - HULL_HALF;
            let time = air / RUN_SPEED;
            let z = p[2] + JUMP_SPEED * time - 0.5 * GRAVITY * time * time;
            if air <= 0.0 || z + HULL_MAXS[2] < mn[2] + 8.0 || z + HULL_MINS[2] > mx[2] - 8.0 {
                continue;
            }
            // Nothing in the way at jump height (stop a unit short of the brush itself).
            let lift = [p[0] - n[0] * run, p[1] - n[1] * run, p[2] + JUMP_APEX];
            let contact = [
                f[0] + n[0] * (HULL_HALF + 1.0) + t[0] * lateral,
                f[1] + n[1] * (HULL_HALF + 1.0) + t[1] * lateral,
                p[2] + JUMP_APEX,
            ];
            let arc = cm.trace(&lift, &contact, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
            if arc.startsolid || arc.fraction < 1.0 {
                continue;
            }
            // The point on the face straight ahead of the node (it may be off-centre).
            best = Some((
                along,
                i,
                run,
                [f[0] + t[0] * lateral, f[1] + t[1] * lateral],
            ));
        }
    }
    best.map(|(_, board, run, face)| JumpMount {
        board,
        mount: LadderMount::Leap { run },
        spot: graph.nodes[board],
        face,
    })
}

/// Extra A\* cost on a leap edge, so a route with any ordinary way up is preferred to one
/// that jumps a gap onto a ladder.
const LEAP_COST: f32 = 400.0;

/// Add one-way **leap** edges for ladders that are still unanchored (Plan 76 T6): no floor
/// node at the foot, no hang mount. q2dm7's ladder to the upper storey rises out of a slime
/// moat and is mounted by a running jump from the bank — the only way up there.
///
/// Runs LATE, after the drop passes, for the reason teleporter edges do. `components()` and
/// the passes built on it (`bridge_components_via_jump`, `rescue_stranded_spawns`) group over
/// the UNDIRECTED graph: a one-way edge up into a storey makes that storey "connected", and
/// the passes then no longer add the jump-down links that are its only way back DOWN. Added
/// early, this edge fixed lower→upper on q2dm7 and broke upper→lower.
///
/// A leap crosses whatever the gap is over, so it is added only where it buys reachability:
/// if the board node can already reach the ladder's top, the ladder is an escape route out
/// of the pit (q2dm3's lava ladder at (944,224)), not a way up, and gets no edge.
pub fn add_ladder_leap_edges(graph: &mut NavGraph, cm: &CollisionModel, bsp: &Bsp) -> usize {
    let mut added = 0;
    for (mn, mx) in ladder_aabbs(bsp) {
        let cx = (mn[0] + mx[0]) / 2.0;
        let cy = (mn[1] + mx[1]) / 2.0;
        let center = [cx, cy, (mn[2] + mx[2]) / 2.0];
        let Some(top) = nearest_ground_3d(graph, [cx, cy, mx[2] + 24.0], LADDER_RADIUS, LADDER_DZ)
        else {
            continue;
        };
        // Already anchored by `add_ladder_edges` (a walk-in foot or a hang mount)?
        let anchored = graph.neighbors(top).iter().any(|&(nb, _)| {
            graph
                .ride_info(top, nb)
                .is_some_and(|i| i.ladder && i.board_ent == center)
        });
        if anchored {
            continue;
        }
        let Some(m) = leap_mount(graph, cm, mn, mx, top) else {
            continue;
        };
        if graph.reaches(m.board, top) {
            continue;
        }
        let (board, far) = (graph.nodes[m.board], graph.nodes[top]);
        graph.add_ride_edge_one_way(
            m.board,
            top,
            (mx[2] - mn[2]).abs() + LEAP_COST,
            crate::navgraph::RideInfo {
                board,
                far,
                dismount: far,
                model_index: 0,
                vertical: true,
                // For a leap the bot steers at the point on the climbing FACE straight ahead
                // of the board node, not the brush centre: that is where it lands on the
                // ladder, and the executor measures "have I arrived" against it.
                board_ent: [m.face[0], m.face[1], center[2]],
                far_ent: center,
                ladder: true,
                mount: m.mount,
                stand_offset: [0.0; 3],
            },
        );
        added += 1;
        tracing::info!(
            center = ?[cx as i32, cy as i32, center[2] as i32],
            z = ?[mn[2] as i32, mx[2] as i32],
            board = ?[board[0] as i32, board[1] as i32, board[2] as i32],
            mount = ?m.mount,
            "ladder climb edge added (leap mount, one-way)"
        );
    }
    added
}

/// Euclidean distance between two world points.
fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Fixed A* cost of a teleporter edge (Plan 52): the crossing itself is a near-instant
/// server-side snap, but a small non-zero cost keeps route lengths honest. In the cache
/// via VERSION.
pub const TELEPORT_COST: f32 = 32.0;

/// Parse teleporter pairs and add **one-way** [`crate::navgraph::EdgeKind::Teleport`]
/// edges (Plan 52).
///
/// Sources: point `misc_teleporter` pads (entity origin) and brush `trigger_teleport`
/// volumes (base-center of the inline model's bounds). Destinations:
/// `misc_teleporter_dest` / `info_teleport_destination`, matched `target` →
/// `targetname` (`g_misc.c` SP_misc_teleporter, `g_trigger.c` SP_trigger_teleport).
/// Both endpoints are ground-snapped, added as nodes, wired to nearby walkable nodes,
/// then linked pad → dest. Returns the number of teleporter edges added.
pub fn add_teleporter_edges(graph: &mut NavGraph, cm: &CollisionModel, bsp: &Bsp) -> usize {
    use std::collections::HashMap;
    // Destination table: targetname → origin.
    let mut dests: HashMap<&str, [f32; 3]> = HashMap::new();
    for e in &bsp.entities {
        if e.classname == "misc_teleporter_dest" || e.classname == "info_teleport_destination" {
            if let (Some(tn), Some(org)) = (e.fields.get("targetname"), e.origin()) {
                dests.insert(tn.as_str(), org);
            }
        }
    }
    if dests.is_empty() {
        return 0;
    }

    // Collect (pad position, target name) for both source forms.
    let mut sources: Vec<([f32; 3], &str)> = Vec::new();
    for e in bsp.find_class("misc_teleporter") {
        if let (Some(org), Some(t)) = (e.origin(), e.fields.get("target")) {
            sources.push((org, t.as_str()));
        }
    }
    for e in bsp.find_class("trigger_teleport") {
        let Some(t) = e.fields.get("target") else {
            continue;
        };
        let Some(model) = entity_model(bsp, e) else {
            continue;
        };
        // Walk-in trigger volume: snap from the base of its bounds.
        let base = [
            (model.mins[0] + model.maxs[0]) / 2.0,
            (model.mins[1] + model.maxs[1]) / 2.0,
            model.mins[2],
        ];
        sources.push((base, t.as_str()));
    }

    let mut added = 0;
    for (pad_org, target) in sources {
        let Some(&dest_org) = dests.get(target) else {
            tracing::warn!(target, "teleporter has no matching destination");
            continue;
        };
        let (Some(pad_node), Some(dest_node)) =
            (ground_node(cm, pad_org), ground_node(cm, dest_org))
        else {
            tracing::warn!(
                ?pad_org,
                ?dest_org,
                "teleporter endpoint has no floor below"
            );
            continue;
        };
        let pad_idx = graph.add_node(pad_node);
        let dest_idx = graph.add_node(dest_node);
        graph.connect_node_to_nearby(cm, pad_idx, 128.0);
        graph.connect_node_to_nearby(cm, dest_idx, 128.0);
        graph.add_teleport_edge(pad_idx, dest_idx, TELEPORT_COST);
        tracing::debug!(?pad_node, ?dest_node, target, "teleporter edge added");
        added += 1;
    }
    added
}

/// Ground-snap `pos`: point-trace down and return the standing origin (floor + 24u),
/// or `None` if there is no floor within 256u below or the start is inside solid.
fn ground_node(cm: &CollisionModel, pos: [f32; 3]) -> Option<[f32; 3]> {
    use crate::collision::MASK_SOLID;
    let top = [pos[0], pos[1], pos[2] + 16.0];
    let bot = [pos[0], pos[1], pos[2] - 256.0];
    // Plan 75 T7 — deliberately still MASK_SOLID. Like `floor_waypoints_multi`'s locator
    // this is a floor probe whose result becomes a node origin, not a hull test, so it is
    // left with the other floor locators rather than switched with the hull traces.
    let tr = cm.trace(&top, &bot, &[0.0; 3], &[0.0; 3], MASK_SOLID);
    if tr.startsolid || tr.fraction >= 1.0 {
        return None;
    }
    Some([pos[0], pos[1], tr.endpos[2] + 24.0])
}

/// Add a two-level vertical lift between top-surface world z-values `z_hi` and `z_lo`
/// at the brush's XY center: a nav node per level, an edge for the ride itself, and
/// trace-checked edges from each node to nearby walkable floor nodes. Returns the
/// number of edges added (≥1 for the ride). `label` is for the debug log.
#[allow(clippy::too_many_arguments)]
fn add_lift(
    graph: &mut NavGraph,
    cm: &CollisionModel,
    model: &crate::bsp::Model,
    model_index: u32,
    z_hi: f32,
    z_lo: f32,
    label: &str,
) -> usize {
    let cx = (model.mins[0] + model.maxs[0]) / 2.0;
    let cy = (model.mins[1] + model.maxs[1]) / 2.0;
    // Nav node = player origin = floor_surface_z + 24 (hull_mins.z = -24).
    let top_node = [cx, cy, z_hi + 24.0];
    let bot_node = [cx, cy, z_lo + 24.0];

    tracing::debug!(cx, cy, z_hi, z_lo, travel = z_hi - z_lo, "{label}");

    let top_idx = graph.add_node(top_node);
    let bot_idx = graph.add_node(bot_node);
    // A vertical RIDE edge (Plan 43): the brain walks onto the pad and is carried, instead of
    // trying to "walk" the impossible vertical edge. Honest cost = travel distance — the old
    // `ELEVATOR_PENALTY` deadlock-avoidance hack is GONE (Plan 31: the traversal executor now
    // waits clear of an occupied shaft and backs off a pinned lift, so lifts are used politely).
    graph.add_ride_edge(
        bot_idx,
        top_idx,
        (z_hi - z_lo).abs(),
        crate::navgraph::RideInfo {
            board: bot_node,
            far: top_node,
            dismount: top_node,
            model_index,
            vertical: true,
            // Vertical lifts never use entity detection (the bot's presence summons the pad),
            // so these are unused; the pad's own position is its wire origin if ever needed.
            board_ent: bot_node,
            far_ent: top_node,
            ladder: false,
            mount: crate::navgraph::LadderMount::Walk,
            stand_offset: [0.0; 3],
        },
    );
    let mut n = 1;
    // Generous radius (256 u): the platform may land away from sampled grid cells.
    n += graph.connect_node_to_nearby(cm, top_idx, 256.0);
    n += graph.connect_node_to_nearby(cm, bot_idx, 256.0);
    n
}

fn try_add_plat(
    graph: &mut NavGraph,
    cm: &CollisionModel,
    bsp: &Bsp,
    entity: &BspEntity,
) -> Option<usize> {
    let model = entity_model(bsp, entity)?;

    // Travel distance: the platform rests at the TOP in the BSP and travels DOWN.
    // `lip` is how much it protrudes at the bottom (default 8). If `height` is set
    // in the entity it overrides the default (model Z extent - lip).
    // (`g_func.c:SP_func_plat`, lines 822-837.)
    let lip: f32 = entity
        .fields
        .get("lip")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(8.0_f32);
    let travel: f32 = entity
        .fields
        .get("height")
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|&h| h > 0.0)
        .unwrap_or_else(|| (model.maxs[2] - model.mins[2]) - lip);

    if travel <= 0.0 {
        return None;
    }
    let model_index = entity_model_index(entity).unwrap_or(0);
    Some(add_lift(
        graph,
        cm,
        model,
        model_index,
        model.maxs[2],
        model.maxs[2] - travel,
        "func_plat elevator bridge",
    ))
}

fn try_add_vertical_door(
    graph: &mut NavGraph,
    cm: &CollisionModel,
    bsp: &Bsp,
    entity: &BspEntity,
) -> Option<usize> {
    // `angle` is the special move direction: -1 = up, -2 = down (`G_SetMovedir`,
    // g_utils.c:381). Anything else is a horizontal door — not a lift; skip it.
    let angle = entity
        .fields
        .get("angle")
        .and_then(|s| s.trim().parse::<f32>().ok());
    let dir = match angle {
        Some(a) if (a - -1.0).abs() < 0.5 => 1.0,  // opens UP
        Some(a) if (a - -2.0).abs() < 0.5 => -1.0, // opens DOWN
        _ => return None,
    };

    let model = entity_model(bsp, entity)?;

    // Travel = size_z - lip (lip default 8 for func_door, `g_func.c:1795-1813`).
    let lip: f32 = entity
        .fields
        .get("lip")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(8.0_f32);
    let travel = (model.maxs[2] - model.mins[2]) - lip;
    if travel <= 0.0 {
        return None;
    }

    // The brush's spawn bounds sit at one rest position; the top surface also occupies
    // `maxs[2] + dir*travel`. The two physical levels are independent of which one is
    // "open" (DOOR_START_OPEN only swaps the rest pose), so take the hi/lo of the pair.
    let other = model.maxs[2] + dir * travel;
    let z_hi = model.maxs[2].max(other);
    let z_lo = model.maxs[2].min(other);
    let model_index = entity_model_index(entity).unwrap_or(0);
    Some(add_lift(
        graph,
        cm,
        model,
        model_index,
        z_hi,
        z_lo,
        "func_door lift bridge",
    ))
}

/// What each DM spawn can actually reach, following edges in their stored direction — the
/// only direction A\* will traverse them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnReach {
    /// Ordered spawn pairs `(a, b)`, `a != b`, with no directed route from `a` to `b`.
    pub unreachable_pairs: usize,
    /// All ordered spawn pairs: `n * (n - 1)`.
    pub total_pairs: usize,
    /// The smallest number of nodes any one spawn can reach (itself included).
    pub min_nodes_reached: usize,
}

/// Directed spawn reachability (Plan 76 T1).
///
/// [`check_spawn_connectivity`] groups nodes over the **undirected** view of the graph, so it
/// answers "is there an edge chain, ignoring direction". A\* does not ignore direction. A
/// spawn whose only edges point INTO it sits in the largest undirected component and reaches
/// nothing: after Plan 75 T6 that was two q2dm5 spawns reaching 4 and 6 nodes while the gate
/// reported `in_largest = 9/9`.
///
/// Spawns are snapped with [`NavGraph::nearest`], the same snap the navigator uses. Jump-down
/// and ride edges are legitimately one-way, so a non-zero count is not automatically a
/// generation bug — but on a DM map every spawn must reach every other, so it IS a bug in
/// the graph as a whole. Until the pre-existing q2dm3/q2dm7 gaps are fixed this is a measure
/// pinned by `tests/spawn_reach.rs`, not the load gate.
pub fn directed_spawn_reach(built: &MapNavBuild) -> SpawnReach {
    let g = &built.graph;
    let n = g.node_count();
    let spawns: Vec<usize> = built
        .spawn_origins
        .iter()
        .filter_map(|s| g.nearest(s))
        .collect();
    let mut unreachable_pairs = 0;
    let mut min_nodes_reached = usize::MAX;
    for &s in &spawns {
        let mut seen = vec![false; n];
        let mut stack = vec![s];
        seen[s] = true;
        let mut reached = 1;
        while let Some(u) = stack.pop() {
            for &(v, _) in g.neighbors(u) {
                if !seen[v] {
                    seen[v] = true;
                    reached += 1;
                    stack.push(v);
                }
            }
        }
        unreachable_pairs += spawns.iter().filter(|&&t| !seen[t]).count();
        min_nodes_reached = min_nodes_reached.min(reached);
    }
    SpawnReach {
        unreachable_pairs,
        total_pairs: spawns.len() * spawns.len().saturating_sub(1),
        min_nodes_reached: if spawns.is_empty() {
            0
        } else {
            min_nodes_reached
        },
    }
}

/// Returns `Ok(())` if every DM spawn point is reachable from the largest
/// connected component of the nav graph. On failure returns a detailed
/// multi-line diagnostic string intended as the body of a fatal error log.
///
/// All Q2 deathmatch maps guarantee mutual spawn reachability by design.
/// A failure here is **always** a bug in BSP parsing, collision model, or
/// nav graph generation — never a legitimate map property. Callers must treat
/// the `Err` case as fatal: do not cache a broken graph, do not run bots on it.
pub fn check_spawn_connectivity(built: &MapNavBuild) -> Result<(), String> {
    if built.in_largest == built.total_spawns {
        return Ok(());
    }

    let comps = built.graph.components();
    let largest_set: std::collections::HashSet<usize> = comps
        .first()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut msg = format!(
        "NAV CONNECTIVITY BUG: only {}/{} spawn points are in the largest component.\n\
         All Q2 deathmatch maps guarantee every spawn is mutually reachable by design.\n\
         This is a bug in BSP parsing, collision model, or nav graph generation.\n\
         See context/pitfalls.md for known issues.\n\
         nodes={} edges={} total_components={} largest_component_size={}",
        built.in_largest,
        built.total_spawns,
        built.graph.node_count(),
        built.graph.edge_count(),
        comps.len(),
        comps.first().map_or(0, |c| c.len()),
    );

    msg.push_str("\n--- spawn diagnostics ---");
    for (i, sp) in built.spawn_origins.iter().enumerate() {
        let nearest = built.graph.nearest(sp);
        let in_lg = nearest.is_some_and(|n| largest_set.contains(&n));
        let comp_idx = nearest
            .and_then(|n| comps.iter().position(|c| c.contains(&n)))
            .unwrap_or(999);
        msg.push_str(&format!(
            "\n  spawn[{i}] ({:.0},{:.0},{:.0}) -> node={:?} component={} {}",
            sp[0],
            sp[1],
            sp[2],
            nearest,
            comp_idx,
            if in_lg {
                "[ok]"
            } else {
                "[BUG: not in largest]"
            },
        ));
    }

    msg.push_str("\n--- component sizes (largest first) ---");
    for (i, c) in comps.iter().enumerate().take(10) {
        msg.push_str(&format!("\n  component[{i}]: {} nodes", c.len()));
    }
    if comps.len() > 10 {
        msg.push_str(&format!(
            "\n  ... {} more components omitted",
            comps.len() - 10
        ));
    }

    Err(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::CollisionModel;
    use std::collections::HashMap;

    fn ent(class: &str, fields: &[(&str, &str)]) -> BspEntity {
        let mut map: HashMap<String, String> = fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        map.insert("classname".into(), class.into());
        BspEntity {
            classname: class.into(),
            fields: map,
        }
    }

    fn bsp_with_entities(entities: Vec<BspEntity>) -> Bsp {
        Bsp {
            version: 38,
            planes: vec![],
            nodes: vec![],
            leafs: vec![],
            brushes: vec![],
            brushsides: vec![],
            leafbrushes: vec![],
            models: vec![],
            vis: vec![],
            entities,
        }
    }

    /// Plan 52: a `misc_teleporter` → `misc_teleporter_dest` pair becomes exactly one
    /// DIRECTED Teleport edge: pad-side routes to the dest side, never back.
    #[test]
    fn teleporter_pair_adds_one_way_edge() {
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0); // flat floor at z=0
        let bsp = bsp_with_entities(vec![
            ent("misc_teleporter", &[("origin", "0 0 8"), ("target", "t1")]),
            ent(
                "misc_teleporter_dest",
                &[("origin", "1000 0 8"), ("targetname", "t1")],
            ),
        ]);
        // Two pre-existing walk nodes, one near each endpoint (far apart →
        // disconnected). z=25: comfortably above the floor-contact epsilon —
        // ground-snapped nodes rest at ~24.03, and a node at exactly 24.0 sits ON
        // the swept-hull clip plane, which the trace treats as touching.
        let mut g = NavGraph::from_raw(
            vec![[40.0, 0.0, 25.0], [1040.0, 0.0, 25.0]],
            vec![vec![], vec![]],
        );
        let added = add_teleporter_edges(&mut g, &cm, &bsp);
        assert_eq!(added, 1, "one teleporter pair → one edge");
        // Nodes 2 (pad) and 3 (dest) were added, ground-snapped to z=24.
        assert!(g.is_teleport_edge(2, 3), "pad → dest is a Teleport edge");
        assert!(!g.is_teleport_edge(3, 2), "reverse is NOT a teleport");
        assert!(
            matches!(g.edge_kind(2, 3), crate::navgraph::EdgeKind::Teleport),
            "edge_kind reports Teleport"
        );
        // A* crosses pad-side → dest-side, but never the reverse (one-way).
        assert!(g.path(0, 1).is_some(), "route exists via the teleporter");
        assert!(g.path(1, 0).is_none(), "teleporters are one-way");
    }

    /// Plan 52: a teleporter whose target has no destination entity adds nothing.
    #[test]
    fn teleporter_without_dest_is_ignored() {
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let bsp = bsp_with_entities(vec![ent(
            "misc_teleporter",
            &[("origin", "0 0 8"), ("target", "nowhere")],
        )]);
        let mut g = NavGraph::from_raw(vec![[40.0, 0.0, 24.0]], vec![vec![]]);
        assert_eq!(add_teleporter_edges(&mut g, &cm, &bsp), 0);
        assert_eq!(g.node_count(), 1, "no nodes added");
    }

    #[test]
    fn validate_spacing_three_way_rejection() {
        // Plan 75 T25/F41h: NaN and ±inf get their OWN sentences (the input parsed
        // fine as an f32 — "invalid value" would misdescribe it), and +inf in
        // particular must NOT slip past a bare `>= MIN` comparison (inf >= MIN is
        // TRUE — neckbeard's design-review find).
        assert!(validate_spacing(f32::NAN).is_err());
        assert!(validate_spacing(f32::INFINITY).is_err());
        assert!(validate_spacing(f32::NEG_INFINITY).is_err());
        assert!(validate_spacing(0.0).is_err());
        assert!(validate_spacing(-1.0).is_err());
        assert!(validate_spacing(3.99).is_err());
        // The floor itself and every deliberate grid in the codebase: accepted.
        for ok in [4.0, 8.0, 12.0, 16.0, 24.0, 64.0] {
            assert!(validate_spacing(ok).is_ok(), "{ok} must be accepted");
        }
        // Messages name the reason, not just "invalid".
        assert!(validate_spacing(f32::NAN).unwrap_err().contains("NaN"));
        assert!(validate_spacing(f32::INFINITY)
            .unwrap_err()
            .contains("infinite"));
        assert!(validate_spacing(0.0).unwrap_err().contains("minimum"));
    }
}
