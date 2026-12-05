//! # acceptance — multi-run competition aggregator (Plan 47, reordered 2026-07-10)
//!
//! Plan 30's live A/B taught us the hard way that a **single** 5-minute competition is statistical
//! noise, not signal: a `q3` CONTROL group's K/D swung 1.00 → 0.86 → 2.60 across three runs of
//! *identical code* (see `context/pitfalls.md`). So no combat-behavior change (Plans 28/29/33) can
//! be judged from one run. This tool is the fix: feed it the logs of **N** competition runs and it
//! aggregates each group's K/D into `mean [min..max]`, then prints a **signal-vs-noise verdict**
//! using the control group's own run-to-run spread as the noise floor — a between-brain difference
//! smaller than the control's spread is not trustworthy.
//!
//! ## Usage
//! ```text
//! # 1. Run the same competition N times (each writes a scoreboard log), e.g.:
//! for i in 1 2 3 4 5; do
//!   timeout -s INT 305 qbots competition --count 3 --brains main,q3 --navmodes astar \
//!     --addr host:27910 > run_$i.log 2>&1
//! done
//! # 2. Aggregate — the control is the UNCHANGED brain (its spread = the noise floor):
//! acceptance --control q3_astar run_1.log run_2.log run_3.log run_4.log run_5.log
//! ```
//!
//! The parsing/aggregation core is pure + unit-tested; `main` is just file IO + printing.

use std::collections::BTreeMap;
use std::process::ExitCode;

/// One group's kills/deaths as parsed from a single run's FINAL scoreboard line.
#[derive(Debug, Clone, PartialEq)]
struct GroupResult {
    name: String,
    kills: u32,
    deaths: u32,
}

/// K/D with the Q2 convention that 0 deaths counts as 1 (avoid div-by-zero; matches the
/// competition scoreboard's own `kd`).
fn kd(kills: u32, deaths: u32) -> f32 {
    kills as f32 / deaths.max(1) as f32
}

/// Parse a `key=<u32>` token out of a whitespace-tokenized line (`kills=13` → `13`).
fn field_u32(line: &str, key: &str) -> Option<u32> {
    line.split_whitespace()
        .find_map(|t| t.strip_prefix(key))
        .and_then(|v| v.parse().ok())
}

/// Parse one scoreboard group row, e.g. `... #2  main_astar bots=3  kills=5  deaths=18  kd=0.28`.
/// Returns `None` for any line without a `#<rank>` marker followed by a name and `kills=`/`deaths=`.
fn parse_group_line(line: &str) -> Option<GroupResult> {
    let name = line
        .split_whitespace()
        .skip_while(|t| !t.starts_with('#'))
        .nth(1)? // the token right after "#<rank>"
        .to_string();
    let kills = field_u32(line, "kills=")?;
    let deaths = field_u32(line, "deaths=")?;
    Some(GroupResult {
        name,
        kills,
        deaths,
    })
}

/// Extract the **final** scoreboard from one run's log: the group rows after the last `[FINAL]`
/// marker (the live scoreboards printed every 30 s are ignored). Falls back to the last `scoreboard`
/// block if the run was cut before printing `[FINAL]`.
fn parse_final_scoreboard(log: &str) -> Vec<GroupResult> {
    let lines: Vec<&str> = log.lines().collect();
    let anchor = lines
        .iter()
        .rposition(|l| l.contains("[FINAL]"))
        .or_else(|| lines.iter().rposition(|l| l.contains("scoreboard")));
    let start = anchor.map(|i| i + 1).unwrap_or(0);
    lines[start..]
        .iter()
        .map_while(|l| {
            // Stop at the first non-group line after the header (e.g. "competition exited").
            if l.contains("scoreboard") {
                return None;
            }
            Some(parse_group_line(l))
        })
        .flatten()
        .collect()
}

/// Aggregated K/D for one group across all runs.
#[derive(Debug, Clone, PartialEq)]
struct GroupAgg {
    name: String,
    kds: Vec<f32>,
    total_kills: u32,
    total_deaths: u32,
}

impl GroupAgg {
    fn mean_kd(&self) -> f32 {
        if self.kds.is_empty() {
            return 0.0;
        }
        self.kds.iter().sum::<f32>() / self.kds.len() as f32
    }
    fn min_kd(&self) -> f32 {
        self.kds.iter().copied().fold(f32::INFINITY, f32::min)
    }
    fn max_kd(&self) -> f32 {
        self.kds.iter().copied().fold(f32::NEG_INFINITY, f32::max)
    }
    /// Run-to-run spread (max − min) — the noise band for this group.
    fn spread(&self) -> f32 {
        if self.kds.is_empty() {
            0.0
        } else {
            self.max_kd() - self.min_kd()
        }
    }
}

/// Aggregate N runs (each a group-result list) into per-group K/D stats, keyed by group name.
fn aggregate(runs: &[Vec<GroupResult>]) -> Vec<GroupAgg> {
    let mut by_name: BTreeMap<String, GroupAgg> = BTreeMap::new();
    for run in runs {
        for g in run {
            let e = by_name.entry(g.name.clone()).or_insert_with(|| GroupAgg {
                name: g.name.clone(),
                kds: Vec::new(),
                total_kills: 0,
                total_deaths: 0,
            });
            e.kds.push(kd(g.kills, g.deaths));
            e.total_kills += g.kills;
            e.total_deaths += g.deaths;
        }
    }
    by_name.into_values().collect()
}

/// Format the aggregate table + a signal-vs-noise verdict. `control` names the group whose spread
/// is the noise floor (the UNCHANGED brain); if absent, the widest group spread is used.
fn report(aggs: &[GroupAgg], control: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("group                mean_kd  [min..max]   spread  runs  Σkills  Σdeaths\n");
    for a in aggs {
        out.push_str(&format!(
            "{:<20} {:>7.2}  [{:.2}..{:.2}]  {:>6.2}  {:>4}  {:>6}  {:>7}\n",
            a.name,
            a.mean_kd(),
            a.min_kd(),
            a.max_kd(),
            a.spread(),
            a.kds.len(),
            a.total_kills,
            a.total_deaths,
        ));
    }
    // Noise floor = the control group's spread (or the max spread across groups).
    let noise = control
        .and_then(|c| aggs.iter().find(|a| a.name == c))
        .map(|a| a.spread())
        .unwrap_or_else(|| aggs.iter().map(|a| a.spread()).fold(0.0, f32::max));
    out.push_str(&format!(
        "\nnoise floor (control spread) = {noise:.2} K/D\n"
    ));
    // Pairwise verdicts: a mean-K/D gap smaller than the noise floor is NOT trustworthy.
    for (i, a) in aggs.iter().enumerate() {
        for b in &aggs[i + 1..] {
            let gap = (a.mean_kd() - b.mean_kd()).abs();
            let verdict = if gap > noise {
                "SIGNAL"
            } else {
                "noise — inconclusive"
            };
            out.push_str(&format!(
                "  {} vs {}: Δmean={:.2}  → {verdict}\n",
                a.name, b.name, gap
            ));
        }
    }
    out
}

// ── Traversal-matrix driver (Plan 47 T2) ──────────────────────────────────────────────────
//
// `acceptance matrix --addr <host:port> [--bin qbots] [--brains a,b] [--maps m1,m2] [--rows sub]
//  [--navmode xg] [--yes]` runs the proven traversal gates per brain and prints one pass/fail
// table. Rows are
// grouped by map; the operator is prompted to switch the server between batches (`--yes` skips
// prompts — a wrong-map row then fails fast on the scenario's own map preflight). The map's nav
// cache is regenerated before each batch.

/// One acceptance row: a scenario invocation + its pass threshold. Thresholds start at the floors
/// proven in `context/mode_perf.md` / plan closeouts — see each row's `note`.
struct MatrixRow {
    map: &'static str,
    name: &'static str,
    /// `qbots` args (scenario + flags); `--addr`/`--brain` are appended per run.
    args: &'static [&'static str],
    /// Pass gate: at least this many bots must reach. Compared against the
    /// aggregate's `reached` COUNT, not its fraction — so the currency is unchanged by
    /// the effective-denominator format: a run the SERVER voided lowers the denominator
    /// but can never satisfy this gate, and a batch that measures nothing has no
    /// parseable fraction at all and fails as `None` (see `parse_reached`).
    min_reached: u32,
    count: u32,
    note: &'static str,
}

const MATRIX: &[MatrixRow] = &[
    MatrixRow {
        map: "q2dm1",
        name: "swim-railgun",
        args: &["spawn-to-weapon", "railgun", "--count", "3", "--max-secs", "90"],
        min_reached: 2,
        count: 3,
        note: "water-room railgun via the swim tunnel (P40/P46: 3/3 proven; floor 2/3 for spawn variance)",
    },
    MatrixRow {
        map: "q2dm3",
        name: "ride-railgun",
        args: &[
            "spawn-to-weapon", "railgun", "--instance", "1",
            "--count", "4", "--max-secs", "150",
        ],
        min_reached: 3,
        count: 4,
        note: "loop-train + lift railgun (P43: 3/4-4/4 proven)",
    },
    MatrixRow {
        map: "q2dm3",
        name: "quad-train-lava",
        args: &[
            "spawn-to-item", "quaddamage",
            "--count", "4", "--max-secs", "150",
        ],
        min_reached: 1,
        count: 4,
        note: "ride *10 over the lava (P43: reliable from spawn3; far spawns ~1-2/4 → floor 1/4, target 3/4 pending P35)",
    },
    MatrixRow {
        map: "q2dm2",
        name: "spawn-to-spawn",
        args: &["spawn-to-spawn", "--count", "8", "--max-secs", "180"],
        min_reached: 3,
        count: 8,
        note: "farthest-spawn reach, 180s cap (90s under-measured: 1-4/8). Measured 2026-07-10: runtester 3/8, main 6/8, q3 4/8 → floor 3/8 (worst measured brain); target 8/8 — q2dm2 route quality is a named follow-up (connectivity full ≠ navigable).",
    },
];

/// Pull `--flag <value>` out of `args`, returning the value.
///
/// PURE part ([try_take_flag]) + exiting wrapper: the old `drain(pos..=pos + 1)`
/// panicked (exit 101, std backtrace, no flag named) when the flag was the LAST
/// argument — `get(pos + 1)` is None-safe but the inclusive drain range is not.
/// RED: `acceptance matrix --addr` → panic.
fn take_flag(args: &mut Vec<String>, flag: &str) -> Option<String> {
    match try_take_flag(args, flag) {
        Ok(v) => v,
        Err(e) => {
            // 2 = "you called me wrong", this tool's usage-error code. process::exit
            // rather than returning ExitCode: every call site is in the arg-parsing
            // phase of run_matrix, before any work has started.
            eprintln!("acceptance matrix: {e}");
            std::process::exit(2);
        }
    }
}

fn try_take_flag(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(pos) = args.iter().position(|a| a == flag) else {
        return Ok(None);
    };
    let Some(v) = args.get(pos + 1).cloned() else {
        return Err(format!(
            "{flag} requires a value (found as the last argument)"
        ));
    };
    // `--addr --brains x` would silently consume the next FLAG as the value.
    if v.starts_with("--") {
        return Err(format!(
            "{flag} requires a value — the next argument '{v}' looks like a flag"
        ));
    }
    args.drain(pos..pos + 2);
    Ok(Some(v))
}

/// Last `n` lines of `text` — for child-process stderr tails in the matrix regen.
fn tail_lines(text: &str, n: usize) -> String {
    let ls: Vec<&str> = text.lines().collect();
    let start = ls.len().saturating_sub(n);
    ls[start..].join("\n")
}

fn run_matrix(mut args: Vec<String>) -> ExitCode {
    let Some(addr) = take_flag(&mut args, "--addr") else {
        eprintln!("matrix: --addr <host:port> is required");
        return ExitCode::from(2);
    };
    let bin = take_flag(&mut args, "--bin").unwrap_or_else(|| "target/debug/qbots".into());
    let brains: Vec<String> = take_flag(&mut args, "--brains")
        .unwrap_or_else(|| "runtester".into())
        .split(',')
        .map(str::to_string)
        .collect();
    // Optional nav backend override appended to every scenario run (Plan 62: the `xg`
    // A/B batch runs the same rows with `--navmode xg` vs the default `as`).
    let navmode = take_flag(&mut args, "--navmode");
    let maps_filter: Option<Vec<String>> =
        take_flag(&mut args, "--maps").map(|m| m.split(',').map(str::to_string).collect());
    let rows_filter = take_flag(&mut args, "--rows");
    let skip_prompts = args.iter().any(|a| a == "--yes");

    let rows: Vec<&MatrixRow> = MATRIX
        .iter()
        .filter(|r| {
            maps_filter
                .as_ref()
                .is_none_or(|ms| ms.iter().any(|m| m == r.map))
        })
        .filter(|r| {
            rows_filter
                .as_ref()
                .is_none_or(|f| r.name.contains(f.as_str()))
        })
        .collect();
    if rows.is_empty() {
        // Verify-round Q1 (hoodie): name the filters — a typo'd --maps/--rows
        // otherwise gets a dead end with no hint which one missed.
        eprintln!("matrix: no rows match the filters (check --maps / --rows spelling)");
        return ExitCode::from(2);
    }

    // One executed run: (row, brain, outcome) — outcome = Some((reached, count)) or None
    // (run/parse error).
    type RunResult<'a> = (&'a MatrixRow, String, Option<(u32, u32)>);
    let mut results: Vec<RunResult> = Vec::new();
    let mut current_map = "";
    // Maps whose cache regen exited nonzero — surfaced as a durable note under the
    // final table, because the in-run warnings scroll away (the table is the artifact
    // an operator reads after a long afternoon).
    let mut regen_failed: Vec<&'static str> = Vec::new();
    for row in &rows {
        if row.map != current_map {
            current_map = row.map;
            if !skip_prompts {
                eprintln!("\n>>> Load `{current_map}` on the server, then press Enter…");
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
            }
            // Regenerate the map's cache (one variant per map — the lift-penalty hack was
            // deleted in Plan 31; lifts always carry their honest cost now).
            eprintln!("[matrix] regenerating {current_map} cache…");
            // T26: this status was DISCARDED (`let _ = ....output()`) — a missing
            // binary or a failed regen made every row below silently measure a
            // stale/absent cache. Spawn failure is a setup error (every row would fail
            // identically) → abort. Nonzero exit → loud warning + stderr tail + the
            // durable note under the final table; row verdicts stay the arbiter.
            match std::process::Command::new(&bin)
                .args([
                    "generate-map-cache",
                    "--map",
                    current_map,
                    "--spacing",
                    "24",
                    "--allow-failures",
                ])
                .output()
            {
                Err(e) => {
                    eprintln!(
                        "[matrix] FATAL: could not spawn generate-map-cache from '{bin}': {e}"
                    );
                    // Verify-round LOW-5 (neckbeard): say what the abort costs —
                    // rows for EARLIER maps already ran against a good cache and
                    // are the only movement data you have.
                    eprintln!(
                        "[matrix] every later row would fail the same way — aborting; {} completed row(s) discarded",
                        results.len()
                    );
                    return ExitCode::from(2);
                }
                Ok(out) if !out.status.success() => {
                    let code = out
                        .status
                        .code()
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "signal".into());
                    eprintln!(
                        "[matrix] WARNING: generate-map-cache exited {code} for {current_map} — the cache may be STALE or MISSING; rows below run against whatever exists"
                    );
                    let tail = tail_lines(&String::from_utf8_lossy(&out.stderr), 3);
                    if !tail.is_empty() {
                        eprintln!("[matrix] child stderr:\n{tail}");
                    }
                    eprintln!(
                        "[matrix] caveat: exit 0 under --allow-failures can still mean a partially-connected cache — the row verdicts are the arbiter, not this line"
                    );
                    regen_failed.push(current_map);
                }
                Ok(_) => {}
            }
        }
        for brain in &brains {
            let nm = navmode.as_deref().unwrap_or("as");
            eprintln!(
                "[matrix] {} / {} / --brain {brain} / --navmode {nm} …",
                row.map, row.name
            );
            let mut cmd = std::process::Command::new(&bin);
            cmd.args(row.args).args(["--addr", &addr, "--brain", brain]);
            if let Some(nm) = navmode.as_deref() {
                cmd.args(["--navmode", nm]);
            }
            let out = cmd.output();
            let outcome = out.ok().and_then(|o| {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                );
                parse_reached(&text)
            });
            match outcome {
                // `{c}` is the EFFECTIVE denominator, not the launched count: printing
                // a bare `3/3` under a `≥3/8` gate would read as perfect for a row that
                // measured 3 of 8. Show both numbers so a half-voided row can't flatter
                // itself — that is exactly how a false "24/24" headline gets written.
                Some((r, c)) => eprintln!(
                    "[matrix]   → {r}/{c} reached (effective; {} launched)",
                    row.count
                ),
                None => eprintln!(
                    "[matrix]   → NO RESULT (run error / wrong map / every datapoint deferred = exit 3)"
                ),
            }
            results.push((row, brain.clone(), outcome));
        }
    }

    // Final table.
    println!("\nrow                map        brain       result  gate   verdict");
    let mut all_pass = true;
    for (row, brain, outcome) in &results {
        let (result, pass) = match outcome {
            Some((r, c)) => (format!("{r}/{c}"), *r >= row.min_reached),
            None => ("ERROR".into(), false),
        };
        all_pass &= pass;
        println!(
            "{:<18} {:<10} {:<10} {:>7}  ≥{}/{}  {}",
            row.name,
            row.map,
            brain,
            result,
            row.min_reached,
            row.count,
            if pass { "PASS" } else { "FAIL" }
        );
    }
    println!("\nnotes:");
    for row in &rows {
        println!("  {:<18} {}", row.name, row.note);
    }
    if !regen_failed.is_empty() {
        println!(
            "\nWARNING: cache regeneration FAILED for: {} — those rows ran against a stale or missing cache (see the in-run warnings above). Re-run generate-map-cache before trusting those verdicts.",
            regen_failed.join(", ")
        );
    }
    if all_pass {
        // Verify-round Q2 (hoodie): a skimming operator or a CI gate reads the
        // headline and stops — don't let it say PASS when rows ran against a
        // stale/missing cache. The caveat lives IN the headline, not just above it.
        if regen_failed.is_empty() {
            println!("\nALL ROWS PASS");
        } else {
            println!(
                "\nALL ROWS PASS — but cache regen FAILED for {}; those verdicts ran against a stale/missing cache (see WARNING above)",
                regen_failed.join(", ")
            );
        }
        ExitCode::SUCCESS
    } else {
        println!("\nFAILURES PRESENT (see table)");
        ExitCode::from(2)
    }
}

/// Parse the scenario aggregate line `scenario batch (N bots): effective R/C …`.
/// `R/C` is the effective fraction (deferred runs excluded) — the gate currency.
/// Format lives in qbots `scenario::BatchTally::Display`; keep the two in step
/// (no cross-crate type to share: qbots is a binary crate).
fn parse_reached(text: &str) -> Option<(u32, u32)> {
    // Two-step ON PURPOSE: locate the LAST aggregate line, then parse ONLY that line.
    // A `find_map` whose closure bails on a fraction-less line would fall through to an
    // EARLIER aggregate line and report a previous batch's fraction as this batch's
    // verdict. The last line is the verdict, and a batch that measured nothing has no
    // fraction ⇒ None, always.
    let line = text
        .lines()
        .rev()
        .find(|l| l.contains("scenario batch ("))?;
    let after = line.split_once("scenario batch (")?.1.split_once("): ")?.1;
    let frac = after.split_whitespace().find(|t| t.contains('/'))?;
    let (a, b) = frac.split_once('/')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("matrix") {
        return run_matrix(args.split_off(1));
    }
    // Same drain bug as take_flag's — reuse the pure helper, but here main() can
    // RETURN a code instead of exiting (neckbeard's style note: this file's dominant
    // pattern is `return ExitCode::from(2)`).
    let control: Option<String> = match try_take_flag(&mut args, "--control") {
        Ok(v) => v,
        Err(e) => {
            eprintln!("acceptance: {e}");
            return ExitCode::from(2);
        }
    };
    if args.is_empty() {
        eprintln!(
            "usage:\n  acceptance [--control <group>] <run1.log> <run2.log> ...\n\
             \x20   aggregates N competition scoreboards into mean±spread K/D + a signal-vs-noise verdict.\n\
             \x20 acceptance matrix --addr <host:port> [--bin qbots] [--brains a,b] [--maps m1,m2] [--rows sub] [--yes]\n\
             \x20   runs the Plan 47 traversal matrix and prints a pass/fail table."
        );
        return ExitCode::from(2);
    }
    let mut runs: Vec<Vec<GroupResult>> = Vec::new();
    for path in &args {
        match std::fs::read_to_string(path) {
            Ok(log) => {
                let board = parse_final_scoreboard(&log);
                if board.is_empty() {
                    eprintln!("[warn] no scoreboard parsed from {path}");
                } else {
                    runs.push(board);
                }
            }
            Err(e) => {
                eprintln!("[error] reading {path}: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    if runs.is_empty() {
        eprintln!("[error] no usable runs");
        return ExitCode::FAILURE;
    }
    let aggs = aggregate(&runs);
    print!("{}", report(&aggs, control.as_deref()));
    println!(
        "\n{} runs aggregated. Reminder: treat a difference below the noise floor as inconclusive.",
        runs.len()
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
0182.324 I ── competition scoreboard [live] (group: kills/deaths, K/D) ──
0182.324 I   #1  q3_astar  bots=3  kills=11   deaths=27   kd=0.41
0182.324 I   #2  main_astar bots=3  kills=4    deaths=21   kd=0.19
0305.142 I ── competition scoreboard [FINAL] (group: kills/deaths, K/D) ──
0305.142 I   #1  q3_astar  bots=3  kills=18   deaths=42   kd=0.43
0305.142 I   #2  main_astar bots=3  kills=5    deaths=40   kd=0.12
0305.142 I competition exited
";

    #[test]
    fn parses_only_the_final_board() {
        let board = parse_final_scoreboard(LOG);
        assert_eq!(
            board.len(),
            2,
            "two groups in the FINAL board (not the live one)"
        );
        assert_eq!(
            board[0],
            GroupResult {
                name: "q3_astar".into(),
                kills: 18,
                deaths: 42
            }
        );
        assert_eq!(board[1].name, "main_astar");
        assert_eq!(board[1].kills, 5);
        assert_eq!(board[1].deaths, 40);
    }

    #[test]
    fn parse_reached_finds_the_last_aggregate_line() {
        // Fixture lines are CAPTURED output (`0043.913 I ` is the fmt layer's prefix),
        // from a live 24-bot run of `tracing::info!("scenario batch ({N} bots): {tally}")`.
        // Regenerate from a live run whenever qbots' `BatchTally::Display` changes — a
        // fixture that drifts from its producer pins a lie (this one already did once).
        let real =
            "0043.913 I scenario batch (24 bots): effective 13/24 (54%) | 13 reached, 11 failed";
        assert_eq!(parse_reached(real), Some((13, 24)));

        // Last aggregate wins, when both carry a fraction.
        let two = format!("0001.000 I {real}\n0002.000 I scenario batch (4 bots): effective 4/4 (100%) | 4 reached, 0 failed");
        assert_eq!(parse_reached(&two), Some((4, 4)));

        // An all-deferred batch prints no `R/C` token, so a run that measured NOTHING
        // parses as None and its matrix row FAILS. That is intended: a batch with zero
        // datapoints must never pass a movement gate (it is exit 3, not exit 2).
        let deferred = "0001.000 I scenario batch (3 bots): NO effective runs — nothing learned about movement | 0 reached, 0 failed, 3 deferred by SERVER (3 intermission)";
        assert_eq!(parse_reached(deferred), None);

        // The fall-through trap: a good batch followed by an all-deferred one is None,
        // NOT the earlier fraction. A row whose final batch measured nothing must not
        // inherit a pass from the batch before it.
        assert_eq!(parse_reached(&format!("{real}\n{deferred}")), None);
        assert_eq!(parse_reached("no aggregate here"), None);
    }

    #[test]
    fn matrix_thresholds_are_coherent() {
        for row in MATRIX {
            assert!(
                row.min_reached <= row.count,
                "{}: gate {}/{} impossible",
                row.name,
                row.min_reached,
                row.count
            );
            // The row's --count must match the threshold's denominator.
            let idx = row.args.iter().position(|a| *a == "--count").unwrap();
            assert_eq!(row.args[idx + 1], row.count.to_string(), "{}", row.name);
        }
    }

    #[test]
    fn group_line_rejects_non_rows() {
        assert!(parse_group_line("0305.142 I competition exited").is_none());
        assert!(parse_group_line("random text").is_none());
    }

    #[test]
    fn aggregates_mean_and_spread_across_runs() {
        // q3 (control) K/D over 3 runs: 1.00, 0.86, 2.60 — the real Plan 30 variance.
        let runs = vec![
            vec![
                GroupResult {
                    name: "q3".into(),
                    kills: 13,
                    deaths: 13,
                }, // 1.00
                GroupResult {
                    name: "main".into(),
                    kills: 9,
                    deaths: 13,
                }, // 0.69
            ],
            vec![
                GroupResult {
                    name: "q3".into(),
                    kills: 6,
                    deaths: 7,
                }, // 0.857
                GroupResult {
                    name: "main".into(),
                    kills: 3,
                    deaths: 6,
                }, // 0.50
            ],
            vec![
                GroupResult {
                    name: "q3".into(),
                    kills: 13,
                    deaths: 5,
                }, // 2.60
                GroupResult {
                    name: "main".into(),
                    kills: 5,
                    deaths: 18,
                }, // 0.278
            ],
        ];
        let aggs = aggregate(&runs);
        let q3 = aggs.iter().find(|a| a.name == "q3").unwrap();
        assert_eq!(q3.kds.len(), 3);
        assert!(
            q3.spread() > 1.7,
            "q3 control spread is huge: {}",
            q3.spread()
        );
    }

    #[test]
    fn verdict_calls_a_small_gap_noise() {
        // The exact Plan 30 numbers: main's mean is well below q3's, but q3's OWN spread (1.74) is
        // larger than the gap → the comparison must be declared inconclusive, not a regression.
        let runs = vec![
            vec![
                GroupResult {
                    name: "q3".into(),
                    kills: 13,
                    deaths: 13,
                },
                GroupResult {
                    name: "main".into(),
                    kills: 9,
                    deaths: 13,
                },
            ],
            vec![
                GroupResult {
                    name: "q3".into(),
                    kills: 13,
                    deaths: 5,
                },
                GroupResult {
                    name: "main".into(),
                    kills: 5,
                    deaths: 18,
                },
            ],
        ];
        let aggs = aggregate(&runs);
        let out = report(&aggs, Some("q3"));
        assert!(
            out.contains("noise — inconclusive"),
            "q3's spread dwarfs the main-vs-q3 gap → inconclusive; got:\n{out}"
        );
    }

    #[test]
    fn try_take_flag_takes_absent_and_trailing_cases_right() {
        let mut args: Vec<String> = ["--addr", "h:1", "--yes"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // absent → None, args untouched
        assert_eq!(try_take_flag(&mut args, "--brains").unwrap(), None);
        assert_eq!(args.len(), 3);
        // present → value + both consumed
        assert_eq!(try_take_flag(&mut args, "--addr").unwrap().unwrap(), "h:1");
        assert_eq!(args, vec!["--yes"]);
        // TRAILING flag → Err (the old drain(pos..=pos+1) panicked here, exit 101)
        let mut t: Vec<String> = vec!["--addr".into()];
        let e = try_take_flag(&mut t, "--addr").unwrap_err();
        assert!(e.contains("last argument"), "{e}");
        // next-arg-is-a-flag → Err, consuming nothing
        let mut f: Vec<String> = ["--addr", "--brains", "x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let e = try_take_flag(&mut f, "--addr").unwrap_err();
        assert!(e.contains("looks like a flag"), "{e}");
        assert_eq!(f.len(), 3);
    }

    #[test]
    fn tail_lines_takes_the_last_n() {
        assert_eq!(tail_lines("a\nb\nc\nd", 2), "c\nd");
        assert_eq!(tail_lines("a", 5), "a");
        assert_eq!(tail_lines("", 3), "");
    }
}
