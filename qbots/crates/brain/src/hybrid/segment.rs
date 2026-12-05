//! `hybrid-segment` — segment ownership. The navmesh owns open-space routing; the A* graph
//! owns **jump-link segments** — the one traversal the navmesh cannot do (its
//! `current_edge_is_jump` is always false, so a pure-navmesh bot can never press jump).
//!
//! Default driver is the navmesh. Each tick, if the bot is near a graph node that has an
//! outgoing jump edge pointed roughly toward the goal, the graph takes over so it can execute
//! the launch (face `launch_yaw`, press jump+forward). Once the jump link is behind the bot,
//! control returns to the navmesh for the next open stretch.

use std::sync::Arc;

use glam::Vec3;

use world::{CollisionModel, EdgeKind, NavGraph, NavMesh};

use crate::nav::NavGoal;
use crate::nav_mode::Navigator;

use super::{goal_key, goal_to_pos, Backend, Sub};

/// Hand off to A* when the bot is within this distance (units) of a node with a goal-ward jump.
const TRIGGER_DIST: f32 = 96.0;
/// A jump edge counts as "toward the goal" when its direction's cosine with the goal direction
/// exceeds this (≈ within 75° of straight-at-goal) — generous, since jump links are sparse.
const GOALWARD_COS: f32 = 0.26;

/// Ticks A\* keeps a leg it took because the navmesh had no route (3 s at the 10 Hz client
/// tick), before the navmesh is asked again. Long enough that the two backends cannot flap
/// across a polygon boundary where the mesh's answer changes from one tick to the next; short
/// enough that the navmesh gets open ground back soon after A\* has carried the bot off the
/// lift, train or ladder the mesh does not model.
const MESH_BLIND_HOLD: u32 = 30;

/// Navmesh open routing + A* jump-link segments (Plan 20).
pub struct HybridSegment {
    sub: Sub,
    active: Backend,
    final_goal: Option<Vec3>,
    /// Ticks left on a leg A\* took because the navmesh had no route — see
    /// [`MESH_BLIND_HOLD`]. Zero whenever A\* is active for a jump/swim link instead.
    mesh_blind: u32,
}

impl HybridSegment {
    pub fn new(graph: Arc<NavGraph>, mesh: Arc<NavMesh>, agent_radius: f32) -> Self {
        Self {
            sub: Sub::new(graph, mesh, agent_radius),
            active: Backend::Navmesh,
            final_goal: None,
            mesh_blind: 0,
        }
    }

    /// True if the bot is near a graph node with an outgoing jump edge aimed at the goal — the
    /// cue to hand the segment to A* so it can execute the launch.
    fn jump_link_ahead(&self, from: Vec3) -> bool {
        let Some(goal) = self.final_goal else {
            return false;
        };
        let to_goal = goal - from;
        if to_goal.length_squared() < 1.0 {
            return false;
        }
        let to_goal = to_goal.normalize();
        let g = &self.sub.graph;
        let Some(n) = g.nearest(&[from.x, from.y, from.z]) else {
            return false;
        };
        if (Vec3::from(g.node_pos(n)) - from).length() > TRIGGER_DIST {
            return false; // not actually at this node yet
        }
        g.neighbors(n).iter().any(|&(to, _)| {
            if !matches!(g.edge_kind(n, to), EdgeKind::Jump { .. }) {
                return false;
            }
            let jdir = Vec3::from(g.node_pos(to)) - Vec3::from(g.node_pos(n));
            jdir.length_squared() > 1.0 && jdir.normalize().dot(to_goal) > GOALWARD_COS
        })
    }

    /// True if the bot is near a graph node that owns a swim edge (or is itself a water node) —
    /// the cue to hand the segment to A* so it can execute the dive/swim/climb-out (Plan 40).
    /// Unlike jump links this is NOT goal-ward gated: a swim route is non-monotonic (you must
    /// dive DOWN, away from a goal that's above, before surfacing), so any nearby swim link
    /// hands control to A*, which owns the only water-aware plan.
    fn swim_link_ahead(&self, from: Vec3) -> bool {
        let g = &self.sub.graph;
        let Some(n) = g.nearest(&[from.x, from.y, from.z]) else {
            return false;
        };
        if (Vec3::from(g.node_pos(n)) - from).length() > TRIGGER_DIST {
            return false;
        }
        g.is_water_node(n) || g.neighbors(n).iter().any(|&(to, _)| g.is_swim_edge(n, to))
    }
}

impl HybridSegment {
    /// Give the navmesh the goal and report who should drive: the navmesh when it has a
    /// usable plan, otherwise A\* (Plan 76 T2).
    ///
    /// The navmesh is the open-space driver, but the fleet-built mesh models walkable floor and
    /// drops only — no lifts, trains, ladders or teleporters — so for a goal on another level
    /// it often has no route at all (q2dm3: 191 of 364 spawn→item pairs). The A\* graph has
    /// those edges. Until Plan 75 T6 this case was masked: bogus level-ground jump edges made
    /// `jump_link_ahead` true almost everywhere, so A\* drove most of the time by accident.
    /// With them gone the navmesh kept legs it could not route and the bot was left with no
    /// pursue point — live on q2dm3 that was 54 % of main-brain ticks, up from 27 %.
    fn navmesh_or_blind(&mut self, goal: &NavGoal, from: Vec3) -> Backend {
        self.sub
            .navmesh
            .set_goal(goal_to_pos(&self.sub.graph, goal), from);
        if self.sub.navmesh.planned_len().is_some() {
            Backend::Navmesh
        } else {
            self.mesh_blind = MESH_BLIND_HOLD;
            Backend::Astar
        }
    }
}

impl Navigator for HybridSegment {
    fn set_goal(&mut self, goal: NavGoal, from: Vec3) {
        self.final_goal = Some(goal_key(&self.sub.graph, &goal));
        // Hand a segment to A* for either a goal-ward jump link or any nearby swim link (Plan 40).
        let near_link = self.jump_link_ahead(from) || self.swim_link_ahead(from);
        // An edge only A* can execute, already under way: a jump, a swim, or a ride. The ride
        // is new with Plan 76 T2 — until A* could own a whole leg it never reached one here.
        let astar_committed = self.sub.astar.current_edge_is_jump()
            || self.sub.astar.current_edge_is_swim()
            || self.sub.astar.current_edge_is_ride();
        self.mesh_blind = self.mesh_blind.saturating_sub(1);
        self.active = match self.active {
            // Open space — switch to A* when a jump/swim link is right here.
            Backend::Navmesh if near_link => Backend::Astar,
            Backend::Navmesh => self.navmesh_or_blind(&goal, from),
            // Executing a jump/swim/ride, or holding a leg the navmesh could not route.
            Backend::Astar if astar_committed || near_link || self.mesh_blind > 0 => Backend::Astar,
            // A* is done with its segment: back to the navmesh — if it can route from here.
            Backend::Astar => {
                // Drop whatever plan the navmesh still holds: it was made from wherever the
                // bot was when A* took over, which may be a lift ride away.
                self.sub.navmesh.force_replan();
                self.navmesh_or_blind(&goal, from)
            }
        };
        if self.active == Backend::Astar {
            self.sub.astar.set_goal(goal, from);
        }
    }

    fn update(&mut self, pos: Vec3, cm: Option<&CollisionModel>) -> bool {
        match self.active {
            Backend::Astar => self.sub.astar.update(pos, cm),
            Backend::Navmesh => self.sub.navmesh.update(pos, cm),
        }
    }

    fn pursue_target(&self, from: Vec3) -> Option<Vec3> {
        match self.active {
            Backend::Astar => self.sub.astar.pursue_target(from),
            Backend::Navmesh => self.sub.navmesh.pursue_target(from),
        }
    }

    fn pursue_target_safe(&self, from: Vec3, cm: &CollisionModel) -> Option<Vec3> {
        match self.active {
            Backend::Astar => self.sub.astar.pursue_target_safe(from, cm),
            Backend::Navmesh => self.sub.navmesh.pursue_target_safe(from, cm),
        }
    }

    fn current_edge_is_jump(&self) -> bool {
        match self.active {
            Backend::Astar => self.sub.astar.current_edge_is_jump(),
            Backend::Navmesh => false,
        }
    }

    fn current_edge_is_swim(&self) -> bool {
        match self.active {
            Backend::Astar => self.sub.astar.current_edge_is_swim(),
            Backend::Navmesh => false,
        }
    }

    fn current_edge_is_ride(&self) -> bool {
        match self.active {
            Backend::Astar => self.sub.astar.current_edge_is_ride(),
            Backend::Navmesh => false,
        }
    }

    fn current_ride_info(&self) -> Option<world::RideInfo> {
        match self.active {
            Backend::Astar => self.sub.astar.current_ride_info(),
            Backend::Navmesh => None,
        }
    }

    fn force_replan(&mut self) {
        match self.active {
            Backend::Astar => self.sub.astar.force_replan(),
            Backend::Navmesh => self.sub.navmesh.force_replan(),
        }
    }

    fn blacklist_waypoint_if_blocked(&mut self, pos: Vec3, cm: &CollisionModel) {
        match self.active {
            Backend::Astar => self.sub.astar.blacklist_waypoint_if_blocked(pos, cm),
            Backend::Navmesh => self.sub.navmesh.blacklist_waypoint_if_blocked(pos, cm),
        }
    }

    fn current_waypoint(&self) -> Option<usize> {
        match self.active {
            Backend::Astar => self.sub.astar.current_waypoint(),
            Backend::Navmesh => Navigator::current_waypoint(&self.sub.navmesh),
        }
    }

    fn current_waypoint_pos(&self) -> Option<[f32; 3]> {
        match self.active {
            Backend::Astar => Navigator::current_waypoint_pos(&self.sub.astar),
            Backend::Navmesh => Navigator::current_waypoint_pos(&self.sub.navmesh),
        }
    }

    fn smooth_with_cm(&mut self, cm: &CollisionModel, from: Vec3) {
        if self.active == Backend::Astar {
            self.sub.astar.smooth_with_cm(cm, from);
        }
    }

    fn set_risk_overlay(&mut self, overlay: Vec<f32>) {
        self.sub.astar.set_risk_overlay(overlay);
    }

    fn goal_abandoned(&self) -> bool {
        self.active == Backend::Astar && self.sub.astar.goal_abandoned()
    }

    fn speed_scale(&self, pos: Vec3) -> f32 {
        match self.active {
            Backend::Astar => self.sub.astar.speed_scale(pos),
            Backend::Navmesh => self.sub.navmesh.speed_scale(pos),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_to_astar_when_a_goalward_jump_link_is_underfoot() {
        // A(0)→B(1) is a jump link pointing +x; the goal is further along +x.
        let g = Arc::new(NavGraph::from_raw_with_jumps(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, -40.0], [200.0, 0.0, -40.0]],
            vec![vec![(1, 100.0)], vec![(2, 100.0)], vec![]],
            vec![(0, 1, 0.0)],
        ));
        let mut d = HybridSegment::new(g, Arc::new(NavMesh::empty()), 16.0);
        // Standing on node A, goal at node C (+x) → the A→B jump is goal-ward → A* takes over.
        d.set_goal(NavGoal::Waypoint(2), Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(
            d.active,
            Backend::Astar,
            "goal-ward jump link hands off to A*"
        );
        // A* now plans through the jump edge. As of Plan 75 T13 its `current_edge_is_jump`
        // fires immediately after `set_goal` — `commit_path` re-anchors `prev_waypoint` —
        // so the first-edge timing caveat this comment used to carry is gone.
        assert_eq!(
            d.current_waypoint(),
            Some(1),
            "A* heads for the jump landing node"
        );
    }

    /// Two 4-cell islands (cells 16 u, origin z = 24) with a 4-cell gap of void between them:
    /// the navmesh routes within an island and has NO route across. Returned with a graph whose
    /// nodes sit on the islands and whose walk edges DO cross — standing in for the lift, train
    /// or ladder that the fleet-built navmesh never contains.
    fn two_islands() -> (Arc<NavGraph>, Arc<NavMesh>) {
        let nx = 12;
        let mut columns = vec![Vec::new(); nx];
        for (ix, c) in columns.iter_mut().enumerate() {
            if !(4..8).contains(&ix) {
                *c = vec![24.0];
            }
        }
        let hf = world::Heightfield {
            cell_size: 16.0,
            nx,
            ny: 1,
            min: [0.0, 0.0],
            columns,
        };
        let mesh = Arc::new(NavMesh::build(&hf, 18.0, None));
        // Nodes: 0 and 1 on the west island, 2 and 3 on the east one.
        let graph = Arc::new(NavGraph::from_raw(
            vec![
                [8.0, 8.0, 24.0],
                [56.0, 8.0, 24.0],
                [136.0, 8.0, 24.0],
                [184.0, 8.0, 24.0],
            ],
            vec![
                vec![(1, 48.0)],
                vec![(0, 48.0), (2, 80.0)],
                vec![(1, 80.0), (3, 48.0)],
                vec![(2, 48.0)],
            ],
        ));
        (graph, mesh)
    }

    #[test]
    fn stays_on_navmesh_in_open_space() {
        // The navmesh can route this goal and there is no jump edge → it keeps the leg.
        // (This test used to pass an EMPTY mesh and assert `Navmesh` — pinning "stay on a
        // backend that has no route", which is the Plan 76 bug.)
        let (g, mesh) = two_islands();
        let mut d = HybridSegment::new(g, mesh, 0.0);
        let from = Vec3::new(8.0, 8.0, 24.0);
        d.set_goal(NavGoal::Waypoint(1), from);
        assert_eq!(d.active, Backend::Navmesh);
        assert!(
            d.pursue_target(from).is_some(),
            "the navmesh has a plan to follow"
        );
    }

    #[test]
    fn astar_takes_the_leg_when_the_navmesh_has_no_route() {
        // Plan 76 T2. The goal is on the other island: no navmesh route, but the graph has
        // one. Before the fix the navmesh kept the leg and `pursue_target` was `None` — the
        // bot steered a free heading and paced in place.
        let (g, mesh) = two_islands();
        let mut d = HybridSegment::new(g, mesh, 0.0);
        let from = Vec3::new(8.0, 8.0, 24.0);
        d.set_goal(NavGoal::Waypoint(3), from);
        assert_eq!(d.active, Backend::Astar, "no mesh route → A* owns the leg");
        assert!(
            d.pursue_target(from).is_some(),
            "and it has a pursue point, so the bot is not left pathless"
        );
    }

    #[test]
    fn a_blind_leg_returns_to_the_navmesh_once_it_can_route_again() {
        // Round trip, and the hold: A* carried the bot onto the goal's island. The navmesh
        // can route from here, but A* keeps the leg for MESH_BLIND_HOLD ticks so the two
        // backends cannot flap on a boundary; after that the navmesh takes over again.
        let (g, mesh) = two_islands();
        let mut d = HybridSegment::new(g, mesh, 0.0);
        d.set_goal(NavGoal::Waypoint(3), Vec3::new(8.0, 8.0, 24.0));
        assert_eq!(d.active, Backend::Astar);
        let across = Vec3::new(136.0, 8.0, 24.0);
        for _ in 0..MESH_BLIND_HOLD - 1 {
            d.set_goal(NavGoal::Waypoint(3), across);
            assert_eq!(d.active, Backend::Astar, "held while the timer runs");
        }
        d.set_goal(NavGoal::Waypoint(3), across);
        d.set_goal(NavGoal::Waypoint(3), across);
        assert_eq!(
            d.active,
            Backend::Navmesh,
            "the mesh can route from the goal's island → it takes the leg back"
        );
        assert!(d.pursue_target(across).is_some());
    }

    #[test]
    fn a_blind_leg_stays_on_astar_while_the_navmesh_still_has_no_route() {
        // The hold expiring must not hand the leg to a backend that still cannot route.
        let (g, mesh) = two_islands();
        let mut d = HybridSegment::new(g, mesh, 0.0);
        let from = Vec3::new(8.0, 8.0, 24.0);
        for _ in 0..MESH_BLIND_HOLD * 3 {
            d.set_goal(NavGoal::Waypoint(3), from);
            assert_eq!(d.active, Backend::Astar);
            assert!(d.pursue_target(from).is_some());
        }
    }
}
