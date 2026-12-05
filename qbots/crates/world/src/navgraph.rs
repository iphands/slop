//! Nav graph — auto-generated waypoints + A* pathfinding.
//!
//! The genuinely original part of the world model (no bot archive did this externally):
//! sample walkable floor positions on a grid, connect neighbors whose edge clears a
//! player-box trace, then A* over the graph.

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};

use rayon::prelude::*;

use crate::collision::{
    CollisionModel, CONTENTS_LAVA, CONTENTS_SLIME, CONTENTS_WATER, MASK_PLAYERSOLID, MASK_SOLID,
    MASK_WATER,
};
use crate::deadly::{floor_is_deadly, landing_strip_deadly, segment_hull_supported};
// Re-exported so long-standing `world::navgraph::segment_has_floor` imports (brain, tests)
// keep working after the Plan 63 move to `crate::deadly` (shared with the navmesh builder).
pub use crate::deadly::segment_has_floor;

/// Q2 standing player hull (`VEC_HULL_MIN/MAX`): the bbox traces use.
pub const HULL_MINS: [f32; 3] = [-16.0, -16.0, -24.0];
pub const HULL_MAXS: [f32; 3] = [16.0, 16.0, 32.0];
/// Max walkable height delta between adjacent waypoints — the step-**climb** height.
/// Matches Q2's real `STEPSIZE`: `pmove.c:32` `#define STEPSIZE 18`. Do not confuse
/// with arrival-tolerance constants (e.g. `WP_REACH_DZ` in `brain::nav`) or trace-lift
/// offsets (e.g. `STEPSIZE` in `brain::recover`) that happen to use a numerically nearby
/// value for unrelated reasons.
pub const STEP: f32 = 18.0;
/// Maximum height difference for which the stair-climb trace is attempted instead of
/// immediate rejection. Must be large enough for the tallest single staircase flight
/// in any q2dm* map. Empirically: q2dm3 has staircase nodes 144u apart vertically at
/// the same XY column; 160u covers that with room. The stair trace itself rejects
/// geometry-blocked paths, so raising this value is safe — it only causes more traces
/// to be attempted, never creates false edges through walls or ceilings.
/// Must stay in the cache fingerprint (`mapcache::Fingerprint`) so stale caches
/// auto-invalidate on change.
pub const STAIR_MAX: f32 = 160.0;
/// Vertical spacing (units) between submerged swim nodes sampled in a water column
/// (Plan 39). Coarse enough to keep the node count bounded, fine enough that adjacent
/// submerged nodes are within a single swim-edge vertical reach. In the cache
/// fingerprint so changing it auto-invalidates stale caches.
pub const SWIM_SPACING: f32 = 32.0;
/// Edge-cost multiplier for **swim↔swim** edges (Plan 39). Q2 water movement is ~0.5×
/// ground speed (`pmove.c:579 wishspeed *= 0.5`), so a swim edge costs ~2× an equal-length
/// walk edge — this keeps A* preferring a dry route whenever one exists. Entry/exit edges
/// (one dry endpoint) are NOT scaled (walking/falling in is cheap). In the cache fingerprint.
pub const SWIM_COST_FACTOR: f32 = 2.0;
/// Max |dz| (units) for any water edge (swim↔swim vertical link, or dry↔water entry/exit).
/// `SWIM_SPACING * 1.5` keeps vertically-adjacent submerged nodes linkable while bounding
/// a single edge's vertical reach (no full-pool jumps). Entry/exit dz is always smaller.
pub const WATER_VLINK: f32 = SWIM_SPACING * 1.5;
/// Reduced player hull for swim traces (Plan 39). A submerged bot is not floor-constrained
/// and can occupy tighter space than the standing hull; the full `HULL_*` is too strict for
/// narrow tunnels. Modest so real geometry (`MASK_SOLID`) still blocks false edges.
pub const SWIM_HULL_MINS: [f32; 3] = [-12.0, -12.0, -12.0];
pub const SWIM_HULL_MAXS: [f32; 3] = [12.0, 12.0, 12.0];
/// Target WORLD-UNIT radius that `generate()` connects each node within. This is the
/// load-bearing quantity — NOT the cell count. Experiments (q2dm1, 2026-06-17) showed
/// the graph quality depends on the absolute connection radius, not the grid: holding
/// this at ~72u, spawn-to-spawn stays good across grid spacings; letting it drift (by
/// keeping a fixed cell count while changing the grid) re-fragments the graph (e.g. 24→16
/// with CONNECT_CELLS fixed dropped the radius 72→48u → 16/24). So the cell radius is
/// DERIVED from this and the grid via [`connect_cells`], which means GRID_SPACING can be
/// changed freely and the connection radius stays correct automatically.
/// In the cache fingerprint so changing it invalidates stale caches.
pub const CONNECT_RADIUS: f32 = 72.0;

/// Hard cap on the per-axis cell connection radius. Without it, a FIXED world-unit
/// `CONNECT_RADIUS` at a fine grid reaches many cells (72u at 12u spacing = ±6 cells →
/// ~90 edges/node), turning the graph into a dense MESH that A* routes along walls and
/// bots jam in. The missed-links that motivated a wide radius are a COARSE-grid artifact
/// (no intermediate node sampled); at a fine grid the dense sampling already provides the
/// intermediate nodes, so ±3 cells suffices for connectivity and keeps the graph SPARSE.
const MAX_CONNECT_CELLS: i32 = 3;

/// Per-axis grid-cell connection radius for `spacing`: cover [`CONNECT_RADIUS`] (ceil) but
/// never exceed [`MAX_CONNECT_CELLS`] so fine grids stay sparse. At spacing 24 → 3 cells
/// (72u, the original); at spacing 12 → 3 cells (36u, not the dense ±6). `≥1` always.
pub fn connect_cells(spacing: f32) -> i32 {
    ((CONNECT_RADIUS / spacing).ceil() as i32).clamp(1, MAX_CONNECT_CELLS)
}
/// Minimum edge cost in the weighted pathfinder, so a popularity overlay can't
/// drive an edge to zero/negative (Plan 08 T3).
const EPS: f32 = 1.0;

/// Cost added to a blacklisted node or edge. Large enough that A\* will always prefer a
/// real detour, but — unlike removing an edge — it never makes a node unreachable: a
/// blacklisted edge with no alternative is still traversed, just expensively. That
/// property is load-bearing and is pinned by
/// `blacklisted_edge_with_no_alternative_is_still_traversed`.
///
/// One const for the whole blacklist family (Plan 75 T15). It used to be declared
/// separately in `path_excluding`, `path_excluding_edges` and `plan_path`'s overlay arm,
/// so the graph side and the brain side could drift apart silently.
pub const BLACKLIST_PENALTY: f32 = 1_000_000.0;

/// The kind of an edge in the nav graph (Plan 14 T2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeKind {
    /// Normal walk/ground-movement edge.
    Walk,
    /// Ledge-drop jump edge: the bot should press jump + forward when leaving
    /// the source node. `launch_yaw` is the world-space yaw (degrees) to face.
    Jump { launch_yaw: f32 },
    /// Swim edge (Plan 39): at least one endpoint is a water node. The bot moves
    /// through the water volume in 3-D (vertical thrust via `intent.up`/pitch) rather
    /// than walking. Includes dry→water entry and water→dry exit (the railgun climb-out).
    Swim,
    /// Ride edge (Plan 42): the bot crosses this edge by riding a moving platform
    /// (`func_train`). It walks to the board point, waits for the platform to arrive
    /// (read live from frames), is carried to the far end, then steps off. The
    /// per-edge [`RideInfo`] (board / far / dismount positions) is fetched via
    /// [`NavGraph::ride_info`].
    Ride,
    /// Teleporter edge (Plan 52): one-way pad → destination. The bot walks into the
    /// pad (`misc_teleporter` / `trigger_teleport`); the **server** snaps it to the
    /// destination (`g_misc.c` teleporter_touch), so traversal is just "walk to the
    /// source node" and the leg completes at the destination node after the snap.
    Teleport,
}

/// Per-edge data for an [`EdgeKind::Ride`] moving-platform edge (Plan 42). The brain reads
/// this to drive the approach → wait → board → ride → dismount sequence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RideInfo {
    /// Where the bot waits and boards — the platform's path endpoint nearest the source node.
    pub board: [f32; 3],
    /// The platform's far path endpoint — the bot dismounts when the platform nears it.
    pub far: [f32; 3],
    /// The walkable ground node the bot steps onto when dismounting.
    pub dismount: [f32; 3],
    /// BSP inline-model index of the `func_train`/`func_plat` (`*N`), for matching the live entity.
    pub model_index: u32,
    /// `true` for a **vertical lift** (`func_plat`/`func_door`): the bot walks onto the pad and
    /// is carried straight up/down (no horizontal wait-for-arrival). `false` for a horizontal
    /// `func_train` the bot boards at a path endpoint when it arrives.
    pub vertical: bool,
    /// Expected **wire entity origin** of the platform when it sits at the board corner
    /// (`path_corner - model.mins`, Q2's `train_next` rule). The brush model's wire origin is
    /// this offset, NOT the stand-center, so the brain matches the live entity against this to
    /// know the train has arrived (Plan 43). Unused for vertical lifts.
    pub board_ent: [f32; 3],
    /// Expected wire entity origin at the far corner (the reverse ride's board). See `board_ent`.
    pub far_ent: [f32; 3],
    /// `true` for a **ladder** climb (`CONTENTS_LADDER`, Plan 35): the bot hugs the ladder and
    /// presses `up` to climb (Q2 `PM_AddCurrents` ladder rule). `board_ent`/`far_ent` hold the
    /// ladder center (the facing target). `false` for func_train/func_plat movers.
    pub ladder: bool,
    /// Constant offset from a train's live **wire origin** to its **standable top-center**
    /// (Plan 43): `platform_top = entity.origin + stand_offset`. The brain uses this to track
    /// the moving platform's top and stay centered on it (over lava) instead of sliding off.
    /// Zero for lifts/ladders.
    pub stand_offset: [f32; 3],
    /// Ladders only: how the bot gets ON the ladder from `board` (Plan 76 T6).
    pub mount: LadderMount,
}

/// How a ladder is mounted from its board node (Plan 76 T6).
///
/// Most ladders reach the floor: the bot walks into the brush and climbs
/// ([`LadderMount::Walk`]). Two stock-map ladders do not, and each was the ONLY way up to a
/// spawn tier, so the old "find a floor node at the ladder's foot" anchoring found nothing
/// and the ladder got no edge at all:
///
/// - q2dm3's south-alcove ladder hangs 72 u above its shaft floor. A standing hull (top at
///   origin + 32) passes underneath it; the player jumps to bring the hull up to the brush.
/// - q2dm7's ladder to the upper storey rises out of a slime moat. The player runs off the
///   bank and jumps the moat onto it.
///
/// Only the ascending direction mounts; a descent just climbs down and drops.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum LadderMount {
    /// The ladder reaches the board node's floor: walk into it.
    #[default]
    Walk,
    /// The ladder's foot is above head height at `board`. Stand at `board` (it is placed just
    /// OUTSIDE the ladder face — underneath the brush the head only bumps its underside),
    /// jump straight up until the origin has risen `rise` units, then push into the ladder.
    Hang { rise: f32 },
    /// The ladder is across a gap from `board`. Run at the ladder and jump once the bot is
    /// `run` units past `board` toward it — just short of the lip.
    Leap { run: f32 },
}

/// A navigation graph: waypoints (bot-origin positions) + LOS-checked edges.
pub struct NavGraph {
    pub nodes: Vec<[f32; 3]>,
    adj: Vec<Vec<(usize, f32)>>,         // (neighbor index, edge cost)
    jump_edges: HashSet<(usize, usize)>, // (from, to) pairs that are jump edges
    jump_yaws: HashMap<(usize, usize), f32>, // launch_yaw per jump edge
    /// Directed `(from, to)` pairs that are swim edges (Plan 39). Bidirectional swim
    /// edges store both directions, so `edge_kind`/`is_swim_edge` need only one lookup.
    swim_edges: HashSet<(usize, usize)>,
    /// Indices of nodes that lie inside a water volume (Plan 39). Used by the brain to
    /// drive vertical swim movement and to protect swim edges from the false-edge prune.
    water_nodes: HashSet<usize>,
    /// Directed `(from, to)` pairs that are ride edges (Plan 42). Both directions of a
    /// bidirectional ride are stored so `edge_kind`/`is_ride_edge` need one lookup.
    ride_edges: HashSet<(usize, usize)>,
    /// Per-ride-edge metadata (board/far/dismount positions + model index), keyed by the
    /// directed `(from, to)` pair (Plan 42).
    ride_info: HashMap<(usize, usize), RideInfo>,
    /// Directed `(pad, dest)` teleporter edges (Plan 52). Always one-way — a return
    /// trip needs its own teleporter (or a walk route).
    teleport_edges: HashSet<(usize, usize)>,
}

impl NavGraph {
    /// Sample walkable floor on a `spacing`-unit grid over `bounds`, connect 8-neighbors
    /// whose edge is clear and step is small. Grid sampling and edge connectivity are
    /// both parallelized with rayon; node ordering is sorted by grid key so two runs
    /// on the same BSP produce byte-identical caches.
    pub fn generate(cm: &CollisionModel, bounds: ([f32; 3], [f32; 3]), spacing: f32) -> Self {
        // Plan 75 T25/F41h: the column loop below (`x += spacing` while `x <= end`)
        // never advances at spacing <= 0, and NaN skips it entirely (`NaN <= x` is
        // false) — a hang, or a silently-empty graph that gets cached. The library
        // doors return Err via `validate_spacing`; this assert is for DIRECT callers.
        // `is_finite` is load-bearing: +inf passes a bare `>= MIN_SPACING` and
        // degenerates the grid to a single column (neckbeard's design-review find).
        assert!(
            spacing.is_finite() && spacing >= crate::build::MIN_SPACING,
            "spacing must be a finite value >= {} (got {spacing})",
            crate::build::MIN_SPACING
        );
        // --- Phase 1: collect all candidate (x, y) grid columns ------------------
        let mut columns: Vec<(f32, f32, i32, i32)> = Vec::new();
        let mut x = bounds.0[0];
        while x <= bounds.1[0] {
            let mut y = bounds.0[1];
            while y <= bounds.1[1] {
                let gx = (x / spacing).round() as i32;
                let gy = (y / spacing).round() as i32;
                columns.push((x, y, gx, gy));
                y += spacing;
            }
            x += spacing;
        }

        // --- Phase 2: parallel multi-floor probe (CollisionModel is Sync) ----------
        // Each column can yield multiple floors (e.g. roof-top + indoor level below).
        // flat_map_iter keeps rayon work-stealing while returning a sequential iterator
        // per column; the move captures (gx,gy) into each emitted pair.
        // Each emitted node carries an `is_water` tag (Plan 39): dry floor nodes from
        // `floor_waypoints_multi` (false) plus submerged/surface nodes from
        // `water_waypoints_multi` (true). Water nodes are connected in 3-D by the swim
        // edge pass below; dry nodes use the existing XY-grid stair logic.
        let mut hits: Vec<((i32, i32), [f32; 3], bool)> = columns
            .par_iter()
            .flat_map_iter(|&(x, y, gx, gy)| {
                let dry = floor_waypoints_multi(cm, x, y, bounds)
                    .into_iter()
                    .map(move |wp| ((gx, gy), wp, false));
                let wet = water_waypoints_multi(cm, x, y, bounds)
                    .into_iter()
                    .map(move |wp| ((gx, gy), wp, true));
                dry.chain(wet)
            })
            .collect();

        // Sort by (grid_key, z, is_water) so node indices are deterministic across runs.
        hits.sort_by(|((ax, ay), aw, awet), ((bx, by), bw, bwet)| {
            (*ax, *ay)
                .cmp(&(*bx, *by))
                .then_with(|| aw[2].total_cmp(&bw[2]))
                .then_with(|| awet.cmp(bwet))
        });

        // Grid maps each column to all node indices it contains (ordered by z asc).
        let mut nodes: Vec<[f32; 3]> = Vec::with_capacity(hits.len());
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::with_capacity(hits.len());
        let mut water_nodes: HashSet<usize> = HashSet::new();
        for ((gx, gy), wp, is_water) in hits {
            let idx = nodes.len();
            grid.entry((gx, gy)).or_default().push(idx);
            if is_water {
                water_nodes.insert(idx);
            }
            nodes.push(wp);
        }

        // --- Phase 3: parallel edge computation -----------------------------------
        // For each node, look at the 8 adjacent columns and try to connect to every
        // node in each column whose |dz| is within STAIR_MAX. This handles the case
        // where adjacent columns have nodes on different floors: the z-distance filter
        // keeps only floor-level peers; the stair trace rejects walls.
        // No shared mutable state during the parallel section.
        // Cell radius derived from the world-unit CONNECT_RADIUS, so changing `spacing`
        // keeps the absolute connection radius constant (see CONNECT_RADIUS docs).
        let cells = connect_cells(spacing);
        // Each edge carries an `is_swim` flag so the sequential merge below can populate
        // `swim_edges` (Plan 39). Water-involved pairs use 3-D swim connectivity; dry pairs
        // keep the XY-grid stair logic.
        let per_node: Vec<Vec<(usize, f32, bool)>> = nodes
            .par_iter()
            .enumerate()
            .map(|(i, &a)| {
                let gx = (a[0] / spacing).round() as i32;
                let gy = (a[1] / spacing).round() as i32;
                let a_water = water_nodes.contains(&i);
                let mut edges: Vec<(usize, f32, bool)> = Vec::new();
                // Connect a neighbourhood of ±cells grid cells, not just the 8 immediate
                // neighbours. A ±1 (24u) connection misses real walkable links that span
                // 2-4 cells — e.g. across a ramp/step where the intermediate column has no
                // sampled node — which fragments the graph into dozens of false components
                // (proven by tools/compgaps: 934 missed walkable links on q2dm1). The
                // per-pair hull/stair check below still rejects wall-separated pairs, so
                // widening only adds genuinely walkable edges.
                for ddx in -cells..=cells {
                    for ddy in -cells..=cells {
                        // Same column (0,0): only water nodes link here (vertical swim
                        // lattice). Dry floors never stack walkably in one column.
                        if ddx == 0 && ddy == 0 {
                            if !a_water {
                                continue;
                            }
                            if let Some(col) = grid.get(&(gx, gy)) {
                                for &j in col {
                                    if j == i || !water_nodes.contains(&j) {
                                        continue;
                                    }
                                    if let Some(c) = try_swim_edge(cm, &a, &nodes[j], true) {
                                        edges.push((j, c, true));
                                    }
                                }
                            }
                            continue;
                        }
                        let Some(col) = grid.get(&(gx + ddx, gy + ddy)) else {
                            continue;
                        };
                        for &j in col {
                            if j == i {
                                continue;
                            }
                            let b = nodes[j];
                            // Exact per-axis connection window: the cell scan over-covers
                            // (ceil), so trim to ±CONNECT_RADIUS world units. Keeps the
                            // absolute radius identical for every grid spacing (grid=24 →
                            // ±72u = the old ±3 cells; grid=16 → ±72u, not the rounded 80u).
                            if (b[0] - a[0]).abs() > CONNECT_RADIUS
                                || (b[1] - a[1]).abs() > CONNECT_RADIUS
                            {
                                continue;
                            }
                            let b_water = water_nodes.contains(&j);
                            // Water-involved pair (swim↔swim, or dry↔water entry/exit):
                            // 3-D reduced-hull connectivity that bypasses the STEP/STAIR
                            // gates. The exit edge (water-surface → dry railgun ledge) is
                            // the critical bridge that fuses the railgun room (Plan 39 T4).
                            if a_water || b_water {
                                if let Some(c) = try_swim_edge(cm, &a, &b, a_water && b_water) {
                                    edges.push((j, c, true));
                                }
                                continue;
                            }
                            let dz = b[2] - a[2];
                            if dz.abs() > STAIR_MAX {
                                continue; // too steep for stairs — cliff or void
                            }
                            let ok = if dz.abs() <= STEP {
                                // Flat or gentle slope: try direct hull trace first.
                                // Fall back to the step-climb trace when the direct trace
                                // fails — stair risers can clip the diagonal even for
                                // small height deltas.
                                // The hull trace flies at body height and clears freely
                                // over a lava trench narrower than CONNECT_RADIUS between
                                // two safe rim nodes — a passing trace must ALSO show
                                // continuous non-deadly floor (Plan 50 E1, cache v22).
                                if flat_hull_clear(cm, &a, &b) {
                                    // Point-sampled floor first (cheap, and the lava-trench
                                    // guard); a grate the hull spans but points fall through
                                    // is still floor (Plan 76 T6).
                                    segment_has_floor(cm, a, b) || segment_hull_supported(cm, a, b)
                                } else if dz.abs() > 0.5 {
                                    let (lower, upper) = if dz > 0.0 { (a, b) } else { (b, a) };
                                    walkable_stair(cm, lower, upper)
                                } else {
                                    false
                                }
                            } else {
                                // Height diff in (STEP, STAIR_MAX]: the diagonal trace
                                // would clip stair risers. Use the step-climb trace that
                                // mirrors Q2 pmove's up→forward movement pattern.
                                let (lower, upper) = if dz > 0.0 { (a, b) } else { (b, a) };
                                walkable_stair(cm, lower, upper)
                            };
                            if ok {
                                edges.push((j, dist(&a, &b), false));
                            }
                        }
                    }
                }
                edges
            })
            .collect();

        // Merge per-node edge lists sequentially: build the adjacency and record swim
        // edges. Each direction is computed independently, so a bidirectional swim edge
        // appears in both endpoints' lists → both `(i,j)` and `(j,i)` enter `swim_edges`.
        let mut adj: Vec<Vec<(usize, f32)>> = vec![Vec::new(); nodes.len()];
        let mut swim_edges: HashSet<(usize, usize)> = HashSet::new();
        for (i, list) in per_node.into_iter().enumerate() {
            for (j, cost, is_swim) in list {
                adj[i].push((j, cost));
                if is_swim {
                    swim_edges.insert((i, j));
                }
            }
        }

        NavGraph {
            nodes,
            adj,
            jump_edges: HashSet::new(),
            jump_yaws: HashMap::new(),
            swim_edges,
            water_nodes,
            ride_edges: HashSet::new(),
            ride_info: HashMap::new(),
            teleport_edges: HashSet::new(),
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    /// World position of node `idx`. Used to express a roam waypoint as a concrete
    /// position goal for backends (navmesh) that don't index this graph's nodes.
    pub fn node_pos(&self, idx: usize) -> [f32; 3] {
        self.nodes[idx]
    }
    pub fn edge_count(&self) -> usize {
        self.adj.iter().map(|e| e.len()).sum()
    }

    /// Number of jump edges in the graph, whether it was generated live or loaded from cache.
    ///
    /// Reach for this rather than a build pass's return value when you want "how many jump edges
    /// does this map have". `detect_jump_edges`' `usize` counts only what *that pass* added, and
    /// the cache-hit branch of `cached_map_nav` hardcodes it to 0 (the graph arrives already
    /// built), so that return value reads 0 for every production load. `jump_edges` is serialized
    /// and restored by `from_raw_with_jumps`, so this is correct on both paths.
    pub fn jump_edge_count(&self) -> usize {
        self.jump_edges.len()
    }

    /// Classify every undirected edge for the prune, in PARALLEL (the trace work). Order
    /// is preserved (`flat_map_iter` over ascending node indices, then adjacency order), so
    /// the output equals the sequential classifier — see `classify_prune_edges_seq` and the
    /// `prune_classify_par_matches_seq` test.
    fn classify_prune_edges_par(&self, cm: &CollisionModel, max_hd: f32) -> Vec<EdgeClass> {
        let nodes = &self.nodes;
        let adj = &self.adj;
        let swim = &self.swim_edges;
        let ride = &self.ride_edges;
        let tele = &self.teleport_edges;
        (0..nodes.len())
            .into_par_iter()
            .flat_map_iter(|a| {
                adj[a].iter().filter_map(move |&(b, _)| {
                    // Swim edges (Plan 39) are validated by a 3-D reduced-hull trace, and ride
                    // edges (Plan 42) cross open space on a moving platform — neither follows a
                    // walk/stair line, so the prune's hull check would falsely flag them. Keep
                    // them as trustworthy (visited once per undirected pair, a < b).
                    if a < b && (swim.contains(&(a, b)) || ride.contains(&(a, b))) {
                        return Some(EdgeClass::Trustworthy(a, b));
                    }
                    // Teleporter edges (Plan 52) are one-way server-side snaps — no walkable
                    // line exists, so the hull check would always flag them. Trustworthy.
                    if tele.contains(&(a, b)) {
                        return Some(EdgeClass::Trustworthy(a, b));
                    }
                    classify_prune_edge(nodes, cm, max_hd, a, b)
                })
            })
            .collect()
    }

    /// Sequential twin of [`Self::classify_prune_edges_par`] — same logic, single-threaded.
    /// Kept for the equality test that guards the parallel version.
    #[cfg(test)]
    fn classify_prune_edges_seq(&self, cm: &CollisionModel, max_hd: f32) -> Vec<EdgeClass> {
        let mut v = Vec::new();
        for a in 0..self.nodes.len() {
            for &(b, _) in &self.adj[a] {
                if a < b && (self.swim_edges.contains(&(a, b)) || self.ride_edges.contains(&(a, b)))
                {
                    v.push(EdgeClass::Trustworthy(a, b));
                    continue;
                }
                if self.teleport_edges.contains(&(a, b)) {
                    v.push(EdgeClass::Trustworthy(a, b));
                    continue;
                }
                if let Some(c) = classify_prune_edge(&self.nodes, cm, max_hd, a, b) {
                    v.push(c);
                }
            }
        }
        v
    }

    /// Prune **redundant** hull-blocked edges that the bot cannot physically follow,
    /// while keeping every load-bearing one. Two classes of false edge are removed:
    ///
    /// - **Long** blocked edges (`hd > max_hd`): bridge/seed passes add these (up to
    ///   `BRIDGE_HDIST`); `walkable_stair` accepts them by sampling surfaces across open
    ///   space, but straight-line steering clips the wall between → unfollowable.
    /// - **Flat** blocked edges (`|dz| ≤ STEP`): a same-level edge with a wall in the
    ///   straight line is unambiguously false — there is no stair to climb, so the bot
    ///   just jams into the wall. These cause replan churn (the bot is sent to a waypoint
    ///   65-120u away across a wall, gives up, replans to another false-flat node, repeats)
    ///   and tank path efficiency. They survived the long-only prune (hd 96-120 < 144).
    ///
    /// Real **short steep** edges (`|dz| > STEP`, `hd ≤ max_hd`) are kept untraced — a
    /// blocked straight line is NORMAL for a staircase the bot climbs via pmove stepping.
    ///
    /// Connectivity-preserving: union all trustworthy edges, then keep a candidate only if
    /// its endpoints are still in different components (a real bridge), else drop it.
    /// Removes both directions. Returns directed edges removed. Re-check spawn connectivity.
    pub fn prune_long_blocked_edges(&mut self, cm: &CollisionModel, max_hd: f32) -> usize {
        let n = self.nodes.len();

        // Phase 1 (PARALLEL): classify every undirected edge. ALL the cm.trace /
        // walkable_stair calls happen here — pure read-only collision queries with no
        // shared mutable state — so they fan out across cores via rayon. This is the
        // dominant cost (millions of traces at fine grids). `flat_map_iter` preserves
        // order, so the classification Vec is identical to a sequential pass (asserted by
        // the `prune_classify_par_matches_seq` test), which keeps the result deterministic.
        let classes = self.classify_prune_edges_par(cm, max_hd);

        // Phase 2 (SEQUENTIAL): union-find merge. Final component membership is independent
        // of union order, but the keep/drop decision must process candidates in sorted order
        // against the accumulated component state, so this stays single-threaded.
        let mut uf = UnionFind::new(n);
        let mut candidates: Vec<(usize, usize, f32)> = Vec::new();
        for c in classes {
            match c {
                EdgeClass::Trustworthy(a, b) => uf.union(a, b),
                EdgeClass::Candidate(a, b, hd2) => candidates.push((a, b, hd2)),
            }
        }
        // Shortest candidate bridges first so we keep the tightest real connection.
        candidates.sort_by(|x, y| x.2.partial_cmp(&y.2).unwrap());
        let mut drop: Vec<(usize, usize)> = Vec::new();
        for (a, b, _) in candidates {
            if uf.find(a) == uf.find(b) {
                drop.push((a, b)); // already connected without it → redundant false edge
            } else {
                uf.union(a, b); // load-bearing bridge → keep
            }
        }
        let mut removed = 0;
        for (a, b) in drop {
            let before = self.adj[a].len();
            self.adj[a].retain(|&(nb, _)| nb != b);
            removed += before - self.adj[a].len();
            let before = self.adj[b].len();
            self.adj[b].retain(|&(nb, _)| nb != a);
            removed += before - self.adj[b].len();
            self.jump_edges.remove(&(a, b));
            self.jump_edges.remove(&(b, a));
            self.jump_yaws.remove(&(a, b));
            self.jump_yaws.remove(&(b, a));
            self.swim_edges.remove(&(a, b));
            self.swim_edges.remove(&(b, a));
            self.ride_edges.remove(&(a, b));
            self.ride_edges.remove(&(b, a));
            self.ride_info.remove(&(a, b));
            self.ride_info.remove(&(b, a));
            self.teleport_edges.remove(&(a, b));
            self.teleport_edges.remove(&(b, a));
        }
        removed
    }

    /// Build a graph directly from nodes + adjacency (each adjacency entry is
    /// `(neighbor index, edge cost)`). Intended for tests that need a nav graph
    /// without running the BSP sampler. `nodes` and `adj` must align in length.
    pub fn from_raw(nodes: Vec<[f32; 3]>, adj: Vec<Vec<(usize, f32)>>) -> Self {
        assert_eq!(
            nodes.len(),
            adj.len(),
            "nodes and adjacency vectors must have equal length"
        );
        Self {
            nodes,
            adj,
            jump_edges: HashSet::new(),
            jump_yaws: HashMap::new(),
            swim_edges: HashSet::new(),
            water_nodes: HashSet::new(),
            ride_edges: HashSet::new(),
            ride_info: HashMap::new(),
            teleport_edges: HashSet::new(),
        }
    }

    /// Build a graph from pre-serialized components (mapcache deserialization).
    /// `jump_triples` is a list of `(from, to, launch_yaw)`.
    pub fn from_raw_with_jumps(
        nodes: Vec<[f32; 3]>,
        adj: Vec<Vec<(usize, f32)>>,
        jump_triples: Vec<(usize, usize, f32)>,
    ) -> Self {
        assert_eq!(
            nodes.len(),
            adj.len(),
            "nodes and adjacency vectors must have equal length"
        );
        let mut jump_edges = HashSet::new();
        let mut jump_yaws = HashMap::new();
        for (from, to, yaw) in jump_triples {
            jump_edges.insert((from, to));
            jump_yaws.insert((from, to), yaw);
        }
        Self {
            nodes,
            adj,
            jump_edges,
            jump_yaws,
            swim_edges: HashSet::new(),
            water_nodes: HashSet::new(),
            ride_edges: HashSet::new(),
            ride_info: HashMap::new(),
            teleport_edges: HashSet::new(),
        }
    }

    /// Inject pre-serialized swim edges + water-node tags (mapcache deserialization,
    /// Plan 39). Both directions of each bidirectional swim edge are stored.
    pub fn set_swim_and_water(&mut self, swim: Vec<(usize, usize)>, water: Vec<usize>) {
        self.swim_edges = swim.into_iter().collect();
        self.water_nodes = water.into_iter().collect();
    }

    /// Swim edges and water-node indices for serialization (Plan 39), each sorted for
    /// determinism. Swim edges are returned directed exactly as stored (both directions).
    pub fn raw_swim_and_water(&self) -> (Vec<(usize, usize)>, Vec<usize>) {
        let mut swim: Vec<(usize, usize)> = self.swim_edges.iter().copied().collect();
        swim.sort_unstable();
        let mut water: Vec<usize> = self.water_nodes.iter().copied().collect();
        water.sort_unstable();
        (swim, water)
    }

    /// True if node `idx` lies inside a water volume (Plan 39).
    pub fn is_water_node(&self, idx: usize) -> bool {
        self.water_nodes.contains(&idx)
    }

    /// True if the directed edge `(a, b)` is a swim edge (Plan 39).
    pub fn is_swim_edge(&self, a: usize, b: usize) -> bool {
        self.swim_edges.contains(&(a, b))
    }

    /// Add a bidirectional ride edge (Plan 42) between nodes `a` (board side) and `b`
    /// (dismount side), with cost `cost`. `info_ab` describes the ride taken when crossing
    /// `a → b`; the reverse `b → a` gets the board/dismount swapped (same far endpoints).
    pub fn add_ride_edge(&mut self, a: usize, b: usize, cost: f32, info_ab: RideInfo) {
        if a >= self.adj.len() || b >= self.adj.len() {
            return;
        }
        self.adj[a].push((b, cost));
        self.adj[b].push((a, cost));
        self.ride_edges.insert((a, b));
        self.ride_edges.insert((b, a));
        self.ride_info.insert((a, b), info_ab);
        // Reverse ride: board where the a→b ride dismounted, ride back to the a side.
        self.ride_info.insert(
            (b, a),
            RideInfo {
                board: info_ab.far,
                far: info_ab.board,
                dismount: self.nodes[a],
                model_index: info_ab.model_index,
                vertical: info_ab.vertical,
                board_ent: info_ab.far_ent,
                far_ent: info_ab.board_ent,
                ladder: info_ab.ladder,
                // The reverse of a ladder edge is a descent, which never needs a mount.
                mount: LadderMount::Walk,
                stand_offset: info_ab.stand_offset,
            },
        );
    }

    /// Re-type uphill walk edges a player cannot WALK but can HOP as jump edges (Plan 76 T6).
    ///
    /// [`walkable_stair`] slices a climb into equal sub-steps of at most [`STEP`], so a single
    /// 24 u riser passes as two 12 u steps. The engine does not slice: `PM_StepSlideMove`
    /// lifts the hull 18 u and no more, and the bot stops dead at the riser (q2dm3's ladder
    /// alcove — 11 of 16 live bots ended their run there). The edge is real, it just needs the
    /// jump button, so it keeps its place and cost and only changes kind. Downhill is
    /// untouched: walking off a 24 u riser needs nothing.
    ///
    /// Returns the number of directed edges re-typed.
    pub fn type_riser_hops(&mut self, cm: &CollisionModel) -> usize {
        let graph = &*self;
        let hops: Vec<(usize, usize, f32)> = (0..graph.nodes.len())
            .into_par_iter()
            .flat_map_iter(|a| {
                graph.adj[a].iter().filter_map(move |&(b, _)| {
                    let (pa, pb) = (graph.nodes[a], graph.nodes[b]);
                    if pb[2] - pa[2] <= STEP
                        || !matches!(graph.edge_kind(a, b), EdgeKind::Walk)
                        || step_walk(cm, pa, pb, STEP)
                        || !step_walk(cm, pa, pb, HOP_RISER)
                    {
                        return None;
                    }
                    Some((a, b, (pb[1] - pa[1]).atan2(pb[0] - pa[0]).to_degrees()))
                })
            })
            .collect();
        for &(a, b, yaw) in &hops {
            self.jump_edges.insert((a, b));
            self.jump_yaws.insert((a, b), yaw);
        }
        hops.len()
    }

    /// Is there a directed route `from → to`? A plain flood over stored edge directions —
    /// what A\* can traverse, unlike [`Self::components`], which ignores direction.
    pub fn reaches(&self, from: usize, to: usize) -> bool {
        if from >= self.adj.len() || to >= self.adj.len() {
            return false;
        }
        let mut seen = vec![false; self.adj.len()];
        let mut stack = vec![from];
        seen[from] = true;
        while let Some(u) = stack.pop() {
            if u == to {
                return true;
            }
            for &(v, _) in &self.adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    stack.push(v);
                }
            }
        }
        false
    }

    /// A ride edge in ONE direction only (Plan 76 T6): a ladder mounted by leaping a gap
    /// goes up; coming back down it would end in whatever the gap is over.
    pub fn add_ride_edge_one_way(&mut self, a: usize, b: usize, cost: f32, info_ab: RideInfo) {
        if a >= self.adj.len() || b >= self.adj.len() {
            return;
        }
        self.adj[a].push((b, cost));
        self.ride_edges.insert((a, b));
        self.ride_info.insert((a, b), info_ab);
    }

    /// True if the directed edge `(a, b)` is a ride edge (Plan 42).
    pub fn is_ride_edge(&self, a: usize, b: usize) -> bool {
        self.ride_edges.contains(&(a, b))
    }

    /// Add a **one-way** teleporter edge `pad → dest` (Plan 52). The reverse direction
    /// is never implied — Q2 teleporters are one-way.
    pub fn add_teleport_edge(&mut self, pad: usize, dest: usize, cost: f32) {
        if pad >= self.adj.len() || dest >= self.adj.len() {
            return;
        }
        self.adj[pad].push((dest, cost));
        self.teleport_edges.insert((pad, dest));
    }

    /// True if the directed edge `(a, b)` is a teleporter edge (Plan 52).
    pub fn is_teleport_edge(&self, a: usize, b: usize) -> bool {
        self.teleport_edges.contains(&(a, b))
    }

    /// Inject pre-serialized teleporter edges (mapcache deserialization, Plan 52).
    pub fn set_teleports(&mut self, teleports: Vec<(usize, usize)>) {
        self.teleport_edges = teleports.into_iter().collect();
    }

    /// Teleporter edges for serialization (Plan 52), sorted for determinism. Directed
    /// `(pad, dest)` exactly as stored.
    pub fn raw_teleports(&self) -> Vec<(usize, usize)> {
        let mut t: Vec<(usize, usize)> = self.teleport_edges.iter().copied().collect();
        t.sort_unstable();
        t
    }

    /// The [`RideInfo`] for the directed ride edge `(from, to)`, if it is one (Plan 42).
    pub fn ride_info(&self, from: usize, to: usize) -> Option<RideInfo> {
        self.ride_info.get(&(from, to)).copied()
    }

    /// Inject pre-serialized ride edges (mapcache deserialization, Plan 42). Each tuple is a
    /// directed `(from, to, RideInfo)`; both directions are stored explicitly by the caller.
    pub fn set_rides(&mut self, rides: Vec<(usize, usize, RideInfo)>) {
        for (from, to, info) in rides {
            self.ride_edges.insert((from, to));
            self.ride_info.insert((from, to), info);
        }
    }

    /// Ride edges for serialization (Plan 42), sorted for determinism. Returns directed
    /// `(from, to, RideInfo)` exactly as stored (both directions).
    pub fn raw_rides(&self) -> Vec<(usize, usize, RideInfo)> {
        let mut rides: Vec<(usize, usize, RideInfo)> = self
            .ride_info
            .iter()
            .map(|(&(f, t), &info)| (f, t, info))
            .collect();
        rides.sort_by_key(|&(f, t, _)| (f, t));
        rides
    }

    /// Borrow the graph's raw components for serialization. Returns clones of the
    /// internal data so the graph remains usable afterward. `jump_triples` is sorted
    /// `(from, to, launch_yaw)` for determinism across runs.
    #[allow(clippy::type_complexity)]
    pub fn raw_parts(
        &self,
    ) -> (
        Vec<[f32; 3]>,
        Vec<Vec<(usize, f32)>>,
        Vec<(usize, usize, f32)>,
    ) {
        let mut jump_triples: Vec<(usize, usize, f32)> = self
            .jump_yaws
            .iter()
            .map(|(&(f, t), &y)| (f, t, y))
            .collect();
        jump_triples.sort_by_key(|&(f, t, _)| (f, t));
        (self.nodes.clone(), self.adj.clone(), jump_triples)
    }

    /// Add a node to the graph and return its index.
    pub fn add_node(&mut self, node: [f32; 3]) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(node);
        self.adj.push(Vec::new());
        idx
    }

    /// Add a bidirectional edge between two nodes.
    pub fn add_edge(&mut self, a: usize, b: usize, cost: f32) {
        if a < self.adj.len() && b < self.adj.len() {
            self.adj[a].push((b, cost));
            self.adj[b].push((a, cost));
        }
    }

    /// Connected components (BFS). Useful for diagnosing multi-level fragmentation.
    /// WARNING: O(n + e) - expensive for large graphs. Cache the result if calling multiple times.
    pub fn components(&self) -> Vec<Vec<usize>> {
        let n = self.nodes.len();
        // Group over the UNDIRECTED view of the adjacency (Plan 35 T3). Walk edges are stored
        // bidirectionally, but jump-down bridges are ONE-WAY (`adj[hi] → lo` only) — a
        // forward-only DFS made the grouping visit-order-dependent: if the lower floor was
        // visited first, a hi→lo drop edge never merged the pair even though A* happily paths
        // across it (q2dm7's play areas were split this way while a route existed). One-way
        // drops COUNT as connectivity by design (the q2dm3 jump-bridge precedent); build the
        // reverse adjacency so the DFS sees them from both sides.
        let mut rev: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (u, nbs) in self.adj.iter().enumerate() {
            for &(nb, _) in nbs {
                rev[nb].push(u);
            }
        }
        let mut seen = vec![false; n];
        let mut comps = Vec::new();
        for start in 0..n {
            if seen[start] {
                continue;
            }
            let mut comp = Vec::new();
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(u) = stack.pop() {
                comp.push(u);
                for &(nb, _) in &self.adj[u] {
                    if !seen[nb] {
                        seen[nb] = true;
                        stack.push(nb);
                    }
                }
                for &nb in &rev[u] {
                    if !seen[nb] {
                        seen[nb] = true;
                        stack.push(nb);
                    }
                }
            }
            comps.push(comp);
        }
        comps.sort_by_key(|b| std::cmp::Reverse(b.len()));
        comps
    }

    /// Number of outgoing edges from node `idx` (for diagnostics).
    pub fn adj_count(&self, idx: usize) -> usize {
        self.adj.get(idx).map_or(0, |v| v.len())
    }

    /// Outgoing edges `(neighbor_idx, cost)` from node `idx` (for diagnostics/tools).
    pub fn neighbors(&self, idx: usize) -> &[(usize, f32)] {
        self.adj.get(idx).map_or(&[], |v| v.as_slice())
    }

    /// Sorted list of unique Z-levels of all neighbors of node `idx` (for diagnostics).
    pub fn adj_neighbor_z_levels(&self, idx: usize) -> Vec<i32> {
        let Some(neighbors) = self.adj.get(idx) else {
            return vec![];
        };
        let mut zs: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
        for &(nb, _) in neighbors {
            if let Some(p) = self.nodes.get(nb) {
                zs.insert(p[2] as i32);
            }
        }
        zs.into_iter().collect()
    }

    /// Nearest waypoint to `p` (linear; graphs are modest).
    pub fn nearest(&self, p: &[f32; 3]) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| dist2(a, p).total_cmp(&dist2(b, p)))
            .map(|(i, _)| i)
    }

    /// BFS from `start`; among all reachable nodes, return the one nearest to `target`.
    /// Used when start and a desired goal are in different components.
    pub fn nearest_reachable_from(&self, start: usize, target: &[f32; 3]) -> Option<usize> {
        let n = self.nodes.len();
        let mut seen = vec![false; n];
        let mut queue = std::collections::VecDeque::new();
        seen[start] = true;
        queue.push_back(start);
        let mut best: Option<(usize, f32)> = None;
        while let Some(u) = queue.pop_front() {
            let d = dist2(&self.nodes[u], target);
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((u, d));
            }
            for &(nb, _) in &self.adj[u] {
                if !seen[nb] {
                    seen[nb] = true;
                    queue.push_back(nb);
                }
            }
        }
        best.map(|(i, _)| i)
    }

    /// A* path from node `start` to `goal` (node indices), or `None` if unreachable.
    pub fn path(&self, start: usize, goal: usize) -> Option<Vec<usize>> {
        self.path_inner(start, goal, |_| 0.0, |_, _| 0.0)
    }

    /// Single-source Dijkstra flood: the best travel cost from `from` to EVERY node
    /// (`f32::INFINITY` = unreachable, including everything when `from` is out of range).
    ///
    /// The Xonotic-style rating session's primitive (Plan 59 T5): havocbot floods the graph
    /// ONCE per goal-rating session (`navigation_markroutes`, `navigation.qc:1082-1169`) and
    /// then rates N candidates against the per-node costs, instead of running N point
    /// queries. Costs are in the same units as the graph's edge costs (the `path*` family).
    /// Runtime-only — no mapcache format impact.
    pub fn flood_costs(&self, from: usize) -> Vec<f32> {
        self.flood_costs_weighted(from, &[])
    }

    /// [`Self::flood_costs`] with the same per-node **additive cost overlay** semantics as
    /// [`Self::path_weighted`]: edge cost `cur→nb` = `(base_cost + overlay[cur]).max(EPS)`;
    /// missing overlay entries read 0.
    pub fn flood_costs_weighted(&self, from: usize, overlay: &[f32]) -> Vec<f32> {
        let n = self.nodes.len();
        let mut g = vec![f32::INFINITY; n];
        if from >= n {
            return g;
        }
        let mut closed = vec![false; n];
        g[from] = 0.0;
        let mut open: BinaryHeap<Reverse<(FOrd, usize)>> = BinaryHeap::new();
        open.push(Reverse((FOrd(0.0), from)));
        while let Some(Reverse((_, cur))) = open.pop() {
            if closed[cur] {
                continue;
            }
            closed[cur] = true;
            let add = overlay.get(cur).copied().unwrap_or(0.0);
            for &(nb, cost) in &self.adj[cur] {
                if closed[nb] {
                    continue;
                }
                let ng = g[cur] + (cost + add).max(EPS);
                if ng < g[nb] {
                    g[nb] = ng;
                    open.push(Reverse((FOrd(ng), nb)));
                }
            }
        }
        g
    }

    /// A* path from `start` to `goal` with a per-node **additive cost overlay**
    /// added to each edge leaving a node (Plan 08 T3): edge cost `cur→nb` =
    /// `(base_cost + overlay[cur]).max(EPS)`. A positive overlay (danger) makes a
    /// node costly to leave → routes around it; a negative overlay (popularity)
    /// makes it cheap → gravitates toward it. Reachability is unchanged (the
    /// overlay never removes an edge), so this returns `None` iff [`Self::path`].
    ///
    /// The heuristic stays Euclidean distance (a base-cost lower bound); with a
    /// negative overlay it may be inadmissible, yielding a slightly suboptimal
    /// path — acceptable, since we *want* the popularity bias to show through.
    pub fn path_weighted(&self, start: usize, goal: usize, overlay: &[f32]) -> Option<Vec<usize>> {
        self.path_inner(
            start,
            goal,
            |cur| overlay.get(cur).copied().unwrap_or(0.0),
            |_, _| 0.0,
        )
    }

    /// [`Self::path_weighted`] with a **directed-edge blacklist** as well, which is what
    /// the fell-off-ledge recovery needs: the overlay arm of `plan_path` could not express
    /// an edge penalty at all, so a blacklisted edge was re-crossed on the next replan
    /// whenever a risk overlay was active (Plan 75 T15 / F16).
    ///
    /// All three penalties are additive on the edge *leaving* `cur`, inside the same
    /// `.max(EPS)` clamp the other entry points use — moving them outside the clamp would
    /// change the unpenalised case. Because this routes through `path_inner` it keeps the
    /// z-penalty; before T15 the edge-blacklist reroute was the one path that could take
    /// the 30-40 s down-then-up detour the z-penalty exists to prevent.
    ///
    /// PENALTY does not remove an edge: a blacklisted edge with no alternative is still
    /// traversed, expensively, so reachability is preserved.
    pub fn path_weighted_excluding_edges(
        &self,
        start: usize,
        goal: usize,
        overlay: &[f32],
        node_bl: &HashSet<usize>,
        edge_bl: &HashSet<(usize, usize)>,
    ) -> Option<Vec<usize>> {
        self.path_inner(
            start,
            goal,
            // `.get()`, not indexing: a short overlay must read 0, not panic in a bot task.
            |cur| {
                let mut c = overlay.get(cur).copied().unwrap_or(0.0);
                if node_bl.contains(&cur) {
                    c += BLACKLIST_PENALTY;
                }
                c
            },
            |cur, nb| {
                if edge_bl.contains(&(cur, nb)) {
                    BLACKLIST_PENALTY
                } else {
                    0.0
                }
            },
        )
    }

    /// A* path from `start` to `goal`, excluding (heavily penalising) any node in
    /// `blacklist`. Used by the navigation driver's give-up recovery: when a bot
    /// repeatedly fails to traverse a waypoint, that node is blacklisted so the next
    /// plan routes around it rather than retrying the same path.
    pub fn path_excluding(
        &self,
        start: usize,
        goal: usize,
        blacklist: &HashSet<usize>,
    ) -> Option<Vec<usize>> {
        if blacklist.is_empty() {
            return self.path(start, goal);
        }
        self.path_inner(
            start,
            goal,
            |cur| {
                if blacklist.contains(&cur) {
                    BLACKLIST_PENALTY
                } else {
                    0.0
                }
            },
            |_, _| 0.0,
        )
    }

    /// Like `path_excluding` but also penalises specific directed edges `(from, to)`.
    /// Node blacklist and edge blacklist are applied independently and additively.
    /// Used by the fell-off-ledge recovery to avoid the exact staircase approach
    /// that caused a fall without blocking all routes through those nodes.
    ///
    /// Like `path_excluding` but also penalises specific directed edges `(from, to)`.
    /// Node blacklist and edge blacklist are applied independently and additively.
    /// Used by the fell-off-ledge recovery to avoid the exact staircase approach
    /// that caused a fall without blocking all routes through those nodes.
    ///
    /// A thin wrapper over [`Self::path_weighted_excluding_edges`] with no overlay (Plan
    /// 75 T15). It used to hand-roll its own A\* loop, whose heuristic was plain
    /// Euclidean — it lacked the z-penalty every other entry point has, while this
    /// function's own empty-blacklist early return went through `path()`, which has it.
    /// So adding the *first* blacklisted item flipped the heuristic under the search: the
    /// empty and the populated cases were routed by two different functions, and the
    /// fell-off-ledge reroute — characteristically downhill, exactly where `vpen` matters
    /// most — was the one path that could still take the 30-40 s down-then-up detour the
    /// penalty exists to prevent. Pinned by
    /// `an_empty_and_a_populated_blacklist_must_agree_on_the_route`.
    ///
    /// The empty-blacklist early return is gone with the loop: with one shared loop it
    /// buys nothing, and it was the mechanism of the discontinuity above.
    /// (`path_excluding` keeps its own, which is a true no-op — `path()` is `path_inner`
    /// with always-zero closures.) `start == goal` is handled by `path_inner`, which
    /// returns `Some(vec![start])` without consulting either blacklist, as this did.
    ///
    /// Kept as a NAMED wrapper rather than having callers pass `&[]` to
    /// `path_weighted_excluding_edges` directly: a bare `&[]` at a call site reads as
    /// "no penalties" to the next person, and the name carries the intent.
    pub fn path_excluding_edges(
        &self,
        start: usize,
        goal: usize,
        node_bl: &HashSet<usize>,
        edge_bl: &HashSet<(usize, usize)>,
    ) -> Option<Vec<usize>> {
        self.path_weighted_excluding_edges(start, goal, &[], node_bl, edge_bl)
    }

    /// String-pull smoothing (Plan 14 T1): collapse a grid path into the longest
    /// legal straight runs. From `from` (current bot position), scan forward through
    /// `path`; for each node the LOS trace is clear, keep extending; the first
    /// blocked candidate commits the last-visible node as the new apex. Repeat until
    /// the goal is reached. Returns a new node-index sequence (subset of `path`).
    ///
    /// Uses a **hull** trace at the bot's own WIDTH/DEPTH (`SMOOTH_MINS`/`SMOOTH_MAXS`,
    /// ±16/±24 under `MASK_PLAYERSOLID`) — not a zero-size point trace, as this comment
    /// previously claimed. A point trace clears an inside corner the bot's body cannot, which
    /// is the wall-bumping the hull sizes exist to prevent; individual edges already have
    /// clearance from `generate()`, and the string-pull only checks whether the intermediate
    /// nodes can be skipped. This is the "Simple Stupid Funnel Algorithm" via successive LOS
    /// tests (distilled §9).
    ///
    /// **Contract (Plan 75 T14, F44c):** a commit never collapses over a non-`Walk` edge.
    /// Both endpoints of every `Jump`/`Swim`/`Ride`/`Teleport` edge in `path` remain adjacent
    /// in the result — ladders included, since a ladder is `EdgeKind::Ride` with
    /// `RideInfo.ladder`. Consequence for callers: on a path containing such an edge the
    /// smoothed result may be no shorter than `path`. Smoothing is only a shortcut — nothing
    /// here can make a path unreachable, because the unsmoothed `path` is always available.
    pub fn smooth_path(&self, cm: &CollisionModel, path: &[usize], from: [f32; 3]) -> Vec<usize> {
        if path.len() <= 2 {
            return path.to_vec();
        }

        // Maximum allowed Z-delta when collapsing an intermediate node.
        //
        // A zero-size point trace between staircase landings clears solid geometry
        // (the staircase interior is open air), so naive smoothing eliminates all
        // intermediate stair nodes and leaves a diagonal path that exits the staircase
        // edge and causes the bot to walk off into free-fall.  Capping dz preserves
        // staircase sequences: each stair step is ~18 u (STEP), so 2.5 steps ≈ 48 u
        // is safely above noise but well below a real staircase run (~136 u for a
        // multi-floor flight).  Ramps on flat terrain accumulate < 24 u per node, so
        // gentle slopes are still smoothable.
        const MAX_SMOOTH_DZ: f32 = 48.0;
        // Cap horizontal lookahead: point traces clear staircase interiors and
        // platform voids (the Z-delta cap handles stairs; the hdist cap limits
        // how far the bot races before it can react to an edge).  5 grid cells
        // (120u) is enough to shortcut local wall corners without sending the bot
        // 600u across an open platform toward a distant waypoint it may overshoot.
        const MAX_SMOOTH_HDIST: f32 = 120.0;

        let mut result = Vec::new();
        result.push(path[0]);

        let mut apex = from;
        let mut commit_idx = 0usize; // index in `path` we most recently committed

        // Smoothing LOS hull: full bot WIDTH/DEPTH (±16) so a shortcut that would
        // clip the bot's body on an inside corner is rejected (a zero-width point
        // trace clears such corners and causes wall-bumping). Ceiling headroom is
        // reduced from +32 to +24 to avoid spurious `startsolid` at high nodes whose
        // hull top exactly touches a low ceiling (e.g. q2dm1 z=920 node under z=952
        // ceiling) — that edge case previously made the team disable hull smoothing.
        const SMOOTH_MINS: [f32; 3] = [-16.0, -16.0, -24.0];
        const SMOOTH_MAXS: [f32; 3] = [16.0, 16.0, 24.0];
        while commit_idx < path.len() - 1 {
            // Scan forward from apex for the furthest LOS-clear node.
            let mut furthest = commit_idx;
            for (j, &node_idx) in path.iter().enumerate().skip(commit_idx + 1) {
                let candidate = self.nodes[node_idx];
                // Don't smooth across significant elevation changes: the trace
                // may clear staircase interiors even though the bot can't walk there
                // directly (it needs the actual stair geometry underfoot).
                if (candidate[2] - apex[2]).abs() > MAX_SMOOTH_DZ {
                    break;
                }
                // Cap horizontal range: a bot aiming for a far node can overshoot
                // ledge edges at full speed before it can correct course.
                let hdist2 = (candidate[0] - apex[0]).powi(2) + (candidate[1] - apex[1]).powi(2);
                if hdist2 > MAX_SMOOTH_HDIST * MAX_SMOOTH_HDIST {
                    break;
                }
                // F44c (Plan 75 T14): never collapse across an edge that is not `Walk`.
                //
                // Committing index `f` replaces every edge `(c,c+1) … (f-1,f)` with one
                // chord, so the edges DESTROYED by a commit are exactly those — and the
                // follower reads an edge's kind from the two nodes it joins. Candidate `j`'s
                // *entering* edge is `(j-1, j)`; at `j == commit_idx + 1` that is the apex's
                // own leaving edge, which is why this check must run for EVERY scanned `j`
                // and not be guarded by `j > commit_idx + 1`. Guarding it leaves the one edge
                // the round that destroys it never consulted.
                //
                // A Jump/Swim/Ride/Teleport edge is an instruction, not geometry: losing it
                // means the bot walks off the ledge, misses the train, or strolls past a
                // teleport pad it can no longer target. Ladders are `EdgeKind::Ride` with
                // `RideInfo.ladder`, so they are covered here too.
                //
                // Breaking (not `continue`-ing or skipping) is what makes this complete: the
                // scan stops, `furthest` stays where it was, and when nothing was committable
                // the `else` branch below advances exactly one node — which is precisely
                // "commit `commit_idx + 1`", keeping both ends of the non-Walk edge.
                //
                // Placed after the cheap geometric gates and before `cm.trace`: a hull trace
                // dominates the hash probes `edge_kind` costs, so this slot skips the trace
                // for non-Walk candidates without paying the probes for geometrically
                // infeasible ones. Same shape as `brains/zb2.rs`'s per-candidate `Walk` test.
                if !matches!(self.edge_kind(path[j - 1], node_idx), EdgeKind::Walk) {
                    break;
                }
                let t = cm.trace(
                    &apex,
                    &candidate,
                    &SMOOTH_MINS,
                    &SMOOTH_MAXS,
                    MASK_PLAYERSOLID,
                );
                if t.fraction >= 1.0 && !t.startsolid {
                    furthest = j;
                } else {
                    break; // first block — stop scanning
                }
            }

            if furthest > commit_idx {
                // Commit the furthest visible node.
                if result.last().copied() != Some(path[furthest]) {
                    result.push(path[furthest]);
                }
                apex = self.nodes[path[furthest]];
                commit_idx = furthest;
            } else {
                // Even the immediate next node is not LOS-clear — step past it.
                let next = commit_idx + 1;
                if result.last().copied() != Some(path[next]) {
                    result.push(path[next]);
                }
                apex = self.nodes[path[next]];
                commit_idx = next;
            }
        }

        result
    }

    /// Seed nav nodes at DM spawn origins (Plan 14 T3). For each spawn position
    /// that has no existing node within `STEP`, validate the position is walkable
    /// (hull not startsolid), add it, and hull-trace-connect it to nearby nodes
    /// (within ~128 u, same height-step constraint as `generate`). Returns the
    /// number of nodes added.
    pub fn seed_spawns(&mut self, cm: &CollisionModel, spawns: &[[f32; 3]]) -> usize {
        let mut to_add: Vec<[f32; 3]> = Vec::new();
        for &sp in spawns {
            // Skip if an existing node (or already-queued spawn) is close enough.
            let already = self.nodes.iter().chain(to_add.iter()).any(|n| {
                let dx = n[0] - sp[0];
                let dy = n[1] - sp[1];
                let dz = n[2] - sp[2];
                dx * dx + dy * dy + dz * dz < STEP * STEP
            });
            if already {
                continue;
            }
            // Validate the spawn position is not embedded in solid geometry.
            let stand = cm.trace(&sp, &sp, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
            if stand.startsolid {
                continue;
            }
            to_add.push(sp);
        }

        // seed nodes use a tighter dz cap than STAIR_MAX: only connect to nodes
        // within 3 stair steps (3×STEP=54u) of the seed position. Cross-floor
        // connections (e.g. weapon node at z=912 to a platform at z=792) are
        // invalid — the bot cannot walk 100+ units straight up — and the main
        // graph (generate + bridge_components) already handles real staircase
        // connections between floors.
        const SEED_MAX_DZ: f32 = STEP * 3.0; // 54 u ≈ 3 stair steps
        let added = to_add.len();
        for wp in to_add {
            let new_idx = self.nodes.len();
            self.nodes.push(wp);
            self.adj.push(Vec::new());
            // Connect to all existing nodes (pre-this-addition) within reach.
            for other_idx in 0..new_idx {
                let other = self.nodes[other_idx];
                let dz = wp[2] - other[2];
                if dz.abs() > SEED_MAX_DZ {
                    continue;
                }
                let d2 = {
                    let dx = wp[0] - other[0];
                    let dy = wp[1] - other[1];
                    dx * dx + dy * dy
                };
                if d2 > 128.0 * 128.0 {
                    continue;
                }
                let connected = if dz.abs() <= STEP {
                    let t = cm.trace(&wp, &other, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
                    if !t.startsolid && t.fraction >= 1.0 {
                        true
                    } else if dz.abs() > 0.5 {
                        let (lower, upper) = if dz < 0.0 { (wp, other) } else { (other, wp) };
                        walkable_stair(cm, lower, upper)
                    } else {
                        false
                    }
                } else {
                    let (lower, upper) = if dz < 0.0 { (wp, other) } else { (other, wp) };
                    walkable_stair(cm, lower, upper)
                };
                if !connected {
                    continue;
                }
                let cost = dist(&wp, &other);
                self.adj[new_idx].push((other_idx, cost));
                self.adj[other_idx].push((new_idx, cost));
            }
        }
        added
    }

    /// Connect an already-added node at `idx` to all OTHER nodes in the graph that
    /// are within `max_hdist` horizontally and `STAIR_MAX` vertically, using the
    /// same hull/stair trace logic as `generate`. Bidirectional edges are added.
    /// Returns the number of new edges added. Used to wire elevator (func_plat) nodes
    /// into the existing walkable graph after the main generation pass.
    pub fn connect_node_to_nearby(
        &mut self,
        cm: &CollisionModel,
        idx: usize,
        max_hdist: f32,
    ) -> usize {
        let wp = self.nodes[idx];
        let mut added = 0;
        let n = self.nodes.len();
        for other_idx in 0..n {
            if other_idx == idx {
                continue;
            }
            let other = self.nodes[other_idx];
            let dz = wp[2] - other[2];
            if dz.abs() > STAIR_MAX {
                continue;
            }
            let dx = wp[0] - other[0];
            let dy = wp[1] - other[1];
            if dx * dx + dy * dy > max_hdist * max_hdist {
                continue;
            }
            if self.adj[idx].iter().any(|&(nb, _)| nb == other_idx) {
                continue; // already connected
            }
            let connected = if dz.abs() <= STEP {
                let t = cm.trace(&wp, &other, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
                if !t.startsolid && t.fraction >= 1.0 {
                    true
                } else if dz.abs() > 0.5 {
                    let (lower, upper) = if dz > 0.0 { (other, wp) } else { (wp, other) };
                    walkable_stair(cm, lower, upper)
                } else {
                    false
                }
            } else {
                let (lower, upper) = if dz > 0.0 { (other, wp) } else { (wp, other) };
                walkable_stair(cm, lower, upper)
            };
            if connected {
                let cost = dist(&wp, &other);
                self.adj[idx].push((other_idx, cost));
                self.adj[other_idx].push((idx, cost));
                added += 1;
            }
        }
        added
    }

    /// Stitch together fragments of the nav graph that are *physically* walkable into
    /// each other but were left in separate connected components because grid sampling
    /// dropped the threshold column between them (a doorway, a 1–2 cell gap, a step
    /// where the multi-floor probe landed on a different z per column).
    ///
    /// The strict 8-neighbour edge-builder in [`Self::generate`] only links nodes in
    /// adjacent grid cells (`dh <= ~34 u`). When two walkable regions are sampled but
    /// the cells exactly on their shared border aren't, the regions never connect even
    /// though a player walks straight across. This pass looks for the *closest* node
    /// pair between two different components within `max_hdist` horizontally and
    /// `STAIR_MAX` vertically, and adds an edge iff `walkable_link_bridge` confirms a
    /// clear hull/stair path. The trace guard makes it impossible to bridge across a wall,
    /// ceiling, or floor (e.g. the unreachable roof component stays isolated).
    ///
    /// Runs repeatedly to a fixed point: bridging A↔B can expose a now-reachable C.
    /// Uses a spatial hash bucketed at `max_hdist` so it stays near-linear, not O(n²).
    /// Returns the total number of bridge edges added across all iterations.
    pub fn bridge_components(&mut self, cm: &CollisionModel, max_hdist: f32) -> usize {
        let mut total = 0;
        // A handful of iterations reaches a fixed point on real maps; cap to be safe.
        for _ in 0..8 {
            let added = self.bridge_pass(cm, max_hdist);
            total += added;
            if added == 0 {
                break;
            }
        }
        total
    }

    /// One sweep of [`Self::bridge_components`]. Computes current components, then for
    /// every node tries to connect it to the nearest node in a *different* component
    /// within range. Returns the number of edges added this pass.
    fn bridge_pass(&mut self, cm: &CollisionModel, max_hdist: f32) -> usize {
        let n = self.nodes.len();
        if n == 0 {
            return 0;
        }

        // node → component id (so we only bridge across components, never within).
        let comps = self.components();
        let mut comp_id = vec![usize::MAX; n];
        for (ci, c) in comps.iter().enumerate() {
            for &node in c {
                comp_id[node] = ci;
            }
        }
        if comps.len() <= 1 {
            return 0; // already fully connected
        }

        // Spatial hash bucketed at `max_hdist` so each node only examines the 3×3
        // block of cells around it (any node within max_hdist lives in one of them).
        let cell = max_hdist.max(1.0);
        let key = |p: &[f32; 3]| ((p[0] / cell).floor() as i32, (p[1] / cell).floor() as i32);
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, p) in self.nodes.iter().enumerate() {
            buckets.entry(key(p)).or_default().push(i);
        }

        // Enumerate every cross-component pair within range and test walkability.
        // Using `j > i` enumerates each unordered pair exactly once. The expensive part is
        // `walkable_stair_link_orig` (cm traces); it is read-only, so the per-`i` candidate
        // search runs in PARALLEL across cores. `flat_map_iter` preserves order, so the
        // collected candidate list (and the sequential apply below) is identical to a serial
        // pass. The component ids + spatial buckets are read-only here.
        let max_h2 = max_hdist * max_hdist;
        let nodes = &self.nodes;
        let comp_id = &comp_id;
        let buckets = &buckets;
        let candidates: Vec<(usize, usize, f32)> = (0..n)
            .into_par_iter()
            .flat_map_iter(move |i| {
                let a = nodes[i];
                let (kx, ky) = key(&a);
                let mut local: Vec<(usize, usize, f32)> = Vec::new();
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        let Some(cellnodes) = buckets.get(&(kx + dx, ky + dy)) else {
                            continue;
                        };
                        for &j in cellnodes {
                            if j <= i || comp_id[j] == comp_id[i] {
                                continue; // each pair once; skip same-component
                            }
                            let b = nodes[j];
                            if (b[2] - a[2]).abs() > STAIR_MAX {
                                continue;
                            }
                            let h2 = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
                            if h2 > max_h2 {
                                continue;
                            }
                            if walkable_stair_link_orig(cm, a, b) {
                                local.push((i, j, dist(&a, &b)));
                            }
                        }
                    }
                }
                local.into_iter()
            })
            .collect();

        let mut added = 0;
        for (i, j, cost) in candidates {
            // Skip if a previous candidate this pass already linked these two.
            if self.adj[i].iter().any(|&(nb, _)| nb == j) {
                continue;
            }
            self.adj[i].push((j, cost));
            self.adj[j].push((i, cost));
            added += 1;
        }
        added
    }

    /// Bridge disconnected components via **vertical jump-down links** (Plan 42). Many
    /// q2dm3 floors connect only by dropping off a higher ledge onto a lower one (same XY,
    /// `dz` 56–256) — a move [`detect_jump_edges`] misses because its probe reaches only
    /// `spacing*1.5` (~36u). For every near-vertical cross-component node pair (horizontal
    /// `≤ max_hdist`, drop in `(STEP, max_fall]`) with a clear launch arc, add a
    /// `Jump{launch_yaw}` edge from the higher node to the lower one. Repeats up to
    /// `passes` times so a chain of floors fuses. Returns total jump edges added.
    ///
    /// One-directional (down) by design — Q2 lets you fall off a ledge but not jump back
    /// up the same height; the return route is a lift/stair the graph already has. Guarded
    /// by arc-clearance traces and a tight `max_hdist` (only genuine vertical drops), so it
    /// cannot manufacture a horizontal false bridge.
    pub fn bridge_components_via_jump(
        &mut self,
        cm: &CollisionModel,
        max_hdist: f32,
        max_fall: f32,
        passes: usize,
    ) -> usize {
        let zero = [0.0f32; 3];
        let mut total = 0;
        for _ in 0..passes {
            let n = self.nodes.len();
            let comps = self.components();
            if comps.len() <= 1 {
                break;
            }
            let mut comp_id = vec![usize::MAX; n];
            let mut comp_size = vec![0usize; comps.len()];
            for (ci, c) in comps.iter().enumerate() {
                comp_size[ci] = c.len();
                for &node in c {
                    comp_id[node] = ci;
                }
            }

            let cell = max_hdist.max(1.0);
            let key = |p: &[f32; 3]| ((p[0] / cell).floor() as i32, (p[1] / cell).floor() as i32);
            let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
            for (i, p) in self.nodes.iter().enumerate() {
                buckets.entry(key(p)).or_default().push(i);
            }

            // For each unordered cross-component pair within range, validate a jump-down from
            // the higher node onto the lower. Parallel read-only search (mirrors bridge_pass).
            let max_h2 = max_hdist * max_hdist;
            let nodes = &self.nodes;
            let comp_id_ref = &comp_id;
            let buckets_ref = &buckets;
            let candidates: Vec<(usize, usize, f32, f32)> = (0..n)
                .into_par_iter()
                .flat_map_iter(move |i| {
                    let a = nodes[i];
                    let (kx, ky) = key(&a);
                    let mut local: Vec<(usize, usize, f32, f32)> = Vec::new();
                    for dx in -1..=1 {
                        for dy in -1..=1 {
                            let Some(cellnodes) = buckets_ref.get(&(kx + dx, ky + dy)) else {
                                continue;
                            };
                            for &j in cellnodes {
                                if j <= i || comp_id_ref[j] == comp_id_ref[i] {
                                    continue;
                                }
                                let b = nodes[j];
                                let h2 = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
                                if h2 > max_h2 {
                                    continue;
                                }
                                // Orient: hi = higher node, lo = lower.
                                let (hi, lo) = if a[2] >= b[2] { (i, j) } else { (j, i) };
                                if let Some((cost, yaw)) =
                                    jump_down_link(nodes, cm, &zero, max_fall, hi, lo)
                                {
                                    local.push((hi, lo, cost, yaw));
                                }
                            }
                        }
                    }
                    local.into_iter()
                })
                .collect();

            // Apply: shortest-drop candidates first, only if still cross-component (union-find
            // by re-checking comp membership as we add — keeps it a real bridge, avoids dupes).
            let mut cand = candidates;
            cand.sort_by(|x, y| x.2.partial_cmp(&y.2).unwrap());
            let mut uf = UnionFind::new(n);
            for (ci, c) in comps.iter().enumerate() {
                let _ = ci;
                let mut it = c.iter();
                if let Some(&first) = it.next() {
                    for &node in it {
                        uf.union(first, node);
                    }
                }
            }
            let mut added = 0;
            for (hi, lo, cost, yaw) in cand {
                if uf.find(hi) == uf.find(lo) {
                    continue; // already connected (this pass) → skip redundant
                }
                uf.union(hi, lo);
                self.adj[hi].push((lo, cost));
                self.jump_edges.insert((hi, lo));
                self.jump_yaws.insert((hi, lo), yaw);
                added += 1;
            }
            total += added;
            if added == 0 {
                break;
            }
        }
        total
    }

    /// Rescue pass for **stranded spawn-bearing components** (Plan 52). After
    /// [`Self::bridge_components_via_jump`], a component that still holds DM spawns but
    /// is not the play component gets one more chance: the same jump-down candidate
    /// search, but with a deeper `max_fall` and restricted to pairs linking the stranded
    /// component to the play component — spawnless ceiling/wall-top networks are never
    /// touched, so this cannot inflate the play area with junk surfaces.
    ///
    /// Motivation: base64's grenade-launcher room (spawn at `(-720,824,-520)`) exits via
    /// a ~288u floor-shaft drop — survivable in Q2 (minor fall damage) but past the
    /// universal `JUMP_BRIDGE_MAX_FALL` of 256 that q2dm* graphs are tuned to. Deep
    /// drops stay opt-in: this pass adds **one** shortest validated edge per stranded
    /// component (enough for the undirected connectivity gate and for A* to route the
    /// drop) and is a no-op on maps whose spawns already connect.
    pub fn rescue_stranded_spawns(
        &mut self,
        cm: &CollisionModel,
        max_hdist: f32,
        max_fall: f32,
        spawns: &[[f32; 3]],
    ) -> usize {
        let comps = self.components();
        if comps.len() <= 1 || spawns.is_empty() {
            return 0;
        }
        let mut comp_id = vec![usize::MAX; self.nodes.len()];
        for (ci, c) in comps.iter().enumerate() {
            for &node in c {
                comp_id[node] = ci;
            }
        }
        // Spawn count per component — the same nearest-node mapping the connectivity
        // gate uses, so "stranded" here is exactly what the gate would flag.
        let mut spawn_count = vec![0usize; comps.len()];
        for sp in spawns {
            if let Some(nd) = self.nearest(sp) {
                if comp_id[nd] != usize::MAX {
                    spawn_count[comp_id[nd]] += 1;
                }
            }
        }
        let Some(play) = (0..comps.len()).max_by_key(|&ci| (spawn_count[ci], comps[ci].len()))
        else {
            return 0;
        };
        let stranded: Vec<usize> = (0..comps.len())
            .filter(|&ci| ci != play && spawn_count[ci] > 0)
            .collect();
        if stranded.is_empty() {
            return 0;
        }
        for &ci in &stranded {
            tracing::debug!(
                comp = ci,
                nodes = comps[ci].len(),
                spawns = spawn_count[ci],
                "rescue: stranded spawn component"
            );
        }

        // Stranded components are small (a room, a ledge); iterate their nodes and scan
        // play-component nodes bucketed at `max_hdist` — cheaper than the full-graph
        // bucketing of the normal pass.
        let cell = max_hdist.max(1.0);
        let key = |p: &[f32; 3]| ((p[0] / cell).floor() as i32, (p[1] / cell).floor() as i32);
        let mut play_buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for &i in &comps[play] {
            play_buckets.entry(key(&self.nodes[i])).or_default().push(i);
        }

        let zero = [0.0f32; 3];
        let max_h2 = max_hdist * max_hdist;
        // (hi, lo, cost, yaw, stranded component)
        let mut candidates: Vec<(usize, usize, f32, f32, usize)> = Vec::new();
        let mut in_range = 0usize;
        for &ci in &stranded {
            for &i in &comps[ci] {
                let a = self.nodes[i];
                let (kx, ky) = key(&a);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        let Some(cellnodes) = play_buckets.get(&(kx + dx, ky + dy)) else {
                            continue;
                        };
                        for &j in cellnodes {
                            let b = self.nodes[j];
                            let h2 = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
                            if h2 > max_h2 {
                                continue;
                            }
                            let (hi, lo) = if a[2] >= b[2] { (i, j) } else { (j, i) };
                            let drop = self.nodes[hi][2] - self.nodes[lo][2];
                            if drop > STEP && drop <= max_fall {
                                in_range += 1;
                                tracing::trace!(
                                    hi = ?self.nodes[hi],
                                    lo = ?self.nodes[lo],
                                    drop,
                                    "rescue: geometric pair"
                                );
                            }
                            if let Some((cost, yaw)) =
                                jump_down_link(&self.nodes, cm, &zero, max_fall, hi, lo)
                            {
                                candidates.push((hi, lo, cost, yaw, ci));
                            }
                        }
                    }
                }
            }
        }
        tracing::debug!(
            in_range,
            candidates = candidates.len(),
            "rescue: validated jump-down candidates"
        );
        candidates.sort_by(|x, y| x.2.total_cmp(&y.2));
        let mut rescued_comps: HashSet<usize> = HashSet::new();
        let mut added = 0;
        for (hi, lo, cost, yaw, ci) in candidates {
            if !rescued_comps.insert(ci) {
                continue; // this stranded component already got its (shortest) edge
            }
            self.adj[hi].push((lo, cost));
            self.jump_edges.insert((hi, lo));
            self.jump_yaws.insert((hi, lo), yaw);
            added += 1;
        }
        added
    }

    /// The **play component**: the connected component containing the most DM spawn
    /// points. This is the area the game actually happens in — and the right set for
    /// bots to roam. It is NOT necessarily the component with the most *nodes*: large
    /// Q2 maps generate big spurious surface networks (perimeter wall-tops / ceilings
    /// sampled by the floor probe) that no player can reach. Those out-size the play
    /// area in node count but contain zero spawns. Spawn-presence is the true signal
    /// of "this is where players are," so we rank components by spawn count, breaking
    /// ties by node count. Returns the component's node indices (empty if no spawns).
    pub fn largest_spawn_component(&self, spawns: &[[f32; 3]]) -> Vec<usize> {
        let comps = self.components();
        if comps.is_empty() {
            return Vec::new();
        }
        let mut node_comp = vec![usize::MAX; self.nodes.len()];
        for (ci, c) in comps.iter().enumerate() {
            for &n in c {
                node_comp[n] = ci;
            }
        }
        let mut spawn_count = vec![0usize; comps.len()];
        for sp in spawns {
            if let Some(n) = self.nearest(sp) {
                let ci = node_comp[n];
                if ci != usize::MAX {
                    spawn_count[ci] += 1;
                }
            }
        }
        // Pick the component with the most spawns; tie-break on node count (comps is
        // already sorted by node count desc, so the first max wins the tie).
        let best = (0..comps.len()).max_by_key(|&ci| (spawn_count[ci], comps[ci].len()));
        best.map(|ci| comps[ci].clone()).unwrap_or_default()
    }

    /// Check how many of the given spawn positions are in the **play component**
    /// (the largest spawn-bearing component, see [`Self::largest_spawn_component`]).
    /// Returns `(in_play_component, total)`. When every spawn is mutually reachable
    /// this is `(total, total)` — the contract `check_spawn_connectivity` enforces.
    pub fn spawns_in_largest_component(&self, spawns: &[[f32; 3]]) -> (usize, usize) {
        if spawns.is_empty() {
            return (0, 0);
        }
        let play: HashSet<usize> = self.largest_spawn_component(spawns).into_iter().collect();
        let connected = spawns
            .iter()
            .filter(|sp| self.nearest(sp).is_some_and(|i| play.contains(&i)))
            .count();
        (connected, spawns.len())
    }

    /// Detect ledge-drop jump links (Plan 14 T2). Conservative: downward jumps only
    /// (height drop > STEP, < MAX_FALL=256). For each node A, probes in 8 directions
    /// at `spacing * 1.5`; if a lower floor is found AND the nearest sampled node B
    /// is within `STEP * 2` of the landing point AND no walk-edge already exists,
    /// adds a `Jump { launch_yaw }` edge A→B and records it. Returns the count added.
    ///
    /// Call after `generate()` (+ optional `seed_spawns()`). The resulting edges are
    /// safe to traverse — Q2 ignores jump while airborne, so holding jump while
    /// approaching a ledge harmlessly fires once on landing.
    ///
    /// NOTE: Only creates DOWNWARD edges. Full connectivity requires `generate()` to
    /// find all walkable paths (stairs, ramps, etc.) through grid sampling.
    pub fn detect_jump_edges(&mut self, cm: &CollisionModel, spacing: f32) -> usize {
        const MAX_FALL: f32 = 256.0;
        const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
        const DIRS: [(f32, f32); 8] = [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (D, D),
            (-D, D),
            (D, -D),
            (-D, -D),
        ];
        let zero = [0.0f32; 3];
        let probe_dist = spacing * 1.5;
        let n = self.nodes.len();
        let graph: &NavGraph = self;

        // Phase 1 (PARALLEL): per node, find the ledge-drop jump edges to add. Read-only —
        // each probe is independent cm.trace + nearest() lookups (nearest is an O(n) scan,
        // so this whole pass is O(n²) and the dominant build cost — parallelising it across
        // cores is the big win). Returns per-node lists of (b, cost, launch_yaw), deduped by
        // b within the node (matching the original's "skip if already added this node").
        let per_node: Vec<Vec<(usize, f32, f32)>> = (0..n)
            .into_par_iter()
            .map(|a| {
                // Plan 75 T6: a submerged node is not a valid launch point, so it is skipped
                // entirely rather than probed. Two independent reasons:
                //   1. the floor offset is wrong for it — swim nodes are sampled against
                //      `SWIM_HULL_MINS[2] == -12.0`, not `HULL_MINS[2] == -24.0`;
                //   2. `floor_z` below is not a floor at all. `deadly.rs`'s header states it:
                //      "MASK_SOLID traces pass straight through liquids and stop on the solid
                //      *bed* beneath a pool", so a submerged probe measures the pool BOTTOM.
                //      `landing_strip_deadly` would then be checking a strip 24 u *inside* the
                //      water and pass, typing the result Jump — and `edge_kind` consults
                //      `jump_yaws` before `swim_edges`, so the brain is told to jump where it
                //      should swim.
                // **The discriminator is the OFFSET, not the node kind.** Dry nodes
                // (`floor_waypoints_multi` → `floor_z + 24.0`), teleporter nodes (`ground_node`
                // → `tr.endpos[2] + 24.0`) and lift nodes (`add_lift`, whose own comment says
                // "Nav node = player origin = floor_surface_z + 24 (hull_mins.z = -24)") all use
                // the same +24 convention, so the floor-to-floor fix below is exact for them and
                // they must NOT be skipped here. Do not "skip the special kinds" uniformly.
                // Dry and water sets are disjoint by construction: `floor_waypoints_multi`
                // already rejects any dry candidate with `point_contents(&wp) & MASK_WATER != 0`,
                // so this cannot clip a dry node standing beside a pool.
                //
                // **This filters the LAUNCH end only.** A dry node may still LAND on a water
                // node: the probe traces through liquid to the pool bed, `landing` sits 24 u
                // above that bed (often still submerged), `nearest()` returns the tagged swim
                // node, and `edge_kind` still types the result Jump. That is arguably correct —
                // you can fall into a pool and then swim — but it is deliberate, not an oversight.
                // Filed as Plan 75 T6-y; revisit if telemetry shows bots wedging at pool edges.
                if graph.is_water_node(a) {
                    return Vec::new();
                }
                let an = graph.nodes[a];
                let mut found: Vec<(usize, f32, f32)> = Vec::new();
                for (dx, dy) in DIRS {
                    let px = an[0] + dx * probe_dist;
                    let py = an[1] + dy * probe_dist;
                    // Down-trace from above the probe to A - MAX_FALL.
                    let top = [px, py, an[2] + 200.0];
                    let bot = [px, py, an[2] - MAX_FALL];
                    // Plan 75 T7 — deliberately still MASK_SOLID. This probe feeds T6's
                    // floor-to-floor drop measurement, which was just fixed and mutation-
                    // tested; widening the mask here would change `floor_z` under code whose
                    // behaviour is already pinned, for no part of T7's claim. Revisit only
                    // with a measurement, not a reading.
                    let down = cm.trace(&top, &bot, &zero, &zero, MASK_SOLID);
                    if down.fraction >= 1.0 || down.startsolid {
                        continue; // no floor below
                    }
                    let floor_z = down.endpos[2];
                    // Plan 75 T6: measure FLOOR to FLOOR. A node origin sits `-HULL_MINS[2]`
                    // (= 24) above the floor it stands on, so measuring from the origin made
                    // level ground read a 24 u drop — inside `STEP..=MAX_FALL` (18..=256) — and
                    // emit a spurious jump edge on every flat tile.
                    //
                    // RESIDUAL, filed as Plan 75 T6-x and left deliberately: not every dry
                    // origin is exactly `floor + 24`. `floor_waypoints_multi` has a hull-rest
                    // fallback (`hull_rest_z`) for nodes whose 32x32 hull rests ABOVE the
                    // point-trace floor in a groove — V-grooves, 45° channel beds, base64's
                    // drain duct — searching up to `HULL_REST_MAX = 40.0`. Since `40 > STEP (18)`,
                    // a groove node resting >= 18 u above its point floor still reads a positive
                    // drop and still emits an edge after this fix. Arguably correct (a bot
                    // resting 40 u above a groove bottom CAN drop), but it is a known gap rather
                    // than an oversight. The exact fix would trace the node's OWN column for its
                    // floor — one extra trace against the 8 already done — and measure
                    // `own_floor - floor_z`.
                    let drop = (an[2] + HULL_MINS[2]) - floor_z;
                    if !(STEP..=MAX_FALL).contains(&drop) {
                        continue; // not a meaningful downward ledge
                    }
                    // The probe's MASK_SOLID floor may be a lava BED, and the bot lands
                    // at the probe point (launch_yaw aims there) skidding onward — reject
                    // ledge drops whose landing strip is deadly (Plan 50 E3).
                    //
                    // Bound once: a bot lands at ORIGIN level, not hull-foot level, so this is
                    // the same `-HULL_MINS[2]` (= +24) the drop measurement above inverts. Two
                    // separate expressions could drift apart if the hull ever changed.
                    let origin_z = floor_z - HULL_MINS[2];
                    if landing_strip_deadly(cm, [px, py, origin_z], [dx, dy]) {
                        continue;
                    }
                    let landing = [px, py, origin_z];
                    let Some(b) = graph.nearest(&landing) else {
                        continue;
                    };
                    let bn = graph.nodes[b];
                    if b == a {
                        continue;
                    }
                    // B must be close to landing horizontally.
                    let dx2 = (bn[0] - landing[0]).powi(2) + (bn[1] - landing[1]).powi(2);
                    if dx2 > (STEP * 2.0).powi(2) {
                        continue;
                    }
                    // Skip if a walk edge already exists, or we already picked this b for a.
                    if graph.adj[a].iter().any(|&(nb, _)| nb == b)
                        || found.iter().any(|&(bb, _, _)| bb == b)
                    {
                        continue;
                    }
                    // Ensure the first half of the path A→B is clear (no wall).
                    let t = cm.trace(&an, &bn, &zero, &zero, MASK_PLAYERSOLID);
                    if t.startsolid || t.fraction < 0.4 {
                        continue;
                    }
                    let launch_yaw = dy.atan2(dx).to_degrees();
                    found.push((b, dist(&an, &bn), launch_yaw));
                }
                found
            })
            .collect();

        // Phase 2 (SEQUENTIAL): apply. Each node has a distinct `a`, so jump-edge keys (a, b)
        // never collide across nodes — the result equals the original in-place version.
        let mut added = 0;
        for (a, list) in per_node.into_iter().enumerate() {
            for (b, cost, launch_yaw) in list {
                self.adj[a].push((b, cost));
                self.jump_edges.insert((a, b));
                self.jump_yaws.insert((a, b), launch_yaw);
                added += 1;
            }
        }
        added
    }

    /// Returns the [`EdgeKind`] of edge `(from, to)`. Returns `Walk` if the
    /// edge is not in the jump-edge set (or doesn't exist).
    pub fn edge_kind(&self, from: usize, to: usize) -> EdgeKind {
        if let Some(&launch_yaw) = self.jump_yaws.get(&(from, to)) {
            EdgeKind::Jump { launch_yaw }
        } else if self.swim_edges.contains(&(from, to)) {
            EdgeKind::Swim
        } else if self.ride_edges.contains(&(from, to)) {
            EdgeKind::Ride
        } else if self.teleport_edges.contains(&(from, to)) {
            EdgeKind::Teleport
        } else {
            EdgeKind::Walk
        }
    }

    /// Sum of base edge costs along a node path (diagnostics / degeneracy check).
    pub fn path_len(&self, path: &[usize]) -> f32 {
        path.windows(2)
            .map(|w| dist(&self.nodes[w[0]], &self.nodes[w[1]]))
            .sum()
    }

    /// A\* core — **the only A\* loop in this file.** Every `path*` entry point routes
    /// through here, so the heuristic below (Euclidean + z-penalty) is shared and no
    /// entry point can silently lose the z-penalty. If you need a new kind of penalty,
    /// add a **closure**, not a new loop: `path_excluding_edges` used to hand-roll its
    /// own copy of this loop, and because that copy omitted the z-penalty the empty- and
    /// populated-blacklist cases were routed by two different heuristics.
    ///
    /// * `add_node(cur)` — additive cost on the edge *leaving* `cur`. The risk overlay,
    ///   the node PENALTY, or both baked together by the caller. Must tolerate a short or
    ///   empty overlay: use `overlay.get(cur).copied().unwrap_or(0.0)`, never `overlay[cur]`
    ///   — a short overlay would panic inside a bot task.
    /// * `add_edge(cur, nb)` — additive cost on the *directed* edge `cur → nb` (the
    ///   fell-off-ledge PENALTY). Pass `|_, _| 0.0` for callers that do not penalise edges.
    fn path_inner<F: Fn(usize) -> f32, G: Fn(usize, usize) -> f32>(
        &self,
        start: usize,
        goal: usize,
        add_node: F,
        add_edge: G,
    ) -> Option<Vec<usize>> {
        if start == goal {
            return Some(vec![start]);
        }
        let n = self.nodes.len();
        let mut g = vec![f32::INFINITY; n];
        let mut came = vec![None; n];
        let mut closed = vec![false; n];
        g[start] = 0.0;
        let mut open: BinaryHeap<Reverse<(FOrd, usize)>> = BinaryHeap::new();
        open.push(Reverse((
            FOrd(dist(&self.nodes[start], &self.nodes[goal])),
            start,
        )));

        while let Some(Reverse((_, cur))) = open.pop() {
            if cur == goal {
                return Some(reconstruct(&came, start, goal));
            }
            if closed[cur] {
                continue;
            }
            closed[cur] = true;
            let node_cost = add_node(cur);
            for &(nb, cost) in &self.adj[cur] {
                if closed[nb] {
                    continue;
                }
                // Adding a 0.0 `add_edge` is exact for the callers that pass `|_, _| 0.0`,
                // so generalising this signature does not change their results.
                let ng = g[cur] + (cost + node_cost + add_edge(cur, nb)).max(EPS);
                if ng < g[nb] {
                    g[nb] = ng;
                    came[nb] = Some(cur);
                    // Penalise nodes that are below the goal height: being
                    // 1u lower than the goal adds 0.5u to the heuristic.
                    // This discourages A* from routing DOWN when the goal is
                    // above the current node (e.g. weapon at z=920 — the
                    // Euclidean-only heuristic incorrectly prefers z=472 nodes
                    // that are "closer" in 3D but require a longer actual path).
                    // Makes the heuristic inadmissible but prevents catastrophic
                    // down-then-up detours that cost 30-40 s of extra travel.
                    let goal_z = self.nodes[goal][2];
                    let nb_z = self.nodes[nb][2];
                    // Factor ≥2.5 is required: at z=920→weapon the horizontal
                    // distance savings (1237u→591u) for a z=664 detour outweigh
                    // a 0.5 factor (128u), so A* still routes down. 3.0 tips
                    // the balance: 256u drop × 3.0 = 768u > the 646u h-saving.
                    let vpen = (goal_z - nb_z).max(0.0) * 3.0;
                    let f = ng + dist(&self.nodes[nb], &self.nodes[goal]) + vpen;
                    open.push(Reverse((FOrd(f), nb)));
                }
            }
        }
        None
    }
}

/// Sample ALL walkable floors at grid column (x, y) by probing downward repeatedly,
/// stepping through solid-brush layers to reach indoor floors.
///
/// The original single-probe approach only found the topmost floor (e.g. a roof),
/// missing any indoor levels beneath a solid ceiling. Multi-floor probing is the
/// fix: after each surface hit, walk downward through the solid brush in 8-unit
/// steps until re-entering empty space, then probe again for the next floor.
///
/// Safe upper bound: Q2 maps never have more than 8 walkable floor levels per column
/// (typical is 1-2). Each step through a brush takes at most O(thickness / 8) iters
/// (~16 for a 128-unit thick ceiling), so the per-column cost stays small.
fn floor_waypoints_multi(
    cm: &CollisionModel,
    x: f32,
    y: f32,
    bounds: ([f32; 3], [f32; 3]),
) -> Vec<[f32; 3]> {
    const MAX_FLOORS: usize = 8;
    let floor_min_z = bounds.0[2] - 200.0;
    let mut results = Vec::new();
    let mut probe_z = bounds.1[2] + 200.0;

    for _ in 0..MAX_FLOORS {
        let top = [x, y, probe_z];
        let bot = [x, y, floor_min_z];
        // Plan 75 T7 — deliberately still MASK_SOLID, not MASK_PLAYERSOLID. This is the
        // point-extent floor locator for node placement; the hull stand check downstream
        // (`hull_rest_z`'s caller) uses the hull extents and IS switched. Leaving this one
        // means a column that passes through a clip brush finds the floor *below* it and
        // gets rescued onto the clip top by `hull_rest_z`, rather than the node simply
        // vanishing. Whether that is the right behaviour is a measurement question, not a
        // reading question — T8's per-map node census is where it gets answered.
        let down = cm.trace(&top, &bot, &[0.0; 3], &[0.0; 3], MASK_SOLID);

        if down.fraction >= 1.0 || down.startsolid {
            break; // no more floors in this column
        }

        let floor_z = down.endpos[2];
        // bot origin stands 24 u above the floor (hull mins.z = -24)
        let wp = [x, y, floor_z + 24.0];

        // A lava/slime-covered floor is never a node: the `wp` water check below only
        // rejects liquid deeper than 24 u, so a SHALLOW pool would otherwise place a
        // "dry" node hovering over lava (Plan 48 L1).
        if !floor_is_deadly(cm, &down.endpos) && cm.point_contents(&wp) & MASK_WATER == 0 {
            let stand = cm.trace(&wp, &wp, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
            if !stand.startsolid {
                results.push(wp);
            } else if let Some(rest) = hull_rest_z(cm, x, y, floor_z) {
                // Hull-rest fallback (Plan 52): on non-flat floors (V-grooves, 45°
                // channel beds, sloped trim) the POINT trace reaches deeper than the
                // 32×32 hull can — the hull straddles the slopes and comes to rest
                // higher, exactly like pmove does for a real player. base64's drain
                // duct (the only exit from its GL-room spawn) is such a groove and
                // sampled ZERO nodes without this.
                results.push([x, y, rest]);
            }
        }

        // Step downward through the solid brush we just hit to find the next
        // empty cavity below. Steps of 8 u handle the thinnest realistic Q2 brush.
        //
        // `MASK_SOLID`, deliberately (Plan 76 T1 reverts Plan 75 T7 here). `point_contents`
        // answers for the whole LEAF — it never tests brushes — and a leaf carries `PLAYERCLIP`
        // from any detail clip brush inside it, filled or not. Scanning with the player mask
        // therefore walked straight past open cavities whose floor a hull stands on perfectly
        // well (59–267 nodes per stock map; it alone split q2dm4's spawns 7/4). The hull stand
        // trace above is brush-accurate and stays `MASK_PLAYERSOLID`: THAT is the test that
        // decides whether a player fits, not this scan.
        let mut exit_z = floor_z - 8.0;
        let mut found_next = false;
        while exit_z > floor_min_z {
            if cm.point_contents(&[x, y, exit_z]) & MASK_SOLID == 0 {
                probe_z = exit_z;
                found_next = true;
                break;
            }
            exit_z -= 8.0;
        }
        if !found_next {
            break;
        }
    }

    results
}

/// Where the player hull actually comes to rest in column `(x, y)` above a point-floor
/// at `floor_z` (Plan 52). Returns the standing **origin** z, or `None` if the hull
/// cannot rest cleanly within `HULL_REST_MAX` above the point contact.
///
/// The floor probe's point trace finds the deepest solid contact, but on a non-flat
/// floor (V-groove, sloped channel bed) the 32×32 hull bridges the slopes and rests
/// higher — the stationary hull check at `point + 24` is `startsolid` even though a
/// real player stands there fine (pmove resolves the same way this trace does).
fn hull_rest_z(cm: &CollisionModel, x: f32, y: f32, floor_z: f32) -> Option<f32> {
    // How far above the flat-floor origin (`floor_z + 24`) the hull may rest and still
    // count as "standing on this floor". A 45° groove that fits the 32u hull rests at
    // most ~16u higher than the groove bottom; 40 leaves margin without accepting a
    // rest on some unrelated rim above.
    const HULL_REST_MAX: f32 = 40.0;
    let top = [x, y, floor_z + 24.0 + HULL_REST_MAX];
    let bot = [x, y, floor_z + 24.0];
    let down = cm.trace(&top, &bot, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
    if down.startsolid {
        return None; // no clearance even at the top of the window
    }
    // The hull fits — but can a player STAND there? Below this slope the engine gives no ground
    // contact (`pmove.c` `PM_CatagorizePosition`: `plane.normal[2] < 0.7`) and the bot slides
    // off. q2dm7's 65° moat banks grew nodes this way, and routes led bots into the slime
    // (Plan 76 T6).
    if down.fraction < 1.0 && down.plane.normal[2] < 0.7 {
        return None;
    }
    if down.fraction >= 1.0 {
        return None; // hull never contacts — the startsolid came from something else
    }
    let rest = down.endpos[2];
    // Confirm the rest position is genuinely clear (paranoia: zero-length hull check,
    // same predicate the flat-floor path uses).
    let stand = cm.trace(
        &[x, y, rest],
        &[x, y, rest],
        &HULL_MINS,
        &HULL_MAXS,
        MASK_PLAYERSOLID,
    );
    if stand.startsolid {
        return None;
    }
    Some(rest)
}

/// Sample submerged + surface swim nodes in column `(x, y)` (Plan 39).
///
/// Walks the column top-down looking for contiguous `CONTENTS_WATER` spans (lava/slime
/// are deadly and never swum, so only `CONTENTS_WATER` qualifies). For each span emits a
/// **surface** node near the water top plus **submerged** lattice nodes every
/// [`SWIM_SPACING`] down to just above the pool floor. Each candidate is validated with a
/// reduced-hull point trace ([`SWIM_HULL_MINS`]/[`SWIM_HULL_MAXS`]) so positions embedded in
/// solid (tunnel walls, the pool floor) are skipped. Returns the bot-origin positions.
fn water_waypoints_multi(
    cm: &CollisionModel,
    x: f32,
    y: f32,
    bounds: ([f32; 3], [f32; 3]),
) -> Vec<[f32; 3]> {
    // Coarse vertical scan step to locate water spans; fine enough not to miss a thin pool.
    const SCAN: f32 = 16.0;
    let z_lo_bound = bounds.0[2] - 8.0;
    let z_hi_bound = bounds.1[2] + 8.0;

    // Collect contiguous water spans as (z_bottom, z_top) scanning downward.
    let mut spans: Vec<(f32, f32)> = Vec::new();
    let mut z = z_hi_bound;
    let mut span_top: Option<f32> = None;
    let mut last_water_z = z;
    while z >= z_lo_bound {
        let in_water = cm.point_contents(&[x, y, z]) & CONTENTS_WATER != 0;
        match (in_water, span_top) {
            (true, None) => {
                span_top = Some(z);
                last_water_z = z;
            }
            (true, Some(_)) => last_water_z = z,
            (false, Some(top)) => {
                spans.push((last_water_z, top));
                span_top = None;
            }
            (false, None) => {}
        }
        z -= SCAN;
    }
    if let Some(top) = span_top {
        spans.push((last_water_z, top));
    }

    let mut results = Vec::new();
    for (z_bot, z_top) in spans {
        // Surface node at the highest sampled water Z (a floating bot maps here). Then a
        // submerged lattice down to the pool floor. `validate` skips solid-embedded points.
        let mut zc = z_top;
        let mut pushed_bottom = false;
        while zc >= z_bot {
            push_water_node(cm, x, y, zc, &mut results);
            if (zc - z_bot).abs() < 1.0 {
                pushed_bottom = true;
            }
            zc -= SWIM_SPACING;
        }
        // Ensure a node near the pool floor even if the lattice stepped past it.
        if !pushed_bottom {
            push_water_node(cm, x, y, z_bot, &mut results);
        }
    }
    results
}

/// Try to connect two nodes with a **swim** edge (Plan 39 T3/T4). At least one endpoint is
/// a water node. Returns the edge cost if a reduced-hull 3-D trace is clear, else `None`.
///
/// Unlike walk edges, swim edges have **no STEP/STAIR gate** — a submerged bot moves freely
/// in 3-D — but `|dz|` is capped at [`WATER_VLINK`] so a single edge can't span a whole pool.
/// `both_water` (swim↔swim) scales cost by [`SWIM_COST_FACTOR`] (slow water move); a dry
/// endpoint (entry/exit) keeps the raw distance — walking/falling in/out is cheap.
fn try_swim_edge(cm: &CollisionModel, a: &[f32; 3], b: &[f32; 3], both_water: bool) -> Option<f32> {
    if (b[2] - a[2]).abs() > WATER_VLINK {
        return None;
    }
    let t = cm.trace(a, b, &SWIM_HULL_MINS, &SWIM_HULL_MAXS, MASK_PLAYERSOLID);
    if t.startsolid || t.fraction < 1.0 {
        return None;
    }
    let d = dist(a, b);
    Some(if both_water { d * SWIM_COST_FACTOR } else { d })
}

/// Validate a candidate swim node at `(x, y, z)` and push it to `results` if it is inside
/// water and not embedded in solid (reduced-hull point trace). Deduplicates near-identical
/// Z so the surface/lattice/floor passes don't emit overlapping nodes.
fn push_water_node(cm: &CollisionModel, x: f32, y: f32, z: f32, results: &mut Vec<[f32; 3]>) {
    let p = [x, y, z];
    if cm.point_contents(&p) & CONTENTS_WATER == 0 {
        return;
    }
    let stand = cm.trace(&p, &p, &SWIM_HULL_MINS, &SWIM_HULL_MAXS, MASK_PLAYERSOLID);
    if stand.startsolid {
        return;
    }
    if results.last().is_some_and(|l| (l[2] - z).abs() < 1.0) {
        return;
    }
    results.push(p);
}

/// Check whether a bot can walk *upward* from `lower` to `upper` via a staircase,
/// for the case where the direct height difference is in `(STEP, STAIR_MAX]`.
/// Public so the `nav-debug` diagnostic command can call it directly.
///
/// A direct diagonal hull trace clips stair *risers* (the vertical walls between
/// treads) even on fully walkable stairs. This function instead simulates Q2
/// pmove's step-climb pattern: step up by `STEP` vertically, then advance
/// horizontally by the proportional XY distance, repeating until reaching `upper`.
/// Each sub-trace uses the full player hull, so actual walls and cliff faces still
/// block the path. Stair risers don't block the upward vertical traces, and the
/// horizontal traces at each stepped height clear any risers below that level.
///
/// `upper[2] > lower[2]` is assumed; `total_dz` must be in `(0, STAIR_MAX]`.
/// Classification of one undirected edge for `prune_long_blocked_edges`. Pure function of
/// (nodes, collision model) — computed in parallel, merged sequentially.
#[derive(Debug, Clone, Copy, PartialEq)]
enum EdgeClass {
    /// Hull-clear or a confirmed real stair — part of the trustworthy base graph.
    Trustworthy(usize, usize),
    /// Blocked + not a real stair (flat-blocked, long-blocked, or steep-non-stair). The
    /// `f32` is the squared horizontal span, used to sort candidates shortest-first.
    Candidate(usize, usize, f32),
}

/// Classify the undirected edge `(a, b)` for the prune. Returns `None` for `a >= b` so each
/// undirected edge is visited once. Read-only: safe to call concurrently across edges.
fn classify_prune_edge(
    nodes: &[[f32; 3]],
    cm: &CollisionModel,
    max_hd: f32,
    a: usize,
    b: usize,
) -> Option<EdgeClass> {
    if a >= b {
        return None; // visit each undirected edge once
    }
    let pa = nodes[a];
    let pb = nodes[b];
    let hd2 = (pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2);
    let dz = (pb[2] - pa[2]).abs();
    let t = cm.trace(&pa, &pb, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
    let blocked = t.startsolid || t.fraction < 0.999;
    if !blocked {
        return Some(EdgeClass::Trustworthy(a, b)); // hull-clear base edge
    }
    // Blocked straight line. A short steep edge MIGHT be a real staircase the bot climbs
    // via pmove stepping — confirm with walkable_stair. If that also fails (stair=NO) it is
    // a false cliff (e.g. q2dm1 weapon 3972→3978 dz=128 hd=96) that traps bots → candidate.
    if hd2 <= max_hd * max_hd && dz > STEP {
        let (lo, hi) = if pa[2] < pb[2] { (pa, pb) } else { (pb, pa) };
        if walkable_stair(cm, lo, hi) {
            return Some(EdgeClass::Trustworthy(a, b)); // real stair
        }
    }
    Some(EdgeClass::Candidate(a, b, hd2)) // flat/long/steep-non-stair false edge
}

pub fn walkable_stair(cm: &CollisionModel, lower: [f32; 3], upper: [f32; 3]) -> bool {
    let total_dz = upper[2] - lower[2];
    let steps = (total_dz / STEP).ceil() as usize;
    let mut pos = lower;
    for step in 0..steps {
        let frac = (step + 1) as f32 / steps as f32;
        let target_z = lower[2] + total_dz * frac;
        // 1. Step up vertically at current XY.
        let stepped = [pos[0], pos[1], target_z];
        let up_t = cm.trace(&pos, &stepped, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        if up_t.startsolid || up_t.fraction < 1.0 {
            return false;
        }
        // 2. Move horizontally to the proportional XY fraction of the total path.
        let forward = [
            lower[0] + (upper[0] - lower[0]) * frac,
            lower[1] + (upper[1] - lower[1]) * frac,
            target_z,
        ];
        let h_t = cm.trace(&stepped, &forward, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        if h_t.startsolid || h_t.fraction < 1.0 {
            return false;
        }
        // 3. Floor-existence check: a real staircase tread is within STEP*2 below the
        //    bot's current position.  A false "folded-staircase" shortcut through open
        //    staircase air has NO intermediate floor — the nearest floor is the lower
        //    endpoint, > STEP*2 below at any intermediate step.  Probing STEP*2 down
        //    (36u) is deep enough to find a tread (the bot's hull min is -24u, so a
        //    tread surface at hull_min below the origin is found at fraction ≈ 0.67)
        //    but shallow enough to miss the lower floor at this step height.
        let floor_probe = cm.trace(
            &forward,
            &[forward[0], forward[1], forward[2] - STEP * 2.0],
            &HULL_MINS,
            &HULL_MAXS,
            MASK_PLAYERSOLID,
        );
        if floor_probe.startsolid || floor_probe.fraction >= 1.0 {
            // startsolid: bot is inside geometry (invalid step position).
            // fraction=1.0: no floor within STEP*2 below — bot would be floating.
            return false;
        }
        // The hull floor hit is MASK_SOLID-only — a "tread" that is really a lava/slime
        // bed must not validate the stair (Plan 50 E1). Feet sit at endpos + mins.z.
        let feet = [
            floor_probe.endpos[0],
            floor_probe.endpos[1],
            floor_probe.endpos[2] + HULL_MINS[2] + 1.0,
        ];
        if cm.point_contents(&feet) & (CONTENTS_LAVA | CONTENTS_SLIME) != 0 {
            return false;
        }
        pos = forward;
    }
    true
}

/// Tallest single riser an uphill hop may clear (units). A standing jump peaks at ~41 u at the
/// bots' 33 ms command step and the engine still steps up 18 u while airborne, so ~59 u is the
/// physical limit; this keeps a margin for a jump that does not start at the perfect spot.
const HOP_RISER: f32 = 48.0;

/// Walk a standing hull from `a` to `b` the way `PM_StepSlideMove` does (`pmove.c`): move
/// forward; if blocked, lift by at most `max_step`, move, and settle back down. True when it
/// arrives at `b`'s height.
fn step_walk(cm: &CollisionModel, a: [f32; 3], b: [f32; 3], max_step: f32) -> bool {
    const STRIDE: f32 = 8.0;
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let hdist = (dx * dx + dy * dy).sqrt();
    let n = (hdist / STRIDE).ceil().max(1.0) as usize;
    let clear = |p: &[f32; 3], q: &[f32; 3]| {
        let t = cm.trace(p, q, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        !t.startsolid && t.fraction >= 1.0
    };
    let mut pos = a;
    for i in 1..=n {
        let f = i as f32 / n as f32;
        let (x, y) = (a[0] + dx * f, a[1] + dy * f);
        let level = [x, y, pos[2]];
        let moved = if clear(&pos, &level) {
            level
        } else {
            let up = [pos[0], pos[1], pos[2] + max_step];
            let over = [x, y, up[2]];
            if !clear(&pos, &up) || !clear(&up, &over) {
                return false;
            }
            over
        };
        // Settle onto the floor; a drop deeper than a step is a fall, not this walk.
        let down = [x, y, moved[2] - max_step - STEP];
        let t = cm.trace(&moved, &down, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        if t.startsolid || t.fraction >= 1.0 {
            return false;
        }
        pos = t.endpos;
    }
    (pos[2] - b[2]).abs() <= STEP
}

/// Is the flat hull corridor between `a` and `b` clear — in the direction A\* will store it?
///
/// A swept box between two points is the same volume whichever end it starts from, but the
/// trace is not symmetric: a hull that *starts* flush against a wall can report
/// `fraction = 0.0, startsolid = false` for a move that the opposite sweep completes at
/// `fraction = 1.0` (measured on q2dm5's spawn alcove at (-128,1128,280): outward 0.00,
/// inward 1.00, flat floor, `segment_has_floor` true). `generate()` builds each direction
/// independently, so trusting only the forward sweep produced walk edges INTO such a spot and
/// none OUT of it.
///
/// Nobody noticed until Plan 75 T6, because the bogus level-ground jump edges that T6 removed
/// were — by accident — the only way out of those spots. With them gone, spawns on q2dm3,
/// q2dm4 and q2dm5 could reach as few as 4 nodes (Plan 76 T1).
///
/// The reverse sweep is only consulted when the forward one was blocked WITHOUT starting in
/// solid: a start that is genuinely embedded must stay unconnected. Same either-direction
/// rule `walkable_stair_link_orig` has always used for bridge edges.
fn flat_hull_clear(cm: &CollisionModel, a: &[f32; 3], b: &[f32; 3]) -> bool {
    let fwd = cm.trace(a, b, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
    if fwd.startsolid {
        return false;
    }
    if fwd.fraction >= 1.0 {
        return true;
    }
    let rev = cm.trace(b, a, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
    !rev.startsolid && rev.fraction >= 1.0
}

/// Can a bot walk between `a` and `b` for the purpose of bridging two disconnected
/// nav-graph components? Uses the same logic as the generate()-phase edge builder:
/// direct hull trace for small dz, `walkable_stair` (with floor-existence check) for
/// large dz. This is the only function called by `bridge_pass`.
fn walkable_stair_link_orig(cm: &CollisionModel, a: [f32; 3], b: [f32; 3]) -> bool {
    let dz = b[2] - a[2];
    if dz.abs() > STAIR_MAX {
        return false;
    }
    if dz.abs() <= STEP {
        // Same trench blindness as the generate()-phase flat edges (Plan 50 E1): a clear
        // hull trace over a lava gap must not bridge components across it.
        let fwd = cm.trace(&a, &b, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        if !fwd.startsolid && fwd.fraction >= 1.0 {
            return segment_has_floor(cm, a, b);
        }
        let rev = cm.trace(&b, &a, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        if !rev.startsolid && rev.fraction >= 1.0 {
            return segment_has_floor(cm, a, b);
        }
        if dz.abs() <= 0.5 {
            return false;
        }
    }
    // Reject near-vertical edges for bridge_pass: real Q2 staircases have
    // hdist/dz ≈ 1.0+ (each tread ≈ 18u wide, each riser ≈ 18u tall).
    // A slope < 0.3 means almost straight up — not a real staircase, so reject.
    // Known-good NW staircase bridge: hdist=120, dz=102 → slope=1.18 (well above 0.3).
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let hdist = (dx * dx + dy * dy).sqrt();
    if hdist / dz.abs() < 0.3 {
        return false;
    }
    let (lower, upper) = if dz > 0.0 { (a, b) } else { (b, a) };
    walkable_stair(cm, lower, upper)
}

/// Validate a jump-down link from higher node `hi` onto lower node `lo` (Plan 42,
/// [`NavGraph::bridge_components_via_jump`]). Requires the drop `hi.z - lo.z` to lie in
/// `(STEP, max_fall]` and the launch arc to be clear: the bot moves horizontally off the
/// `hi` ledge to above `lo`, then falls onto it. Returns `(cost, launch_yaw)` if valid.
fn jump_down_link(
    nodes: &[[f32; 3]],
    cm: &CollisionModel,
    zero: &[f32; 3],
    max_fall: f32,
    hi: usize,
    lo: usize,
) -> Option<(f32, f32)> {
    let hp = nodes[hi];
    let lp = nodes[lo];
    let drop = hp[2] - lp[2];
    if drop <= STEP || drop > max_fall {
        return None;
    }
    // Launch over the gap to directly above the landing, then fall. Tried at TWO launch
    // heights (Plan 35 T3): standing height first, then hop height (+32u — well under the
    // 45u jump apex). Real ledges often have a lip/curb at the edge that blocks the flat
    // standing-height sweep even though a bot trivially hops it — q2dm6/q2dm7's stacked-floor
    // junctions were all rejected this way (the brains DO jump on jump edges, so the hop is
    // faithful to how the edge is actually traversed).
    for launch_dz in [0.0, 32.0] {
        let start = [hp[0], hp[1], hp[2] + launch_dz];
        let over = [lp[0], lp[1], hp[2] + launch_dz];
        // The hop itself must be clear (only matters for the raised launch).
        if launch_dz > 0.0 {
            let up = cm.trace(&hp, &start, zero, zero, MASK_PLAYERSOLID);
            if up.startsolid || up.fraction < 1.0 {
                continue;
            }
        }
        let t1 = cm.trace(&start, &over, zero, zero, MASK_PLAYERSOLID);
        if t1.startsolid || t1.fraction < 0.95 {
            continue; // wall between the ledge and the drop point at this height
        }
        // Fall straight down onto the landing node.
        let t2 = cm.trace(&over, &lp, zero, zero, MASK_PLAYERSOLID);
        if t2.startsolid || t2.fraction < 0.95 {
            continue; // overhang / ceiling blocks the fall
        }
        // Landing-overshoot check (Plan 50 E3): reject bridges whose landing strip
        // touches lava/slime — the bot arrives with momentum and skids past the node.
        let travel = {
            let dx = lp[0] - hp[0];
            let dy = lp[1] - hp[1];
            let h = (dx * dx + dy * dy).sqrt();
            if h < 1.0 {
                [0.0, 0.0]
            } else {
                [dx / h, dy / h]
            }
        };
        if landing_strip_deadly(cm, lp, travel) {
            return None; // the landing strip is the same for both launch heights
        }
        let yaw = (lp[1] - hp[1]).atan2(lp[0] - hp[0]).to_degrees();
        return Some((dist(&hp, &lp), yaw));
    }
    None
}

fn dist(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    dist2(a, b).sqrt()
}
fn dist2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

fn reconstruct(came: &[Option<usize>], start: usize, goal: usize) -> Vec<usize> {
    let mut path = vec![goal];
    let mut cur = goal;
    while cur != start {
        cur = came[cur].expect("path chain must reach start");
        path.push(cur);
    }
    path.reverse();
    path
}

// f32 ordering wrapper for the BinaryHeap (no NaN in our costs).
#[derive(Clone, Copy, PartialEq)]
struct FOrd(f32);
impl Eq for FOrd {}
impl PartialOrd for FOrd {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for FOrd {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}

/// Disjoint-set (union-find) with path compression + union by rank. Used by
/// [`NavGraph::prune_long_blocked_edges`] to keep load-bearing bridges while pruning
/// redundant false edges in a single near-linear pass.
struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, x: usize) -> usize {
        let mut root = x;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        // Path compression.
        let mut cur = x;
        while self.parent[cur] != root {
            let next = self.parent[cur];
            self.parent[cur] = root;
            cur = next;
        }
        root
    }

    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return;
        }
        match self.rank[ra].cmp(&self.rank[rb]) {
            Ordering::Less => self.parent[ra] = rb,
            Ordering::Greater => self.parent[rb] = ra,
            Ordering::Equal => {
                self.parent[rb] = ra;
                self.rank[ra] += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `from_raw`'s adjacency argument: one `Vec` of `(neighbour, cost)` per node. Named so
    /// fixture signatures stay readable (clippy's `type_complexity` otherwise fires on it).
    type Adj = Vec<Vec<(usize, f32)>>;

    /// Two waypoints on flat ground, connected; A* finds the direct path.
    #[test]
    fn path_between_neighbors() {
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [128.0, 0.0, 0.0]],
            vec![vec![(1, 64.0)], vec![(0, 64.0), (2, 64.0)], vec![(1, 64.0)]],
        );
        let path = g.path(0, 2).unwrap();
        assert_eq!(path, vec![0, 1, 2]);
    }

    #[test]
    fn unreachable_returns_none() {
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            vec![vec![], vec![]], // no edges
        );
        assert!(g.path(0, 1).is_none());
    }

    /// Plan 59 T5: the single-source flood returns per-node best costs matching the edge
    /// sums, ∞ for disconnected components, and honors the additive overlay exactly like
    /// `path_weighted`.
    #[test]
    fn flood_costs_line_graph_and_unreachable() {
        // 0 —64— 1 —64— 2, plus a disconnected node 3.
        let g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 0.0],
                [64.0, 0.0, 0.0],
                [128.0, 0.0, 0.0],
                [999.0, 0.0, 0.0],
            ],
            vec![
                vec![(1, 64.0)],
                vec![(0, 64.0), (2, 64.0)],
                vec![(1, 64.0)],
                vec![],
            ],
        );
        let c = g.flood_costs(0);
        assert_eq!(c[0], 0.0);
        assert_eq!(c[1], 64.0);
        assert_eq!(c[2], 128.0);
        assert_eq!(c[3], f32::INFINITY);
        // Out-of-range source → everything unreachable, no panic.
        assert!(g.flood_costs(99).iter().all(|&x| x == f32::INFINITY));
    }

    /// The flood must pick the cheaper of two routes, and an overlay on the cheap route's
    /// middle node must flip the choice — same relaxation as `path_weighted`.
    #[test]
    fn flood_costs_weighted_reroutes() {
        // Diamond: 0→1→3 costs 10+10; 0→2→3 costs 15+15.
        let g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [10.0, -10.0, 0.0],
                [20.0, 0.0, 0.0],
            ],
            vec![
                vec![(1, 10.0), (2, 15.0)],
                vec![(0, 10.0), (3, 10.0)],
                vec![(0, 15.0), (3, 15.0)],
                vec![(1, 10.0), (2, 15.0)],
            ],
        );
        assert_eq!(g.flood_costs(0)[3], 20.0);
        // Danger on node 1: leaving it now costs +100 → the 30-cost route wins.
        let mut overlay = vec![0.0; 4];
        overlay[1] = 100.0;
        assert_eq!(g.flood_costs_weighted(0, &overlay)[3], 30.0);
        // Parity with path_weighted's route choice.
        assert_eq!(g.path_weighted(0, 3, &overlay).unwrap(), vec![0, 2, 3]);
    }

    /// Plan 39: a water channel between two dry ledges. `generate` must sample water nodes,
    /// connect them with swim edges, bridge the ledges through the water (entry/exit), and
    /// A* must find a path from the left ledge to the right ledge that crosses water.
    #[test]
    fn water_channel_is_swimmable() {
        let cm = crate::collision::water_channel_world();
        // Span both side ledges (|x|>64) and the central water channel.
        let bounds = ([-144.0, -32.0, -16.0], [144.0, 32.0, 200.0]);
        let g = NavGraph::generate(&cm, bounds, 24.0);

        // Water nodes were sampled in the channel.
        let water_count = (0..g.node_count()).filter(|&i| g.is_water_node(i)).count();
        assert!(water_count > 0, "expected swim nodes in the channel");

        // At least one swim edge exists, and some swim edge bypasses STEP vertically
        // (a 3-D link the walk graph could never make).
        let (swim, _) = g.raw_swim_and_water();
        assert!(!swim.is_empty(), "expected swim edges");
        let steep_swim = swim
            .iter()
            .any(|&(a, b)| (g.nodes[a][2] - g.nodes[b][2]).abs() > STEP);
        assert!(
            steep_swim,
            "expected a swim edge steeper than STEP (3-D link)"
        );

        // Find a dry ledge node on each side (z≈24, |x|>64).
        let dry_left = (0..g.node_count())
            .find(|&i| !g.is_water_node(i) && g.nodes[i][0] < -64.0)
            .expect("left ledge node");
        let dry_right = (0..g.node_count())
            .find(|&i| !g.is_water_node(i) && g.nodes[i][0] > 64.0)
            .expect("right ledge node");

        // A* crosses the water from ledge to ledge.
        let path = g
            .path(dry_left, dry_right)
            .expect("path across the channel");
        assert!(
            path.iter().any(|&n| g.is_water_node(n)),
            "the path must go through water nodes"
        );
    }

    #[test]
    fn nearest_picks_closest() {
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            vec![vec![], vec![]],
        );
        assert_eq!(g.nearest(&[95.0, 0.0, 0.0]), Some(1));
        assert_eq!(g.nearest(&[5.0, 0.0, 0.0]), Some(0));
    }

    /// Two equal-ish routes A→C: direct via B, longer via D. The unweighted path
    /// picks the shorter (A-B-C).
    fn diamond_graph() -> NavGraph {
        // 0=A(0,0,0) 1=B(0,100,0) 2=C(0,200,0) 3=D(100,100,0)
        NavGraph::from_raw(
            vec![
                [0.0, 0.0, 0.0],
                [0.0, 100.0, 0.0],
                [0.0, 200.0, 0.0],
                [100.0, 100.0, 0.0],
            ],
            vec![
                vec![(1, 100.0), (3, 141.0)], // A → B, D
                vec![(0, 100.0), (2, 100.0)], // B → A, C
                vec![(1, 100.0), (3, 141.0)], // C → B, D
                vec![(0, 141.0), (2, 141.0)], // D → A, C
            ],
        )
    }

    #[test]
    fn unweighted_picks_shorter_route() {
        let g = diamond_graph();
        let path = g.path(0, 2).unwrap();
        assert_eq!(path, vec![0, 1, 2], "unweighted A→C goes A-B-C (200 < 282)");
    }

    #[test]
    fn weighted_detours_around_dangerous_node() {
        let g = diamond_graph();
        // Make B (node 1) deadly → the A-B-C route is penalized, A-D-C wins.
        let overlay = vec![0.0, 1000.0, 0.0, 0.0];
        let path = g.path_weighted(0, 2, &overlay).unwrap();
        assert_eq!(path, vec![0, 3, 2], "danger at B routes via D");
    }

    #[test]
    fn weighted_gravitates_to_popular_node() {
        let g = diamond_graph();
        // Make B (node 1) very popular (negative overlay → cheap to leave) so
        // A-B-C is preferred even though A-D-C was equal/shorter in base length.
        let overlay = vec![0.0, -1000.0, 0.0, 0.0];
        let path = g.path_weighted(0, 2, &overlay).unwrap();
        assert_eq!(
            path,
            vec![0, 1, 2],
            "popularity at B pulls the route through B"
        );
    }

    #[test]
    fn weighted_unreachable_stays_none() {
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            vec![vec![], vec![]],
        );
        assert!(g.path_weighted(0, 1, &[0.0, 0.0]).is_none());
    }

    // ── smooth_path tests (Plan 14 T1) ──────────────────────────────────────

    /// Straight-line path A→B→C in open air: string-pull collapses to [A, C].
    /// Nodes are 50u apart so the 120u MAX_SMOOTH_HDIST cap can see C from A (100u).
    #[test]
    fn smooth_path_straight_run_collapses() {
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [50.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            vec![vec![(1, 50.0)], vec![(0, 50.0), (2, 50.0)], vec![(1, 50.0)]],
        );
        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0); // all-clear
        let path = vec![0, 1, 2];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        // A→C (100u < 120u cap) is LOS-clear, so the middle node (1) is skipped.
        assert!(
            smoothed.len() < path.len(),
            "straight run: smoothed path ({}) should be shorter than raw ({})",
            smoothed.len(),
            path.len()
        );
        assert_eq!(*smoothed.last().unwrap(), 2, "goal node must be preserved");
    }

    /// L-shaped path A→B→C→D in open space (all-clear model): the string-pull
    /// should collapse all intermediate nodes since A has direct LOS to D.
    /// Nodes are 50u apart so A→D diagonal (112u) fits within MAX_SMOOTH_HDIST=120u.
    #[test]
    fn smooth_path_l_shape_open_collapses() {
        let g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 0.0],    // 0: A
                [50.0, 0.0, 0.0],   // 1: B
                [50.0, 50.0, 0.0],  // 2: C
                [50.0, 100.0, 0.0], // 3: D  — A→D = sqrt(50²+100²) ≈ 112u < 120u cap
            ],
            vec![
                vec![(1, 50.0)],
                vec![(0, 50.0), (2, 50.0)],
                vec![(1, 50.0), (3, 50.0)],
                vec![(2, 50.0)],
            ],
        );
        // All-clear model: wall at x<-10000 (never in range).
        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let path = vec![0, 1, 2, 3];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        // All nodes within 120u of A → collapsed to [A, D].
        assert_eq!(smoothed[0], 0, "first node is A");
        assert_eq!(*smoothed.last().unwrap(), 3, "goal D is preserved");
        assert!(
            smoothed.len() <= path.len(),
            "smoothed is not longer than original"
        );
        assert_eq!(smoothed, vec![0, 3], "open path collapses to [A, D]");
    }

    /// A spawn off the grid is seeded and connected to the existing graph.
    #[test]
    fn seed_spawns_adds_and_connects() {
        // One existing node at origin; all-clear collision model.
        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let mut g = NavGraph::from_raw(vec![[0.0, 0.0, 0.0]], vec![vec![]]);
        // Spawn 80 u away (within 128u connect radius; no existing node within STEP=18).
        let n_before = g.node_count();
        let added = g.seed_spawns(&cm, &[[80.0, 0.0, 0.0]]);
        assert_eq!(added, 1, "one node seeded");
        assert_eq!(g.node_count(), n_before + 1, "graph grew");
        // New node should be connected to node 0.
        assert!(
            g.adj[1].iter().any(|&(nb, _)| nb == 0),
            "seeded node connected to existing graph"
        );
    }

    /// A spawn already close to an existing node is not double-seeded.
    #[test]
    fn seed_spawns_skips_nearby_node() {
        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let mut g = NavGraph::from_raw(vec![[0.0, 0.0, 0.0]], vec![vec![]]);
        // Spawn only 5 u away — within STEP=18, should be skipped.
        let added = g.seed_spawns(&cm, &[[5.0, 0.0, 0.0]]);
        assert_eq!(added, 0, "nearby spawn not duplicated");
    }

    /// spawns_in_largest_component counts correctly.
    #[test]
    fn spawns_connectivity_counts_correct() {
        // Two disconnected nodes; spawn nearest to node 0 (in largest component by tie).
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]],
            vec![vec![], vec![]],
        );
        let (connected, total) = g.spawns_in_largest_component(&[[1.0, 0.0, 0.0]]);
        assert_eq!(total, 1);
        assert_eq!(connected, 1, "spawn maps to some component");
    }

    /// The PARALLEL prune classification must produce byte-for-byte the same result as a
    /// sequential pass — same edges, same order, same Trustworthy/Candidate split — so the
    /// parallelised prune is guaranteed deterministic and identical to the original.
    #[test]
    fn prune_classify_par_matches_seq() {
        // Solid below z=50, empty above (floor surface at z=50).
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 50.0);
        // ~120 nodes, mostly at z=100 (clear) with every 7th at z=24 (below the floor → its
        // incoming edges trace into solid → Candidate). Enough nodes that rayon splits work.
        let mut nodes = Vec::new();
        for i in 0..120 {
            let z = if i % 7 == 0 { 24.0 } else { 100.0 };
            nodes.push([(i as f32) * 30.0, 0.0, z]);
        }
        let mut adj: Vec<Vec<(usize, f32)>> = vec![Vec::new(); nodes.len()];
        for i in 0..nodes.len() {
            for j in (i + 1)..(i + 5).min(nodes.len()) {
                let d = ((nodes[j][0] - nodes[i][0]).powi(2) + (nodes[j][2] - nodes[i][2]).powi(2))
                    .sqrt();
                adj[i].push((j, d));
                adj[j].push((i, d));
            }
        }
        let g = NavGraph::from_raw(nodes, adj);
        let max_hd = 100.0;
        let par = g.classify_prune_edges_par(&cm, max_hd);
        let seq = g.classify_prune_edges_seq(&cm, max_hd);
        assert_eq!(
            par, seq,
            "parallel classification must equal sequential, in order"
        );
        assert!(
            par.iter().any(|c| matches!(c, EdgeClass::Trustworthy(..))),
            "expected some Trustworthy edges"
        );
        assert!(
            par.iter().any(|c| matches!(c, EdgeClass::Candidate(..))),
            "expected some Candidate edges (blocked, non-stair)"
        );
    }

    /// detect_jump_edges creates a ledge-drop edge where a height-gapped pair
    /// of nodes has no walk edge (height diff > STEP).
    #[test]
    fn detect_jump_edges_adds_ledge_drop() {
        // half_space([0,0,1], 0): t = p.z - 0 = p.z; front (z>0) = EMPTY, back (z<0) = SOLID.
        // This gives a floor surface at z=0 for all x,y.
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        // Node A is on a ledge at z=100; node B is on the floor at z=24.
        // Height diff = 76 > STEP=18 → no walk edge was added.
        let mut g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 100.0], // 0: A — ledge
                [96.0, 0.0, 24.0], // 1: B — floor below (96u away, 76u drop)
            ],
            vec![vec![], vec![]],
        );
        let added = g.detect_jump_edges(&cm, 64.0);
        assert!(added >= 1, "expected ≥1 jump edge, got {added}");
        // The A→B edge should be tagged as Jump.
        assert!(
            matches!(g.edge_kind(0, 1), EdgeKind::Jump { .. }),
            "A→B must be a Jump edge"
        );
        // No symmetric walk edge should exist (only a one-way jump down).
        // Walk edge A→B: if present, would be walk. Jump edge is in jump_edges set.
        // We just verify edge_kind for the pair we added.
    }

    /// Plan 75 T6: on LEVEL ground the old `drop = an[2] - floor_z` measured from the node
    /// ORIGIN, and origins are sampled 24 u above their floor (`floor_z + 24.0`, where
    /// `floor_waypoints_multi` places them). 24 sits inside `STEP..=MAX_FALL` (18..=256), so
    /// every flat tile produced a spurious jump edge. Floor to floor, the same ground reads 0.
    ///
    /// This is the RED test for T6: it must report a NON-ZERO `added` before the fix. A test
    /// that returned 0 both ways would prove nothing, so the count is the assertion.
    #[test]
    fn detect_jump_edges_flat_floor_adds_none() {
        // half_space([0,0,1], 0): t = p.z - 0 = p.z; front (z>0) = EMPTY, back (z<0) = SOLID.
        // A floor surface at z=0 for all x,y — perfectly level, no ledge anywhere.
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        // Nodes ON that floor, at the sampling convention z = floor_z + 24.0 = 24. Four
        // collinear nodes 96 u apart == JUMP_SPACING(64) * 1.5 == probe_dist, so every
        // neighbour pair is exactly one probe apart. The claim under test is not "one pair is
        // clean" but "*every* flat tile emitted an edge" — a single pair would let a fix that
        // only special-cased the first tile pass. The other 7 directions per node either land
        // on empty space whose nearest node is `a` itself (skipped) or exceed the STEP * 2
        // horizontal gate; the diagonals land ~74 u from the nearer node, past 36.
        let mut g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 24.0],   // 0
                [96.0, 0.0, 24.0],  // 1 — one probe from 0
                [192.0, 0.0, 24.0], // 2 — one probe from 1
                [288.0, 0.0, 24.0], // 3 — one probe from 2
            ],
            vec![vec![], vec![], vec![], vec![]],
        );
        let added = g.detect_jump_edges(&cm, 64.0);
        assert_eq!(
            added, 0,
            "level ground must yield no jump edges; the old origin-relative drop read \
             24 and passed STEP=18, so anything >0 here is the T6 bug"
        );
    }

    /// Plan 75 T6: a submerged node is never used as a jump launch point.
    ///
    /// Deliberately the SAME geometry as `detect_jump_edges_adds_ledge_drop` — which passes
    /// today by yielding ≥1 edge — so the water mark on node 0 is the only difference. That is
    /// what makes this test pin the skip rather than re-assert the geometry: if the skip were
    /// absent the pair below is proven to produce an edge, so this fails.
    ///
    /// The synthetic model has no liquid volume, so this pins the *skip* and not the submerged
    /// geometry that motivates it. The motivation is real-world: `deadly.rs` records that
    /// MASK_SOLID traces "pass straight through liquids and stop on the solid *bed*", so a
    /// submerged node's `floor_z` is a pool bottom and `edge_kind` would type the result Jump
    /// (it consults `jump_yaws` before `swim_edges`) — telling the brain to jump where it
    /// should swim.
    #[test]
    fn detect_jump_edges_skips_water_nodes() {
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let mut g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 100.0], // 0: A — ledge, but SUBMERGED
                [96.0, 0.0, 24.0], // 1: B — floor below
            ],
            // B already walks to A. Without this, B probes -X at A and (under a reverted drop
            // formula) emits the symmetric edge, so the test would fail for a reason its message
            // does not describe. With it, the `adj[a]` already-has-edge gate suppresses that
            // regardless of the drop formula, leaving `added == 0` to mean exactly one thing:
            // the water skip fired. Level-ground neighbours do have walk edges in production,
            // so this is also the more faithful fixture.
            vec![vec![], vec![(0, 1.0)]],
        );
        g.water_nodes.insert(0);
        assert!(g.is_water_node(0));
        let added = g.detect_jump_edges(&cm, 64.0);
        assert_eq!(
            added, 0,
            "a water node must not launch a jump edge; the same geometry unmarked yields ≥1 \
             (see detect_jump_edges_adds_ledge_drop)"
        );
    }

    /// Plan 75 T6: the water skip is on the LAUNCH point only. A dry node may still land in
    /// water — falling into a pool is legal, and the swim edges take over on arrival.
    ///
    /// This exists because the skip's comment claims dry and water sets are disjoint "by
    /// construction", which is a statement about `floor_waypoints_multi`. Nothing enforces it on
    /// a synthetic graph, so without this test an over-broad future fix (skipping water at BOTH
    /// ends, or filtering the landing) would pass every other test in the file.
    #[test]
    fn detect_jump_edges_dry_node_may_land_on_water() {
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let mut g = NavGraph::from_raw(
            vec![[0.0, 0.0, 100.0], [96.0, 0.0, 24.0]],
            vec![vec![], vec![]],
        );
        g.water_nodes.insert(1); // the LANDING node is submerged; the launcher is not
        let added = g.detect_jump_edges(&cm, 64.0);
        assert!(
            added >= 1,
            "skipping water LAUNCH points must not suppress edges INTO water — that is a \
             deliberate boundary (Plan 75 T6-y), not a gap"
        );
    }

    /// Plan 75 T6 residual (filed as T6-x): a HULL-REST node still reads a positive drop after
    /// the floor-to-floor fix, because not every dry origin is exactly `floor + 24`.
    ///
    /// **This is a KNOWN GAP, not desired behaviour**, and the test does NOT track the
    /// generator's constant. `HULL_REST_MAX` below is an independent literal: this test builds
    /// nodes with `from_raw` and never calls `floor_waypoints_multi`/`hull_rest_z`, so moving
    /// the generator's `HULL_REST_MAX` 40→20 leaves this test passing untouched (20 is still
    /// above `STEP`). Do not read it as drift detection between the two.
    ///
    /// What it actually pins: the `STEP..=MAX_FALL` gate boundary, and the existence of the
    /// T6-x residual — it fails when `STEP` or `MAX_FALL` moves, or when T6-x makes the drop
    /// exact by tracing the node's own column. It passes before AND after T6, so its value is
    /// the boundary pin, not proof of the fix.
    #[test]
    fn detect_jump_edges_hull_rest_node_still_jumps() {
        // An independent literal standing in for the generator's HULL_REST_MAX (40.0), used
        // only to place a node above the STEP boundary. See the doc comment: this does NOT
        // detect the generator's constant moving.
        const HULL_REST_MAX: f32 = 40.0;
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        // A rests HULL_REST_MAX above the flat-floor origin → feet HULL_REST_MAX above floor.
        // 40 > STEP (18) → drop 40 is inside STEP..=MAX_FALL → edge still emitted.
        let mut g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 24.0 + HULL_REST_MAX], // 0: A — hull-rest node
                [96.0, 0.0, 24.0],                // 1: B — floor below
            ],
            vec![vec![], vec![]],
        );
        let added = g.detect_jump_edges(&cm, 64.0);
        assert!(
            added >= 1,
            "residual: a hull-rest node resting {HULL_REST_MAX}u above its point floor still \
             yields a jump edge (HULL_REST_MAX 40 > STEP 18). If this fails, either the \
             constants moved or T6-x made the drop exact — update the T6-x follow-up."
        );
    }

    /// Plan 52: the floor probe samples a V-groove duct via the hull-rest fallback —
    /// the point floor at the groove seam is too deep for the 32×32 hull (stationary
    /// check startsolid), but the hull rests on the slopes 16u higher, like pmove.
    #[test]
    fn floor_probe_samples_v_groove_via_hull_rest() {
        let cm = crate::collision::v_groove_world();
        let bounds = ([-100.0, -100.0, -50.0], [100.0, 100.0, 200.0]);
        // Groove seam column (y=0): point floor z=0, hull rests at origin z=40.
        let seam = floor_waypoints_multi(&cm, 0.0, 0.0, bounds);
        assert_eq!(seam.len(), 1, "seam column must yield exactly one node");
        assert!(
            (seam[0][2] - 40.0).abs() < 1.0,
            "hull rests at origin z≈40, got {}",
            seam[0][2]
        );
        // Off-seam column (y=5): point floor z=5, rest origin z=45.
        let off = floor_waypoints_multi(&cm, 0.0, 5.0, bounds);
        assert_eq!(off.len(), 1);
        assert!(
            (off[0][2] - 45.0).abs() < 1.0,
            "hull rests at origin z≈45, got {}",
            off[0][2]
        );
    }

    /// Plan 52: a spawn-bearing ledge whose only exit is a drop deeper than the
    /// universal jump-bridge cap (256) but within the rescue cap (384) gets one
    /// jump-down edge to the play component, flipping the connectivity gate.
    #[test]
    fn rescue_bridges_stranded_spawn_ledge() {
        // Floor surface at z=0 everywhere; ledge node A at z=324 (300u above the
        // floor nodes at z=24 — past 256, within 384), 96u horizontal.
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let mut g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 324.0],  // 0: A — stranded ledge, has a spawn
                [96.0, 0.0, 24.0],  // 1: B — floor (play component)
                [144.0, 0.0, 24.0], // 2: C — floor, connected to B
            ],
            vec![vec![], vec![(2, 48.0)], vec![(1, 48.0)]],
        );
        let spawns = [[0.0, 0.0, 324.0], [96.0, 0.0, 24.0], [144.0, 0.0, 24.0]];
        // Sanity: the normal cap can't bridge a 300u drop.
        assert_eq!(g.bridge_components_via_jump(&cm, 104.0, 256.0, 6), 0);
        assert_eq!(g.spawns_in_largest_component(&spawns), (2, 3));

        let added = g.rescue_stranded_spawns(&cm, 104.0, 384.0, &spawns);
        assert_eq!(added, 1, "one rescue edge for the one stranded component");
        assert!(
            matches!(g.edge_kind(0, 1), EdgeKind::Jump { .. }),
            "A→B must be a Jump edge"
        );
        assert_eq!(
            g.spawns_in_largest_component(&spawns),
            (3, 3),
            "gate flips to all-connected"
        );
    }

    /// Plan 52: the rescue pass never links spawnless components — the same geometry
    /// with no spawn on the ledge stays split.
    #[test]
    fn rescue_ignores_spawnless_components() {
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let mut g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 324.0],  // 0: spawnless ledge
                [96.0, 0.0, 24.0],  // 1: floor
                [144.0, 0.0, 24.0], // 2: floor
            ],
            vec![vec![], vec![(2, 48.0)], vec![(1, 48.0)]],
        );
        let spawns = [[96.0, 0.0, 24.0], [144.0, 0.0, 24.0]];
        let added = g.rescue_stranded_spawns(&cm, 104.0, 384.0, &spawns);
        assert_eq!(added, 0, "spawnless ledge must not be rescued");
        assert_eq!(g.components().len(), 2, "components stay split");
    }

    /// Path of length ≤2 is returned unchanged.
    #[test]
    fn smooth_path_short_path_unchanged() {
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            vec![vec![(1, 100.0)], vec![(0, 100.0)]],
        );
        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let path = vec![0, 1];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        assert_eq!(smoothed, path, "length-2 path is returned as-is");
    }

    /// A minimal vertical-lift `RideInfo` for fixtures. The geometry fields are unused by
    /// `smooth_path` (which only consults `edge_kind`), so they are set to the edge's own
    /// endpoints rather than invented.
    fn fixture_ride_info(a: [f32; 3], b: [f32; 3]) -> RideInfo {
        RideInfo {
            board: a,
            far: b,
            dismount: b,
            model_index: 7,
            vertical: true,
            board_ent: a,
            far_ent: b,
            ladder: false,
            mount: LadderMount::Walk,
            stand_offset: [0.0; 3],
        }
    }

    /// **The property F44c is really about:** every non-`Walk` edge of `orig` must survive
    /// smoothing as a *consecutive pair* in `smoothed`.
    ///
    /// Smoothing commits a chord and drops the nodes between, so an edge can be destroyed
    /// rather than merely re-routed. The follower reads an edge's kind from the two nodes it
    /// joins (`edge_kind`), so a destroyed Jump/Swim/Ride/Teleport edge is not "a shorter
    /// path" — it is a lost instruction: the bot walks off the ledge instead of jumping,
    /// misses the train, or strolls past a teleport pad it can no longer target. Ladders are
    /// `EdgeKind::Ride` with `RideInfo.ladder: true` (`traverse.rs` branches on it), so they
    /// are covered by the same rule and need no separate case.
    ///
    /// This is a *complement* to the exact-`Vec` asserts, not a substitute: the exact assert
    /// pins the whole result, this one names the invariant when a future fixture changes
    /// geometry and the exact expectation moves with it.
    fn assert_special_edges_preserved(g: &NavGraph, orig: &[usize], smoothed: &[usize]) {
        for w in orig.windows(2) {
            let kind = g.edge_kind(w[0], w[1]);
            if matches!(kind, EdgeKind::Walk) {
                continue;
            }
            let kept = smoothed.windows(2).any(|s| s[0] == w[0] && s[1] == w[1]);
            assert!(
                kept,
                "special edge ({}, {}) = {:?} was destroyed by smoothing: {} -> {}",
                w[0],
                w[1],
                kind,
                orig.len(),
                smoothed.len()
            );
        }
    }

    /// The shared A–B–C–D fixture: 50u spacing, all z=0, so A→D ≈ 112u is inside the 120u
    /// `MAX_SMOOTH_HDIST` cap and an all-`Walk` graph collapses to `[A, D]` (the existing
    /// `smooth_path_l_shape_open_collapses` asserts exactly that). Making one interior edge
    /// special is the only variable.
    fn smoothing_fixture() -> (Vec<[f32; 3]>, Adj) {
        (
            vec![
                [0.0, 0.0, 0.0],    // A
                [50.0, 0.0, 0.0],   // B
                [50.0, 50.0, 0.0],  // C
                [50.0, 100.0, 0.0], // D
            ],
            vec![
                vec![(1, 50.0)],
                vec![(0, 50.0), (2, 50.0)],
                vec![(1, 50.0), (3, 50.0)],
                vec![(2, 50.0)],
            ],
        )
    }

    /// F44c: a **Ride** edge mid-path keeps both of its ends.
    #[test]
    fn smooth_path_preserves_ride_edge() {
        let (nodes, adj) = smoothing_fixture();
        let mut g = NavGraph::from_raw(nodes, adj);
        g.add_ride_edge(
            1,
            2,
            50.0,
            fixture_ride_info([50.0, 0.0, 0.0], [50.0, 50.0, 0.0]),
        );

        // Fixture sanity BEFORE the code under test — T13's lesson. `edge_kind` returns
        // `Walk` for any unknown pair, so without this assert a graph that silently lost the
        // ride edge would make every assertion below pass for the wrong reason.
        assert!(
            matches!(g.edge_kind(1, 2), EdgeKind::Ride),
            "fixture: B→C must read back as Ride"
        );

        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0); // all-clear
        let path = vec![0, 1, 2, 3];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        assert_eq!(
            smoothed,
            vec![0, 1, 2, 3],
            "the Ride edge B→C must keep both ends adjacent"
        );
        assert_special_edges_preserved(&g, &path, &smoothed);
    }

    /// F44c: a **Jump** edge mid-path keeps both of its ends.
    ///
    /// Mandatory alongside Ride because `edge_kind` consults `jump_yaws` FIRST. `matches!`
    /// against `Walk` is safe for that; a hand-rolled `!swim && !ride && !teleport` would
    /// silently drop Jump. This test is what pins it.
    #[test]
    fn smooth_path_preserves_jump_edge() {
        let (nodes, adj) = smoothing_fixture();
        let g = NavGraph::from_raw_with_jumps(nodes, adj, vec![(1, 2, 90.0)]);
        assert!(
            matches!(g.edge_kind(1, 2), EdgeKind::Jump { .. }),
            "fixture: B→C must read back as Jump"
        );

        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let path = vec![0, 1, 2, 3];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        assert_eq!(
            smoothed,
            vec![0, 1, 2, 3],
            "the Jump edge B→C must keep both ends"
        );
        assert_special_edges_preserved(&g, &path, &smoothed);
    }

    /// F44c: a **Teleport** edge mid-path keeps both of its ends — the highest-stakes of the
    /// four, because a chord across a teleport pair reads `Walk` *and* disables
    /// `teleport_pad_target`, so the bot walks straight past a trigger volume it can no
    /// longer aim at.
    ///
    /// Teleport is one-way by design (Q2 `trigger_teleport`), so only the direction the path
    /// actually travels is asserted special; the reverse pair must NOT be.
    #[test]
    fn smooth_path_preserves_teleport_edge() {
        let (nodes, adj) = smoothing_fixture();
        let mut g = NavGraph::from_raw(nodes, adj);
        g.add_teleport_edge(1, 2, 50.0);
        assert!(
            matches!(g.edge_kind(1, 2), EdgeKind::Teleport),
            "fixture: B→C must read back as Teleport"
        );
        assert!(
            matches!(g.edge_kind(2, 1), EdgeKind::Walk),
            "teleport is one-way: the reverse pair must not be special"
        );

        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let path = vec![0, 1, 2, 3];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        assert_eq!(
            smoothed,
            vec![0, 1, 2, 3],
            "the Teleport edge B→C must keep both ends"
        );
        assert_special_edges_preserved(&g, &path, &smoothed);
    }

    /// The pathological case: **every** edge special. Smoothing may commit nothing at all,
    /// but it must TERMINATE and return the path intact. This is where a future "helpful"
    /// guard in the not-LOS-clear `else` branch would wedge the loop.
    #[test]
    fn smooth_path_all_special_edges_terminates() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [50.0, 0.0, 0.0],
            [100.0, 0.0, 0.0],
            [150.0, 0.0, 0.0],
        ];
        let adj = vec![
            vec![(1, 50.0)],
            vec![(0, 50.0), (2, 50.0)],
            vec![(1, 50.0), (3, 50.0)],
            vec![(2, 50.0)],
        ];
        let g =
            NavGraph::from_raw_with_jumps(nodes, adj, vec![(0, 1, 0.0), (1, 2, 0.0), (2, 3, 0.0)]);
        for w in [(0usize, 1usize), (1, 2), (2, 3)] {
            assert!(
                matches!(g.edge_kind(w.0, w.1), EdgeKind::Jump { .. }),
                "fixture: edge ({},{}) must be special",
                w.0,
                w.1
            );
        }

        let cm = CollisionModel::half_space([1.0, 0.0, 0.0], -10000.0);
        let path = vec![0, 1, 2, 3];
        let smoothed = g.smooth_path(&cm, &path, [0.0, 0.0, 0.0]);
        assert_eq!(smoothed, path, "no edge may be collapsed away");
        assert_special_edges_preserved(&g, &path, &smoothed);
    }

    // ── Plan 75 T15: pinning tests for the blacklist path functions ────────────────
    //
    // `path_excluding_edges` had ZERO test coverage in the workspace before this block —
    // grepping all of `crates/` returns only its definition (`:924`) and one call
    // (`nav.rs:220`). That is *why* F16 survived: the edge blacklist was honoured in one
    // arm of `plan_path` and silently dropped in the other two, and nothing could notice.
    // These tests pin what the hand-rolled loop provides TODAY, so the refactor that
    // follows cannot silently change it. Written first, per AGENTS.md §3.

    /// `start == goal` short-circuits to `Some(vec![start])` and consults NEITHER
    /// blacklist. The two early returns (`:931` blacklists-empty, `:935` start==goal) are
    /// in either order and both return unconditionally, so deleting one is a no-op —
    /// pinned here so a future reader does not have to re-derive that.
    #[test]
    fn start_eq_goal_ignores_both_blacklists() {
        let g = diamond_graph();
        let node_bl: HashSet<usize> = [0usize, 1, 2, 3].iter().copied().collect();
        let edge_bl: HashSet<(usize, usize)> = [(0usize, 1), (1, 2)].iter().copied().collect();
        assert_eq!(
            g.path_excluding_edges(2, 2, &node_bl, &edge_bl).unwrap(),
            vec![2],
            "already at the goal: no edge to classify, no blacklist to consult"
        );
    }

    /// A blacklisted edge is avoided when another route exists. On the diamond, A→C is
    /// 200u via B and 282u via D, so avoiding (0,1) must cost the detour.
    #[test]
    fn blacklisted_edge_is_rerouted_around() {
        let g = diamond_graph();
        let node_bl = HashSet::new();
        let edge_bl: HashSet<(usize, usize)> = [(0usize, 1)].iter().copied().collect();
        assert_eq!(
            g.path_excluding_edges(0, 2, &node_bl, &edge_bl).unwrap(),
            vec![0, 3, 2],
            "A→B blacklisted: A-D-C (282u) beats the blocked A-B-C (200u)"
        );
    }

    /// **PENALTY does not REMOVE an edge.** When the blacklisted edge is the only route
    /// the path is still returned. Reachability is load-bearing — `path_weighted`'s own
    /// doc says "the overlay never removes an edge" — and nobody had written it down for
    /// the blacklist path. A future "just skip blacklisted edges" optimisation breaks
    /// every bot whose only way out runs over one.
    #[test]
    fn blacklisted_edge_with_no_alternative_is_still_traversed() {
        // Chain 0→1→2, no bypass.
        let g = NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [200.0, 0.0, 0.0]],
            vec![
                vec![(1, 100.0)],
                vec![(0, 100.0), (2, 100.0)],
                vec![(1, 100.0)],
            ],
        );
        let node_bl = HashSet::new();
        let edge_bl: HashSet<(usize, usize)> = [(1usize, 2)].iter().copied().collect();
        let path = g
            .path_excluding_edges(0, 2, &node_bl, &edge_bl)
            .expect("PENALTY must not remove the only route — reachability survives");
        assert_eq!(path, vec![0, 1, 2]);
    }

    /// Empty blacklists ⇒ identical to the plain unweighted `path`. Pins that a future
    /// entry point cannot diverge from `path` when nothing is penalised.
    #[test]
    fn empty_blacklists_match_the_plain_path() {
        let g = diamond_graph();
        let node_bl = HashSet::new();
        let edge_bl: HashSet<(usize, usize)> = HashSet::new();
        assert_eq!(
            g.path_excluding_edges(0, 2, &node_bl, &edge_bl).unwrap(),
            g.path(0, 2).unwrap(),
            "nothing penalised: the two entry points must agree"
        );
    }
    /// The NODE blacklist must be applied by the new entry point, not just the edge one.
    ///
    /// This exists because mutation I — ignoring `node_bl` in `add_node` — slipped every
    /// other test in this file AND every brain test: `plan_path` passes a non-empty
    /// `node_bl` to `path_weighted_excluding_edges` from both its overlay arm and its
    /// degeneracy fallback, but no test blacklisted a *node* through it. A coverage gap
    /// found by mutation, not by reading.
    #[test]
    fn node_blacklist_is_applied_alongside_the_overlay() {
        let g = diamond_graph();
        let mut node_bl: HashSet<usize> = HashSet::new();
        node_bl.insert(1usize);
        let edge_bl: HashSet<(usize, usize)> = HashSet::new();
        let overlay = vec![0.0; 4];
        assert_eq!(
            g.path_weighted_excluding_edges(0, 2, &overlay, &node_bl, &edge_bl)
                .unwrap(),
            vec![0, 3, 2],
            "node 1 blacklisted: A-D-C (282u) beats A-B-C (200u)"
        );
    }

    /// Node and edge blacklists **compose**, and PENALTY still does not remove an edge:
    /// with every route to C penalised, the cheapest penalised one wins rather than the
    /// query returning `None`.
    ///
    /// One route is blocked by an EDGE and the other by a NODE, so both closures have to
    /// be live for the answer to be [0,1,2]:
    ///   A-B-C  edge (0,1) penalised            -> 1e6 + 100 + 100      = 1e6 + 200
    ///   A-D-C  node 3 penalised (edge 3→2)     -> 141 + 141 + 1e6      = 1e6 + 282
    /// A-B-C is the cheaper penalised route. Drop the node penalty and A-D-C wins at a
    /// bare 282u; drop the edge penalty and A-B-C wins at a bare 200u — the assertion is
    /// satisfied either way by the wrong reason, which is why the node test above is the
    /// one that pins `add_node` and this one pins composition.
    #[test]
    fn node_and_edge_blacklists_compose_without_breaking_reachability() {
        let g = diamond_graph();
        let mut node_bl: HashSet<usize> = HashSet::new();
        node_bl.insert(3usize);
        let mut edge_bl: HashSet<(usize, usize)> = HashSet::new();
        edge_bl.insert((0usize, 1));
        let overlay = vec![0.0; 4];
        assert_eq!(
            g.path_weighted_excluding_edges(0, 2, &overlay, &node_bl, &edge_bl)
                .expect("PENALTY must not remove the last route"),
            vec![0, 1, 2],
            "the cheaper penalised route wins once both routes cost 1e6"
        );
    }

    /// **THE DISCONTINUITY, and the z-penalty pin.**
    ///
    /// `path_excluding_edges` hand-rolled its own A\* loop whose heuristic was plain
    /// Euclidean, while `path_inner` — used by `path`, `path_weighted` and
    /// `path_excluding` — adds `vpen = (goal_z - nb_z).max(0) * 3`. Its own empty-
    /// blacklist early return went through `path()`, which HAS the penalty. So adding
    /// the *first* blacklisted item flipped the heuristic under the search: the empty
    /// and the populated cases were routed by two different functions.
    ///
    /// The decoy node 4 makes the blacklist non-empty without touching the route, which
    /// isolates the heuristic from the penalty — otherwise a reroute and a heuristic
    /// change would be indistinguishable.
    ///
    /// Fixture (goal G at z=100):
    ///   0=S(0,0,0)   1=L(100,0,0)  downhill, 100u BELOW the goal
    ///   2=H( 50,0,100) at goal height      4=decoy(0,500,0), dead end off S
    ///   3=G(200,0,100)
    /// via L: 100 + 141.4 = **241.4u** base — the shorter route.
    /// via H: 111.8 + 150   = **261.8u** base — the longer route.
    /// Euclidean-only A\* picks L. The z-penalty makes L cost 300 to leave (100u below
    /// the goal × 3), so H's f (261.8) beats L's (541.4) and the high route wins.
    /// This is exactly the "catastrophic down-then-up detour" `vpen`'s comment says it
    /// exists to prevent — and the fell-off-ledge reroute is characteristically downhill,
    /// so it is the case the missing penalty hurt most.
    #[test]
    fn an_empty_and_a_populated_blacklist_must_agree_on_the_route() {
        let g = NavGraph::from_raw(
            vec![
                [0.0, 0.0, 0.0],     // 0 S
                [100.0, 0.0, 0.0],   // 1 L  (100u below the goal)
                [50.0, 0.0, 100.0],  // 2 H  (at goal height)
                [200.0, 0.0, 100.0], // 3 G  (goal)
                [0.0, 500.0, 0.0],   // 4 decoy
            ],
            vec![
                vec![(1, 100.0), (2, 111.8), (4, 500.0)],
                vec![(0, 100.0), (3, 141.4)],
                vec![(0, 111.8), (3, 150.0)],
                vec![(1, 141.4), (2, 150.0)],
                vec![(0, 500.0)],
            ],
        );
        // Fixture sanity before touching the code under test (T13's lesson): the downhill
        // route really is the shorter one in BASE cost, or the z-penalty cannot be what
        // flips the answer and the test proves nothing. Computed from the fixture rather
        // than hardcoded — a literal `100.0 + 141.4 < 111.8 + 150.0` is always true, which
        // clippy rejects under `-D warnings`, and worse, would stay "passing" if someone
        // moved the nodes.
        let via_l = dist(&g.nodes[0], &g.nodes[1]) + dist(&g.nodes[1], &g.nodes[3]);
        let via_h = dist(&g.nodes[0], &g.nodes[2]) + dist(&g.nodes[2], &g.nodes[3]);
        assert!(
            via_l < via_h,
            "fixture: via-L ({via_l:.1}u) must be the shorter base route than via-H \
             ({via_h:.1}u), or the z-penalty is not what decides this"
        );

        let no_nodes: HashSet<usize> = HashSet::new();
        let no_edges: HashSet<(usize, usize)> = HashSet::new();
        let mut decoy: HashSet<usize> = HashSet::new();
        decoy.insert(4usize);

        let via_empty = g.path_excluding_edges(0, 3, &no_nodes, &no_edges).unwrap();
        let via_decoy = g.path_excluding_edges(0, 3, &decoy, &no_edges).unwrap();
        assert_eq!(
            via_empty, via_decoy,
            "an empty and a populated blacklist must be routed by the SAME heuristic; \
             the populated case took the hand-rolled loop, which lacked the z-penalty"
        );
        assert_eq!(
            via_decoy,
            vec![0, 2, 3],
            "the z-penalty must prefer the high route over the 100u-downhill one"
        );
    }

    #[test]
    #[should_panic(expected = "spacing must be a finite value")]
    fn generate_rejects_zero_spacing() {
        // Plan 75 T25/F41h: the column loop never advances at spacing <= 0 — the
        // assert turns an infinite loop into an immediate, named panic. RED was
        // captured live before the fix: `timeout 10 qbots generate-map-cache
        // --spacing 0` → exit 124.
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let _ = NavGraph::generate(&cm, ([0.0, 0.0, 0.0], [100.0, 100.0, 50.0]), 0.0);
    }

    #[test]
    #[should_panic(expected = "spacing must be a finite value")]
    fn generate_rejects_nan_spacing() {
        // NaN skips the loop entirely (`NaN <= x` is false) — a silently-empty graph
        // that would get cached. +inf is covered by the same is_finite leg.
        let cm = CollisionModel::half_space([0.0, 0.0, 1.0], 0.0);
        let _ = NavGraph::generate(&cm, ([0.0, 0.0, 0.0], [100.0, 100.0, 50.0]), f32::NAN);
    }
}
