//! gridscan — measure nav-graph fragmentation as a function of grid spacing,
//! BEFORE any bridging. Decides whether "bridges" are compensating for a too-coarse
//! sampling grid: if a finer grid drops the component count toward 1, the bridge
//! pass (and its dangerous long-range BRIDGE_HDIST) is a workaround we could shrink
//! or remove rather than a fundamental necessity.
//!
//! For each spacing it builds ONLY `NavGraph::generate` (no seed_spawns, no
//! add_elevator_edges, no bridge_components, no prune) and reports node count,
//! component count, largest component size, and how many DM spawns land in the
//! largest component.
//!
//! Usage:
//!   cargo run -p tools --bin gridscan -- <baseq2> <map> [spacing ...]
//! Example:
//!   cargo run -p tools --bin gridscan -- vendor/baseq2 q2dm1 24 16 12 8

use std::path::Path;
use std::time::Instant;
use world::{Bsp, CollisionModel, NavGraph};

/// Split spacing tokens into (parsed, bad-with-positions). PURE so the `first_arg`
/// position math and the all-or-nothing rule are unit-testable — the arg-position
/// arithmetic is exactly the kind of thing that rots silently (neckbeard, verify
/// round). `first_arg` is the 1-based argv position of `tokens[0]` (3 for
/// `gridscan <baseq2> <map> <spacing...>`).
fn classify_spacings(tokens: &[String], first_arg: usize) -> (Vec<f32>, Vec<String>) {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for (i, s) in tokens.iter().enumerate() {
        match s.parse::<f32>() {
            Ok(v) => ok.push(v),
            Err(_) => bad.push(format!("'{s}' (arg {})", first_arg + i)),
        }
    }
    (ok, bad)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: gridscan <baseq2> <map> [spacing ...]   (default spacings: 24 16 12)");
        std::process::exit(2);
    }
    let baseq2 = Path::new(&args[1]);
    let map = &args[2];
    let spacings: Vec<f32> = if args.len() > 3 {
        // T26: the old `filter_map(parse.ok())` SILENTLY DROPPED bad tokens —
        // `gridscan b q2dm1 abc` printed a table header with zero rows and exited 0
        // (looks like success with an empty table), and `24 abc 12` ran [24, 12] with
        // no word. Name ALL bad tokens with their positions (hoodie: operators fix
        // typos in bulk; one-at-a-time iteration is maddening).
        let (ok, bad) = classify_spacings(&args[3..], 3);
        if !bad.is_empty() {
            // Singular/plural so a one-token typo reads as a sentence, not a grammar
            // test; ALL bad tokens are still named.
            let (noun, tail) = if bad.len() == 1 {
                ("spacing", "is not a number")
            } else {
                ("spacings", "are not numbers")
            };
            eprintln!(
                "gridscan: {noun} {} {tail} — every spacing must parse",
                bad.join(", ")
            );
            std::process::exit(2);
        }
        ok
    } else {
        vec![24.0, 16.0, 12.0]
    };
    // Through the library validator BEFORE the generate loop: NavGraph::generate's
    // assert (T25) would otherwise panic with exit 101 where a usage error belongs
    // (RED: `gridscan ... 0` → assert panic, exit 101). The validator's own
    // sentence already carries the value — no redundant prefix (hoodie).
    for &sp in &spacings {
        if let Err(e) = world::validate_spacing(sp) {
            eprintln!("gridscan: {e}");
            std::process::exit(2);
        }
    }

    let bsp = Bsp::load(baseq2, map)?;
    let cm = CollisionModel::from_bsp(&bsp);
    let model = bsp.models.first().ok_or("BSP has no models")?;
    let bounds = (model.mins, model.maxs);
    let spawns: Vec<[f32; 3]> = bsp.spawn_points().iter().map(|s| s.origin).collect();

    println!(
        "map={map} spawns={} (generate-only, pre-bridge)\n",
        spawns.len()
    );
    println!(
        "{:>7}  {:>7}  {:>6}  {:>9}  {:>10}  {:>8}",
        "spacing", "nodes", "comps", "largest", "spawns/lg", "gen_ms"
    );

    for &sp in &spacings {
        let t0 = Instant::now();
        let g = NavGraph::generate(&cm, bounds, sp);
        let gen_ms = t0.elapsed().as_millis();
        let comps = g.components();
        let largest = comps.iter().map(|c| c.len()).max().unwrap_or(0);
        let (in_lg, total) = g.spawns_in_largest_component(&spawns);
        println!(
            "{sp:>7.0}  {:>7}  {:>6}  {:>9}  {:>7}/{:<2}  {gen_ms:>8}",
            g.node_count(),
            comps.len(),
            largest,
            in_lg,
            total
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_spacings_names_bad_tokens_with_positions() {
        let toks: Vec<String> = ["24", "abc", "12", "xyz"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (ok, bad) = classify_spacings(&toks, 3);
        assert_eq!(
            ok,
            vec![24.0, 12.0],
            "good tokens still parse around a bad one"
        );
        assert_eq!(
            bad,
            vec!["'abc' (arg 4)".to_string(), "'xyz' (arg 6)".to_string()],
            "EVERY bad token is named, with its 1-based argv position"
        );
        // Offset param: a caller with different positional depth gets different numbers.
        let one: Vec<String> = vec!["oops".into()];
        let (_, bad) = classify_spacings(&one, 5);
        assert_eq!(bad, vec!["'oops' (arg 5)"]);
    }
}
