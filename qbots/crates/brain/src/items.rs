//! Item rating and goal selection.
//!
//! Ports Eraser's `dist_divide` item weighting (`RoamFindBestItem`,
//! `bot_items.c:100-326`; see `distilled/eraser.md` §8). Eraser scores each
//! pickup as `value / dist_divide`; lower `dist_divide` = more eager to grab it.
//! We expose the per-class value directly and a goal picker.
//!
//! Eraser's `dist_divide` defaults to `1`, but real powerups warrant explicit
//! higher values (one of this plan's "fix Eraser's gaps" items): Quad/Invuln are
//! game-changing, mega-health is a big swing, etc. The `quad_freak` personality
//! doubles the Quad rating.

use crate::brains::core::MapItem;
use crate::perception::{classify_item_classname, health_wanted, EntityClass, Worldview};
use crate::skill::BotSkill;
use crate::weapons::Weapon;
use glam::Vec3;

/// Build the static item table (Plan 30) from the map's BSP entity lump: every `item_*`/
/// `weapon_*`/`ammo_*` spawn entity, classified to an [`EntityClass`] and resolved to its nearest
/// nav-graph node (for A*-distance scoring). Built once per map, shared read-only via
/// [`BrainMap::items`](crate::brains::core::BrainMap::items). Entities without a parseable origin
/// or a non-item classname are skipped.
pub fn build_map_items(bsp: &world::Bsp, graph: &world::NavGraph) -> Vec<MapItem> {
    bsp.entities
        .iter()
        .filter_map(|e| {
            let class = classify_item_classname(&e.classname)?;
            let origin = e.origin()?;
            Some(MapItem {
                class,
                weapon: Weapon::from_classname(&e.classname),
                origin: Vec3::from(origin),
                nav_node: graph.nearest(&origin),
            })
        })
        .collect()
}

/// Q2 item respawn delay (seconds) by class — how long a pad stays empty after pickup before
/// the item returns (`vendor/yquake2/src/game/g_items.c`: most items `SetRespawn(…, 30)`; armor
/// 20 s; powerups 60 s+). Used by [`ItemMemory`] to stop bots running to a pad they just saw empty.
fn respawn_time(class: EntityClass) -> f32 {
    match class {
        EntityClass::ItemArmor => 20.0,
        EntityClass::ItemPowerup => 60.0,
        // weapons / ammo / health
        _ => 30.0,
    }
}

/// Distance within which we trust the PVS to tell us an item is present/absent: if the bot is
/// this close to a known item spawn and the server is NOT transmitting the item entity, the pad
/// is genuinely empty (PVS would carry a nearby item), so it was taken. Beyond this the absence
/// is uninformative (PVS-culled ≠ taken), so we leave the item "assumed present".
const ITEM_TRUST_RANGE: f32 = 500.0;
/// An item entity within this distance of a known spawn origin counts as "that pad is stocked".
const ITEM_PAD_RADIUS: f32 = 48.0;
/// How far BELOW its BSP origin a live item may sit: `droptofloor` traces the item up to 128 u
/// straight down and moves it to the floor (`vendor/yquake2/src/game/g_items.c` `droptofloor`,
/// `dest = origin + (0,0,-128)`), plus slack for the trace's box. Found by Plan 74 B2: a 3D
/// 48 u match never saw pads authored above the floor as stocked, so they always read "taken".
const ITEM_PAD_DROP: f32 = 136.0;

/// Is a live item at `live` the item of the pad whose BSP origin is `pad`? Horizontally within
/// [`ITEM_PAD_RADIUS`], and at most [`ITEM_PAD_DROP`] below (a few units above) the BSP origin.
fn on_pad(live: Vec3, pad: Vec3) -> bool {
    let dz = live.z - pad.z;
    (live - pad).truncate().length() < ITEM_PAD_RADIUS && (-ITEM_PAD_DROP..=8.0).contains(&dz)
}

/// True for a pickup class the bot would seek (excludes players/projectiles/unknown).
fn is_pickup(class: EntityClass) -> bool {
    matches!(
        class,
        EntityClass::ItemHealth
            | EntityClass::ItemArmor
            | EntityClass::ItemWeapon
            | EntityClass::ItemPowerup
    )
}

/// Per-bot memory of which map items are currently taken (Plan 30 T2). PVS-honest: it only
/// records what **this bot** has itself observed (a spawn pad seen empty within trusted range),
/// decaying back to "assume present" after the class respawn timer — never shared omniscience.
///
/// Keyed by index into the [`BrainMap::items`](crate::brains::core::BrainMap::items) table.
#[derive(Debug, Clone)]
pub struct ItemMemory {
    /// item-index → wall-clock seconds when we last saw its pad empty.
    taken: std::collections::HashMap<usize, f32>,
    /// Within this distance a missing pad entity counts as "taken" ([`ITEM_TRUST_RANGE`] unless
    /// built with [`ItemMemory::with_trust_range`]).
    trust_range: f32,
}

impl Default for ItemMemory {
    fn default() -> Self {
        Self::with_trust_range(ITEM_TRUST_RANGE)
    }
}

impl ItemMemory {
    pub fn new() -> Self {
        Self::default()
    }

    /// A memory that trusts PVS absence only within `range` (Plan 74 B2: PVS does not carry a
    /// pad behind a wall even 400 u away, so a 500 u range marks live pads "taken").
    pub fn with_trust_range(range: f32) -> Self {
        Self {
            taken: std::collections::HashMap::new(),
            trust_range: range,
        }
    }

    /// Update the memory from this frame: for every known item within [`ITEM_TRUST_RANGE`], mark
    /// it taken (or refresh the timer) if no matching item entity is on the pad, or clear the mark
    /// if we can see it's stocked. Items out of trust range are left untouched. `now` is the bot's
    /// monotonic clock (seconds).
    pub fn observe(&mut self, items: &[MapItem], view: &Worldview, now: f32) {
        let bot = view.self_state().origin;
        for (i, item) in items.iter().enumerate() {
            if !is_pickup(item.class) {
                continue;
            }
            if (bot - item.origin).length() > self.trust_range {
                continue; // too far to trust the PVS absence
            }
            let stocked = view
                .entities()
                .any(|e| is_pickup(e.class) && on_pad(e.origin, item.origin));
            if stocked {
                self.taken.remove(&i); // seen present → forget any stale "taken" mark
            } else {
                // Pad empty within trust range. Mark it taken; if it was already marked and the
                // respawn timer has *elapsed* yet the pad is STILL empty, re-arm the timer (someone
                // grabbed it again the instant it returned) so we don't route to an empty pad.
                let refresh = self
                    .taken
                    .get(&i)
                    .is_none_or(|&t| now - t > respawn_time(item.class));
                if refresh {
                    self.taken.insert(i, now);
                }
            }
        }
    }

    /// Is map item `i` (of `class`) likely available now? `true` if never seen taken, or the
    /// respawn timer has elapsed since we last saw it empty.
    pub fn available(&self, i: usize, class: EntityClass, now: f32) -> bool {
        self.taken
            .get(&i)
            .is_none_or(|&t| now - t > respawn_time(class))
    }
}

/// Base desirability of an item class (higher = more worth detouring for).
/// Loosely Eraser's `1 / dist_divide`: Quad/Invuln dominate, then mega/armor,
/// then weapons, then plain health.
fn base_value(class: EntityClass) -> f32 {
    match class {
        // Powerups (Eraser left these at default 1; we value them explicitly).
        EntityClass::ItemPowerup => 5.0,
        EntityClass::ItemArmor => 4.0,
        EntityClass::ItemWeapon => 3.0,
        EntityClass::ItemHealth => 2.0,
        _ => 0.0,
    }
}

/// Effective item value, applying personality (`quad_freak` over-weights powerups).
pub fn item_value(class: EntityClass, skill: &BotSkill) -> f32 {
    let v = base_value(class);
    if skill.quad_freak && class == EntityClass::ItemPowerup {
        v * 2.0
    } else {
        v
    }
}

/// The best item to navigate toward: highest `value / distance`, considering the
/// bot's health need (a low-health bot weights health/armor up). Returns the
/// item's origin and class, or `None` if no item is visible.
pub fn best_item_goal(view: &Worldview, skill: &BotSkill) -> Option<(Vec3, EntityClass)> {
    let origin = view.self_state().origin;
    let low_health = view.is_low_health();
    let wants_health = health_wanted(view.self_state().health);
    view.items()
        // N6 (Plan 75 T3): the server refuses a health pickup at full health
        // (`vendor/yquake2/src/game/g_items.c:842-848`), so a full-health bot routed to a pad
        // stands on it. **Filter — do not re-weight**: zeroing `val` would still win `max_by`
        // when every candidate is zero, so a health-pad-only scene would return
        // `Some((_, ItemHealth))` and its test would pass while the bug shipped.
        //
        // Armor is deliberately NOT guarded: `Pickup_Armor` has no max check at all
        // (`g_items.c:908+`) — it always takes the item and salvages the worse one.
        .filter(|e| e.class != EntityClass::ItemHealth || wants_health)
        .map(|e| {
            let dist = (e.origin - origin).length().max(1.0);
            let mut val = item_value(e.class, skill);
            // A hurt bot prioritizes health/armor.
            if low_health && matches!(e.class, EntityClass::ItemHealth | EntityClass::ItemArmor) {
                val *= 2.0;
            }
            (val / dist, e.origin, e.class)
        })
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, origin, class)| (origin, class))
}

/// **`main`-brain-only** loadout/health-aware item picker (Plan 45). Extends
/// [`best_item_goal`] with two strategic biases so the bot *builds up* instead of
/// grabbing whatever is nearest:
/// - **Weapon hunger** when we hold only the spawn Blaster (×4) or a bare
///   Machinegun/Chaingun (×2) — a real weapon is the single biggest survivability
///   upgrade against a precise opponent.
/// - **Health/armor hunger** that ramps as our health/armor drops.
///
/// It also **filters out** `ItemHealth` when `health_wanted(health)` is false — the server
/// refuses that pickup (Plan 75 T3). That is the one behaviour here driven by the vendor rather
/// than by the Eraser-derived value model.
///
/// `health` and `armor` are **parameters, not read from `view`**, and the refusal filter uses the
/// argument: `health_mult` does too, so an override at a call site moves both together instead of
/// letting the picker rate by one health and filter by another.
///
/// [`best_item_goal`] is the neutral baseline, shared by the `q3` **and** `xon` brains (its doc
/// here once implied `q3` only). Plan 75 T3's refusal filter lands in *both* pickers, so it
/// reaches `main`, `q3` and `xon` — not `main` alone. Returns the best item's origin + class, or
/// `None`.
pub fn best_item_goal_weighted(
    view: &Worldview,
    skill: &BotSkill,
    held_weapon: Option<Weapon>,
    health: i32,
    armor: i32,
) -> Option<(Vec3, EntityClass)> {
    let origin = view.self_state().origin;

    // A real weapon is worth detouring for when we're stuck on the spawn loadout.
    let weapon_mult = match held_weapon {
        None | Some(Weapon::Blaster) => 4.0,
        Some(Weapon::Machinegun) | Some(Weapon::Chaingun) => 2.0,
        _ => 1.0,
    };
    // Health / armor hunger ramps as we drop below full.
    let health_mult = if health < 50 {
        3.0
    } else if health < 80 {
        1.6
    } else {
        1.0
    };
    let armor_mult = if armor < 30 {
        2.5
    } else if armor < 80 {
        1.4
    } else {
        1.0
    };

    view.items()
        // N6 (Plan 75 T3), same filter as `best_item_goal` — and note it reads the **`health`
        // parameter**, not `view.self_state().health`. This function derives `health_mult` from
        // the parameter, so reading the view here too would give it two sources of truth for the
        // same quantity; they agree at every current call site (`main.rs:160`, `:351`, `:480`) but
        // the signature exists to allow an override, and a silent disagreement is the kind of bug
        // that survives review. Armor is not guarded — see `best_item_goal`.
        .filter(|e| e.class != EntityClass::ItemHealth || health_wanted(health))
        .map(|e| {
            let dist = (e.origin - origin).length().max(1.0);
            let mut val = item_value(e.class, skill);
            match e.class {
                EntityClass::ItemWeapon => val *= weapon_mult,
                EntityClass::ItemHealth => val *= health_mult,
                EntityClass::ItemArmor => val *= armor_mult,
                _ => {}
            }
            (val / dist, e.origin, e.class)
        })
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, origin, class)| (origin, class))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powerup_outranks_health() {
        let skill = BotSkill::default();
        assert!(
            item_value(EntityClass::ItemPowerup, &skill)
                > item_value(EntityClass::ItemHealth, &skill)
        );
        assert!(
            item_value(EntityClass::ItemArmor, &skill)
                > item_value(EntityClass::ItemWeapon, &skill)
        );
    }

    #[test]
    fn quad_freak_doubles_powerup() {
        let mut skill = BotSkill::default();
        let base = item_value(EntityClass::ItemPowerup, &skill);
        skill.quad_freak = true;
        assert!((item_value(EntityClass::ItemPowerup, &skill) - base * 2.0).abs() < 0.001);
        // Non-powerups unaffected.
        assert!(
            (item_value(EntityClass::ItemHealth, &skill)
                - item_value(EntityClass::ItemHealth, &BotSkill::default()))
            .abs()
                < 0.001
        );
    }

    #[test]
    fn unknown_item_is_worthless() {
        let skill = BotSkill::default();
        assert_eq!(item_value(EntityClass::Unknown, &skill), 0.0);
    }

    #[test]
    fn weighted_goal_none_when_no_items() {
        use client::parse::ConfigStrings;
        use q2proto::Frame;
        let view = Worldview::from_frame(&Frame::default(), &ConfigStrings::default(), 0);
        let skill = BotSkill::default();
        assert!(
            best_item_goal_weighted(&view, &skill, Some(Weapon::Blaster), 100, 100).is_none(),
            "no items in view → no goal"
        );
    }

    // ── N6: do not walk to health the server will refuse (Plan 75 T3) ───────────────────────
    //
    // `Pickup_Health` refuses at `health >= max_health` unless the item sets `HEALTH_IGNORE_MAX`
    // (`vendor/yquake2/src/game/g_items.c:842-848`), so a full-health bot routed to a pad stands
    // on it. Both value pickers must FILTER `ItemHealth` out, not re-weight it: zeroing `val`
    // still wins `max_by` when every candidate is zero, which is precisely what
    // `health_pack_only_at_full_health_is_not_a_goal` catches.
    //
    // Every positive case uses a **health-only** fixture on purpose. The plan asked for "health 60
    // → the health pack" against a scene that also held an armor shard; that test cannot pass —
    // `items.rs`'s low-health ×2 applies to `ItemHealth | ItemArmor` *equally* over base values
    // Armor 4.0 vs Health 2.0, so armor wins at every health value.
    // `armor_outranks_health_at_every_health_value` pins that pre-existing ranking, so nobody
    // "repairs" the impossible test by tuning distances until it goes green.

    #[test]
    fn health_pack_only_at_full_health_is_not_a_goal() {
        let skill = BotSkill::default();
        let items = [([100.0, 0.0, 0.0], HEALTH_MODEL)];

        let view = view_at_health(100, 100, [0.0, 0.0, 0.0], &items);
        assert_eq!(
            best_item_goal(&view, &skill).map(|(_, c)| c),
            None,
            "full health: the server refuses the pickup (g_items.c:842-848)"
        );
        assert_eq!(
            best_item_goal_weighted(&view, &skill, Some(Weapon::Blaster), 100, 100).map(|(_, c)| c),
            None,
            "full health: same refusal, weighted picker"
        );
    }

    #[test]
    fn hurt_bot_still_targets_a_health_pack() {
        let skill = BotSkill::default();
        let items = [([100.0, 0.0, 0.0], HEALTH_MODEL)];

        // 60 is below `DEFAULT_MAX_HEALTH` and above `is_low_health`'s 25, so this isolates the
        // refusal guard from the value multiplier. Without it, a blanket `ItemHealth` skip would
        // pass every negative assertion above and fail nothing.
        let view = view_at_health(60, 100, [0.0, 0.0, 0.0], &items);
        assert_eq!(
            best_item_goal(&view, &skill).map(|(_, c)| c),
            Some(EntityClass::ItemHealth),
            "a guard, not a blanket filter"
        );
        assert_eq!(
            best_item_goal_weighted(&view, &skill, Some(Weapon::Blaster), 60, 100).map(|(_, c)| c),
            Some(EntityClass::ItemHealth),
            "a guard, not a blanket filter (weighted)"
        );
    }

    #[test]
    fn armor_is_never_refused_at_full_health() {
        let skill = BotSkill::default();
        let items = [([100.0, 0.0, 0.0], ARMOR_MODEL)];

        // `Pickup_Armor` has no max check at all (`g_items.c:908+`) — it always takes the item,
        // upgrading or replacing and salvaging the worse one. This pins that against someone
        // copying jev's `FULL_ARMOR` pad policy (`brains/jev/pads.rs`) into the picker as though
        // it were a server rule.
        let view = view_at_health(100, 100, [0.0, 0.0, 0.0], &items);
        assert_eq!(
            best_item_goal(&view, &skill).map(|(_, c)| c),
            Some(EntityClass::ItemArmor),
            "armor at full health is still a valid goal"
        );
        assert_eq!(
            best_item_goal_weighted(&view, &skill, Some(Weapon::Blaster), 100, 100).map(|(_, c)| c),
            Some(EntityClass::ItemArmor),
            "armor at full health is still a valid goal (weighted)"
        );
    }

    /// Pins the pre-existing value ranking that made the plan's "health 60 → the health pack" test
    /// impossible: equidistant armor (base 4.0) outranks health (base 2.0) at EVERY health value,
    /// because the low-health ×2 bump applies to both classes equally.
    #[test]
    fn armor_outranks_health_at_every_health_value() {
        let skill = BotSkill::default();
        let items = [
            ([100.0, 0.0, 0.0], HEALTH_MODEL),
            ([100.0, 0.0, 0.0], ARMOR_MODEL),
        ];

        for health in [100i16, 60, 30, 10] {
            let view = view_at_health(health, 100, [0.0, 0.0, 0.0], &items);
            assert_eq!(
                best_item_goal(&view, &skill).map(|(_, c)| c),
                Some(EntityClass::ItemArmor),
                "health {health}: equidistant armor still outranks the pack (4.0 > 2.0)"
            );
        }
    }

    // ── ItemMemory (Plan 30 T2) ────────────────────────────────────────────────────────────
    use client::parse::ConfigStrings;
    use q2proto::{EntityState, Frame};

    use client::CS_MODELS;

    // Model strings that `classify_model` (`perception.rs:706-720`) resolves to the class we mean:
    // `items/healing/` and `items/mega_h` → `ItemHealth`, `armor` → `ItemArmor`. These are the
    // vendor's real paths (`game/g_items.c:2615`, `:2685`).
    const HEALTH_MODEL: &str = "models/items/healing/medium/tris.md2";
    const ARMOR_MODEL: &str = "models/items/armor/body/tris.md2";

    /// Worldview with the bot at `self_origin` and the given item entities (each a `(origin,
    /// model_string)`; the model string is classified by the perception layer — use one containing
    /// "health" for an `ItemHealth`). Health is 0, i.e. `Frame::default()`'s, which is all the
    /// `ItemMemory` tests below need; the picker tests use [`view_at_health`].
    fn view_with(self_origin: [f32; 3], items: &[([f32; 3], &str)]) -> Worldview {
        view_at_health(0, 0, self_origin, items)
    }

    /// Like [`view_with`] but with an explicit health, for the N6 refusal tests (Plan 75 T3).
    /// `health` is written to `playerstate.stats[STAT_HEALTH]` (`perception.rs:32` = 1) and
    /// `armor` to `stats[STAT_ARMOR]` (= 5), the way `brains/jev/pads.rs`'s own fixture does
    /// (`stats[1]`, `stats[5]`). `i16` so no truncating cast is needed — the wire carries i16.
    fn view_at_health(
        health: i16,
        armor: i16,
        self_origin: [f32; 3],
        items: &[([f32; 3], &str)],
    ) -> Worldview {
        let mut cs = ConfigStrings::default();
        let mut frame = Frame::default();
        frame.playerstate.stats[1] = health;
        frame.playerstate.stats[5] = armor;
        frame.playerstate.pmove.origin = [
            (self_origin[0] * 8.0) as i16,
            (self_origin[1] * 8.0) as i16,
            (self_origin[2] * 8.0) as i16,
        ];
        for (i, (origin, model)) in items.iter().enumerate() {
            let modelindex = 40 + i;
            cs.set(CS_MODELS + modelindex, *model);
            frame.entities.push(EntityState {
                number: 60 + i as i32,
                modelindex: modelindex as i32,
                origin: *origin,
                ..Default::default()
            });
        }
        Worldview::from_frame(&frame, &cs, 0)
    }

    fn health_item(origin: [f32; 3]) -> MapItem {
        MapItem {
            class: EntityClass::ItemHealth,
            weapon: None,
            origin: Vec3::from(origin),
            nav_node: None,
        }
    }

    #[test]
    fn empty_pad_in_range_is_taken_then_respawns() {
        let mut mem = ItemMemory::new();
        let items = [health_item([100.0, 0.0, 0.0])];
        // Bot near the pad (within trust range), no item entity present → pad is taken.
        let view = view_with([120.0, 0.0, 0.0], &[]);
        mem.observe(&items, &view, 10.0);
        assert!(
            !mem.available(0, EntityClass::ItemHealth, 10.0),
            "just seen empty"
        );
        // Health respawns after 30 s.
        assert!(
            !mem.available(0, EntityClass::ItemHealth, 39.0),
            "still within 30 s"
        );
        assert!(
            mem.available(0, EntityClass::ItemHealth, 41.0),
            "respawned after 30 s"
        );
    }

    #[test]
    fn dropped_item_below_its_bsp_origin_still_stocks_the_pad() {
        // Authored 100 u above the floor: the live item sits 100 u lower (droptofloor).
        let items = [health_item([100.0, 0.0, 100.0])];
        let mut mem = ItemMemory::new();
        mem.observe(
            &items,
            &view_with(
                [120.0, 0.0, 0.0],
                &[([100.0, 0.0, 0.0], "models/items/healing/medium/tris.md2")],
            ),
            10.0,
        );
        assert!(
            mem.available(0, EntityClass::ItemHealth, 10.0),
            "stocked, not taken"
        );
        assert!(on_pad(
            Vec3::new(130.0, 0.0, 100.0),
            Vec3::new(100.0, 0.0, 100.0)
        ));
        assert!(
            !on_pad(Vec3::new(100.0, 0.0, 300.0), Vec3::new(100.0, 0.0, 100.0)),
            "an item ABOVE its pad is another item"
        );
        assert!(!on_pad(
            Vec3::new(200.0, 0.0, 100.0),
            Vec3::new(100.0, 0.0, 100.0)
        ));
    }

    #[test]
    fn far_pad_absence_is_uninformative() {
        let mut mem = ItemMemory::new();
        let items = [health_item([5000.0, 0.0, 0.0])]; // way beyond ITEM_TRUST_RANGE
        let view = view_with([0.0, 0.0, 0.0], &[]);
        mem.observe(&items, &view, 10.0);
        assert!(
            mem.available(0, EntityClass::ItemHealth, 10.0),
            "far pad's absence is PVS-culling, not taken → assume present"
        );
    }

    #[test]
    fn stocked_pad_clears_a_stale_taken_mark() {
        let mut mem = ItemMemory::new();
        let items = [health_item([100.0, 0.0, 0.0])];
        // First: seen empty → taken.
        mem.observe(&items, &view_with([120.0, 0.0, 0.0], &[]), 10.0);
        assert!(!mem.available(0, EntityClass::ItemHealth, 12.0));
        // Later: bot returns and the pad is stocked (a health entity sits on it) → cleared.
        let stocked = view_with(
            [120.0, 0.0, 0.0],
            &[([100.0, 0.0, 0.0], "models/items/health")],
        );
        mem.observe(&items, &stocked, 15.0);
        assert!(
            mem.available(0, EntityClass::ItemHealth, 15.0),
            "seen stocked → available again immediately"
        );
    }
}
