//! Behavior FSM — Roam → Hunt → Engage → Flee → Pickup.
//!
//! Drives navigation and combat based on current state. Transitions are
//! triggered by worldview conditions (low health, enemy in sight, item nearby).
//!
//! **Single source of truth for aim/move**: `BehaviorIntent.combat_decision` is always
//! `None`; the caller (`bot_task`) derives aim exclusively from `CombatDriver::evaluate`.
//! The FSM only sets `nav_goal` (where to walk) and `should_pickup`. (Plan 12 T6)

use crate::items::{nearest_wanted_item, ItemAvoid};
use crate::nav::NavGoal;
use crate::perception::{EntityClass, Worldview};
use glam::Vec3;
use world::CollisionModel;

/// Behavior states for the bot.
#[derive(Debug, Clone, PartialEq)]
pub enum BehaviorState {
    /// Seeking random roam nodes or high-value items.
    Roam,
    /// Moving toward last-known enemy position.
    Hunt { last_enemy_pos: Option<Vec3> },
    /// Enemy in sight — engage with combat.
    Engage { target_entity: i32 },
    /// Low health/armor — flee to find health.
    Flee,
    /// Near an item — pick it up.
    Pickup { item_entity: i32 },
}

/// Navigation intent from the FSM. Combat aim/fire is always derived from
/// `CombatDriver::evaluate` in `bot_task` — not from the FSM (Plan 12 T6).
#[derive(Debug, Clone)]
pub struct BehaviorIntent {
    pub nav_goal: Option<NavGoal>,
    pub should_pickup: Option<i32>,
}

impl BehaviorState {
    /// Tick the FSM based on current worldview. Returns movement intent. `los` is
    /// the collision model for the Roam→Engage "enemy in sight" gate (Plan 11): when
    /// `None` it degrades to FOV-only sighting.
    ///
    /// `avoid` is the bot's item-avoid list (Plan 76 T3): every item rule here — the pickup
    /// transition, `roam`, `flee` — sees only items the bot could actually use.
    pub fn tick(
        &mut self,
        view: &Worldview,
        los: Option<&CollisionModel>,
        avoid: &ItemAvoid,
    ) -> BehaviorIntent {
        // Check transitions first
        self.transition(view, los, avoid);

        // Execute current state - extract values to avoid borrow issues
        match self {
            Self::Roam => self.roam(view, avoid),
            Self::Hunt { last_enemy_pos } => {
                let pos = *last_enemy_pos;
                self.hunt(view, pos, avoid)
            }
            Self::Engage { target_entity } => {
                let entity = *target_entity;
                self.engage(view, entity)
            }
            Self::Flee => self.flee(view, avoid),
            Self::Pickup { item_entity } => {
                let entity = *item_entity;
                self.pickup(entity)
            }
        }
    }

    fn transition(&mut self, view: &Worldview, los: Option<&CollisionModel>, avoid: &ItemAvoid) {
        // Low health → Flee (highest priority)
        if view.is_low_health_with_threshold(30) {
            *self = Self::Flee;
            return;
        }

        // Item nearby → Pickup. This rule outranks "enemy in sight" below, so it must only
        // fire for an item the bot can actually take (Plan 76 T3). Unfiltered — as it was
        // until map items became visible with Plan 75 T1 — a full-health bot beside a health
        // pack, or a maxed bot beside armor, sat in `Pickup` every tick: 10 s at a spawn in
        // the first live match, with the hunt it had been on thrown away.
        if let Some(item) = nearest_wanted_item(view, EntityClass::ItemHealth, avoid)
            .or_else(|| nearest_wanted_item(view, EntityClass::ItemArmor, avoid))
        {
            let dist = (item.origin - view.self_state().origin).length();
            if dist < 64.0 {
                tracing::info!(
                    item_entity = item.entity_number,
                    distance = "{:.1}",
                    dist,
                    "picking up item"
                );
                *self = Self::Pickup {
                    item_entity: item.entity_number,
                };
                return;
            }
        }

        // Enemy in sight → Engage. Trace-gated when geometry is available (Plan 11)
        // so a bot doesn't flip to Engage on an enemy behind a wall.
        let nearest = match los {
            Some(cm) => view.nearest_visible_enemy(cm, 90.0),
            None => view.nearest_enemy(90.0),
        };
        tracing::debug!(
            "FSM transition check: state={:?}, nearest_enemy={:?}, enemy_count={}",
            self,
            nearest.as_ref().map(|e| e.entity_number),
            view.enemies().count()
        );

        if let Some(enemy) = nearest {
            let distance = (enemy.origin - view.self_state().origin).length();
            tracing::info!(
                target = enemy.entity_number,
                distance = "{:.1}",
                distance,
                "seeing enemy"
            );
            tracing::debug!(
                "FSM transition: {:?} → Engage (target={}, distance={:.1})",
                self,
                enemy.entity_number,
                distance
            );
            *self = Self::Engage {
                target_entity: enemy.entity_number,
            };
            return;
        }

        // State-specific transitions when no enemy is visible
        match self {
            Self::Hunt { last_enemy_pos } => {
                if last_enemy_pos.is_none() {
                    *self = Self::Roam;
                }
            }
            Self::Engage { target_entity } => {
                // Enemy left FOV — remember last-known position and Hunt.
                let last_pos = view
                    .entities()
                    .find(|e| e.entity_number == *target_entity)
                    .map(|e| e.origin);
                *self = Self::Hunt {
                    last_enemy_pos: last_pos,
                };
            }
            Self::Flee | Self::Pickup { .. } => {}
            Self::Roam => {}
        }
    }

    fn roam(&self, view: &Worldview, avoid: &ItemAvoid) -> BehaviorIntent {
        // Seek the nearest health (while the server would accept it — N6, Plan 75 T3:
        // `vendor/yquake2/src/game/g_items.c` refuses a health pickup at full health) or armor
        // the bot can use. `nearest_wanted_item` carries both the health guard and the avoid
        // list (Plan 76 T3), and returns early at full health without scanning.
        let goal = nearest_wanted_item(view, EntityClass::ItemHealth, avoid)
            .or_else(|| nearest_wanted_item(view, EntityClass::ItemArmor, avoid))
            .map(|item| NavGoal::Position(item.origin));

        BehaviorIntent {
            nav_goal: goal,
            should_pickup: None,
        }
    }

    fn hunt(
        &self,
        view: &Worldview,
        last_enemy_pos: Option<Vec3>,
        avoid: &ItemAvoid,
    ) -> BehaviorIntent {
        if let Some(pos) = last_enemy_pos {
            BehaviorIntent {
                nav_goal: Some(NavGoal::Position(pos)),
                should_pickup: None,
            }
        } else {
            // No last known, roam
            self.roam(view, avoid)
        }
    }

    fn engage(&self, view: &Worldview, target_entity: i32) -> BehaviorIntent {
        let target = view.entities().find(|e| e.entity_number == target_entity);
        // Aim/fire is derived from CombatDriver::evaluate in bot_task, not here.
        BehaviorIntent {
            nav_goal: target.map(|t| NavGoal::Entity(t.origin)),
            should_pickup: None,
        }
    }

    fn flee(&self, view: &Worldview, avoid: &ItemAvoid) -> BehaviorIntent {
        // Seek health — but only while the server would still accept one (N6, same guard as
        // `roam`, now inside `nearest_wanted_item`) and only a pack the bot is not avoiding.
        //
        // `Flee` is *entered* at `health < 30` (`transition`'s top check), so this looks like it
        // can never observe full health. It can: the state-specific match at the end of
        // `transition` is `Self::Flee | Self::Pickup { .. } => {}` — **`Flee` has no exit rule of
        // its own**, leaving only via the three priority checks (low health, item within 64u,
        // enemy in sight). A bot that enters `Flee` at 20, heals on the way and sees no enemy
        // stays in `Flee` at any health. The missing `Flee => Roam` exit is the real defect
        // (Plan 75 follow-up T3-a). Returning `None` here is still the right mitigation:
        // `brains/main.rs`'s goal chain falls through to the item picker, which will not offer
        // a health pad either.
        let goal = nearest_wanted_item(view, EntityClass::ItemHealth, avoid)
            .map(|item| NavGoal::Position(item.origin));

        BehaviorIntent {
            nav_goal: goal,
            should_pickup: None,
        }
    }

    fn pickup(&self, _item_entity: i32) -> BehaviorIntent {
        BehaviorIntent {
            nav_goal: None,
            should_pickup: Some(_item_entity),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use client::parse::ConfigStrings;
    use client::CS_MODELS;
    use q2proto::{EntityState, Frame};

    // Model strings `classify_model` (`perception.rs:738-752`) resolves as intended; the same two
    // literals `items.rs`'s picker tests use, and `perception.rs:838` already pins the armor one.
    const HEALTH_MODEL: &str = "models/items/healing/medium/tris.md2";
    const ARMOR_MODEL: &str = "models/items/armor/body/tris.md2";

    /// Worldview: the bot at the origin with `health`/`armor`, plus one item per
    /// `(origin, model_string)`. Keep items **over 64 u** away — `transition`'s "item nearby →
    /// Pickup" check fires first and would hijack the state before `roam`/`flee` run.
    fn view_at_health(health: i16, armor: i16, items: &[([f32; 3], &str)]) -> Worldview {
        let mut cs = ConfigStrings::default();
        let mut frame = Frame::default();
        // `stats[1]` = STAT_HEALTH, `stats[5]` = STAT_ARMOR (`perception.rs:32,36`), written the
        // way `brains/jev/pads.rs`'s fixture does. `i16` because the wire carries i16.
        frame.playerstate.stats[1] = health;
        frame.playerstate.stats[5] = armor;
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

    /// The position an intent walks to, or `None` when it has no nav goal.
    fn pos_of(intent: &BehaviorIntent) -> Option<Vec3> {
        match intent.nav_goal {
            Some(NavGoal::Position(p)) => Some(p),
            _ => None,
        }
    }

    #[test]
    fn fsm_starts_in_roam() {
        let fsm = BehaviorState::Roam;
        assert_eq!(fsm, BehaviorState::Roam);
    }

    /// Was a tautology — `assert_eq!(BehaviorState::Flee, BehaviorState::Flee)` under the comment
    /// *"This would need a mock worldview with low health / For now, just verify the state
    /// exists"* — and the plan's Verify step ran `cargo test -p brain health`, which matched it and
    /// printed it as evidence of N6 coverage. A silent false green: the filter matched 8 pre-existing
    /// tests, none of which tested the refusal guard. Real body now (Plan 75 T3).
    #[test]
    fn low_health_triggers_flee() {
        let hurt = view_at_health(20, 0, &[]);
        let mut fsm = BehaviorState::Roam;
        fsm.tick(&hurt, None, &ItemAvoid::new());
        assert_eq!(fsm, BehaviorState::Flee, "health 20 < 30 → Flee");

        let healthy = view_at_health(100, 100, &[]);
        let mut fsm = BehaviorState::Roam;
        fsm.tick(&healthy, None, &ItemAvoid::new());
        assert_eq!(
            fsm,
            BehaviorState::Roam,
            "health 100 with nothing nearby stays Roam"
        );
    }

    // ── N6: do not walk to health the server will refuse (Plan 75 T3) ───────────────────────
    //
    // `Pickup_Health` refuses at `health >= max_health` unless the item sets `HEALTH_IGNORE_MAX`
    // (`vendor/yquake2/src/game/g_items.c:842-848`), so a full-health bot sent to a pad stands on
    // it. The FSM guards with `.then(|| …).flatten()` rather than a filter because that is the only
    // *lazy* form: `nearest_item` is an O(n) scan and `tick` runs every frame for every bot,
    // pinned goal or not.

    /// The plan's own test, and the one place its spec works as written: `roam` is
    /// **lexicographic** — `nearest_item(ItemHealth)` first, then armor — with no value model, so
    /// "health 60 → the health pack" holds regardless of distance. Unlike `items.rs`'s pickers,
    /// where equidistant armor outranks health at *every* health value (base 4.0 vs 2.0, and the
    /// low-health ×2 applies to both classes equally).
    #[test]
    fn roam_targets_health_only_when_the_server_will_take_it() {
        // Health NEARER (200 u) than armor (500 u), so the full-health case landing on the farther
        // armor proves the guard skipped the class rather than falling through to "nearest of
        // anything".
        let items = [
            ([200.0, 0.0, 0.0], HEALTH_MODEL),
            ([500.0, 0.0, 0.0], ARMOR_MODEL),
        ];

        let hurt = view_at_health(60, 100, &items);
        let mut fsm = BehaviorState::Roam;
        assert_eq!(
            pos_of(&fsm.tick(&hurt, None, &ItemAvoid::new())),
            Some(Vec3::from([200.0, 0.0, 0.0])),
            "health 60: the server accepts a pack, so roam to it"
        );

        let full = view_at_health(100, 100, &items);
        let mut fsm = BehaviorState::Roam;
        assert_eq!(
            pos_of(&fsm.tick(&full, None, &ItemAvoid::new())),
            Some(Vec3::from([500.0, 0.0, 0.0])),
            "health 100: the server refuses a pack (g_items.c:842-848), so roam to the armor"
        );
    }

    /// `flee` is reachable at full health even though `Flee` is only *entered* below 30: the
    /// state-specific match at the end of `transition` is `Self::Flee | Self::Pickup { .. } => {}`,
    /// so **`Flee` has no exit rule of its own** and persists across ticks unless one of the three
    /// priority checks fires. A bot that flees at 20, heals on the way and sees no enemy stays in
    /// `Flee` at any health — and an unguarded `flee()` keeps walking it to refused pads. The
    /// missing `Flee => Roam` exit is the real defect; it is deferred so any behaviour shift stays
    /// attributable (Follow-up T3-a).
    #[test]
    fn flee_stops_pointing_at_health_once_the_server_refuses_it() {
        let items = [([300.0, 0.0, 0.0], HEALTH_MODEL)];

        let hurt = view_at_health(20, 0, &items);
        let mut fsm = BehaviorState::Flee;
        assert_eq!(
            pos_of(&fsm.tick(&hurt, None, &ItemAvoid::new())),
            Some(Vec3::from([300.0, 0.0, 0.0])),
            "health 20: still flee to the pack"
        );

        let full = view_at_health(100, 100, &items);
        let mut fsm = BehaviorState::Flee;
        assert_eq!(
            fsm.tick(&full, None, &ItemAvoid::new()).nav_goal,
            None,
            "health 100: no health goal — `main`'s chain falls through to the item picker"
        );
        // The state itself is still `Flee`: T3 mitigates the walk, it does not fix the leak.
        assert_eq!(fsm, BehaviorState::Flee);
    }

    /// Armor is never refused (`Pickup_Armor`, `g_items.c:908+`, has no max check), so both
    /// `roam` and the `flee` fallback keep offering it at full health. Pins this against someone
    /// copying jev's `FULL_ARMOR` pad policy in as though it were a server rule.
    #[test]
    fn armor_is_still_a_roam_goal_at_full_health() {
        let items = [([400.0, 0.0, 0.0], ARMOR_MODEL)];
        let view = view_at_health(100, 100, &items);

        let mut fsm = BehaviorState::Roam;
        assert_eq!(
            pos_of(&fsm.tick(&view, None, &ItemAvoid::new())),
            Some(Vec3::from([400.0, 0.0, 0.0])),
            "armor at full health is still a valid roam goal"
        );
        // Sanity: the fixture really did classify it as armor, not "unknown".
        assert!(view.nearest_item(EntityClass::ItemArmor).is_some());
        assert_eq!(view.self_state().health, 100);
    }

    // ── Plan 76 T3: the pickup rule outranks "enemy in sight", so it must be honest ──────────

    /// The first item `view_at_health` creates.
    const ITEM0: i32 = 60;

    #[test]
    fn a_full_health_bot_beside_a_health_pack_does_not_enter_pickup() {
        // The server refuses the pack (Plan 75 T3 guarded `roam`/`flee` and missed this rule).
        // 40 u away: inside the 64 u pickup radius.
        let full = view_at_health(100, 100, &[([40.0, 0.0, 0.0], HEALTH_MODEL)]);
        let mut fsm = BehaviorState::Hunt {
            last_enemy_pos: Some(Vec3::new(500.0, 0.0, 0.0)),
        };
        let intent = fsm.tick(&full, None, &ItemAvoid::new());
        assert!(
            matches!(fsm, BehaviorState::Hunt { .. }),
            "the hunt must survive walking past a pack it cannot take, got {fsm:?}"
        );
        assert_eq!(pos_of(&intent), Some(Vec3::new(500.0, 0.0, 0.0)));
    }

    #[test]
    fn a_hurt_bot_beside_a_health_pack_still_enters_pickup() {
        // The guard for the test above: the rule is filtered, not removed.
        let hurt = view_at_health(60, 100, &[([40.0, 0.0, 0.0], HEALTH_MODEL)]);
        let mut fsm = BehaviorState::Roam;
        fsm.tick(&hurt, None, &ItemAvoid::new());
        assert_eq!(fsm, BehaviorState::Pickup { item_entity: ITEM0 });
    }

    #[test]
    fn an_avoided_armor_does_not_trigger_pickup_or_draw_the_roam_goal() {
        // Maxed armor: the bot stood on the pad, it stayed, the avoid list has it. Neither the
        // pickup transition nor `roam` may send the bot back to it.
        let view = view_at_health(100, 100, &[([40.0, 0.0, 0.0], ARMOR_MODEL)]);
        let mut fsm = BehaviorState::Roam;
        fsm.tick(&view, None, &ItemAvoid::new());
        assert_eq!(
            fsm,
            BehaviorState::Pickup { item_entity: ITEM0 },
            "fixture guard: un-avoided, this armor does trigger pickup"
        );

        let mut avoid = ItemAvoid::new();
        avoid.avoid_for_test(ITEM0);
        let mut fsm = BehaviorState::Roam;
        let intent = fsm.tick(&view, None, &avoid);
        assert_eq!(fsm, BehaviorState::Roam);
        assert_eq!(
            intent.nav_goal, None,
            "roam offers no goal → the caller roams the map"
        );
    }
}
