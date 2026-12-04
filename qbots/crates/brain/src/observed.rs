//! Runtime observation → heatmap ingestion (Plan 08 T1/T4).
//!
//! Owns one bot's [`Heatmap`] plus the bookkeeping to feed it from what the
//! server actually sends us, then exposes a cost overlay for risk-weighted A\*
//! (Plan 08 T3). **Per-bot, never shared** (AGENTS.md §Concurrency): each bot's
//! heatmap reflects only its own PVS-limited observations, exactly like a real
//! player's mental map — we can only fear or credit places we've located.
//!
//! Signals, all PVS-honest:
//! - **Self death/damage** → our own node (highest confidence — we know our
//!   origin exactly; the brain tick detects health hits).
//! - **Enemy presence** → popularity at each visible enemy's nearest node, and
//!   a `name → last-known-node` cache that seeds obituary attribution.
//! - **Obituary prints** → a named victim's death bumps their last-known node,
//!   but only if we've *observed* them recently (T4 omniscience-creep guard),
//!   and only at PRINT_MEDIUM — the level every Q2 death message rides (T19;
//!   join/leave broadcasts at PRINT_HIGH carry netnames and would
//!   false-attribute a death).
//!
//! Composes with Plan 07 T3's tactical projectile dodge: that is frame-scale
//! (dodge an imminent rocket); this is minute-scale (route around a kill-zone).

use std::collections::HashMap;
use std::sync::Arc;

use client::parse::ConfigStrings;
use glam::Vec3;
use q2proto::PRINT_MEDIUM;
use world::NavGraph;

use crate::heatmap::Heatmap;
use crate::perception::{player_name, Worldview};

/// How many frames a cached player-node stays "trusted" for obituary
/// attribution (~2 s): once we've not seen a player for this long we won't pin a
/// fresh death to their stale last-known node (PVS-honesty, T4). The old
/// `perception::STALE_THRESHOLD` it was tuned against never fired in practice
/// (removed, a471a2450) — this TTL is the one that actually bounds staleness here.
const PLAYER_NODE_TTL: i32 = 20; // ~2 s at 10 Hz

/// Compact heatmap state for periodic debug logging (Plan 08 T4). Cheap to build
/// each tick; the brain logs it on a cadence and a future tools binary can render
/// it as a "danger map" overlay.
#[derive(Debug, Clone, Default)]
pub struct HeatmapSnapshot {
    /// Nav nodes under observation.
    pub node_count: usize,
    /// Highest danger value ever seen.
    pub max_danger: f32,
    /// Sum of danger across all nodes (overall "heat").
    pub total_danger: f32,
    /// `(node, danger)` for the few hottest nodes, descending.
    pub hot_nodes: Vec<(usize, f32)>,
}

/// One parsed Q2 death message (`ClientObituary`, `p_hud.c`). The server prints
/// these as `svc_print` text with **no coordinates**, so we resolve names by
/// matching against the known player set rather than parsing grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Obituary {
    /// The player who died.
    pub victim: String,
    /// The player who killed them, if any (`None` = suicide/environment).
    pub killer: Option<String>,
}

/// True when a `svc_print` level can carry a death message. Every Q2 death
/// broadcast rides PRINT_MEDIUM (`shared.h:194-197`;
/// `game/player/client.c:495,586,608`); join/leave/spectator notices are
/// PRINT_HIGH (`client.c:1518,1523,1749,1816,2023`) and level limits are
/// PRINT_HIGH (`g_main.c:349,372`) — none of those are deaths. Equality, not
/// `<=`: out-of-range levels (a mod sending 4+) are dropped, not admitted.
pub fn is_death_print(level: u8) -> bool {
    level == PRINT_MEDIUM
}

/// Parse a `svc_print` line into an [`Obituary`] given the set of known player
/// names. Death lines are free-form ("bot1 was railed by bot2", "bot1 ate bot2's
/// rocket", "bot1 cratered"). Q2 obituaries are **victim-first**
/// (`gi.bprintf(PRINT_MEDIUM, "%s %s %s%s\n", victim, msg, killer, msg2)`,
/// `game/player/client.c:586`), so the victim is the known name that PREFIXES the
/// text and the killer is a later known name. Returns `None` for non-death prints,
/// when no known name appears, or — the F10 fix — when the earliest known name
/// does not prefix the text: the victim is then unknown, and we must NOT misread a
/// later name (the killer) as the victim.
///
/// Matching is name-substring at a word boundary so "Al" doesn't match "Alpha"
/// and "bot1" doesn't match "bot10".
pub fn parse_obituary(text: &str, names: &[&str]) -> Option<Obituary> {
    // Earliest first occurrence of each known name (stable sort keeps name order
    // as a tiebreak).
    let mut hits: Vec<(usize, &str)> = Vec::new();
    for &name in names {
        if name.is_empty() {
            continue;
        }
        if let Some(pos) = find_name(text, name) {
            hits.push((pos, name));
        }
    }
    if hits.is_empty() {
        return None;
    }
    hits.sort_by_key(|(p, _)| *p);
    // Victim-FIRST: the victim is the known name that prefixes the text
    // (client.c:586). If the earliest known name does not prefix it, the victim
    // is unknown — return None rather than fall back to a later name (the killer),
    // which would pin a kill on the wrong node. A leading space is tolerated
    // (`.trim()`); any real token before the victim means the victim is not who we
    // think. Fails CLOSED on a mod/color-code prefix (e.g. "^2Foe was railed…"):
    // a missed death costs one danger bump, a misattributed one biases routing.
    // (`known_names` is deduped at both push sites — seeded once in `new`, and
    // `sample_presence` checks before pushing — so `hits` cannot repeat a name and
    // `hits[1]` is a genuinely different killer; no dedup needed here.)
    let (victim_pos, victim) = hits[0];
    if !text[..victim_pos].trim().is_empty() {
        return None;
    }
    let killer = hits.get(1).map(|(_, n)| n.to_string());
    Some(Obituary {
        victim: victim.to_string(),
        killer,
    })
}

/// First occurrence of `name` in `text` at an alphanumeric/underscore boundary.
fn find_name(text: &str, name: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let nb = name.as_bytes();
    if nb.is_empty() || nb.len() > bytes.len() {
        return None;
    }
    let mut from = 0;
    while from + nb.len() <= bytes.len() {
        let idx = text[from..].find(name)?;
        let start = from + idx;
        let end = start + nb.len();
        let before_ok = start == 0 || !is_name_char(bytes[start - 1]);
        let after_ok = end == bytes.len() || !is_name_char(bytes[end]);
        if before_ok && after_ok {
            return Some(start);
        }
        // Step past the first CHARACTER of the match, not one byte: `start..end`
        // is boundary-safe and holds exactly `name`. A bare `start + 1` lands
        // inside a multi-byte match and the next `text[from..]` panics
        // (find_name("né é x", "é") → "byte index 2 is not a char boundary").
        // Overlap semantics are preserved. The `map_or` fallback is unreachable
        // (a match exists ⇒ ≥1 char) but stays defensive — `nb.len()`, not the old
        // `1`, which would re-introduce the panic if ever reached.
        from = start
            + text[start..end]
                .chars()
                .next()
                .map_or(nb.len(), char::len_utf8);
    }
    None
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Environmental self-death cause, classified from a Q2 obituary print.
/// Variants mirror the attacker-less `meansOfDeath` arms of `ClientObituary`
/// (`vendor/yquake2/src/game/player/client.c:391`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvDeath {
    /// `MOD_LAVA` — "does a back flip into the lava".
    Lava,
    /// `MOD_SLIME` (acid) — "melted".
    Slime,
    /// `MOD_WATER` (drowned / out of breath) — "sank like a rock".
    Drown,
    /// `MOD_CRUSH` (mover squish) — "was squished".
    Squish,
    /// `MOD_FALLING` — "cratered".
    Falling,
    /// `MOD_TRIGGER_HURT` / `MOD_SPLASH` / `MOD_BOMB` — "was in the wrong place".
    TriggerHurt,
}

impl EnvDeath {
    /// Every variant, in [`EnvDeath::index`] order (for tally arrays/reports).
    pub const ALL: [EnvDeath; 6] = [
        EnvDeath::Lava,
        EnvDeath::Slime,
        EnvDeath::Drown,
        EnvDeath::Squish,
        EnvDeath::Falling,
        EnvDeath::TriggerHurt,
    ];

    /// Stable dense index for tally arrays.
    pub fn index(self) -> usize {
        match self {
            EnvDeath::Lava => 0,
            EnvDeath::Slime => 1,
            EnvDeath::Drown => 2,
            EnvDeath::Squish => 3,
            EnvDeath::Falling => 4,
            EnvDeath::TriggerHurt => 5,
        }
    }

    /// Short greppable tag for logs and reports.
    pub fn name(self) -> &'static str {
        match self {
            EnvDeath::Lava => "lava",
            EnvDeath::Slime => "slime",
            EnvDeath::Drown => "drown",
            EnvDeath::Squish => "squish",
            EnvDeath::Falling => "falling",
            EnvDeath::TriggerHurt => "trigger_hurt",
        }
    }
}

/// Classify a `svc_print` line as an environmental self-death of `name`.
///
/// The server broadcasts these as `"<victim> <message>.\n"` with **no attacker**
/// (`ClientObituary`, client.c:391; the trailing period comes from the
/// `"%s %s.\n"` format at client.c:495 — verified live 2026-07-12), so an exact
/// whole-line match on `"<name> <message>"` cannot collide with attacker
/// obituaries — e.g. slime's "melted" never matches "was melted by <attacker>",
/// which uses the period-less `"%s %s %s%s\n"` format (client.c:586).
pub fn classify_env_death(text: &str, name: &str) -> Option<EnvDeath> {
    let rest = text
        .trim_end()
        .strip_prefix(name)?
        .strip_prefix(' ')?
        .trim_end_matches('.');
    match rest {
        "does a back flip into the lava" => Some(EnvDeath::Lava),
        "melted" => Some(EnvDeath::Slime),
        "sank like a rock" => Some(EnvDeath::Drown),
        "was squished" => Some(EnvDeath::Squish),
        "cratered" => Some(EnvDeath::Falling),
        "was in the wrong place" => Some(EnvDeath::TriggerHurt),
        _ => None,
    }
}

/// Per-bot heatmap ingestion driver: feeds a [`Heatmap`] from observed events
/// and exposes the risk-weighted A\* cost overlay. Construct one per bot after
/// its nav graph loads.
pub struct HeatmapObserver {
    heatmap: Heatmap,
    graph: Arc<NavGraph>,
    /// `player name → (last-known node, last-seen frame)`. Seeds obituary
    /// attribution; entries age out by `PLAYER_NODE_TTL`.
    player_nodes: HashMap<String, (usize, i32)>,
    /// Player names we've ever observed (for obituary victim matching).
    known_names: Vec<String>,
}

impl HeatmapObserver {
    /// New observer over `graph` (sized to its node count). `our_name` seeds the
    /// known-name set so our own obituaries resolve (though self-death is
    /// normally attributed via health in the brain tick).
    pub fn new(graph: Arc<NavGraph>, our_name: &str) -> Self {
        let mut known_names = Vec::new();
        if !our_name.is_empty() {
            known_names.push(our_name.to_string());
        }
        Self {
            heatmap: Heatmap::new(graph.node_count()),
            graph,
            player_nodes: HashMap::new(),
            known_names,
        }
    }

    /// Read-only access to the underlying heatmap (diagnostics).
    pub fn heatmap(&self) -> &Heatmap {
        &self.heatmap
    }

    /// Advance time by `dt` seconds: decay danger + popularity. Popularity cools
    /// uniformly here, so [`Self::sample_presence`] only needs to *heat* present
    /// nodes — a quieted lane fades on its own.
    pub fn tick(&mut self, dt: f32) {
        self.heatmap.decay(dt);
    }

    /// Our own death at `origin` — the highest-confidence danger signal (we know
    /// our exact position). Records a full danger bump at the nearest node.
    pub fn on_self_death(&mut self, origin: Vec3) {
        if let Some(node) = self.nearest_node(origin) {
            self.heatmap.record_death(node);
            tracing::debug!(node, "heatmap: recorded own death");
        }
    }

    /// We took damage near `origin` — a weaker "under fire here" signal. Records
    /// a smaller danger bump so repeated incoming fire still marks a kill-zone.
    pub fn on_self_damage(&mut self, origin: Vec3) {
        if let Some(node) = self.nearest_node(origin) {
            self.heatmap.record_damage(node);
        }
    }

    /// Sample enemy presence: bump popularity at each visible enemy's nearest
    /// node and refresh the `name → node` cache used for obituary attribution.
    /// `dt` is seconds since the last sample.
    pub fn sample_presence(&mut self, view: &Worldview, cs: &ConfigStrings, dt: f32, frame: i32) {
        for e in view.enemies() {
            let Some(node) = self.nearest_node(e.origin) else {
                continue;
            };
            self.heatmap.sample_presence(node, true, dt);
            if let Some(name) = player_name(cs, e.entity_number) {
                self.player_nodes.insert(name.clone(), (node, frame));
                if !self.known_names.iter().any(|n| n == &name) {
                    self.known_names.push(name);
                }
            }
        }
    }

    /// A server print, possibly an obituary. `level` is the `svc_print` severity
    /// (`q2proto::PRINT_*`); only PRINT_MEDIUM lines can be deaths
    /// ([`is_death_print`]) — everything else returns at the gate. Attribute a
    /// named victim's death to their last-known node — but only if we've
    /// *observed* them recently (T4: we can't fear a place we've never located).
    /// Our own deaths are handled via health (exact origin) in the brain tick, so
    /// self-victim prints are skipped to avoid double-counting.
    ///
    /// Arg order is `(level, text, our_name, frame)` — `text` and `our_name` are
    /// adjacent `&str`s and a transposition compiles, so keep the order in mind.
    pub fn on_print(&mut self, level: u8, text: &str, our_name: &str, frame: i32) {
        // Gate FIRST: most prints are not deaths (chat, MOTD, join/leave), and
        // the parse path allocates (names Vec, hits Vec, Strings). Filtering
        // before any of that keeps the common path allocation-free AND silent —
        // main.rs's per-print `svc_print` debug! already carries the level, so
        // a gate-side log would only double the debug volume. Without the gate,
        // a PRINT_HIGH "Foe entered the game" broadcast (client.c:1749) —
        // netname at position 0 — false-attributes a death to the joiner's node.
        if !is_death_print(level) {
            return;
        }
        let names: Vec<&str> = self.known_names.iter().map(String::as_str).collect();
        let Some(obit) = parse_obituary(text, &names) else {
            // Parse-stage visibility: a death-level print that attributed no
            // victim — `known` empty ⇒ we know nobody (the common PVS case);
            // non-empty ⇒ the victim-first prefix rule rejected it. The
            // unobserved/stale/self returns below stay silent (pre-T19).
            tracing::debug!(
                text = %text.trim_end(),
                known = ?names,
                "heatmap: death-level print attributed no victim"
            );
            return;
        };
        if !our_name.is_empty() && obit.victim == our_name {
            return; // self-death already recorded via health
        }
        let Some(&(node, last_frame)) = self.player_nodes.get(&obit.victim) else {
            return; // never observed this player → no node to fear
        };
        if frame.saturating_sub(last_frame) > PLAYER_NODE_TTL {
            return; // their last-known node is too stale to trust
        }
        self.heatmap.record_death(node);
        tracing::debug!(
            victim = %obit.victim,
            killer = ?obit.killer,
            node,
            "heatmap: attributed enemy death to last-known node"
        );
    }

    /// Build the per-node cost overlay for risk-weighted A\*:
    /// `W_d·danger − W_p·popularity`. High-skill bots weight danger more
    /// (risk-averse); aggressive bots weight popularity more (seek action).
    pub fn cost_overlay(&self, w_danger: f32, w_pop: f32) -> Vec<f32> {
        self.heatmap.cost_overlay(w_danger, w_pop)
    }

    /// A compact snapshot for periodic debug logging / a danger-map overlay
    /// (Plan 08 T4). `hot_k` caps how many hot nodes to report.
    pub fn snapshot(&self, hot_k: usize) -> HeatmapSnapshot {
        let hm = &self.heatmap;
        HeatmapSnapshot {
            node_count: hm.node_count(),
            max_danger: hm.max_danger_seen(),
            total_danger: hm.total_danger(),
            hot_nodes: hm.hot_nodes(hot_k),
        }
    }

    fn nearest_node(&self, origin: Vec3) -> Option<usize> {
        self.graph.nearest(&[origin.x, origin.y, origin.z])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perception::EntityClass;
    use client::parse::ConfigStrings;
    use glam::Vec3;
    use q2proto::{EntityState, Frame, PlayerState, PRINT_HIGH};

    // ---- parse_obituary (pure) ----

    #[test]
    fn obituary_finds_victim_and_killer() {
        let obit = parse_obituary("bot1 was railed by bot2", &["bot1", "bot2"]).unwrap();
        assert_eq!(obit.victim, "bot1");
        assert_eq!(obit.killer.as_deref(), Some("bot2"));
    }

    #[test]
    fn obituary_suicide_one_name() {
        // "bot1 cratered" — only one known name → suicide (no killer).
        let obit = parse_obituary("bot1 cratered", &["bot1", "bot2"]).unwrap();
        assert_eq!(obit.victim, "bot1");
        assert!(obit.killer.is_none());
    }

    #[test]
    fn obituary_unknown_text_returns_none() {
        // No known name in the text → not attributable.
        assert!(parse_obituary("bot1 was railed by bot2", &["bot9"]).is_none());
        // Non-death print → None.
        assert!(parse_obituary("Server: timelimit hit", &["bot1"]).is_none());
    }

    #[test]
    fn obituary_word_boundary() {
        // "bot1" must not match inside "bot10"; the victim is bot10, killer bot1.
        let obit = parse_obituary("bot10 was railed by bot1", &["bot1", "bot10"]).unwrap();
        assert_eq!(obit.victim, "bot10");
        assert_eq!(obit.killer.as_deref(), Some("bot1"));
    }

    #[test]
    fn obituary_does_not_misread_the_killer_as_the_victim() {
        // F10: Q2 obituaries are victim-FIRST (`gi.bprintf(PRINT_MEDIUM,
        // "%s %s %s%s\n", victim, msg, killer, msg2)`, client.c:586). When the
        // victim is UNKNOWN and the killer is known, the old code took `hits[0]`
        // by position and pinned the KILLER's node as the victim's death node —
        // a false positive that actively misleads A* (worse than a false negative).
        // "Stranger" is unknown, "Foe" is the killer → no attribution.
        assert!(parse_obituary("Stranger was railed by Foe", &["Foe"]).is_none());
        // Positive control: the same text with the victim known parses correctly.
        let o = parse_obituary("Stranger was railed by Foe", &["Stranger", "Foe"]).unwrap();
        assert_eq!(o.victim, "Stranger");
        assert_eq!(o.killer.as_deref(), Some("Foe"));
    }

    #[test]
    fn obituary_parses_the_vendor_bprintf_shapes() {
        // The real wire shapes: client.c:495 `"%s %s.\n"` (env death), :586
        // `"%s %s %s%s\n"` (attacker obituary), :608 `"%s died.\n"` (suicide).
        // Pin the trailing newline + victim-first grammar against the contract
        // we are hardening (none of the other tests carry a `\n`).
        let o = parse_obituary("Foe was railed by Killer\n", &["Foe", "Killer"]).unwrap();
        assert_eq!(o.victim, "Foe");
        assert_eq!(o.killer.as_deref(), Some("Killer"));

        let o = parse_obituary("Foe died.\n", &["Foe", "Killer"]).unwrap();
        assert_eq!(o.victim, "Foe");
        assert!(o.killer.is_none(), "suicide has no attacker");

        // The env form (:495): victim + message, no attacker token.
        let o = parse_obituary("Foe cratered.\n", &["Foe", "Killer"]).unwrap();
        assert_eq!(o.victim, "Foe");
        assert!(o.killer.is_none(), "env death has no attacker");
    }

    #[test]
    fn find_name_advances_past_multibyte_chars() {
        // Old code: `from = start + 1` landed INSIDE a multi-byte char and the
        // next `text[from..]` panicked ("byte index N is not a char boundary").
        // Names come off the wire and may be non-ASCII. The PLAN's example
        // "éé x" does NOT panic (its first match is accepted at a word boundary,
        // → Some(0)); "né x" and "né é x" are the inputs that actually panicked
        // (verified with a throwaway rustc probe).
        //
        // "né x": the first "é" (byte 1) is preceded by 'n' → not a word boundary
        // → rejected; the fix steps past the whole 'é' (2 bytes) → no further
        // match → None. No panic.
        assert_eq!(find_name("né x", "é"), None);
        // "né é x": the first "é" is rejected (preceded by 'n'); the fix steps to
        // the space and finds the second "é" at byte 4 (word boundaries both
        // sides) → Some(4).
        assert_eq!(find_name("né é x", "é"), Some(4));
    }

    // ---- classify_env_death (pure) ----

    #[test]
    fn env_death_classifies_each_kind() {
        let cases = [
            ("qb1 does a back flip into the lava", EnvDeath::Lava),
            ("qb1 melted", EnvDeath::Slime),
            ("qb1 sank like a rock", EnvDeath::Drown),
            ("qb1 was squished", EnvDeath::Squish),
            ("qb1 cratered", EnvDeath::Falling),
            ("qb1 was in the wrong place", EnvDeath::TriggerHurt),
        ];
        for (text, want) in cases {
            assert_eq!(classify_env_death(text, "qb1"), Some(want), "{text}");
            // The real wire format carries a trailing period + newline
            // (client.c:495 `"%s %s.\n"`) — verified live on q2dm6 2026-07-12.
            assert_eq!(
                classify_env_death(&format!("{text}.\n"), "qb1"),
                Some(want),
                "{text} (wire format)"
            );
        }
    }

    #[test]
    fn env_death_ignores_attacker_obits_and_other_victims() {
        // Slime's "melted" must not match the hyperblaster attacker message.
        assert!(classify_env_death("qb1 was melted by qb2's hyperblaster", "qb1").is_none());
        // Someone else's environmental death is not ours.
        assert!(classify_env_death("qb2 does a back flip into the lava", "qb1").is_none());
        // Chat/other prints don't classify.
        assert!(classify_env_death("qb1 entered the game", "qb1").is_none());
        // "qb1" must not match inside "qb10".
        assert!(classify_env_death("qb10 melted", "qb1").is_none());
    }

    #[test]
    fn env_death_index_matches_all_order() {
        for (i, kind) in EnvDeath::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), i);
        }
    }

    // ---- HeatmapObserver (integration over a tiny nav graph + worldview) ----

    /// Three collinear nodes at x = 0, 100, 200.
    fn tiny_graph() -> Arc<NavGraph> {
        Arc::new(NavGraph::from_raw(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [200.0, 0.0, 0.0]],
            vec![
                vec![(1, 100.0)],
                vec![(0, 100.0), (2, 100.0)],
                vec![(1, 100.0)],
            ],
        ))
    }

    #[test]
    fn self_death_records_at_nearest_node() {
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        // Die near node 1 (x≈100).
        obs.on_self_death(Vec3::new(95.0, 0.0, 0.0));
        assert!(obs.heatmap().danger(1) > 0.0, "node 1 gets danger");
        assert_eq!(obs.heatmap().danger(0), 0.0, "node 0 untouched");
        assert_eq!(obs.heatmap().danger(2), 0.0, "node 2 untouched");
    }

    #[test]
    fn snapshot_reports_hot_nodes_and_totals() {
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        obs.on_self_death(Vec3::new(100.0, 0.0, 0.0)); // node 1
        obs.on_self_death(Vec3::new(200.0, 0.0, 0.0)); // node 2
        let snap = obs.snapshot(3);
        assert_eq!(snap.node_count, 3);
        assert!(snap.total_danger > 1.5, "total danger ~2.0");
        assert_eq!(snap.hot_nodes.len(), 2);
        // Hottest first (descending).
        assert!(snap.hot_nodes[0].1 >= snap.hot_nodes[1].1);
    }

    #[test]
    fn presence_seeds_player_node_then_obituary_attributes() {
        // Place an enemy "Foe" (entity_number=2 → CS_PLAYERSKINS+1) at node 2.
        let cs = enemy_skin_configstrings(2, "Foe");
        let view = view_with_enemy_at(Vec3::new(200.0, 0.0, 0.0));
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");

        // Seeing Foe at node 2 heats popularity and caches name→node.
        obs.sample_presence(&view, &cs, 0.1, 100);
        assert!(obs.heatmap().popularity(2) > 0.0, "node 2 popular");

        // Obituary: Foe dies. Attributed to Foe's last-known node (2).
        obs.on_print(PRINT_MEDIUM, "Foe was railed by someone", "me", 100);
        assert!(
            obs.heatmap().danger(2) > 0.0,
            "Foe's death bumps node 2 danger"
        );
    }

    #[test]
    fn on_print_ignores_non_death_print_levels() {
        // The false-death bug: PRINT_HIGH join/leave broadcasts carry a netname
        // at position 0 — "Foe entered the game" (client.c:1749), "Foe
        // disconnected" (:2023) — and an ungated on_print reads them as
        // obituaries, painting a death on every observed enemy's join/leave.
        // Three observers because record_death is not reversible.
        let cs = enemy_skin_configstrings(2, "Foe");
        let view = view_with_enemy_at(Vec3::new(200.0, 0.0, 0.0));

        // Positive control FIRST: this fixture must attribute a death print, or
        // the zero below proves nothing (the T18 tautology lesson).
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        obs.sample_presence(&view, &cs, 0.1, 100);
        obs.on_print(PRINT_MEDIUM, "Foe was railed by someone", "me", 100);
        assert!(obs.heatmap().danger(2) > 0.0, "death print attributes");

        // client.c:1749 — a PRINT_HIGH join broadcast is NOT a death.
        let mut obs2 = HeatmapObserver::new(tiny_graph(), "me");
        obs2.sample_presence(&view, &cs, 0.1, 100);
        obs2.on_print(PRINT_HIGH, "Foe entered the game\n", "me", 100);
        assert_eq!(
            obs2.heatmap().danger(2),
            0.0,
            "PRINT_HIGH join is not a death"
        );

        // Out-of-range levels are dropped too — the gate is equality, not `<=`
        // (a mod sending level 4+ must not sneak a death past).
        let mut obs3 = HeatmapObserver::new(tiny_graph(), "me");
        obs3.sample_presence(&view, &cs, 0.1, 100);
        obs3.on_print(9, "Foe was railed by someone", "me", 100);
        assert_eq!(obs3.heatmap().danger(2), 0.0, "out-of-range level dropped");
    }

    #[test]
    fn obituary_ignores_unobserved_player() {
        // We've never seen "Stranger", so their death is a PVS-honest no-op.
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        obs.on_print(PRINT_MEDIUM, "Stranger was railed by bot2", "me", 100);
        for n in 0..3 {
            assert_eq!(obs.heatmap().danger(n), 0.0, "node {n} untouched");
        }
    }

    #[test]
    fn obituary_ignores_self_victim() {
        // Self-death is handled via health; the obituary is a no-op here.
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        obs.on_print(PRINT_MEDIUM, "me was railed by bot2", "me", 100);
        for n in 0..3 {
            assert_eq!(obs.heatmap().danger(n), 0.0, "node {n} untouched");
        }
    }

    #[test]
    fn obituary_ignores_stale_player() {
        let cs = enemy_skin_configstrings(2, "Foe");
        let view = view_with_enemy_at(Vec3::new(200.0, 0.0, 0.0));
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        obs.sample_presence(&view, &cs, 0.1, 100);
        // Positive control: `on_print` has four early-returns and the assertion
        // below checks one ZERO, so it passes for ANY of them — including name
        // resolution silently breaking again, the exact silent tautology T18
        // caught in this very fixture. Pin the cause: the fixture must resolve
        // "Foe" into the node cache `on_print` consults, or the zero below proves
        // nothing about staleness. (Asserting a positive outcome over a zero one
        // is the rule `pitfalls.md` records — this test obeys it now.)
        assert!(
            obs.player_nodes.contains_key("Foe"),
            "fixture must resolve 'Foe' or the staleness assertion proves nothing"
        );
        // A death reported long after we last saw Foe → too stale to trust.
        obs.on_print(
            PRINT_MEDIUM,
            "Foe was railed by bot2",
            "me",
            100 + PLAYER_NODE_TTL + 1,
        );
        assert_eq!(
            obs.heatmap().danger(2),
            0.0,
            "stale player's death not attributed"
        );
    }

    #[test]
    fn popularity_cools_after_presence_stops() {
        let cs = enemy_skin_configstrings(2, "Foe");
        let view = view_with_enemy_at(Vec3::new(200.0, 0.0, 0.0));
        let mut obs = HeatmapObserver::new(tiny_graph(), "me");
        // Heat node 2.
        for _ in 0..200 {
            obs.sample_presence(&view, &cs, 0.1, 1);
            obs.tick(0.1);
        }
        let hot = obs.heatmap().popularity(2);
        assert!(hot > 0.5, "node 2 heated, got {hot}");
        // Stop seeing the enemy; let decay cool it.
        let empty = Worldview::from_frame(&Frame::default(), &ConfigStrings::default(), 0);
        for _ in 0..5000 {
            obs.sample_presence(&empty, &ConfigStrings::default(), 0.1, 1);
            obs.tick(0.1);
        }
        assert!(
            obs.heatmap().popularity(2) < hot * 0.5,
            "popularity cooled after presence stopped"
        );
    }

    // ---- test helpers ----

    /// The server's `CS_PLAYERSKINS` slot shape: `name\skin`, no leading backslash
    /// (`va("%s\\%s", netname, s)`, `vendor/yquake2/src/game/player/client.c:1870-1871`).
    /// `player_name` takes everything before the first backslash, so this yields `name`.
    fn enemy_skin_configstrings(entity_number: i32, name: &str) -> ConfigStrings {
        let mut cs = ConfigStrings::default();
        let idx = crate::perception::CS_PLAYERSKINS + (entity_number - 1) as usize;
        cs.set(idx, format!("{name}\\male/grunt"));
        cs
    }

    /// A worldview whose only entity is an enemy player (modelindex 255) at `pos`
    /// with entity_number 2.
    fn view_with_enemy_at(pos: Vec3) -> Worldview {
        let mut frame = Frame::default();
        let mut ps = PlayerState::default();
        // Self at the origin so we're not co-located with the enemy.
        ps.pmove.origin = [0, 0, 0];
        frame.playerstate = ps;
        let enemy = EntityState {
            number: 2,
            origin: [pos.x, pos.y, pos.z],
            modelindex: 255,
            ..Default::default()
        };
        frame.entities.push(enemy);
        let cs = ConfigStrings::default();
        let mut view = Worldview::from_frame(&frame, &cs, 0);
        // from_frame classifies modelindex 255 as EnemyPlayer already; ensure it.
        for e in view.entities_mut() {
            if e.entity_number == 2 {
                e.class = EntityClass::EnemyPlayer;
            }
        }
        view
    }
}
