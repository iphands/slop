//! Plan 76 T1 regression: every DM spawn must be able to LEAVE, by directed edges.
//!
//! Plan 75 T6 removed the bogus level-ground jump edges. That was right — and it exposed that
//! `NavGraph::generate` built flat walk edges INTO some spots and none OUT (a hull that starts
//! flush against a wall sweeps `fraction = 0.0` outward while the inward sweep completes), the
//! bogus jumps having been the accidental exits. The undirected connectivity gate could not see
//! it. Measured at the Plan 75 head:
//!
//! | map   | unreachable ordered spawn pairs | fewest nodes any spawn reaches |
//! |-------|---------------------------------|--------------------------------|
//! | q2dm4 | 28 / 110                        | 6,667                          |
//! | q2dm5 | 39 / 72                         | 4                              |
//! | q2dm3 | 33 / 42                         | 122                            |
//!
//! q2dm4 and q2dm5 were fully connected again by T1. q2dm3 (16 pairs left) and q2dm7 (8, never
//! affected by Plan 75) needed two missing capabilities, added in T6 — see the tests below.
//! Every DM spawn is mutually reachable by design; all eight stock maps now measure 0.
//!
//! Gated on the Quake 2 pak being present (`vendor/baseq2` by default, or `QBOTS_BASEQ2`),
//! the same pattern as `ride_q2dm3.rs`.

use std::path::PathBuf;

use world::{directed_spawn_reach, generate_map_nav, GRID_SPACING};

fn baseq2_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("QBOTS_BASEQ2") {
        let pb = PathBuf::from(p);
        return pb.join("pak0.pak").exists().then_some(pb);
    }
    let pb = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/baseq2");
    pb.join("pak0.pak").exists().then_some(pb)
}

fn reach(map: &str) -> Option<world::SpawnReach> {
    let Some(baseq2) = baseq2_dir() else {
        eprintln!("[skip] {map} pak not found (set QBOTS_BASEQ2 or populate vendor/baseq2)");
        return None;
    };
    let built = generate_map_nav(&baseq2, map, GRID_SPACING).expect("generate nav");
    let r = directed_spawn_reach(&built);
    eprintln!("{map}: {r:?}");
    Some(r)
}

#[test]
fn q2dm5_every_spawn_reaches_every_other() {
    let Some(r) = reach("q2dm5") else { return };
    assert_eq!(r.total_pairs, 72, "q2dm5 has 9 DM spawns");
    assert_eq!(
        r.unreachable_pairs, 0,
        "a spawn with no directed way out strands every bot that spawns there"
    );
    assert!(
        r.min_nodes_reached > 1_000,
        "the worst spawn reached {} nodes — it is boxed in",
        r.min_nodes_reached
    );
}

#[test]
fn q2dm4_every_spawn_reaches_every_other() {
    let Some(r) = reach("q2dm4") else { return };
    assert_eq!(r.total_pairs, 110, "q2dm4 has 11 DM spawns");
    assert_eq!(r.unreachable_pairs, 0);
}

/// Plan 76 T6. q2dm3 had 16 unreachable ordered pairs left after T1 (20 before Plan 75, 33
/// at its head): nothing went UP from the ground floor to the two upper tiers, and the top
/// tier's ladder base was an island. Two things were missing, neither of them a jump edge:
/// the rafters over lava are a walkable grate (`segment_hull_supported`), and the south-alcove
/// ladder hangs 72 u above its floor and is mounted with a standing jump (`LadderMount::Hang`).
#[test]
fn q2dm3_every_spawn_reaches_every_other() {
    let Some(r) = reach("q2dm3") else { return };
    assert_eq!(r.total_pairs, 42, "q2dm3 has 7 DM spawns");
    assert_eq!(r.unreachable_pairs, 0);
    assert!(
        r.min_nodes_reached > 2_500,
        "the worst spawn reached {} nodes (122 at the Plan 75 head)",
        r.min_nodes_reached
    );
}

/// Plan 76 T6. q2dm7's upper storey (two spawns) was reachable only DOWNWARD: its one way up
/// is a ladder rising out of a slime moat, mounted by a running jump from the bank
/// (`LadderMount::Leap`), which the old "floor node at the ladder's foot" anchoring skipped.
#[test]
fn q2dm7_every_spawn_reaches_every_other() {
    let Some(r) = reach("q2dm7") else { return };
    assert_eq!(r.total_pairs, 30, "q2dm7 has 6 DM spawns");
    assert_eq!(r.unreachable_pairs, 0);
}

/// The two q2dm3 links, by name, so a regression says WHICH one broke rather than "16 pairs".
#[test]
fn q2dm3_rafters_are_walkable_and_the_hanging_ladder_is_anchored() {
    let Some(baseq2) = baseq2_dir() else {
        eprintln!("[skip] q2dm3 pak not found (set QBOTS_BASEQ2 or populate vendor/baseq2)");
        return;
    };
    let built = generate_map_nav(&baseq2, "q2dm3", GRID_SPACING).expect("generate nav");
    let g = &built.graph;
    let node = |p: [f32; 3]| {
        let i = g.nearest(&p).expect("a node");
        let q = g.node_pos(i);
        let d = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt();
        assert!(d < 4.0, "expected a node at {p:?}, nearest is {q:?}");
        i
    };
    let linked = |a: usize, b: usize| g.neighbors(a).iter().any(|&(n, _)| n == b);
    // Across the rafters (16 u beams, 24 u gaps, lava below), both ways, on three lines.
    for x in [-361.0, -385.0, -409.0] {
        for (ya, yb) in [(-185.0, -257.0), (-257.0, -305.0), (-305.0, -377.0)] {
            let (a, b) = (node([x, ya, 216.0]), node([x, yb, 216.0]));
            assert!(
                linked(a, b) && linked(b, a),
                "rafter crossing ({x},{ya}) <-> ({x},{yb}) at z=216 must be a walk edge both ways"
            );
        }
    }
    // The hanging ladder. Its leg starts at the alcove mouth — where the queue forms — while the
    // mount itself happens 6 u clear of the ladder's south face.
    let (board, top, info) = (0..g.node_count())
        .flat_map(|a| g.neighbors(a).iter().map(move |&(b, _)| (a, b)))
        .find_map(|(a, b)| {
            g.ride_info(a, b)
                .filter(|i| matches!(i.mount, world::LadderMount::Hang { .. }))
                .map(|i| (a, b, i))
        })
        .expect("q2dm3 has a hang-mounted ladder");
    let (start, spot) = (g.node_pos(board), info.board);
    assert!((spot[1] + 590.0).abs() < 2.0, "mounts at y=-590: {spot:?}");
    assert!(
        start[1] - spot[1] >= 56.0,
        "leg starts clear of it: {start:?}"
    );
    assert!(
        (g.node_pos(top)[2] - 360.0).abs() < 1.0,
        "it tops out on the 360 tier"
    );
    assert!(
        matches!(info.mount, world::LadderMount::Hang { rise } if (14.0..30.0).contains(&rise)),
        "hang mount with a rise that clears the 16 u gap to the ladder's foot, got {:?}",
        info.mount
    );
    assert_eq!(
        g.ride_info(top, board).map(|i| i.mount),
        Some(world::LadderMount::Walk),
        "the descent needs no mount"
    );
}

/// q2dm7's moat ladder is a one-way leap from the bank — and q2dm3's lava ladder, which only
/// leads OUT of a pit the bot can already walk around, gets no leap edge at all.
#[test]
fn leap_ladders_are_added_only_where_they_buy_reachability() {
    let Some(baseq2) = baseq2_dir() else {
        eprintln!("[skip] pak not found (set QBOTS_BASEQ2 or populate vendor/baseq2)");
        return;
    };
    let leaps = |map: &str| {
        let built = generate_map_nav(&baseq2, map, GRID_SPACING).expect("generate nav");
        let g = built.graph;
        let mut v = Vec::new();
        for a in 0..g.node_count() {
            for &(b, _) in g.neighbors(a) {
                if let Some(i) = g.ride_info(a, b) {
                    if matches!(i.mount, world::LadderMount::Leap { .. }) {
                        v.push((g.node_pos(a), g.node_pos(b), g.ride_info(b, a).is_some()));
                    }
                }
            }
        }
        v
    };
    let dm7 = leaps("q2dm7");
    assert_eq!(dm7.len(), 1, "exactly the moat ladder: {dm7:?}");
    let (from, to, has_reverse) = dm7[0];
    assert!(
        from[2] < 60.0 && to[2] > 200.0,
        "bank up to the storey: {dm7:?}"
    );
    assert!(
        !has_reverse,
        "one-way: coming back down would end in the slime"
    );
    assert_eq!(
        leaps("q2dm3"),
        vec![],
        "the lava escape ladder is not a route"
    );
}
