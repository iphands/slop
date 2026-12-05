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
//! q2dm4 and q2dm5 are fully connected again. q2dm3 still has 16 pairs that predate Plan 75
//! (it had 20 before it); the ceiling here stops that getting WORSE and is a follow-up to fix,
//! not an acceptance of it — every DM spawn is mutually reachable by design.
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

#[test]
fn q2dm3_spawn_reach_does_not_regress() {
    let Some(r) = reach("q2dm3") else { return };
    assert_eq!(r.total_pairs, 42, "q2dm3 has 7 DM spawns");
    assert!(
        r.unreachable_pairs <= 16,
        "q2dm3 had 16 unreachable ordered spawn pairs when this was written (20 before \
         Plan 75, 33 at its head); got {}",
        r.unreachable_pairs
    );
    assert!(
        r.min_nodes_reached > 1_000,
        "the worst spawn reached {} nodes (122 at the Plan 75 head)",
        r.min_nodes_reached
    );
}
