//! Fleet-wide kill/death tally — observability for the supervisor (Plan 09).
//!
//! This is shared mutable *telemetry*, not shared mutable *world* state: a
//! counter never lets one bot perceive another, so it doesn't trip the
//! AGENTS.md §Concurrency rule (which is about world/perception state). Each bot
//! updates only its own entry, so there's no cross-bot lock contention; the
//! supervisor reads totals for the periodic heartbeat and the final shutdown
//! report.
//!
//! **Writes are per-EVENT, never per tick.** At 24 bots × ~20 Hz a per-tick write
//! would be ~480 lock acquisitions *and* ~480 `String` allocations and hashes a
//! second on one shared mutex — every writer here does `entry(name.to_string())`.
//! That is what the no-contention claim above promises will not happen, and it would
//! undo the memoized per-tick configstring clone in `bot_task` (anchor:
//! "Memoized configstring clone" — "Kills the per-tick deep clone … on every steady
//! tick"). Keep it true: [`FleetStats::mark_joined`]
//! is guarded on the **first** observation of `Active` in `bot_task`, so it fires once
//! per task invocation, not once per tick.
//!
//! # Locks
//!
//! Three independent mutexes (`bots`, `maps`, `joined`). **Never call one of these
//! methods while holding another's lock** — with that single rule they cannot
//! deadlock, and no caller does.

use brain::EnvDeath;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// One bot's running kill/death count.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BotTally {
    pub kills: u64,
    pub deaths: u64,
    /// Environmental suicides (lava/slime/drown/squish/…), indexed by
    /// [`EnvDeath::index`]. These deaths are also counted in `deaths`.
    pub env_suicides: [u64; EnvDeath::ALL.len()],
    /// Health *points* gained from pickups (stimpack/small/large/mega/adrenaline) —
    /// own-playerstate stat increases while alive, so respawn resets don't count
    /// (Plan 67). Amounts, not item counts.
    pub health_picked: u64,
    /// Armor *points* gained from pickups (shard/jacket/combat/body), same
    /// detection rule as `health_picked`.
    pub armor_picked: u64,
    /// Weapons picked up (a *count*, unlike the point-valued fields above) —
    /// `STAT_PICKUP_STRING` transitions naming a gun (Plan 68; Grenades and
    /// Blaster excluded, see `brain::weapons::is_weapon_pickup_name`).
    pub weapons_picked: u64,
}

impl BotTally {
    /// Total environmental suicides across all causes.
    pub fn env_total(&self) -> u64 {
        self.env_suicides.iter().sum()
    }

    /// Compact per-cause breakdown for reports, e.g. `lava:3 drown:1`.
    /// Empty string when no environmental suicides occurred.
    pub fn env_breakdown(&self) -> String {
        EnvDeath::ALL
            .into_iter()
            .filter(|k| self.env_suicides[k.index()] > 0)
            .map(|k| format!("{}:{}", k.name(), self.env_suicides[k.index()]))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Shared, clone-cheap fleet tally keyed by bot name. Cheap to clone (one `Arc`);
/// pass the same clone to every bot task + the supervisor.
#[derive(Clone, Default)]
pub struct FleetStats {
    bots: Arc<Mutex<HashMap<String, BotTally>>>,
    /// Fleet-wide level log (Plan 70): every distinct `servercount` the fleet observed → the map
    /// it loaded. Keyed on servercount (`SV_SpawnServer` bumps it per level spawn), so this dedups
    /// the same level seen by all N bots into one entry, and the `BTreeMap` order is chronological.
    /// The map-change *count* is `len − 1`.
    maps: Arc<Mutex<BTreeMap<i32, String>>>,
    /// Names of bots that reached `ConnState::Active` at least once, ever (Plan 75 T5 /
    /// N2-F2). The supervisor uses it to tell a **failed join** (Plan 53's
    /// fleet-fatal case) from a **rejoin hiccup** after a genuine session — the stall
    /// watchdog, an ICMP-unreachable `recv` and a server restart all end a real session in
    /// `Err`, so `Ok`-based detection misses them.
    ///
    /// Deliberately **not** a field on [`BotTally`], despite the plan's "a flag on the
    /// per-bot entry": `BotTally` is a `Copy` counter bag that `totals()` sums fleet-wide
    /// and `snapshot()` reports, and "ever reached Active" is neither summable (what does
    /// `joined: true` across 24 bots mean — any? all?) nor report telemetry. It is
    /// supervision input.
    ///
    /// The two key spaces need no reconciliation: a name absent from `joined` reads
    /// `false`, which is the correct answer for a registered-but-never-connected bot, so
    /// `register` deliberately does nothing here.
    joined: Arc<Mutex<HashSet<String>>>,
}

impl FleetStats {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a bot with a zero tally so bots that never frag/die still appear
    /// in the final report. Idempotent.
    pub fn register(&self, name: &str) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default();
    }

    /// Record one kill attributed to `name`.
    pub fn record_kill(&self, name: &str) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .kills += 1;
    }

    /// Record one death attributed to `name`.
    pub fn record_death(&self, name: &str) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .deaths += 1;
    }

    /// Record one environmental suicide (lava/slime/…) attributed to `name`.
    /// Does **not** bump `deaths` — the health-based death detector already
    /// counts every death; this only classifies the cause.
    pub fn record_env_suicide(&self, name: &str, kind: EnvDeath) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .env_suicides[kind.index()] += 1;
    }

    /// Record `amount` health points gained from a pickup by `name` (Plan 67).
    pub fn record_health_pickup(&self, name: &str, amount: u64) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .health_picked += amount;
    }

    /// Record `amount` armor points gained from a pickup by `name` (Plan 67).
    pub fn record_armor_pickup(&self, name: &str, amount: u64) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .armor_picked += amount;
    }

    /// Record one weapon picked up by `name` (Plan 68).
    pub fn record_weapon_pickup(&self, name: &str) {
        self.bots
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .weapons_picked += 1;
    }

    /// Note that the fleet loaded `map` at level `servercount` (Plan 70). Idempotent per
    /// servercount, so every bot on the same level records the same entry once — the fleet-wide
    /// dedup. Reconnecting to a level already logged is a no-op (same key, same value).
    pub fn record_map_load(&self, servercount: i32, map: &str) {
        self.maps
            .lock()
            .unwrap()
            .entry(servercount)
            .or_insert_with(|| map.to_string());
    }

    /// How many map changes the fleet lived through: distinct levels seen minus the first
    /// (0 if the fleet only ever saw one level, or never connected).
    pub fn map_changes(&self) -> usize {
        self.maps.lock().unwrap().len().saturating_sub(1)
    }

    /// The maps the fleet played, in chronological order (by servercount). A map revisited later
    /// in a rotation appears again — it's a distinct level spawn.
    pub fn map_sequence(&self) -> Vec<String> {
        self.maps.lock().unwrap().values().cloned().collect()
    }

    /// Fleet totals across all registered bots.
    pub fn totals(&self) -> BotTally {
        self.bots
            .lock()
            .unwrap()
            .values()
            .fold(BotTally::default(), |acc, t| {
                let mut env = acc.env_suicides;
                for (a, b) in env.iter_mut().zip(t.env_suicides) {
                    *a += b;
                }
                BotTally {
                    kills: acc.kills + t.kills,
                    deaths: acc.deaths + t.deaths,
                    env_suicides: env,
                    health_picked: acc.health_picked + t.health_picked,
                    armor_picked: acc.armor_picked + t.armor_picked,
                    weapons_picked: acc.weapons_picked + t.weapons_picked,
                }
            })
    }

    /// Per-bot tallies, sorted by kills descending then name (frag leaders first).
    pub fn snapshot(&self) -> Vec<(String, BotTally)> {
        let mut v: Vec<(String, BotTally)> = self
            .bots
            .lock()
            .unwrap()
            .iter()
            .map(|(n, t)| (n.clone(), *t))
            .collect();
        v.sort_by(|a, b| b.1.kills.cmp(&a.1.kills).then_with(|| a.0.cmp(&b.0)));
        v
    }

    /// Number of registered bots.
    pub fn bot_count(&self) -> usize {
        self.bots.lock().unwrap().len()
    }

    /// Record that `name` reached `Active` — the moment its session became real
    /// (Plan 75 T5). Idempotent: the caller guards it on the first observation of `Active`
    /// so it fires once per task invocation, but nothing here depends on that.
    ///
    /// Does **not** register the bot. A name that was never `register`ed simply gains a
    /// `joined` entry, which [`Self::has_joined`] answers `true` for and `snapshot()` never
    /// reports — supervision and telemetry are deliberately separate key spaces.
    pub fn mark_joined(&self, name: &str) {
        self.joined.lock().unwrap().insert(name.to_string());
    }

    /// Has `name` ever reached `Active`? `false` for a bot that was registered but never
    /// connected, and `false` for a name never seen at all.
    pub fn has_joined(&self, name: &str) -> bool {
        self.joined.lock().unwrap().contains(name)
    }

    /// How many bots have ever reached `Active`. Logged in the fleet heartbeat, where it is
    /// the regression detector for T5's mark site: `bots=N` with `joined=0` means
    /// `note_active`'s `!*was_active` guard stopped firing, and every later join failure
    /// would be classed as never-joined.
    pub fn joined_count(&self) -> usize {
        self.joined.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_accumulates_per_bot() {
        let s = FleetStats::new();
        s.record_kill("a");
        s.record_kill("a");
        s.record_death("a");
        s.record_kill("b");
        let snap: HashMap<String, BotTally> = s.snapshot().into_iter().collect();
        assert_eq!(
            snap["a"],
            BotTally {
                kills: 2,
                deaths: 1,
                ..Default::default()
            }
        );
        assert_eq!(
            snap["b"],
            BotTally {
                kills: 1,
                deaths: 0,
                ..Default::default()
            }
        );
    }

    #[test]
    fn totals_sum_across_bots() {
        let s = FleetStats::new();
        s.record_kill("a");
        s.record_kill("b");
        s.record_death("a");
        s.record_death("b");
        s.record_death("b");
        let t = s.totals();
        assert_eq!(
            t,
            BotTally {
                kills: 2,
                deaths: 3,
                ..Default::default()
            }
        );
    }

    #[test]
    fn snapshot_sorted_by_kills_desc() {
        let s = FleetStats::new();
        s.record_kill("lo");
        s.record_kill("hi");
        s.record_kill("hi");
        let snap = s.snapshot();
        assert_eq!(snap[0].0, "hi");
        assert_eq!(snap[0].1.kills, 2);
        assert_eq!(snap[1].0, "lo");
    }

    #[test]
    fn register_makes_zero_entry() {
        let s = FleetStats::new();
        s.register("idle");
        assert_eq!(s.bot_count(), 1);
        assert_eq!(s.totals(), BotTally::default());
        let snap = s.snapshot();
        assert_eq!(snap[0], ("idle".to_string(), BotTally::default()));
    }

    #[test]
    fn env_suicides_tally_per_cause_and_sum() {
        let s = FleetStats::new();
        s.record_env_suicide("a", EnvDeath::Lava);
        s.record_env_suicide("a", EnvDeath::Lava);
        s.record_env_suicide("a", EnvDeath::Drown);
        s.record_env_suicide("b", EnvDeath::Squish);
        let snap: HashMap<String, BotTally> = s.snapshot().into_iter().collect();
        assert_eq!(snap["a"].env_suicides[EnvDeath::Lava.index()], 2);
        assert_eq!(snap["a"].env_total(), 3);
        assert_eq!(snap["a"].env_breakdown(), "lava:2 drown:1");
        assert_eq!(snap["b"].env_breakdown(), "squish:1");
        assert_eq!(s.totals().env_total(), 4);
        // Cause classification never bumps the death counter itself.
        assert_eq!(s.totals().deaths, 0);
    }

    #[test]
    fn pickups_accumulate_and_sum_in_totals() {
        let s = FleetStats::new();
        s.record_health_pickup("a", 25);
        s.record_health_pickup("a", 100); // megahealth
        s.record_armor_pickup("a", 2); // shard
        s.record_health_pickup("b", 10);
        s.record_armor_pickup("b", 50);
        s.record_weapon_pickup("a");
        s.record_weapon_pickup("a");
        s.record_weapon_pickup("b");
        let snap: HashMap<String, BotTally> = s.snapshot().into_iter().collect();
        assert_eq!(snap["a"].health_picked, 125);
        assert_eq!(snap["a"].armor_picked, 2);
        assert_eq!(snap["a"].weapons_picked, 2);
        assert_eq!(snap["b"].health_picked, 10);
        assert_eq!(snap["b"].armor_picked, 50);
        assert_eq!(snap["b"].weapons_picked, 1);
        let t = s.totals();
        assert_eq!((t.health_picked, t.armor_picked), (135, 52));
        assert_eq!(t.weapons_picked, 3);
        // Pickups never touch the frag counters.
        assert_eq!((t.kills, t.deaths), (0, 0));
    }

    #[test]
    fn register_is_idempotent_and_preserves_tally() {
        let s = FleetStats::new();
        s.record_kill("a");
        s.register("a"); // must not reset
        s.register("a");
        let snap: HashMap<String, BotTally> = s.snapshot().into_iter().collect();
        assert_eq!(snap["a"].kills, 1);
    }

    #[test]
    fn map_changes_dedup_the_same_level_across_bots() {
        let s = FleetStats::new();
        // The whole fleet loads level 3 (q2dm1), then rotates to 4, then 5 — every bot reports.
        for _ in 0..36 {
            s.record_map_load(3, "q2dm1");
        }
        assert_eq!(s.map_changes(), 0, "one level → zero changes");
        for _ in 0..36 {
            s.record_map_load(4, "q2dm3");
        }
        for _ in 0..36 {
            s.record_map_load(5, "q2dm4");
        }
        // 3 distinct levels despite 108 records → 2 changes, chronological sequence.
        assert_eq!(s.map_changes(), 2);
        assert_eq!(s.map_sequence(), ["q2dm1", "q2dm3", "q2dm4"]);
    }

    #[test]
    fn map_changes_counts_a_revisited_map_as_a_new_level() {
        let s = FleetStats::new();
        // A→B→A rotation: distinct servercounts, so the revisit is a real change.
        s.record_map_load(1, "q2dm1");
        s.record_map_load(2, "q2dm2");
        s.record_map_load(3, "q2dm1");
        assert_eq!(s.map_changes(), 2);
        assert_eq!(s.map_sequence(), ["q2dm1", "q2dm2", "q2dm1"]);
    }

    #[test]
    fn map_changes_is_zero_before_any_level_loads() {
        let s = FleetStats::new();
        assert_eq!(s.map_changes(), 0);
        assert!(s.map_sequence().is_empty());
    }

    // ── Plan 75 T5: the session mark the supervisor's fatal/retry decision reads ──────────
    //
    // Filter token is `has_joined`, and `cargo test -p qbots has_joined` must print
    // "3 passed" — a 0-match filter also exits 0, so the COUNT is the assertion, never the
    // exit code.

    #[test]
    fn has_joined_false_until_marked() {
        let s = FleetStats::new();
        s.register("qb0");
        assert!(
            !s.has_joined("qb0"),
            "registered but never connected is NOT a session — this is Plan 53's fleet-fatal case"
        );
        assert_eq!(s.joined_count(), 0);

        s.mark_joined("qb0");
        assert!(s.has_joined("qb0"));
        assert_eq!(s.joined_count(), 1);

        // Idempotent: marking twice is one bot, not two.
        s.mark_joined("qb0");
        assert_eq!(s.joined_count(), 1);
    }

    /// The plan's "survives `register` being called again". `register` uses
    /// `.entry(name).or_default()` on the *telemetry* map and deliberately does nothing to
    /// `joined`, so a re-register (a supervisor restart, a roster rebuild) cannot silently
    /// un-mark a bot that had a real session — which would make it fleet-fatal-eligible again.
    #[test]
    fn has_joined_survives_register() {
        let s = FleetStats::new();
        s.register("qb0");
        s.record_kill("qb0");
        s.mark_joined("qb0");

        s.register("qb0");
        s.register("qb0");

        assert!(
            s.has_joined("qb0"),
            "re-registering must not clear the session mark"
        );
        assert_eq!(
            s.snapshot()[0].1.kills,
            1,
            "and must not clear the tally either (existing invariant)"
        );
        assert_eq!(s.joined_count(), 1);
    }

    /// Cheap insurance against a future "fleet-wide joined" refactor: the mark is per bot
    /// name, and one bot's session must never make another look like it joined.
    #[test]
    fn has_joined_is_per_bot() {
        let s = FleetStats::new();
        s.mark_joined("qb0");
        assert!(s.has_joined("qb0"));
        assert!(!s.has_joined("qb1"), "qb1 never reached Active");
        assert!(!s.has_joined(""), "and an empty name is not a wildcard");
        assert_eq!(s.joined_count(), 1);
    }
}
