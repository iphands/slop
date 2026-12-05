//! # brain::brains::q3 — the Quake 3-derived brain (`q3`; Plan 37)
//!
//! `Q3Brain` reproduces Quake 3 Arena's deathmatch decision loop (`ai_dmnet.c` node FSM +
//! `ai_dmq3.c` aggression/aim/fire) on top of qbots' existing `Navigator`/`world`/`steer`/
//! `recover`. It is a **sibling** to [`MainBrain`](super::main::MainBrain) (the Eraser bot), not
//! a fork: the `trait Brain` seam (Plan 23) lets a second decision philosophy run alongside.
//!
//! The distinctive Q3 ideas (vs `MainBrain`'s flat 5-state FSM):
//! - an **explicit node FSM** — `Seek_LTG`/`Seek_NBG`/`Battle_Fight`/`Battle_Chase`/
//!   `Battle_Retreat`/`Battle_NBG` — whose transitions are gated by the **aggression scalar**
//!   ([`crate::q3char::bot_aggression`]); `Battle_Retreat` (disengage when out-gunned) is new.
//! - the **Q3 aim/fire texture** ([`aim`]): per-weapon accuracy, a reaction-time sight gate, a
//!   fire-throttle duty cycle, radial ground-aim, and a self-preservation fire abort.
//! - **Q3 enemy selection**: alertness-scaled detection range + awareness FOV + LOS.
//!
//! Personality comes from [`Q3Character`] (Plan 36). Navigation is **injected** per tick (same
//! as `MainBrain`); the brain never owns the nav graph.

mod aim;
mod r#move;
pub mod policy;

pub use policy::{GoalPolicy, GoalQuery, NullPolicy, Posture, PostureQuery};

use std::sync::Arc;

use glam::Vec3;
use world::NavGraph;

use crate::brains::core::{Brain, BrainContext, BrainMap, BrainOutput};
use crate::move_ctrl::MovementIntent;
use crate::nav::NavGoal;
use crate::q3char::Q3Character;
use crate::recover::{Recovery, RecoveryAction};
use crate::skill::BotSkill;
use crate::steer::{move_from_world_dir, Steering};
use crate::traverse::{TraversalExecutor, TraversalFrame};
use crate::{items, weapons};

/// The Quake 3 deathmatch FSM nodes (`ai_dmnet.h`, DM-relevant subset; distilled §1). The
/// CTF/teamplay/mission nodes (`Seek_ActivateEntity`, `Stand`, `Observer`, …) are dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Q3Node {
    /// Roam toward a long-term item goal; no enemy. `AINode_Seek_LTG`.
    SeekLtg,
    /// Grab a transient nearby item, then return. `AINode_Seek_NBG`.
    SeekNbg,
    /// Fight the current enemy. `AINode_Battle_Fight`.
    BattleFight,
    /// Chase an enemy that broke line of sight. `AINode_Battle_Chase`.
    BattleChase,
    /// Back away from a fight we're losing (aggression `<` threshold). `AINode_Battle_Retreat`.
    BattleRetreat,
    /// Grab a transient item mid-fight, then return to the battle node. `AINode_Battle_NBG`.
    BattleNbg,
}

impl Q3Node {
    /// Short label for `Brain::status` / logging.
    fn label(self) -> &'static str {
        match self {
            Q3Node::SeekLtg => "seek-ltg",
            Q3Node::SeekNbg => "seek-nbg",
            Q3Node::BattleFight => "fight",
            Q3Node::BattleChase => "chase",
            Q3Node::BattleRetreat => "retreat",
            Q3Node::BattleNbg => "battle-nbg",
        }
    }
}

/// Max node switches per tick before we clamp + log (`MAX_NODESWITCHES`, distilled §1). A higher
/// count means the FSM is thrashing — a safety net, not normal operation.
const MAX_NODESWITCHES: u32 = 50;

/// Is `to_target` (a non-unit direction *from* the viewer) inside a horizontal FOV cone of total
/// angle `fov_deg` centered on the unit `forward`? `fov_deg >= 360` is always true (full
/// awareness). Used for both our awareness cone and the enemy's "is it looking at me?" check.
/// The fight distance idle weapon readiness prepares for (Plan 74 B4) — mid range, where every
/// strong weapon scores and splash weapons are safe.
const IDLE_SWITCH_RANGE: f32 = 512.0;

fn fov_cone(forward: Vec3, to_target: Vec3, fov_deg: f32) -> bool {
    if fov_deg >= 360.0 {
        return true;
    }
    let dir = Vec3::new(to_target.x, to_target.y, 0.0).normalize_or_zero();
    if dir == Vec3::ZERO {
        return true;
    }
    forward.dot(dir) > (fov_deg * 0.5).to_radians().cos()
}

/// The Quake 3-derived decision brain. Owns the node FSM + Q3 character + combat sub-state;
/// the `Navigator` is injected each [`tick`](Brain::tick).
///
/// `P` is the [`GoalPolicy`] (Plan 72): a wrapper's hook into the roam-fallback goal and the
/// engagement posture. It defaults to [`NullPolicy`], so `Q3Brain` in type position — and every
/// `Q3Brain::new(ch)` — is exactly the q3 brain as it was before the seam.
pub struct Q3Brain<P: GoalPolicy = NullPolicy> {
    /// The personality (Plan 36) — drives aggression bias, aim, alertness, dodge, firethrottle.
    ch: Q3Character,
    /// Current FSM node.
    node: Q3Node,
    /// Node to return to after a `BattleNbg`/`SeekNbg` item grab.
    return_node: Q3Node,

    // ── navigation / roam (mirrors MainBrain) ──────────────────────────────────────────
    roam_nodes: Vec<usize>,
    roam_idx: usize,
    nav_graph: Option<Arc<NavGraph>>,
    roam_as_position: bool,

    // ── steering / recovery (reused primitives) ────────────────────────────────────────
    steering: Steering,
    recovery: Recovery,
    /// The shared ladder/swim/ride executor (Plan 46). `q3` previously had NO traversal — a q3 bot
    /// could not swim, ride a lift/train, or climb a ladder in a live match. Now it delegates like
    /// every other brain (applied in `locomote`, the path-following stage).
    traverse: TraversalExecutor,
    /// Skill used only for the shared item-value model (`items::best_item_goal`).
    item_skill: BotSkill,
    /// Visible items not worth walking to right now (Plan 76 T3) — consulted by every
    /// `items::best_item_goal` call below.
    item_avoid: items::ItemAvoid,

    // ── combat sub-state (filled T2–T5) ────────────────────────────────────────────────
    /// The current enemy entity number, if engaged.
    enemy: Option<i32>,
    /// Last position we saw the enemy at (chase/retreat goal).
    last_enemy_pos: Option<Vec3>,
    /// Our health last tick — a drop this frame widens awareness FOV (Q3 §4).
    last_health: i32,
    /// Wall-clock seconds since connect (driven by `dt`); all timers are absolute seconds.
    time: f32,
    /// Deadline (seconds) to give up a chase (`chase_time`, 10 s).
    chase_deadline: f32,
    /// Last time (seconds) the enemy was visible — retreat gives up after 4 s unseen.
    enemy_seen_time: f32,
    /// Next time (seconds) to poll for a nearby-goal pickup (`check_time`, 0.5 s).
    next_nbg_check: f32,
    /// Deadline (seconds) for an in-progress NBG grab (`nbg_time`).
    nbg_deadline: f32,
    /// Seconds the current enemy has been continuously sighted (reaction-time gate). `None`
    /// until first sight.
    enemy_first_seen: Option<f32>,

    // ── fire-throttle duty cycle (T5) ──────────────────────────────────────────────────
    /// End time (seconds) of the current shoot/wait throttle window.
    throttle_until: f32,
    /// Whether the current throttle window permits firing.
    throttle_firing: bool,

    // ── dodge cooldowns (T5) ───────────────────────────────────────────────────────────
    /// Next time (seconds) a dodge-jump is allowed (1 s cooldown).
    next_jump_time: f32,
    /// Next time (seconds) a dodge-crouch is allowed (1 s cooldown).
    next_crouch_time: f32,

    // ── weapon (optimistic held-weapon tracking for `use` requests) ────────────────────
    held_weapon: weapons::Weapon,
    /// Which switches the server grants (Plan 74 B2) — learned, since the wire has no inventory.
    arsenal: weapons::Arsenal,
    /// No idle weapon switch before this time (Plan 74 B4).
    next_idle_switch: f32,
    /// Time (seconds) of the last weapon switch — gates a 0.1 s mid-change fire lockout.
    weapon_switch_time: f32,

    /// Enemy velocity memory for the Q3 aim direction-change penalty (T4).
    aim: aim::AimState,
    /// Circle-strafe direction + flip timer (T5).
    strafe: r#move::StrafeState,

    /// Deterministic per-bot jitter seed mixer (aim error / strafe-flip / dodge rolls).
    rng_state: u32,

    /// The high-level decision hook (Plan 72). [`NullPolicy`] for plain q3.
    policy: P,
}

impl Q3Brain<NullPolicy> {
    /// Construct a Q3 brain with the given character. Nav roam goals + the graph arrive later
    /// via [`set_map`](Brain::set_map). The steering turn-rate scales with the character's aim
    /// skill (a crisp aimer turns faster). Defined only on the [`NullPolicy`] instantiation —
    /// the `HashMap::new` pattern — so `Q3Brain::new(ch)` needs no type annotation.
    pub fn new(ch: Q3Character) -> Self {
        Self::new_with_policy(ch, NullPolicy)
    }
}

impl<P: GoalPolicy> Q3Brain<P> {
    /// Construct a Q3 brain whose roam-fallback goal and posture consult `policy` (Plan 72).
    pub fn new_with_policy(ch: Q3Character, policy: P) -> Self {
        let steering = Steering::new(1.0 + ch.aim_skill * 4.0);
        Self {
            ch,
            node: Q3Node::SeekLtg,
            return_node: Q3Node::SeekLtg,
            roam_nodes: Vec::new(),
            roam_idx: 0,
            nav_graph: None,
            roam_as_position: false,
            steering,
            recovery: Recovery::new(),
            traverse: TraversalExecutor::new(),
            item_skill: BotSkill::default(),
            item_avoid: items::ItemAvoid::new(),
            enemy: None,
            last_enemy_pos: None,
            last_health: 100,
            time: 0.0,
            chase_deadline: 0.0,
            enemy_seen_time: 0.0,
            next_nbg_check: 0.0,
            nbg_deadline: 0.0,
            enemy_first_seen: None,
            throttle_until: 0.0,
            throttle_firing: true,
            next_jump_time: 0.0,
            next_crouch_time: 0.0,
            held_weapon: weapons::Weapon::Blaster,
            arsenal: weapons::Arsenal::default(),
            next_idle_switch: 0.0,
            weapon_switch_time: f32::NEG_INFINITY,
            aim: aim::AimState::new(),
            strafe: r#move::StrafeState::new(),
            rng_state: 0x9e3779b9,
            policy,
        }
    }

    /// The policy, for the wrapper brain that owns this q3 core (Plan 72 `JevBrain`).
    pub fn policy_mut(&mut self) -> &mut P {
        &mut self.policy
    }

    /// Read access to the policy (Plan 72 `JevBrain` tests and status).
    pub fn policy(&self) -> &P {
        &self.policy
    }

    /// A cheap deterministic `[0,1)` roll (per-bot LCG) for the random Q3 cadences (strafe flip,
    /// dodge chance, fire-throttle window) — keeps behavior repeatable in tests.
    fn roll(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        (self.rng_state >> 8) as f32 / ((1u32 << 24) as f32)
    }

    /// Resolve the roam long-term-goal: the highest-value visible item, else the next roam
    /// waypoint (cycled every ~5 s), else hold position. Mirrors `MainBrain`'s roam ladder.
    fn roam_goal(&mut self, view: &crate::perception::Worldview, ticks: u32, pos: Vec3) -> NavGoal {
        if let Some((item_pos, _)) = items::best_item_goal(view, &self.item_skill, &self.item_avoid)
        {
            return NavGoal::Position(item_pos);
        }
        if !self.roam_nodes.is_empty() {
            if ticks.is_multiple_of(50) {
                self.roam_idx =
                    (self.roam_idx + self.roam_nodes.len() / 7 + 1) % self.roam_nodes.len();
            }
            let node = self.roam_nodes[self.roam_idx];
            return if self.roam_as_position {
                match &self.nav_graph {
                    Some(g) => NavGoal::Position(Vec3::from(g.node_pos(node))),
                    None => NavGoal::Waypoint(node),
                }
            } else {
                NavGoal::Waypoint(node)
            };
        }
        NavGoal::Position(pos)
    }

    /// Drive the injected navigator to `goal` and produce the steering portion of a
    /// `MovementIntent` (yaw turn + forward/side + arrive throttle + stuck recovery + jump
    /// edges). This is the non-combat locomotion shared by every node. Combat aim/fire is
    /// layered on top by the battle nodes (T4/T5).
    #[allow(clippy::too_many_arguments)]
    fn locomote(
        &mut self,
        nav: &mut dyn crate::nav_mode::Navigator,
        cm: Option<&world::CollisionModel>,
        pos: Vec3,
        goal: NavGoal,
        dt: f32,
        view: &crate::perception::Worldview,
        mv: &mut MovementIntent,
    ) -> bool {
        let walk_to = match &goal {
            NavGoal::Position(p) => Some(*p),
            _ => None,
        };
        nav.update(pos, cm);
        nav.set_goal(goal, pos);
        if let Some(cm) = cm {
            nav.smooth_with_cm(cm, pos);
        }

        // Corner-cut-safe path look-ahead (Plan 48 L3): hull + lava-aware floor validation,
        // same as MainBrain — the raw look-ahead can cut a corner or a lava pool.
        let pursue_pt = match cm {
            Some(c) => nav.pursue_target_safe(pos, c),
            None => nav.pursue_target(pos),
        };

        // Plan 76 T3: judge the walk to an item goal — no route, standing on it with it still
        // there, or not closing — so an item that cannot be had drops out of the pickers.
        if let Some(p) = walk_to {
            self.item_avoid.observe(view, p, pursue_pt.is_some());
        }

        // View yaw: steer along the path look-ahead.
        let ideal_yaw = pursue_pt
            .filter(|pt| (pt - pos).length_squared() > 1.0)
            .map(|pt| {
                let d = pt - pos;
                d.y.atan2(d.x).to_degrees()
            })
            .unwrap_or(self.steering.view_yaw());
        let view_yaw = self.steering.change_yaw(ideal_yaw, dt);
        mv.look_at(view_yaw, 0.0);

        // World move direction from path look-ahead.
        let world_dir = pursue_pt
            .map(|pt| {
                let d = pt - pos;
                Vec3::new(d.x, d.y, 0.0).normalize_or_zero()
            })
            .unwrap_or(Vec3::ZERO);
        let arrive = pursue_pt
            .map(|pt| Steering::arrive_scale((pt - pos).length()))
            .unwrap_or(1.0);
        // Creep on hazard-bordered stretches (lava walkways) so 10 Hz tracking error
        // can't step us off the edge (Plan 50).
        let creep = crate::hazard::creep_scale(cm, pos, world_dir);
        let (fwd, side) = move_from_world_dir(world_dir, view_yaw, true);
        mv.move_forward(fwd * arrive * creep);
        mv.move_side(side * arrive * creep);

        // Traversal gates (Plan 46): swim/ride/ladder suspend stuck recovery + jump-edge (a
        // surface bob or a stand-and-wait on a lift is not a wedge). This is where `q3` GAINS all
        // traversal — it previously had none in live matches.
        let gates = self.traverse.gates(nav, cm, pos, dt);

        // Stuck recovery (shared with MainBrain; never "engaging" here — combat nodes set their
        // own gates in T5).
        let has_nav_target = pursue_pt.is_some();
        let rec = if gates.any() {
            RecoveryAction::None
        } else {
            self.recovery
                .evaluate(pos, dt, cm, view_yaw, has_nav_target, false)
        };
        if matches!(
            rec,
            RecoveryAction::BackOffThenRepath | RecoveryAction::BoxedIn
        ) {
            self.policy.on_stall();
        }
        // T24/F8a: captured before the match consumes `rec`; returned to the tick for the
        // recorder's `R` flag (BrainOutput.recovery_active).
        let recovery_active = rec.is_active();
        match rec {
            RecoveryAction::None => {}
            RecoveryAction::Jump => mv.jump(),
            RecoveryAction::Strafe { dir } => {
                // Flip a stuck-strafe that would side-step into lava / off a drop (Plan 48 L2).
                mv.move_side(crate::hazard::safe_strafe_dir(cm, pos, view_yaw, dir));
            }
            RecoveryAction::BackOffThenRepath => {
                mv.move_forward(-0.5);
                nav.force_replan();
            }
            RecoveryAction::UseHeading(yaw) => {
                let r = yaw.to_radians();
                let free_dir = Vec3::new(r.cos(), r.sin(), 0.0);
                let (hfwd, hside) = move_from_world_dir(free_dir, view_yaw, true);
                mv.move_forward(hfwd);
                mv.move_side(hside);
            }
            RecoveryAction::BoxedIn => {
                mv.jump();
                nav.force_replan();
            }
        }

        if nav.current_edge_is_jump() && !gates.any() {
            mv.jump();
        }

        // Traversal override (Plan 46): swim (Plan 40) + stateful ride/ladder (Plan 43/35) movement
        // is owned by the shared executor — overwrites the movement axes above on a swim/ride/ladder
        // edge. `fwd`/`side` are the raw (pre-arrive) steering the swim machine reuses.
        let frame = TraversalFrame {
            view,
            cm,
            pos,
            view_yaw,
            steer_fwd: fwd,
            steer_side: side,
            dt,
        };
        self.traverse.apply(mv, gates, nav, &frame);
        recovery_active
    }

    // ── enemy / visibility helpers ─────────────────────────────────────────────────────

    /// Is the current enemy entity still present in the worldview at all (even stale)? `false`
    /// once the server stops sending it (dead / left PVS for good).
    fn enemy_alive(&self, view: &crate::perception::Worldview) -> bool {
        self.enemy
            .map(|n| view.entities().any(|e| e.entity_number == n))
            .unwrap_or(false)
    }

    /// Do we have a clear line of sight to the current enemy *this frame*? With no collision
    /// model loaded we optimistically treat a non-stale enemy as visible.
    fn enemy_visible(
        &self,
        view: &crate::perception::Worldview,
        cm: Option<&world::CollisionModel>,
    ) -> bool {
        let Some(n) = self.enemy else { return false };
        let Some(e) = view.entities().find(|x| x.entity_number == n) else {
            return false;
        };
        if e.is_stale {
            return false;
        }
        match cm {
            Some(cm) => {
                let eye = crate::los::eye_origin(view.self_state().origin.into());
                crate::los::has_los_player(cm, eye, e.origin.into())
            }
            None => true,
        }
    }

    /// `enemy.z − self.z` (world units) for the [`crate::q3char`] bad-angle guard. `None` if no
    /// enemy is in view.
    fn enemy_height_delta(&self, view: &crate::perception::Worldview) -> Option<f32> {
        let n = self.enemy?;
        let e = view.entities().find(|x| x.entity_number == n)?;
        Some(e.origin.z - view.self_state().origin.z)
    }

    /// Is there a transient item within Q3's nearby-goal range (~150 u)?
    fn item_nearby(&self, view: &crate::perception::Worldview) -> bool {
        !view.items_in_range(150.0).is_empty()
    }

    /// Switch FSM node, recording per-node entry timers (`chase_time`, `nbg_time`). Returns
    /// `true` so the caller's switch loop counts it.
    fn enter(&mut self, node: Q3Node) -> bool {
        match node {
            Q3Node::BattleChase => self.chase_deadline = self.time + 10.0,
            Q3Node::SeekNbg | Q3Node::BattleNbg => self.nbg_deadline = self.time + 5.0,
            Q3Node::SeekLtg => self.enemy = None,
            _ => {}
        }
        self.node = node;
        true
    }

    /// Goal for a battle node: the enemy's current origin if known, else the last place we saw
    /// it, else hold.
    fn battle_goal(&self, view: &crate::perception::Worldview) -> NavGoal {
        if let Some(n) = self.enemy {
            if let Some(e) = view.entities().find(|x| x.entity_number == n) {
                return NavGoal::Entity(e.origin);
            }
        }
        if let Some(p) = self.last_enemy_pos {
            return NavGoal::Position(p);
        }
        NavGoal::Position(view.self_state().origin)
    }

    /// Goal while retreating: grab the best nearby item if one exists (back away *toward* a
    /// pickup, Q3 `BotLongTermGoal(retreat=true)`); otherwise step directly away from the enemy.
    fn retreat_goal(&self, view: &crate::perception::Worldview) -> NavGoal {
        if let Some((item_pos, _)) = items::best_item_goal(view, &self.item_skill, &self.item_avoid)
        {
            return NavGoal::Position(item_pos);
        }
        let pos = view.self_state().origin;
        let away = self
            .last_enemy_pos
            .map(|enemy| (pos - enemy).normalize_or_zero())
            .unwrap_or(Vec3::X);
        NavGoal::Position(pos + away * 256.0)
    }

    /// **`BotFindEnemy`** (`ai_dmq3.c:2929`, distilled §4) — pick the best enemy from the
    /// PVS-limited `view.enemies()`:
    /// 1. **Range gate by ALERTNESS:** skip enemies past `√` of `(900 + alertness·4000)²`.
    /// 2. **Closest-preference:** never switch to an enemy farther than the current one.
    /// 3. **Awareness FOV:** full 360° the frame our health dropped (we notice who's hurting
    ///    us); otherwise a cone that widens up close and narrows (~90°) at range.
    /// 4. **Visibility:** LOS trace (zero-size) when a collision model is present.
    /// 5. **Sneak-past:** a distant (`>100u`) enemy who isn't looking at us and whom we'd rather
    ///    not fight (`wants_to_retreat`) is skipped — we slip by instead of committing.
    ///
    /// On a fresh sight `enemy_first_seen` is set to *now* (drives the reaction-time gate); when
    /// *upgrading* from an existing enemy it's set to `now − 2 s` so the reaction delay doesn't
    /// re-trigger mid-fight (Q3 `enemysight_time = now − 2`). "Enemy is shooting" is not
    /// wire-observable, so it's treated as `false` (conservative); the health-drop branch still
    /// grants full awareness when we actually take damage.
    fn select_enemy(
        &mut self,
        view: &crate::perception::Worldview,
        cm: Option<&world::CollisionModel>,
        took_damage: bool,
        post: Posture,
    ) {
        let self_pos = view.self_state().origin;
        let eye = crate::los::eye_origin(self_pos.into());
        let our_yaw = view.self_state().angles.y;
        let our_forward = crate::steer::view_forward(our_yaw);

        let alert_range = 900.0 + self.ch.alertness * 4000.0;
        let alert_range_sq = alert_range * alert_range;

        // Distance² to the current enemy (closest-preference baseline).
        let cur_dist_sq = self
            .enemy
            .and_then(|n| {
                view.entities()
                    .find(|e| e.entity_number == n && !e.is_stale)
            })
            .map(|e| (e.origin - self_pos).length_squared());

        let mut best: Option<(i32, Vec3, f32)> = None;
        for e in view.enemies() {
            let to = e.origin - self_pos;
            let d2 = to.length_squared();
            if d2 > alert_range_sq {
                continue; // out of detection range
            }
            if matches!(cur_dist_sq, Some(cd) if d2 > cd) {
                continue; // don't switch to a farther enemy than the current
            }
            let dist = d2.sqrt();

            // Awareness FOV: 360° on damage, else 150° close → 90° far.
            let awareness_fov = if took_damage {
                360.0
            } else {
                (150.0 - (dist / alert_range) * 60.0).clamp(90.0, 150.0)
            };
            if !fov_cone(our_forward, to, awareness_fov) {
                continue;
            }

            // Line of sight (zero-size trace) when geometry is loaded.
            if let Some(cm) = cm {
                if !crate::los::has_los_player(cm, eye, e.origin.into()) {
                    continue;
                }
            }

            // Sneak-past: distant enemy not looking at us + we'd rather retreat → skip.
            if dist > 100.0 && !took_damage {
                let enemy_forward = crate::steer::view_forward(e.angles.y);
                let in_their_fov = fov_cone(enemy_forward, self_pos - e.origin, 90.0);
                if !in_their_fov {
                    let hdelta = Some(e.origin.z - self_pos.z);
                    // A policy `disengage` adds caution here too (Plan 72): skip, never engage.
                    if post.disengage || crate::q3char::wants_to_retreat(view, &self.ch, hdelta) {
                        continue;
                    }
                }
            }

            if best.map(|(_, _, bd)| d2 < bd).unwrap_or(true) {
                best = Some((e.entity_number, e.origin, d2));
            }
        }

        if let Some((n, origin, _)) = best {
            if self.enemy != Some(n) {
                // Fresh sight → reaction timer starts now; upgrade → now−2 (don't re-trigger).
                self.enemy_first_seen = Some(if self.enemy.is_some() {
                    self.time - 2.0
                } else {
                    self.time
                });
            }
            self.enemy = Some(n);
            self.last_enemy_pos = Some(origin);
            self.enemy_seen_time = self.time;
        }
    }

    /// Apply one round of node transitions (distilled §1), looping until the node is stable or
    /// the `MAX_NODESWITCHES` guard trips. `enemy_visible` is this frame's LOS+sight result.
    fn run_fsm(
        &mut self,
        view: &crate::perception::Worldview,
        wants_retreat: bool,
        wants_chase: bool,
        enemy_visible: bool,
    ) {
        let enemy_alive = self.enemy_alive(view);
        let item_nearby = self.item_nearby(view);
        let mut switches = 0u32;
        loop {
            let switched = match self.node {
                Q3Node::SeekLtg => {
                    if enemy_visible {
                        let next = if wants_retreat {
                            Q3Node::BattleRetreat
                        } else {
                            Q3Node::BattleFight
                        };
                        self.enter(next)
                    } else if item_nearby && self.time >= self.next_nbg_check {
                        self.next_nbg_check = self.time + 0.5;
                        self.enter(Q3Node::SeekNbg)
                    } else {
                        false
                    }
                }
                Q3Node::SeekNbg => {
                    if enemy_visible {
                        let next = if wants_retreat {
                            Q3Node::BattleRetreat
                        } else {
                            Q3Node::BattleFight
                        };
                        self.enter(next)
                    } else if self.time >= self.nbg_deadline || !item_nearby {
                        self.enter(Q3Node::SeekLtg)
                    } else {
                        false
                    }
                }
                Q3Node::BattleFight => {
                    if !enemy_alive {
                        self.enter(Q3Node::SeekLtg)
                    } else if !enemy_visible {
                        let next = if wants_chase {
                            Q3Node::BattleChase
                        } else {
                            Q3Node::SeekLtg
                        };
                        self.enter(next)
                    } else if wants_retreat {
                        self.enter(Q3Node::BattleRetreat)
                    } else if item_nearby && self.time >= self.next_nbg_check {
                        self.next_nbg_check = self.time + 0.5;
                        self.return_node = Q3Node::BattleFight;
                        self.enter(Q3Node::BattleNbg)
                    } else {
                        false
                    }
                }
                Q3Node::BattleChase => {
                    if enemy_visible {
                        self.enter(Q3Node::BattleFight)
                    } else if !enemy_alive || self.time >= self.chase_deadline {
                        self.enter(Q3Node::SeekLtg)
                    } else {
                        false
                    }
                }
                Q3Node::BattleRetreat => {
                    if wants_chase {
                        self.enter(Q3Node::BattleChase)
                    } else if !enemy_alive || (self.time - self.enemy_seen_time) > 4.0 {
                        self.enter(Q3Node::SeekLtg)
                    } else {
                        false
                    }
                }
                Q3Node::BattleNbg => {
                    if !enemy_alive {
                        self.enter(Q3Node::SeekLtg)
                    } else if self.time >= self.nbg_deadline || !item_nearby {
                        self.enter(self.return_node)
                    } else {
                        false
                    }
                }
            };
            if !switched {
                break;
            }
            switches += 1;
            if switches >= MAX_NODESWITCHES {
                tracing::warn!(node = self.node.label(), "Q3 FSM node-switch guard tripped");
                break;
            }
        }
    }

    /// Combat tick for a battle node with a **visible** enemy. Runs `BotAttackMove`,
    /// `BotAimAtEnemy`, and `BotCheckAttack` (distilled §5/§6): picks a weapon, aims with the Q3
    /// error model, decides fire (reaction gate, fire-throttle, self-preservation), and
    /// circle-strafes. `retreat` biases the movement backward (back away while still shooting if
    /// `attack_skill` allows). Returns a `use <weapon>` request if the desired weapon changed.
    fn combat_drive(
        &mut self,
        view: &crate::perception::Worldview,
        cm: Option<&world::CollisionModel>,
        pos: Vec3,
        dt: f32,
        retreat: bool,
        mv: &mut MovementIntent,
    ) -> Option<weapons::Weapon> {
        let n = self.enemy?;
        let e = view.entities().find(|x| x.entity_number == n)?;
        let enemy_pos = e.origin;
        let enemy_vel = e.velocity;
        let to = enemy_pos - pos;
        let dist = to.length().max(1.0);
        let dir = Vec3::new(to.x, to.y, 0.0).normalize_or_zero();

        // Weapon selection. Plan 74 B2: the held weapon is the VIEW MODEL's, never the last
        // request — the old optimistic model set `held_weapon = desired` on the request, so after
        // one `use Railgun` the server ignored (unowned) q3 aimed as if holding a railgun while
        // firing the blaster, and never asked for the rocket launcher it did pick up.
        let held_now = view.self_state().held_weapon;
        if let Some(h) = held_now {
            self.held_weapon = h;
        }
        let weapon_request = self.arsenal.choose(held_now, dist, self.time);
        if weapon_request.is_some() {
            self.weapon_switch_time = self.time;
        }
        let weapon = self.held_weapon;

        // Aim (Q3 per-weapon accuracy + reaction gate + error model).
        let eye = Vec3::from(crate::los::eye_origin(pos.into()));
        let sighted = self
            .enemy_first_seen
            .map(|t| self.time - t)
            .unwrap_or(0.0)
            .max(0.0);
        let mut rng =
            crate::aim::JitterRng::new((self.time * 1000.0) as u32 ^ self.rng_state ^ (n as u32));
        let aimres = aim::aim_at_enemy(
            &mut self.aim,
            &aim::AimInput {
                ch: &self.ch,
                weapon,
                shooter_eye: eye,
                enemy_origin: enemy_pos,
                enemy_vel,
                sighted_secs: sighted,
                visible: true,
                time: self.time,
                cm,
            },
            &mut rng,
        );
        // Snap the view to the aim (the engine snaps); keep steering's integrator in sync.
        self.steering.set_view_yaw(aimres.yaw);
        mv.look_at(aimres.yaw, aimres.pitch);

        // Fire decision.
        if self.check_attack(weapon, dist, eye, pos, enemy_pos, aimres, cm) {
            mv.attack();
        }

        // Movement: circle-strafe (Q3 `BotAttackMove`), biased backward while retreating.
        let flip = self.roll();
        let backup = self.roll();
        let mut world =
            r#move::attack_move(&self.ch, dist, dir, &mut self.strafe, dt, flip, backup);
        // Backpedal while retreating — except beside a deadly rim (Plan 74 B5): 31 of 57 traced
        // q2dm3 lava deaths ended in `retreat`; backing away from the enemy along a walkway is
        // how bots leave it. Near a rim the inward rim-pressure bias below steers instead.
        let near_rim = cm.is_some_and(|c| crate::hazard::rim_pressure(c, pos).is_some());
        if retreat && !near_rim {
            world = (world - dir).normalize_or_zero();
        }
        // Never strafe/backpedal into lava or off a blind drop (Plan 48 L2): mirror the
        // tangential component across the enemy axis, else stand and fight.
        let mut rim_near = false;
        if let Some(c) = cm {
            if crate::hazard::dir_is_hazardous(c, pos, world) {
                let radial = dir * world.dot(dir);
                let mirrored = (2.0 * radial - world).normalize_or_zero();
                world = if !crate::hazard::dir_is_hazardous(c, pos, mirrored) {
                    // Keep the flip for future ticks so we don't re-pick the deadly side.
                    self.strafe.dir = -self.strafe.dir;
                    mirrored
                } else {
                    // Both strafe sides deadly (pool rim): retreat from the rim while the
                    // aim stays locked — standing still gets juggled in (Plan 50).
                    crate::hazard::rim_retreat_dir(c, pos, aimres.yaw).unwrap_or(Vec3::ZERO)
                };
            }
            // Rim pressure (Plan 63): dueling NEAR a rim gets rocket-juggled in even when
            // every commanded direction is safe — bias the fight inward off the rim. On a
            // damage tick the bias becomes the WHOLE move (hit-reflex): mid-juggle, the
            // next rocket finishes the push — drive off the rim before it lands.
            if let Some(bias) = crate::hazard::rim_pressure(c, pos) {
                rim_near = true;
                let took_damage = view.self_state().health < self.last_health;
                world = if took_damage {
                    bias
                } else {
                    (world + bias * 0.6).normalize_or_zero()
                };
            }
        }
        let (fwd, side) = move_from_world_dir(world, aimres.yaw, false);
        mv.move_forward(fwd);
        mv.move_side(side);

        // Jump / crouch dodge with 1 s cooldowns (CROUCHER is best-effort — see brain_notes).
        // Never jump-dodge near a deadly rim (Plan 63): a jump carries combat momentum
        // ballistically — on q2dm6 walkways that's a flight into the basin.
        if self.roll() < self.ch.jumper && self.time >= self.next_jump_time && !rim_near {
            mv.jump();
            self.next_jump_time = self.time + 1.0;
        }
        if self.roll() < self.ch.croucher && self.time >= self.next_crouch_time {
            mv.crouch = true;
            self.next_crouch_time = self.time + 1.0;
        }

        weapon_request
    }

    /// `BotCheckAttack` (`ai_dmq3.c:3555`, distilled §6): fire iff the reaction gate, the
    /// weapon-change lockout, the "facing the aim target" FOV gate, the LOS trace, the range
    /// sanity, the **self-preservation** splash abort, and the **fire-throttle duty cycle** all
    /// permit it.
    #[allow(clippy::too_many_arguments)] // a cohesive fire-decision bundle; splitting hurts clarity
    fn check_attack(
        &mut self,
        weapon: weapons::Weapon,
        dist: f32,
        eye: Vec3,
        self_pos: Vec3,
        enemy_pos: Vec3,
        aim: aim::AimResult,
        cm: Option<&world::CollisionModel>,
    ) -> bool {
        // Reaction-time sight gate (all skills) + the high-skill aim-not-ready gate.
        let sighted = self.enemy_first_seen.map(|t| self.time - t).unwrap_or(0.0);
        if sighted < self.ch.reaction_time || !aim.ready {
            return false;
        }
        // Don't fire mid weapon-change (0.1 s).
        if self.time - self.weapon_switch_time < 0.1 {
            return false;
        }
        // Must be roughly looking at the aim target (120° if close, else 50°).
        let fov = if dist < 100.0 { 120.0 } else { 50.0 };
        if !fov_cone(
            crate::steer::view_forward(aim.yaw),
            enemy_pos - self_pos,
            fov,
        ) {
            return false;
        }
        // LOS unblocked.
        if let Some(cm) = cm {
            if !crate::los::has_los_player(cm, eye.into(), enemy_pos.into()) {
                return false;
            }
        }
        // Range sanity.
        if dist < weapon.min_safe_distance() {
            return false;
        }
        if weapon == weapons::Weapon::Blaster && dist > weapon.effective_range() {
            return false;
        }
        // Self-preservation: don't rocket our own feet near a wall.
        if let Some(cm) = cm {
            if self.ch.self_preservation > 0.3
                && aim::would_self_splash(cm, eye, self_pos, enemy_pos, weapon)
            {
                return false;
            }
        }
        // Fire-throttle duty cycle.
        self.throttle_allows()
    }

    /// The fire-throttle duty cycle (`FIRETHROTTLE`, distilled §6.3): maintain alternating
    /// shoot/wait windows whose lengths come from the characteristic — humanizes sustained fire.
    /// `random() > throttle` → a `throttle`-second *wait*; else a `(1−throttle)`-second *shoot*.
    fn throttle_allows(&mut self) -> bool {
        if self.time >= self.throttle_until {
            let ft = self.ch.firethrottle.clamp(0.0, 1.0);
            if self.roll() > ft {
                self.throttle_firing = false;
                self.throttle_until = self.time + ft.max(0.05);
            } else {
                self.throttle_firing = true;
                self.throttle_until = self.time + (1.0 - ft).max(0.05);
            }
        }
        self.throttle_firing
    }
}

impl<P: GoalPolicy + Send> Brain for Q3Brain<P> {
    fn set_map(&mut self, map: BrainMap) {
        let BrainMap {
            roam_nodes,
            nav_graph,
            roam_as_position,
            items: _, // q3 uses its own neutral PVS item picker (Plan 30 keeps q3 baseline)
        } = map;
        self.roam_nodes = roam_nodes;
        // The cursor indexes the OLD map's roster; on a rotation to a smaller map a stale
        // value panics in `roam_goal` on any non-modulo tick (Plan 65 T4, seen live
        // q2dm1→q2dm3: len 6279, index 8501).
        self.roam_idx = 0;
        self.nav_graph = Some(nav_graph);
        self.roam_as_position = roam_as_position;
        // N15 (T22): per-map traversal state. set_map can be skipped on a nav-build
        // failure (main.rs gates it on `if let Some(map_nav)`) — on_death is the
        // load-bearing hook; keep both.
        self.traverse.reset();
        // Plan 76 T3: entity numbers belong to the old level.
        self.item_avoid.reset();
    }

    fn status(&self) -> &str {
        self.node.label()
    }

    fn on_kill(&mut self) {
        // Reacquire fresh next fight; keep the character fixed (no auto-skill drift in Q3).
        self.enemy = None;
    }

    fn on_death(&mut self) {
        // Respawn loadout is the blaster; reset combat state.
        self.held_weapon = weapons::Weapon::Blaster;
        self.arsenal.reset();
        self.enemy = None;
        self.last_enemy_pos = None;
        self.enemy_first_seen = None;
        self.node = Q3Node::SeekLtg;
        self.return_node = Q3Node::SeekLtg;
        // N15 (T22): the traversal latch must not outlive the death.
        self.traverse.reset();
        // Plan 76 T3: the respawn loadout is empty — what was refused is wanted again.
        self.item_avoid.reset();
    }

    fn tick(&mut self, ctx: BrainContext) -> BrainOutput {
        let BrainContext {
            view,
            nav,
            cm,
            dt,
            ticks,
            goal_override,
        } = ctx;
        self.time += dt;
        self.item_avoid.tick(dt);

        let pos = view.self_state().origin;
        let health = view.self_state().health;
        let took_damage = health < self.last_health;

        // ── 1. Perceive: acquire/refresh the enemy + this frame's aggression decision ──
        // The policy's posture is asked ONCE, before enemy selection, so the sneak-past veto and
        // the FSM inputs below see the same answer (Plan 72).
        let post = self.policy.posture(&PostureQuery { view, ch: &self.ch });
        self.select_enemy(view, cm, took_damage, post);
        let enemy_visible = self.enemy_visible(view, cm);
        let hdelta = self.enemy_height_delta(view);
        let h_retreat = crate::q3char::wants_to_retreat(view, &self.ch, hdelta);
        let h_chase = crate::q3char::wants_to_chase(view, &self.ch, hdelta);
        // Add caution only: a disengage forces retreat AND clears chase — both true would loop
        // `run_fsm` Fight → Retreat → Chase → … into a non-firing Chase (see `policy`).
        let wants_retreat = h_retreat || post.disengage;
        let wants_chase = h_chase && !post.disengage;
        debug_assert!(
            !(wants_retreat && wants_chase),
            "q3char retreat/chase are `<`/`>` of one threshold"
        );

        // ── 2. Node FSM transitions (aggression-gated) ──
        self.run_fsm(view, wants_retreat, wants_chase, enemy_visible);

        // ── 3. Drive movement per node: combat (visible enemy) vs path-following ──
        let mut mv = MovementIntent::new();
        let mut weapon_request = None;
        // T24/F8a: hoisted because the two locomote calls below are scoped to the
        // `if let` and the recorder's `R` flag needs it at the BrainOutput site. Stays
        // false on the no-nav walk-forward path — no recovery ran there.
        let mut recovery_active = false;
        if let Some(nav) = nav {
            if let Some(g) = goal_override.clone() {
                // Scenario / pinned-goal override always path-follows.
                recovery_active = self.locomote(nav, cm, pos, g, dt, view, &mut mv);
            } else {
                match self.node {
                    Q3Node::BattleFight if enemy_visible => {
                        // Keep nav warm (a path to the enemy) for an instant chase if LOS drops.
                        // `None` is deliberate (Plan 75 T16): this path is a keep-warm artifact,
                        // not traversed, and an orbit timeout while strafing inside ORBIT_RADIUS
                        // is a normal combat state, not a stuck signal — the wall check would
                        // blacklist the battle-goal node on false positives and churn the
                        // blacklist mid-fight. The real chase (LOS drops → FSM moves to
                        // BattleChase) runs through `locomote`, which does pass `cm`.
                        nav.update(pos, None);
                        nav.set_goal(self.battle_goal(view), pos);
                        weapon_request = self.combat_drive(view, cm, pos, dt, false, &mut mv);
                    }
                    Q3Node::BattleRetreat if enemy_visible => {
                        // `None` is deliberate, as in BattleFight above: keep-warm, not
                        // traversed; an orbit timeout while backing away is not a stuck signal.
                        // Plan 75 T16.
                        nav.update(pos, None);
                        let g = self
                            .policy
                            .retreat_goal(&GoalQuery { view, ticks, pos })
                            .unwrap_or_else(|| self.retreat_goal(view));
                        nav.set_goal(g, pos);
                        weapon_request = self.combat_drive(view, cm, pos, dt, true, &mut mv);
                    }
                    other => {
                        let goal = match other {
                            Q3Node::SeekNbg | Q3Node::BattleNbg => {
                                items::best_item_goal(view, &self.item_skill, &self.item_avoid)
                                    .map(|(p, _)| NavGoal::Position(p))
                                    .unwrap_or_else(|| self.roam_goal(view, ticks, pos))
                            }
                            // Chase / lost-sight fight / retreat → path toward the goal.
                            Q3Node::BattleFight | Q3Node::BattleChase => self.battle_goal(view),
                            Q3Node::BattleRetreat => self
                                .policy
                                .retreat_goal(&GoalQuery { view, ticks, pos })
                                .unwrap_or_else(|| self.retreat_goal(view)),
                            // Roam fallback: the one goal a policy may replace (Plan 72).
                            _ => match self.policy.objective(&GoalQuery { view, ticks, pos }) {
                                Some(g) => g,
                                None => self.roam_goal(view, ticks, pos),
                            },
                        };
                        recovery_active = self.locomote(nav, cm, pos, goal, dt, view, &mut mv);
                    }
                }
            }
        } else {
            // No nav graph yet — walk forward so the bot isn't a statue.
            mv.move_forward(1.0);
        }

        // Idle weapon readiness (Plan 74 B4): out of combat, hold the best owned weapon for a
        // mid-range fight now, instead of switching at the first shot. One ask per second at
        // most; the Arsenal skips weapons the server recently refused.
        if weapon_request.is_none()
            && !enemy_visible
            && goal_override.is_none()
            && self.time >= self.next_idle_switch
        {
            self.next_idle_switch = self.time + 1.0;
            weapon_request =
                self.arsenal
                    .choose(view.self_state().held_weapon, IDLE_SWITCH_RANGE, self.time);
            if weapon_request.is_some() {
                self.weapon_switch_time = self.time;
            }
        }

        // Survival override (Plan 50 E2): standing in lava/slime outranks combat, dodge,
        // and route — face the nearest safe floor, sprint, swim up, and jump the pool rim.
        // Health-gated: a sinking corpse still ticks — don't "escape" (or log) post-mortem.
        if let Some(c) = cm {
            if let Some(esc) = (health > 0)
                .then(|| crate::hazard::escape_from_lava(c, pos))
                .flatten()
            {
                let yaw = esc.y.atan2(esc.x).to_degrees();
                self.steering.set_view_yaw(yaw);
                mv.look_at(yaw, 0.0);
                mv.forward = 1.0;
                mv.side = 0.0;
                mv.jump();
                mv.up = 1.0;
                let vel = view.self_state().velocity;
                tracing::debug!(
                    x = pos.x as i32,
                    y = pos.y as i32,
                    z = pos.z as i32,
                    vz = vel.z as i32,
                    hs = vel.truncate().length() as i32,
                    "EVT lava_escape"
                );
            }
        }

        self.last_health = health;

        BrainOutput {
            intent: mv,
            weapon_request,
            intent_forward: mv.forward,
            recovery_active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav_mode::StubNav;
    use crate::perception::Worldview;
    use client::parse::ConfigStrings;
    use q2proto::Frame;

    fn empty_view() -> Worldview {
        Worldview::from_frame(&Frame::default(), &ConfigStrings::default(), 0)
    }

    #[test]
    fn new_brain_starts_in_seek_ltg() {
        let b = Q3Brain::new(Q3Character::default());
        assert_eq!(b.status(), "seek-ltg");
    }

    #[test]
    fn set_map_resets_roam_cursor() {
        // Plan 65 T4 regression: a rotation to a smaller map left `roam_idx` pointing
        // past the new roster (seen live q2dm1→q2dm3: len 6279, index 8501 — a panic
        // that killed the bot's supervisor loop for good). ticks=1 keeps the
        // every-50th-tick re-modulo in `roam_goal` from masking the stale cursor.
        let map = |n: usize| BrainMap {
            roam_nodes: (0..n).collect(),
            nav_graph: Arc::new(NavGraph::from_raw(
                (0..n).map(|i| [i as f32 * 32.0, 0.0, 0.0]).collect(),
                vec![Vec::new(); n],
            )),
            roam_as_position: false,
            items: Vec::new(),
        };
        let mut b = Q3Brain::new(Q3Character::default());
        b.set_map(map(10));
        b.roam_idx = 9;
        b.set_map(map(2));
        let view = empty_view();
        let _ = b.roam_goal(&view, 1, Vec3::ZERO); // must not panic
        assert!(b.roam_idx < b.roam_nodes.len());
        // N15 (T22): set_map also drops a latched traversal state.
        b.traverse.latch_ride_for_test();
        let nav = StubNav::default();
        assert!(
            b.traverse.gates(&nav, None, Vec3::ZERO, 0.1).ride_active,
            "latch observable"
        );
        b.set_map(map(2));
        assert!(
            !b.traverse.gates(&nav, None, Vec3::ZERO, 0.1).ride_active,
            "set_map reset the ride latch"
        );
    }

    #[test]
    fn roam_drives_navigator_to_a_goal() {
        let mut b = Q3Brain::new(Q3Character::default());
        let view = empty_view();
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        let out = b.tick(BrainContext {
            view: &view,
            nav: Some(&mut nav),
            cm: None,
            dt: 0.1,
            ticks: 1,
            goal_override: None,
        });
        // With a look-ahead point ahead in +x, the bot should command some forward motion.
        assert!(nav.last_goal.is_some(), "a roam goal was set");
        assert!(out.intent.forward > 0.0, "bot walks toward the look-ahead");
    }

    #[test]
    fn no_nav_walks_forward() {
        let mut b = Q3Brain::new(Q3Character::default());
        let view = empty_view();
        let out = b.tick(BrainContext {
            view: &view,
            nav: None,
            cm: None,
            dt: 0.1,
            ticks: 1,
            goal_override: None,
        });
        assert_eq!(out.intent.forward, 1.0);
    }

    #[test]
    fn on_death_resets_to_seek_ltg() {
        let mut b = Q3Brain::new(Q3Character::sarge());
        b.node = Q3Node::BattleFight;
        b.enemy = Some(7);
        // N15 (T22): the traversal latch must not outlive the death either.
        b.traverse.latch_ride_for_test();
        let nav = StubNav::default();
        assert!(
            b.traverse.gates(&nav, None, Vec3::ZERO, 0.1).ride_active,
            "latch observable"
        );
        b.on_death();
        assert_eq!(b.status(), "seek-ltg");
        assert!(b.enemy.is_none());
        assert!(
            !b.traverse.gates(&nav, None, Vec3::ZERO, 0.1).ride_active,
            "on_death reset the ride latch"
        );
    }

    /// A view with one visible enemy in the open + a held weapon/health that the caller chooses,
    /// so the FSM can be driven deterministically with no server/cm (LOS optimistic).
    fn view_enemy(view_model: &str, health: i16, ammo: i16) -> Worldview {
        use q2proto::EntityState;
        let mut frame = Frame::default();
        frame.playerstate.gunindex = 1;
        frame.playerstate.stats[1] = health;
        frame.playerstate.stats[3] = ammo;
        frame.playerstate.stats[5] = 100; // armor
        frame.entities = vec![EntityState {
            number: 9,
            origin: [200.0, 0.0, 0.0],
            angles: [0.0, 180.0, 0.0], // facing −x, toward the bot at the origin
            modelindex: 255,           // player
            ..Default::default()
        }];
        let mut cs = ConfigStrings::default();
        cs.set(32 + 1, view_model);
        Worldview::from_frame(&frame, &cs, 0)
    }

    fn drive(b: &mut Q3Brain, view: &Worldview) {
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        b.tick(BrainContext {
            view,
            nav: Some(&mut nav),
            cm: None, // optimistic LOS so the enemy counts as visible
            dt: 0.1,
            ticks: 1,
            goal_override: None,
        });
    }

    #[test]
    fn high_aggression_enemy_enters_fight() {
        // Sarge (high aggression) + railgun + slugs + full health → wants_chase → Fight.
        let mut b = Q3Brain::new(Q3Character::sarge());
        let view = view_enemy("models/weapons/v_rail/tris.md2", 100, 8);
        drive(&mut b, &view);
        assert_eq!(b.status(), "fight");
        assert_eq!(b.enemy, Some(9));
    }

    #[test]
    fn out_gunned_enemy_enters_retreat() {
        // Machinegun (tier<50 → aggression 0) → wants_retreat → Retreat on contact.
        let mut b = Q3Brain::new(Q3Character::default());
        let view = view_enemy("models/weapons/v_machn/tris.md2", 100, 200);
        drive(&mut b, &view);
        assert_eq!(b.status(), "retreat");
    }

    #[test]
    fn fight_loses_sight_chases_when_aggressive() {
        let mut b = Q3Brain::new(Q3Character::sarge());
        let view = view_enemy("models/weapons/v_rail/tris.md2", 100, 8);
        drive(&mut b, &view); // → Fight
        assert_eq!(b.status(), "fight");
        // Now the enemy goes stale (out of PVS) → not visible but still wants_chase → Chase.
        let mut stale = view.clone();
        for e in stale.entities_mut() {
            if e.entity_number == 9 {
                e.is_stale = true;
            }
        }
        drive(&mut b, &stale);
        assert_eq!(b.status(), "chase");
    }

    #[test]
    fn enemy_gone_returns_to_seek() {
        let mut b = Q3Brain::new(Q3Character::sarge());
        let view = view_enemy("models/weapons/v_rail/tris.md2", 100, 8);
        drive(&mut b, &view); // → Fight
                              // Enemy entity vanishes entirely (dead) → SeekLtg.
        let empty = empty_view();
        drive(&mut b, &empty);
        assert_eq!(b.status(), "seek-ltg");
        assert!(b.enemy.is_none());
    }

    /// Build a view with one enemy at a chosen distance + facing yaw + our health.
    fn view_enemy_at(
        dist: f32,
        enemy_yaw: f32,
        view_model: &str,
        ammo: i16,
        health: i16,
    ) -> Worldview {
        use q2proto::EntityState;
        let mut frame = Frame::default();
        frame.playerstate.gunindex = 1;
        frame.playerstate.stats[1] = health;
        frame.playerstate.stats[3] = ammo;
        frame.playerstate.stats[5] = 100;
        frame.entities = vec![EntityState {
            number: 9,
            origin: [dist, 0.0, 0.0],
            angles: [0.0, enemy_yaw, 0.0],
            modelindex: 255,
            ..Default::default()
        }];
        let mut cs = ConfigStrings::default();
        cs.set(32 + 1, view_model);
        Worldview::from_frame(&frame, &cs, 0)
    }

    #[test]
    fn sneak_past_distant_outgunned_enemy_not_facing_us() {
        // Default char, machinegun (wants_retreat), distant (200u), enemy facing AWAY (+x) →
        // not in their FOV + we'd rather retreat → sneak past → stay SeekLtg.
        let mut b = Q3Brain::new(Q3Character::default());
        let view = view_enemy_at(200.0, 0.0, "models/weapons/v_machn/tris.md2", 200, 100);
        drive(&mut b, &view);
        assert_eq!(b.status(), "seek-ltg");
        assert!(b.enemy.is_none(), "did not commit to the sneak-past enemy");
    }

    #[test]
    fn alertness_range_gates_far_enemy() {
        // Default alertness 0.6 → range 900 + 0.6·4000 = 3300u. An enemy at 4000u (facing us,
        // railgun) is out of detection range → not engaged.
        let mut b = Q3Brain::new(Q3Character::default());
        let view = view_enemy_at(4000.0, 180.0, "models/weapons/v_rail/tris.md2", 8, 100);
        drive(&mut b, &view);
        assert_eq!(b.status(), "seek-ltg");
        assert!(b.enemy.is_none());
    }

    #[test]
    fn taking_damage_grants_full_awareness() {
        // Enemy facing AWAY (would normally be sneak-past), but we took damage this frame → 360°
        // awareness commits to them regardless. Machinegun → out-gunned → Retreat.
        let mut b = Q3Brain::new(Q3Character::default());
        b.last_health = 100; // previous frame
        let view = view_enemy_at(200.0, 0.0, "models/weapons/v_machn/tris.md2", 200, 70); // hurt
        drive(&mut b, &view);
        assert_eq!(
            b.enemy,
            Some(9),
            "committed despite the enemy not facing us"
        );
        assert_eq!(b.status(), "retreat");
    }

    // ── Plan 72 T6: behaviour-preservation golden ──────────────────────────────────────────

    /// The committed 200-tick trace. Recorded from the q3 brain **before** the `GoalPolicy` seam
    /// existed (Plan 72 T6 step 1) — a refactor that changes any byte of it changed behaviour.
    const PARITY_GOLDEN: &str = include_str!("testdata/parity_200.txt");

    /// A view holding one item entity (a body-armor pickup, `modelindex` 2) 100 u ahead —
    /// inside q3's 150 u nearby-goal range — plus, optionally, the railgun-sighted enemy.
    fn view_item(with_enemy: bool) -> Worldview {
        use q2proto::EntityState;
        let mut frame = Frame::default();
        frame.playerstate.gunindex = 1;
        frame.playerstate.stats[1] = 100;
        frame.playerstate.stats[3] = 8;
        frame.playerstate.stats[5] = 100;
        frame.entities = vec![EntityState {
            number: 12,
            origin: [100.0, 0.0, 0.0],
            modelindex: 2,
            ..Default::default()
        }];
        if with_enemy {
            frame.entities.push(EntityState {
                number: 9,
                origin: [200.0, 0.0, 0.0],
                angles: [0.0, 180.0, 0.0],
                modelindex: 255,
                ..Default::default()
            });
        }
        let mut cs = ConfigStrings::default();
        cs.set(32 + 1, "models/weapons/v_rail/tris.md2");
        cs.set(32 + 2, "models/items/armor/body/tris.md2");
        Worldview::from_frame(&frame, &cs, 0)
    }

    /// The scripted 200-tick sequence: every FSM node, both posture sites, the roam fallback
    /// arm (`roam_nodes` set, ticks advance so the 50-tick cursor moves), and a static position
    /// so stuck recovery escalates. One `Worldview` per tick.
    fn parity_script() -> Vec<Worldview> {
        let rail = "models/weapons/v_rail/tris.md2";
        let machn = "models/weapons/v_machn/tris.md2";
        let fight = view_enemy(rail, 100, 8);
        let mut stale = fight.clone();
        for e in stale.entities_mut() {
            if e.entity_number == 9 {
                e.is_stale = true;
            }
        }
        let phases: [(usize, Worldview); 12] = [
            (30, empty_view()),                               // SeekLtg roam (`:926`)
            (25, fight.clone()),                              // BattleFight
            (15, stale),                                      // BattleChase
            (15, empty_view()),                               // back to SeekLtg
            (20, view_item(false)),                           // SeekNbg
            (20, view_enemy(machn, 100, 200)),                // BattleRetreat
            (10, empty_view()),                               // SeekLtg
            (15, view_enemy_at(200.0, 0.0, machn, 200, 100)), // `:506` sneak-past veto
            (10, view_enemy_at(200.0, 0.0, machn, 200, 70)),  // damage → full awareness
            (15, view_item(true)),                            // fight with an item near → BattleNbg
            (15, fight),                                      // BattleFight again
            (10, empty_view()),                               // SeekLtg, recovery escalating
        ];
        let script: Vec<Worldview> = phases
            .into_iter()
            .flat_map(|(n, v)| std::iter::repeat_n(v, n))
            .collect();
        assert_eq!(
            script.len(),
            200,
            "the golden is defined over exactly 200 ticks"
        );
        script
    }

    /// Run the script and render one line per tick: tick, node label, the full `BrainOutput`,
    /// and the goal set on the navigator this tick. `{:?}` on `f32` is the shortest
    /// round-tripping form, so string equality here is bit equality of every float.
    fn parity_trace(b: &mut Q3Brain) -> String {
        b.set_map(BrainMap {
            roam_nodes: (0..10).collect(),
            nav_graph: Arc::new(NavGraph::from_raw(
                (0..10).map(|i| [i as f32 * 64.0, 32.0, 0.0]).collect(),
                vec![Vec::new(); 10],
            )),
            roam_as_position: false,
            items: Vec::new(),
        });
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        let mut out = String::new();
        for (t, view) in parity_script().iter().enumerate() {
            nav.last_goal = None;
            let o = b.tick(BrainContext {
                view,
                nav: Some(&mut nav),
                cm: None,
                dt: 0.1,
                ticks: t as u32 + 1,
                goal_override: None,
            });
            out.push_str(&format!(
                "{t:03} {} | {o:?} | {:?}\n",
                b.status(),
                nav.last_goal
            ));
        }
        out
    }

    #[test]
    fn q3_parity_golden() {
        let trace = parity_trace(&mut Q3Brain::new(Q3Character::sarge()));
        if std::env::var_os("Q3_PARITY_RECORD").is_some() {
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/brains/q3/testdata/parity_200.txt"
            );
            std::fs::write(path, &trace).expect("write the q3 parity golden");
            return;
        }
        for (i, (got, want)) in trace.lines().zip(PARITY_GOLDEN.lines()).enumerate() {
            assert_eq!(got, want, "q3 behaviour changed at tick {i}");
        }
        assert_eq!(
            trace.lines().count(),
            PARITY_GOLDEN.lines().count(),
            "trace length differs from the golden"
        );
    }

    /// A scripted policy for the seam tests: a fixed posture + objective, and a stall counter.
    #[derive(Default)]
    struct TestPolicy {
        disengage: bool,
        goal: Option<NavGoal>,
        stalls: u32,
    }

    impl GoalPolicy for TestPolicy {
        fn objective(&mut self, _q: &GoalQuery) -> Option<NavGoal> {
            self.goal.clone()
        }
        fn posture(&mut self, _q: &PostureQuery) -> Posture {
            Posture {
                disengage: self.disengage,
            }
        }
        fn on_stall(&mut self) {
            self.stalls += 1;
        }
    }

    fn tick_with(b: &mut Q3Brain<TestPolicy>, view: &Worldview, nav: &mut StubNav, t: u32) {
        b.tick(BrainContext {
            view,
            nav: Some(nav),
            cm: None,
            dt: 0.1,
            ticks: t,
            goal_override: None,
        });
    }

    #[test]
    fn disengage_on_a_chase_state_retreats_instead_of_looping_into_chase() {
        // Sarge + railgun + full health is the `high_aggression_enemy_enters_fight` state:
        // q3char says CHASE. A disengage must land in BattleRetreat. With the first draft's
        // merge (retreat forced on, chase left on) run_fsm cycles Fight→Retreat→Chase→… until
        // MAX_NODESWITCHES and stops in Chase (50 mod 3) — a node that never calls combat_drive.
        let policy = TestPolicy {
            disengage: true,
            ..Default::default()
        };
        let mut b = Q3Brain::new_with_policy(Q3Character::sarge(), policy);
        let view = view_enemy("models/weapons/v_rail/tris.md2", 100, 8);
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        tick_with(&mut b, &view, &mut nav, 1);
        assert_eq!(b.status(), "retreat");
        tick_with(&mut b, &view, &mut nav, 2);
        assert_eq!(
            b.status(),
            "retreat",
            "stays in retreat; no Retreat→Chase hop"
        );
    }

    #[test]
    fn disengage_vetoes_a_distant_unaware_enemy_q3_would_engage() {
        // Railgun + full health: plain q3 commits to an enemy 200u away even if it faces away
        // (wants_retreat is false, so the sneak-past veto does not fire). A disengage adds
        // that caution: skip it and stay roaming.
        let view = view_enemy_at(200.0, 0.0, "models/weapons/v_rail/tris.md2", 8, 100);
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        let mut plain = Q3Brain::new_with_policy(Q3Character::sarge(), TestPolicy::default());
        tick_with(&mut plain, &view, &mut nav, 1);
        assert_eq!(plain.enemy, Some(9), "plain q3 engages");
        let cautious = TestPolicy {
            disengage: true,
            ..Default::default()
        };
        let mut b = Q3Brain::new_with_policy(Q3Character::sarge(), cautious);
        tick_with(&mut b, &view, &mut nav, 1);
        assert!(b.enemy.is_none(), "disengage skips the unaware enemy");
        assert_eq!(b.status(), "seek-ltg");
    }

    #[test]
    fn objective_replaces_only_the_roam_fallback_goal() {
        let g = NavGoal::Position(Vec3::new(512.0, -64.0, 0.0));
        let policy = TestPolicy {
            goal: Some(g.clone()),
            ..Default::default()
        };
        let mut b = Q3Brain::new_with_policy(Q3Character::sarge(), policy);
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        // SeekLtg, no enemy: the policy's goal is what the navigator gets.
        tick_with(&mut b, &empty_view(), &mut nav, 1);
        assert_eq!(b.status(), "seek-ltg");
        assert_eq!(nav.last_goal, Some(g.clone()));
        // A visible enemy: BattleFight drives battle_goal — the objective has no effect.
        let view = view_enemy("models/weapons/v_rail/tris.md2", 100, 8);
        tick_with(&mut b, &view, &mut nav, 2);
        assert_eq!(b.status(), "fight");
        assert_ne!(nav.last_goal, Some(g), "battle nodes ignore the objective");
    }

    #[test]
    fn stuck_recovery_escalation_reports_on_stall() {
        // A static position with a look-ahead ahead of us: recovery escalates (the golden shows
        // back-off ticks in the same situation), and each escalation reaches the policy.
        let mut b = Q3Brain::new_with_policy(Q3Character::sarge(), TestPolicy::default());
        let mut nav = StubNav {
            pursue: Some(Vec3::new(200.0, 0.0, 0.0)),
            ..Default::default()
        };
        let view = empty_view();
        for t in 1..=200 {
            tick_with(&mut b, &view, &mut nav, t);
        }
        assert!(b.policy_mut().stalls > 0, "on_stall was called");
    }
}
