//! BSP verification tool - verify BSP parsing correctness against vendor expectations

use std::path::Path;
use std::sync::Arc;
use world::{Bsp, CollisionModel, HULL_MAXS, HULL_MINS, MASK_PLAYERSOLID, MASK_SOLID};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: bsp_verify <map_name>");
        eprintln!("Example: bsp_verify q2dm1");
        // 2 = "you called me wrong", the suite-wide usage code (hoodie Q4.1). The
        // RUN outcomes below stay 1: "I ran and found something wrong" is a
        // different sentence from "you typed it wrong".
        std::process::exit(2);
    }

    let map_name = &args[1];
    let base_path = std::env::var("QBOTS_BASE_PATH").unwrap_or_else(|_| "baseq2".to_string());

    println!("Loading BSP: {} from {}/", map_name, base_path);

    // Load BSP
    let bsp = Bsp::load(Path::new(&base_path), map_name)?;
    println!("✓ BSP loaded successfully");

    // Test 1: Header verification
    println!("\n=== Test 1: Header Verification ===");
    println!("  Models: {}", bsp.models.len());
    println!("  Planes: {}", bsp.planes.len());
    println!("  Nodes: {}", bsp.nodes.len());
    println!("  Leafs: {}", bsp.leafs.len());
    println!("  Brushes: {}", bsp.brushes.len());
    println!("  Brushsides: {}", bsp.brushsides.len());
    println!("  Leafbrushes: {}", bsp.leafbrushes.len());
    println!("  Entities: {}", bsp.entities.len());

    // Test 2: Entity parsing
    println!("\n=== Test 2: Entity Parsing ===");
    let spawn_points = bsp.spawn_points();
    println!("  Found {} spawn points", spawn_points.len());
    for (i, sp) in spawn_points.iter().enumerate() {
        println!(
            "    spawn[{}]: ({:.0}, {:.0}, {:.0})",
            i, sp.origin[0], sp.origin[1], sp.origin[2]
        );
    }

    // Plan 75 T26: zero spawns is a hard error — every test below indexes spawn_points.
    if spawn_points.is_empty() {
        eprintln!("bsp_verify: map '{map_name}' has no spawn points — nothing to verify");
        std::process::exit(1);
    }
    // Checks a small map cannot run are SKIPPED WITH A NOTE and counted, so the summary
    // can never claim coverage it did not have (the banner-lie pattern this task fixes).
    let mut skipped = 0usize;
    let mut issues: Vec<String> = Vec::new();

    // Test 3: Collision model
    println!("\n=== Test 3: Collision Model ===");
    let cm = Arc::new(CollisionModel::from_bsp(&bsp));

    // Test point contents at known locations. `.get(3)`, not len arithmetic — the
    // `>= 2` guard that indexed `[3]` at Test 7 was exactly this off-by-one class;
    // make the skip structural instead of a parallel count that can rot again.
    let mut test_points = vec![
        ("spawn[0]", spawn_points[0].origin),
        ("sky", [1000.0, 1000.0, 2000.0]),
    ];
    if let Some(sp3) = spawn_points.get(3) {
        test_points.insert(1, ("spawn[3]", sp3.origin));
    } else {
        println!(
            "  (spawn[3] contents probe skipped — map has {} spawns, need >= 4)",
            spawn_points.len()
        );
        skipped += 1;
    }

    for (name, point) in &test_points {
        let contents = cm.point_contents(point);
        let is_solid = contents & MASK_SOLID != 0;
        let is_water = contents & (32 | 8 | 16) != 0; // WATER | LAVA | SLIME
        println!(
            "  {} at ({:.0}, {:.0}, {:.0}): contents={:#x} (solid={}, water={})",
            name, point[0], point[1], point[2], contents, is_solid, is_water
        );
    }

    // Test 4: Trace verification
    println!("\n=== Test 4: Trace Verification ===");

    // Test 1: Trace from air to ground at spawn[0]
    let spawn0 = spawn_points[0].origin;
    let top = [spawn0[0], spawn0[1], spawn0[2] + 200.0];
    let bot = [spawn0[0], spawn0[1], spawn0[2] - 200.0];
    let trace = cm.trace(&top, &bot, &[0.0; 3], &[0.0; 3], MASK_PLAYERSOLID);
    println!(
        "  Trace from ({:.0}, {:.0}, {:.0}) to ({:.0}, {:.0}, {:.0}):",
        top[0], top[1], top[2], bot[0], bot[1], bot[2]
    );
    println!(
        "    fraction={:.3}, startsolid={}, endpos=({:.0}, {:.0}, {:.0})",
        trace.fraction, trace.startsolid, trace.endpos[0], trace.endpos[1], trace.endpos[2]
    );

    // Test 2: Trace through wall — at spawn[3] when the map has one. The old code
    // hardcoded q2dm1's (-80, 800, 482) and LABELLED it "spawn[3]", but q2dm1's actual
    // spawn[3] is (-80, 800, 472) — the label was false even on the reference map
    // (482 is spawn[0]'s z). Derive the probe point; skip with a note on small maps.
    match spawn_points.get(3) {
        Some(sp3) => {
            let p = sp3.origin;
            let trace = cm.trace(&p, &p, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
            println!(
                "  Hull at spawn[3] ({:.0}, {:.0}, {:.0}):",
                p[0], p[1], p[2]
            );
            println!(
                "    startsolid={}, allsolid={}",
                trace.startsolid, trace.allsolid
            );
            if trace.allsolid {
                // Verify-round (neckbeard Q1): a degenerate trace AT the origin reads
                // all-solid when the spawn origin sits at/below the floor surface —
                // say so here, or the next person files it as a collision-model
                // regression. Observational, not gated.
                println!("    (an all-solid hull at the spawn origin is EXPECTED — origins sit at/below the floor surface; observational, not gated)");
            }
        }
        None => {
            println!(
                "  Hull-at-spawn[3] probe skipped — map has {} spawns, need >= 4",
                spawn_points.len()
            );
            skipped += 1;
        }
    }

    // Test 3: Trace through air (should be clear)
    let air_start = [0.0, 0.0, 1000.0];
    let air_end = [0.0, 0.0, 500.0];
    let trace = cm.trace(
        &air_start,
        &air_end,
        &HULL_MINS,
        &HULL_MAXS,
        MASK_PLAYERSOLID,
    );
    println!("  Trace through air from (0, 0, 1000) to (0, 0, 500):");
    println!(
        "    fraction={:.3}, startsolid={}",
        trace.fraction, trace.startsolid
    );

    // Test 5: Nav graph node verification
    println!("\n=== Test 5: Nav Graph Node Verification ===");
    // Sibling idiom (compgaps/gridscan): graceful Err → exit 1, not a panic.
    let model = bsp.models.first().ok_or("BSP has no models")?;
    let graph = world::NavGraph::generate(&cm, (model.mins, model.maxs), 64.0);
    println!("  Generated {} nodes", graph.node_count());

    // Check a sample of nodes
    let sample_nodes = vec![0, 100, 500, 1000, 2000];
    for &idx in &sample_nodes {
        if idx >= graph.node_count() {
            continue;
        }
        let node = graph.nodes[idx];
        let contents = cm.point_contents(&node);
        let is_water = contents & (32 | 8 | 16) != 0;

        let stand = cm.trace(&node, &node, &HULL_MINS, &HULL_MAXS, MASK_PLAYERSOLID);
        let is_walkable = !stand.startsolid && !is_water;

        println!(
            "  Node {}: ({:.0}, {:.0}, {:.0}) - walkable={}",
            idx, node[0], node[1], node[2], is_walkable
        );
    }

    // Test 6: Component analysis
    println!("\n=== Test 6: Component Analysis ===");
    let components = graph.components();
    println!("  Found {} components", components.len());
    for (i, comp) in components.iter().enumerate() {
        println!("    component[{}]: {} nodes", i, comp.len());
    }

    // Test 7: Spawn-to-spawn pathfinding
    println!("\n=== Test 7: Spawn-to-Spawn Pathfinding ===");
    if spawn_points.len() >= 2 {
        // The old guard was `len >= 2` but indexed `[3]` — a 2-3 spawn map still
        // panicked. On a small map, probe to the LAST spawn instead of skipping:
        // the connectivity check stays alive everywhere, and q2dm1 (10 spawns) is
        // bit-identical to before.
        let to_idx = if spawn_points.len() >= 4 {
            3
        } else {
            spawn_points.len() - 1
        };
        let from = spawn_points[0].origin;
        let to = spawn_points[to_idx].origin;

        let from_node = graph.nearest(&from);
        let to_node = graph.nearest(&to);

        println!(
            "  From spawn[0] ({:.0}, {:.0}, {:.0}) to spawn[{to_idx}] ({:.0}, {:.0}, {:.0})",
            from[0], from[1], from[2], to[0], to[1], to[2]
        );
        println!("  From node: {:?}, To node: {:?}", from_node, to_node);

        match (from_node, to_node) {
            (Some(from_idx), Some(to_idx)) => match graph.path(from_idx, to_idx) {
                Some(p) => println!("  Path found: {} nodes", p.len()),
                // Was `println!("  NO PATH FOUND!")` followed five lines later by an
                // unconditional "BSP parsing appears to be working correctly." — the
                // banner contradicted the line above it. Failures are ISSUES now and
                // gate the summary.
                None => issues.push(format!(
                    "Test 7: no path spawn[0] -> spawn[{to_idx}] (both endpoints resolved to nodes)"
                )),
            },
            // The old `if let (Some, Some)` had no else — a spawn with no nearby nav
            // node printed NOTHING (a silent skip). Both None legs are issues now.
            (f, t) => {
                if f.is_none() {
                    issues.push("Test 7: no nav node near spawn[0]".into());
                }
                if t.is_none() {
                    issues.push(format!("Test 7: no nav node near spawn[{to_idx}]"));
                }
            }
        }
    } else {
        println!(
            "  Test 7 skipped — map has {} spawns, need >= 2 for a pathfinding check",
            spawn_points.len()
        );
        skipped += 1;
    }

    println!("\n=== Summary ===");
    if issues.is_empty() {
        // Claim only what was checked: pathfinding passed, Tests 1-6 are observational.
        println!("BSP parsing checks PASSED — no pathfinding issues; {skipped} check(s) skipped.");
        println!(
            "Tests 1-6 above are observational — eyeball trace fractions and node walkability for anything suspicious."
        );
    } else {
        // ISSUE lines to stderr (they survive `bsp_verify ... > results.txt`), one
        // greppable vocabulary, each named by its test.
        for iss in &issues {
            eprintln!("ISSUE: {iss}");
        }
        eprintln!(
            "VERIFICATION FAILED — {} issue(s), {} check(s) skipped",
            issues.len(),
            skipped
        );
        std::process::exit(1);
    }

    Ok(())
}
