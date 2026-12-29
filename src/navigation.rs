#[cfg(feature = "renzora")]
pub mod authoring;

use crate::{
    GameState,
    access::ZoneAccess,
    assets::GameDefinition,
    gameplay::{GameStep, Session},
    origins::{ContentId, NativePathNode, Traversal, ZoneId},
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap, HashSet, VecDeque},
    sync::OnceLock,
};
#[derive(Clone)]
struct Node {
    point: Vec3,
    zone: ZoneId,
    native: Option<NativePathNode>,
    exterior: bool,
}
impl Node {
    fn accessible(&self, access: &ZoneAccess) -> bool {
        self.exterior || self.zone.0 == "zone.unassigned" || access.reachable.contains(&self.zone)
    }

    fn disconnectable(&self, origin: Vec3, radius: f32) -> bool {
        self.native.is_some_and(|native| {
            let extent = Vec3::splat(radius + 266. * 0.0254);
            native.spawn_flags & 0x4100 == 0
                && (matches!(native.r#type, 17 | 18)
                    || (self.point.cmpge(origin - extent).all()
                        && self.point.cmple(origin + extent).all()))
        })
    }
}
// Keep the full endpoint records in the content catalog. Even ordinary walking
// edges otherwise reserve room for two markers and their eight strings.
#[derive(Clone, Copy)]
struct NativeTraversal {
    yaw: f32,
    disconnected: bool,
    walkers: bool,
    leapers: bool,
}
#[derive(Clone)]
struct Edge {
    to: usize,
    same_zone: bool,
    chamber_blocked: bool,
    prop_blocked: bool,
    traversal: Traversal,
    animation: Option<String>,
    blockers: Vec<ContentId>,
    cost: f32,
    native: Option<NativeTraversal>,
}

const TRAVERSAL_RADIUS_SQUARED: f32 = 0.8 * 0.8;
// A native negotiation marker can be anywhere within a standing zombie's
// 72-inch height. Its coordinates are not necessarily on the walking surface.
const NATIVE_TRAVERSAL_HEIGHT: f32 = 72. * 0.0254;

impl Edge {
    fn supports(&self, leaper: bool) -> bool {
        self.native
            .is_none_or(|link| if leaper { link.leapers } else { link.walkers })
    }

    fn at_start(&self, feet: Vec3, marker: Vec3) -> bool {
        let offset = marker - feet;
        if self.native.is_some() && (0.0..=NATIVE_TRAVERSAL_HEIGHT).contains(&offset.y) {
            offset.xz().length_squared() <= TRAVERSAL_RADIUS_SQUARED
        } else {
            offset.length_squared() <= TRAVERSAL_RADIUS_SQUARED
        }
    }
}

pub struct TraversalStep {
    pub start: Vec3,
    pub end: Vec3,
    pub alias: String,
    pub yaw: f32,
}
#[derive(Clone)]
pub struct Admission {
    pub position: Vec3,
    pub zone: ZoneId,
    pub source: String,
    pub rising: bool,
    pub find_flesh: bool,
    pub yaw: f32,
    pub desired_origin: Option<Vec3>,
}
#[derive(Resource, Default)]
pub struct Navigation {
    #[cfg(feature = "dev-tools")]
    pub(crate) selected_spawn: Option<usize>,
    nodes: Vec<Node>,
    nodes_by_x: OnceLock<Vec<usize>>,
    edges: Vec<Vec<Edge>>,
    walker_incoming: Vec<Vec<(usize, usize)>>,
    spawns: Vec<Admission>,
    entrances: Vec<crate::access::SpawnEntranceDefinition>,
    entrance_nodes: HashMap<ContentId, usize>,
    admissions: Vec<usize>,
    last_spawn: Option<usize>,
    // A fallback's closest reachable node depends on the exact target position.
    cache: HashMap<(usize, usize, bool), (Vec3, Option<Vec3>)>,
    order: VecDeque<(usize, usize, bool)>,
    search: RouteSearch,
    pub revision: u32,
    // Each pair indexes edges[from][slot]. The adjacency lists never reorder.
    blocked_paths: HashMap<Entity, Vec<(usize, usize)>>,
}
#[derive(Default)]
struct RouteSearch {
    costs: Vec<f32>,
    previous: Vec<usize>,
    open: BinaryHeap<Work>,
    reachable: Vec<bool>,
    pending: Vec<usize>,
}
#[derive(Clone, Copy)]
struct Work {
    cost: f32,
    node: usize,
}
impl PartialEq for Work {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.node == other.node
    }
}
impl Eq for Work {}
impl PartialOrd for Work {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Work {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.node.cmp(&self.node))
    }
}
#[test]
fn disconnected_native_markers_stay_blocked_on_the_runtime_graph() {
    use bevy::ecs::system::RunSystemOnce;

    let mut game = crate::test_support::GAME.clone();
    let marker = game
        .content
        .navigation_links
        .iter_mut()
        .find(|link| link.from.0 == "node.native.2162" && link.to.0 == "node.native.2161")
        .unwrap()
        .negotiation
        .as_mut()
        .unwrap();
    marker.disconnect_count = 2;
    let mut world = World::new();
    world.insert_resource(game);
    world.init_resource::<Navigation>();
    world.run_system_once(reset).unwrap();
    let nav = world.resource::<Navigation>();
    let mut access = ZoneAccess::default();
    access
        .reachable
        .extend(nav.nodes.iter().map(|n| n.zone.clone()));
    let feet = nav.nodes[2162].point.with_y(-5.2832);
    assert!(
        nav.traversal(feet, nav.nodes[2161].point, &access)
            .is_none()
    );
}

#[test]
fn raised_jump_markers_accept_grounded_zombies_on_the_same_floor() {
    use bevy::ecs::system::RunSystemOnce;

    let game = crate::test_support::GAME.clone();
    let mut world = World::new();
    world.insert_resource(game);
    world.init_resource::<Navigation>();
    world.run_system_once(reset).unwrap();
    let mut nav = world.resource_mut::<Navigation>();
    let mut access = ZoneAccess::default();
    access
        .reachable
        .extend(nav.nodes.iter().map(|n| n.zone.clone()));

    // Floor elevations at the bunker and chamber jumps and the east and
    // west scaffold approaches to the Pack-a-Punch walkways.
    for (from, to, floor_y, alias) in [
        (2162, 2161, -5.2832, "zm_jump_down_127"),
        (1617, 1616, -7.2136, "zm_jump_down_96"),
        (624, 625, 7.2644, "zm_scaffold_72"),
        (630, 631, 7.3152, "zm_scaffold_72"),
    ] {
        let marker = nav.nodes[from].point;
        let landing = nav.nodes[to].point;
        let feet = marker.with_y(floor_y);
        assert!(marker.distance(feet) > 0.8);
        assert_eq!(nav.destination(feet, landing, &access), landing);
        let step = nav.traversal(feet, landing, &access).unwrap();
        assert_eq!(step.alias, alias);
        if from == 2162 {
            assert_eq!(step.yaw, std::f32::consts::FRAC_PI_2);
        }
        assert_eq!(step.start, marker);
        assert_eq!(step.end, landing);
        assert!(nav.traversal(feet + Vec3::Z, landing, &access).is_none());
        assert!(
            nav.traversal(marker - Vec3::Y * 3., landing, &access)
                .is_none()
        );
        nav.edges[from]
            .iter_mut()
            .find(|edge| edge.to == to)
            .unwrap()
            .chamber_blocked = true;
        assert!(nav.traversal(feet, landing, &access).is_none());
    }
}

impl Navigation {
    /// Multiplayer paths use the same directed graph without gameplay-zone
    /// locks. Disconnected links and animated traversals such as window vaults
    /// are not walkable edges.
    pub(crate) fn from_walkable_paths(bytes: &[u8]) -> Result<Self, String> {
        let (source, ids) = crate::origins::navigation::PathData::read(bytes)?;
        let mut nodes = Vec::with_capacity(source.nodes.len());
        let mut edges = Vec::with_capacity(source.nodes.len());
        for node in source.nodes {
            nodes.push(Node {
                point: Vec3::from_array(node.position()),
                zone: ZoneId("zone.unassigned".into()),
                native: Some(node.native()),
                exterior: false,
            });
            edges.push(
                node.links
                    .into_iter()
                    .filter(|link| link.disconnect_count == 0 && link.negotiation == 0)
                    .map(|link| Edge {
                        to: ids[&link.target],
                        same_zone: true,
                        chamber_blocked: false,
                        prop_blocked: false,
                        traversal: Traversal::Walk,
                        animation: None,
                        blockers: Vec::new(),
                        cost: link.cost(),
                        native: None,
                    })
                    .collect(),
            );
        }
        Ok(Self {
            nodes,
            edges,
            ..default()
        })
    }

    fn index_approaches(&mut self, filter_spawns: bool) {
        // One-way drops make incoming and outgoing window paths asymmetric.
        let entrances: HashSet<_> = self.entrance_nodes.values().copied().collect();
        let mut incoming = vec![Vec::new(); self.nodes.len()];
        for (from, edges) in self.edges.iter().enumerate() {
            for (slot, edge) in edges.iter().enumerate() {
                incoming[edge.to].push((from, slot));
            }
        }
        let mut pending = self.entrance_nodes.values().copied().collect::<Vec<_>>();
        while let Some(from) = pending.pop() {
            if self.nodes[from].exterior {
                continue;
            }
            self.nodes[from].exterior = true;
            for &(previous, slot) in &incoming[from] {
                if !entrances.contains(&previous)
                    || matches!(self.edges[previous][slot].traversal, Traversal::Walk)
                {
                    pending.push(previous);
                }
            }
        }
        if filter_spawns {
            self.walker_incoming = incoming;
        }
    }

    fn invalidate(&mut self) {
        self.cache.clear();
        self.order.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    // Victis path data does not carry the connection IDs of doors and
    // breakable clips. Test the space a walker needs, including links whose
    // endpoints both lie outside the closed brush.
    fn paths_through(&self, pose: &Transform, shape: &Collider) -> Vec<(usize, usize)> {
        const RADIUS: f32 = 15. * 0.0254;
        let bounds = shape.aabb(pose.translation, pose.rotation, 0.);
        let offset = Vec3::Y * (33. * 0.0254);
        let low = bounds.min - Vec3::splat(RADIUS) - offset;
        let high = bounds.max + Vec3::splat(RADIUS) - offset;
        let mut blocked = Vec::new();
        for (from, edges) in self.edges.iter().enumerate() {
            let a = self.nodes[from].point;
            for (slot, edge) in edges.iter().enumerate() {
                let b = self.nodes[edge.to].point;
                if a.max(b).cmplt(low).any() || a.min(b).cmpgt(high).any() {
                    continue;
                }
                let path = Collider::capsule_endpoints(RADIUS, Vec3::ZERO, b - a);
                if avian3d::collision::collider::contact_query::intersection_test(
                    shape,
                    pose.translation,
                    pose.rotation,
                    &path,
                    a + offset,
                    Quat::IDENTITY,
                )
                .unwrap_or(false)
                {
                    blocked.push((from, slot));
                }
            }
        }
        blocked
    }

    pub(crate) fn block_clips<'a>(
        &mut self,
        owner: Entity,
        clips: impl Iterator<Item = (&'a Transform, &'a Collider)>,
    ) {
        let blocked: Vec<_> = clips
            .flat_map(|(pose, shape)| self.paths_through(pose, shape))
            .collect();
        self.replace_blocked_paths(owner, Some(blocked));
    }

    fn replace_blocked_paths(&mut self, owner: Entity, blocked: Option<Vec<(usize, usize)>>) {
        let blocked = blocked.filter(|paths| !paths.is_empty());
        if self.blocked_paths.get(&owner) == blocked.as_ref() {
            return;
        }
        if let Some(previous) = self.blocked_paths.remove(&owner) {
            for (from, slot) in previous {
                self.edges[from][slot].prop_blocked = false;
            }
        }
        if let Some(paths) = blocked {
            self.blocked_paths.insert(owner, paths);
        }
        // Other owners can still block a link this owner just released.
        for &(from, slot) in self.blocked_paths.values().flatten() {
            self.edges[from][slot].prop_blocked = true;
        }
        self.invalidate();
    }

    pub(crate) fn disconnect_paths(
        &mut self,
        owner: Entity,
        origin: Vec3,
        radius: f32,
        spatial: &SpatialQuery,
    ) -> bool {
        if self.nodes.is_empty() || self.nodes.iter().any(|node| node.native.is_none()) {
            return false;
        }
        let shape = Collider::cuboid(30. * 0.0254, 30. * 0.0254, 30. * 0.0254);
        let filter = crate::environment::actor_solids([]);
        let mut blocked = Vec::new();
        for (from, node) in self.nodes.iter().enumerate() {
            if !node.disconnectable(origin, radius) {
                continue;
            }
            let start = node.point + Vec3::Y * (33. * 0.0254);
            for (slot, edge) in self.edges[from].iter().enumerate() {
                let delta = self.nodes[edge.to].point - node.point;
                let hit = if let Ok(direction) = Dir3::new(delta) {
                    spatial
                        .cast_shape_predicate(
                            &shape,
                            start,
                            Quat::IDENTITY,
                            direction,
                            &ShapeCastConfig::from_max_distance(delta.length()),
                            &filter,
                            &|entity| entity == owner,
                        )
                        .is_some()
                } else {
                    crate::environment::any_overlap(
                        spatial,
                        &shape,
                        start,
                        Quat::IDENTITY,
                        &filter,
                        |hit| hit == owner,
                    )
                };
                if hit {
                    blocked.push((from, slot));
                }
            }
        }
        self.replace_blocked_paths(owner, Some(blocked));
        true
    }

    pub(crate) fn connect_paths(&mut self, owner: Entity) {
        self.replace_blocked_paths(owner, None);
    }

    pub fn refresh_chamber(
        &mut self,
        spatial: &SpatialQuery,
        walls: &std::collections::HashSet<Entity>,
    ) {
        let center = Vec3::new(262.636, -7.9756, 200.8124);
        for (from, edges) in self.edges.iter_mut().enumerate() {
            let a = self.nodes[from].point + Vec3::Y * 0.8;
            if (a - center).with_y(0.).length_squared() > 45.72_f32.powi(2) {
                continue;
            }
            for edge in edges {
                let b = self.nodes[edge.to].point + Vec3::Y * 0.8;
                let delta = b - a;
                edge.chamber_blocked = Dir3::new(delta).is_ok_and(|direction| {
                    spatial
                        .cast_ray_predicate(
                            a,
                            direction,
                            delta.length(),
                            true,
                            &crate::environment::solids([]),
                            &|entity| walls.contains(&entity),
                        )
                        .is_some()
                });
            }
        }
        self.invalidate();
    }

    fn node_order(&self) -> &[usize] {
        if self.nodes.is_empty() {
            return &[];
        }
        self.nodes_by_x.get_or_init(|| {
            // Elevator-local nodes form isolated paths in the moving car. Their
            // rest positions can be closer than the lobby floor on Die Rise.
            let mut order: Vec<_> = (0..self.nodes.len())
                .filter(|&i| !self.nodes[i].native.is_some_and(|n| n.on_elevator))
                .collect();
            order
                .sort_unstable_by(|&a, &b| self.nodes[a].point.x.total_cmp(&self.nodes[b].point.x));
            order
        })
    }

    pub(crate) fn entry_point(&self, game: &GameDefinition, id: &ContentId) -> Option<Vec3> {
        if let Some(&index) = self.entrance_nodes.get(id) {
            return Some(self.nodes[index].point);
        }
        game.content
            .navigation_nodes
            .iter()
            .find(|node| node.id == *id)
            .map(|node| Vec3::from_array(node.position))
    }

    fn nearest(&self, p: Vec3, access: &ZoneAccess, active: bool) -> Option<usize> {
        self.nearest_within(p, access, active, f32::INFINITY)
    }

    fn nearest_within(
        &self,
        p: Vec3,
        access: &ZoneAccess,
        active: bool,
        mut distance: f32,
    ) -> Option<usize> {
        let order = self.node_order();
        let split = order.partition_point(|&i| self.nodes[i].point.x < p.x);
        let mut best = None;
        for backwards in [true, false] {
            let mut side = if backwards {
                &order[..split]
            } else {
                &order[split..]
            };
            while let Some((&index, rest)) = if backwards {
                side.split_last()
            } else {
                side.split_first()
            } {
                side = rest;
                let node = &self.nodes[index];
                if (node.point.x - p.x).powi(2) > distance {
                    break;
                }
                let offset = node.point - p;
                // A marker can sit at chest height. Once a walker is in reach of
                // a jump start, don't turn back toward a lower landing behind it.
                let candidate = if node.native.is_some_and(|native| {
                    let radius_squared = if active && native.r#type == 17 {
                        TRAVERSAL_RADIUS_SQUARED
                    } else {
                        (2. * 0.0254_f32).powi(2)
                    };
                    offset.xz().length_squared() <= radius_squared
                        && (0.0..=NATIVE_TRAVERSAL_HEIGHT).contains(&offset.y)
                }) {
                    offset.xz().length_squared()
                } else {
                    offset.length_squared()
                };
                if (candidate < distance || candidate == distance && best.is_none_or(|i| index < i))
                    // The church stairs have inbound-only nodes. A closed door
                    // can also disable every exit from an otherwise active node.
                    // Keep those as possible goals, never as route origins.
                    && (!active
                        || node.accessible(access)
                            && self.edges[index]
                                .iter()
                                .any(|edge| self.allowed_from_accessible(index, edge, access)))
                {
                    best = Some(index);
                    distance = candidate;
                }
            }
        }
        best
    }
    fn allowed(&self, from: usize, e: &Edge, access: &ZoneAccess) -> bool {
        self.nodes[from].accessible(access) && self.allowed_from_accessible(from, e, access)
    }

    // A search starts on an accessible node and only enqueues accessible
    // neighbors. Exterior approaches can be open even when their zone is shut.
    fn allowed_from_accessible(&self, from: usize, e: &Edge, access: &ZoneAccess) -> bool {
        debug_assert!(self.nodes[from].accessible(access));
        !e.chamber_blocked
            && !e.prop_blocked
            && e.native.is_none_or(|n| !n.disconnected)
            && (matches!(e.traversal, Traversal::Walk) || e.animation.is_some())
            && (e.same_zone && !self.nodes[from].exterior || self.nodes[e.to].accessible(access))
            && e.blockers.iter().all(|id| access.opened(id))
    }
    pub fn direct_allowed(&self, a: Vec3, b: Vec3, access: &ZoneAccess) -> bool {
        self.nearest(a, access, false)
            .zip(self.nearest(b, access, false))
            .is_some_and(|(a, b)| {
                self.nodes[a].accessible(access)
                    && (a == b
                        || self.edges[a].iter().any(|edge| {
                            edge.to == b
                                && matches!(edge.traversal, Traversal::Walk)
                                && self.allowed_from_accessible(a, edge, access)
                        }))
            })
    }
    pub fn destination(&mut self, position: Vec3, target: Vec3, access: &ZoneAccess) -> Vec3 {
        self.walk_destination(position, target, None, access)
    }
    pub(crate) fn walk_destination(
        &mut self,
        position: Vec3,
        target: Vec3,
        current: Option<Vec3>,
        access: &ZoneAccess,
    ) -> Vec3 {
        self.chase_destination(position, target, current, access, false, |_| false)
    }
    pub(crate) fn chase_destination(
        &mut self,
        position: Vec3,
        target: Vec3,
        current: Option<Vec3>,
        access: &ZoneAccess,
        leaper: bool,
        blocked: impl FnOnce(Vec3) -> bool,
    ) -> Vec3 {
        let Some(goal) = self.nearest(target, access, false) else {
            return position;
        };
        self.walk_to(
            position,
            goal,
            Some(target),
            current,
            access,
            leaper,
            blocked,
        )
    }
    pub(crate) fn entrance_destination(
        &mut self,
        position: Vec3,
        entrance: &crate::access::SpawnEntranceDefinition,
        current: Option<Vec3>,
        access: &ZoneAccess,
        blocked: impl FnOnce(Vec3) -> bool,
    ) -> Vec3 {
        let Some(&goal) = self.entrance_nodes.get(&entrance.node) else {
            return position;
        };
        self.walk_to(position, goal, None, current, access, false, blocked)
    }
    fn walk_to(
        &mut self,
        position: Vec3,
        goal: usize,
        target: Option<Vec3>,
        current: Option<Vec3>,
        access: &ZoneAccess,
        leaper: bool,
        blocked: impl FnOnce(Vec3) -> bool,
    ) -> Vec3 {
        let Some(start) = self.nearest(position, access, true) else {
            return position;
        };
        let exact = target.is_none();
        let target = target.unwrap_or(self.nodes[goal].point);
        let (point, fallback) = self.route(start, goal, target, access, leaper);
        if fallback && exact {
            return position;
        }
        // A nearby one-way node can become nearest halfway down a valid walk.
        // Do not turn around to reach a node whose next step is the very same
        // waypoint we're already walking towards (e.g. 978 -> 331 at the dig).
        if !fallback
            && let Some(current) = current
            && (current - position).xz().dot((point - position).xz()) < 0.
            && let Some(back) = self.edges[start].iter().find_map(|edge| {
                (matches!(edge.traversal, Traversal::Walk) && self.nodes[edge.to].point == point)
                    .then_some(edge.to)
            })
            && let Some(ahead) = self.edges[back].iter().find_map(|edge| {
                (matches!(edge.traversal, Traversal::Walk)
                    && self.nodes[edge.to].point.distance_squared(current) < 0.0001
                    && self.allowed(back, edge, access))
                .then_some(edge.to)
            })
            && (self
                .route(back, goal, target, access, leaper)
                .0
                .distance_squared(current)
                < 0.0001
                || self.nodes[ahead]
                    .native
                    .is_some_and(|node| node.r#type == 17)
                    && {
                        // A parallel takeoff may now be cheaper from behind us.
                        // Finish approaching this one if it still leads to the goal.
                        let (next, fallback) = self.route(ahead, goal, target, access, leaper);
                        !fallback
                            && self.edges[ahead].iter().any(|edge| {
                                !matches!(edge.traversal, Traversal::Walk)
                                    && self.nodes[edge.to].point == next
                            })
                    })
        {
            return current;
        }
        let next = self.approach(position, start, point);
        // Finish a turn before taking a shortcut through a rail or a wall.
        if let Some(previous) = current
            && previous.distance_squared(next) > 0.001
            && previous.xz().distance_squared(position.xz()) > 0.05_f32.powi(2)
            && let Some(turn) = self.nearest(previous, access, true)
            && self.nodes[turn].point.distance_squared(previous) < 0.001
            && self.edges[turn].iter().any(|edge| {
                matches!(edge.traversal, Traversal::Walk)
                    && self.nodes[edge.to].point.distance_squared(next) < 0.001
                    && self.allowed_from_accessible(turn, edge, access)
            })
            && blocked(next)
        {
            previous
        } else {
            next
        }
    }
    fn approach(&self, position: Vec3, start: usize, point: Vec3) -> Vec3 {
        if self.edges[start].iter().any(|edge| {
            !matches!(edge.traversal, Traversal::Walk)
                && self.nodes[edge.to].point == point
                && !edge.at_start(position, self.nodes[start].point)
        }) {
            self.nodes[start].point
        } else {
            point
        }
    }
    pub(crate) fn entrance_traversal(
        &self,
        position: Vec3,
        entrance: &crate::access::SpawnEntranceDefinition,
        access: &ZoneAccess,
    ) -> Option<TraversalStep> {
        let from = *self.entrance_nodes.get(&entrance.node)?;
        // A window can be a few metres away around the outside of a wall.
        // Stay on its approach path until we reach the actual entry marker.
        self.edges[from].iter().find_map(|edge| {
            if matches!(edge.traversal, Traversal::Walk)
                || !edge.at_start(position, self.nodes[from].point)
                || !self.allowed(from, edge, access)
            {
                return None;
            }
            Some(TraversalStep {
                start: self.nodes[from].point,
                end: self.nodes[edge.to].point,
                alias: edge.animation.clone()?,
                yaw: edge.native?.yaw,
            })
        })
    }
    fn route(
        &mut self,
        start: usize,
        goal: usize,
        target: Vec3,
        access: &ZoneAccess,
        leaper: bool,
    ) -> (Vec3, bool) {
        if start == goal {
            return if self.nodes[goal].accessible(access) {
                (target, false)
            } else {
                (self.nodes[start].point, true)
            };
        }
        if let Some((point, fallback_target)) = self.cache.get(&(start, goal, leaper)).copied()
            && fallback_target.is_none_or(|old| old == target)
        {
            return (point, fallback_target.is_some());
        }
        let mut search = std::mem::take(&mut self.search);
        let RouteSearch {
            costs,
            previous,
            open,
            ..
        } = &mut search;
        costs.resize(self.nodes.len(), f32::INFINITY);
        costs.fill(f32::INFINITY);
        previous.resize(self.nodes.len(), usize::MAX);
        previous.fill(usize::MAX);
        open.clear();
        let mut best = start;
        costs[start] = 0.;
        open.push(Work {
            cost: 0.,
            node: start,
        });
        while let Some(Work { cost, node }) = open.pop() {
            if cost > costs[node] {
                continue;
            }
            if self.nodes[node].point.distance_squared(target)
                < self.nodes[best].point.distance_squared(target)
            {
                best = node;
            }
            if node == goal {
                best = node;
                break;
            }
            for edge in &self.edges[node] {
                let next = cost + edge.cost;
                if next < costs[edge.to]
                    && edge.supports(leaper)
                    && self.allowed_from_accessible(node, edge, access)
                {
                    costs[edge.to] = next;
                    previous[edge.to] = node;
                    open.push(Work {
                        cost: next,
                        node: edge.to,
                    });
                }
            }
        }
        let fallback = best != goal;
        let mut node = best;
        while previous[node] != start && previous[node] != usize::MAX {
            node = previous[node];
        }
        self.search = search;
        let point = self.nodes[node].point;
        let key = (start, goal, leaper);
        if self
            .cache
            .insert(key, (point, fallback.then_some(target)))
            .is_none()
        {
            self.order.push_back(key);
            if self.order.len() > 512
                && let Some(old) = self.order.pop_front()
            {
                self.cache.remove(&old);
            }
        }
        (point, fallback)
    }
    pub fn traversal(
        &self,
        position: Vec3,
        destination: Vec3,
        access: &ZoneAccess,
    ) -> Option<TraversalStep> {
        let from = self.nearest_within(
            position,
            access,
            true,
            TRAVERSAL_RADIUS_SQUARED + NATIVE_TRAVERSAL_HEIGHT.powi(2),
        )?;
        let edge = self.edges[from].iter().find(|edge| {
            !matches!(edge.traversal, Traversal::Walk)
                && edge.at_start(position, self.nodes[from].point)
                && self.nodes[edge.to].point.distance_squared(destination) < 0.25
                && self.allowed(from, edge, access)
        })?;
        let start = self.nodes[from].point;
        let end = self.nodes[edge.to].point;
        let delta = end - start;
        Some(TraversalStep {
            start,
            end,
            alias: edge.animation.clone()?,
            yaw: edge
                .native
                .map_or_else(|| (-delta.z).atan2(delta.x), |n| n.yaw),
        })
    }
    pub fn alternate(&self, position: Vec3, target: Vec3, old: Vec3, access: &ZoneAccess) -> Vec3 {
        self.nearest(position, access, true)
            .and_then(|start| {
                self.edges[start]
                    .iter()
                    .filter(|e| {
                        e.supports(false)
                            && self.allowed(start, e, access)
                            && self.nodes[e.to].point.distance_squared(old) > 0.25
                    })
                    .min_by(|a, b| {
                        self.nodes[a.to]
                            .point
                            .distance_squared(target)
                            .total_cmp(&self.nodes[b.to].point.distance_squared(target))
                    })
                    .map(|e| self.approach(position, start, self.nodes[e.to].point))
            })
            .unwrap_or(position)
    }
    #[cfg(feature = "dev-tools")]
    pub(crate) fn spawn_candidates(&self) -> impl Iterator<Item = (usize, &Admission)> {
        self.admissions
            .iter()
            .filter_map(|&i| self.spawns.get(i).map(|s| (i, s)))
    }
    #[cfg(feature = "dev-tools")]
    pub(crate) fn select_spawn(&mut self, index: usize) -> Result<(), String> {
        if self.selected_spawn.is_some() || !self.admissions.contains(&index) {
            return Err("Spawn candidate is unavailable or a selection is already pending".into());
        }
        self.selected_spawn = Some(index);
        Ok(())
    }
    pub fn choose_spawn(
        &mut self,
        session: &mut Session,
        preferred: impl Fn(&Admission) -> bool,
    ) -> Option<&Admission> {
        let index = self.admissions[session.spawn_index(self.admissions.len())?];
        #[cfg(feature = "dev-tools")]
        if let Some(selected) = self.selected_spawn.take()
            && self.admissions.contains(&selected)
        {
            self.last_spawn = Some(selected);
            return self.spawns.get(selected);
        }
        // Give a repeated location one more roll. Keep the first choice when
        // there is no better active site, subject to the final clearance test.
        let mut chosen = index;
        if self.last_spawn == Some(index) || !preferred(&self.spawns[index]) {
            let mut candidates = self
                .admissions
                .iter()
                .copied()
                .filter(|&i| preferred(&self.spawns[i]));
            let count = candidates.clone().count();
            if count > 0 {
                chosen = candidates.nth(session.random() as usize % count)?;
            }
        }
        self.last_spawn = Some(chosen);
        self.spawns.get(chosen)
    }
    pub(crate) fn choose_entrance(
        &mut self,
        spawn: &Admission,
        spawner: &crate::access::ActorSpawnerDefinition,
        access: &ZoneAccess,
        session: &mut Session,
    ) -> Option<crate::access::SpawnEntranceDefinition> {
        let desired = spawn
            .desired_origin
            .or(spawner.desired_origin.map(Vec3::from_array));
        let origin = desired.unwrap_or(spawn.position);
        let goals = self.entrance_choices(spawn.position, origin, access);
        let first = goals[0]?;
        if desired.is_some() {
            return Some(first.clone());
        }
        let mut previous = Vec3::from_array(first.position).distance(spawn.position);
        let mut count = 1;
        for goal in goals.iter().skip(1).flatten() {
            let current = Vec3::from_array(goal.position).distance(spawn.position);
            if current - previous > 500. * 0.0254 {
                break;
            }
            previous = current;
            count += 1;
        }
        goals[session.random() as usize % count].cloned()
    }

    pub(crate) fn alternate_entrance(
        &mut self,
        position: Vec3,
        current: &crate::access::SpawnEntranceDefinition,
        access: &ZoneAccess,
    ) -> Option<crate::access::SpawnEntranceDefinition> {
        self.entrance_choices(position, position, access)
            .into_iter()
            .flatten()
            .find(|entrance| entrance.node != current.node)
            .cloned()
    }

    fn entrance_choices(
        &mut self,
        position: Vec3,
        origin: Vec3,
        access: &ZoneAccess,
    ) -> [Option<&crate::access::SpawnEntranceDefinition>; 3] {
        let Some(start) = self.nearest(position, access, true) else {
            return [None; 3];
        };
        let mut search = std::mem::take(&mut self.search);
        let RouteSearch {
            reachable, pending, ..
        } = &mut search;
        reachable.resize(self.nodes.len(), false);
        reachable.fill(false);
        reachable[start] = true;
        pending.clear();
        pending.push(start);
        while let Some(from) = pending.pop() {
            let entrance = self.entrance_nodes.values().any(|&node| node == from);
            for edge in &self.edges[from] {
                if (!entrance || matches!(edge.traversal, Traversal::Walk))
                    && !reachable[edge.to]
                    && edge.supports(false)
                    && self.allowed_from_accessible(from, edge, access)
                {
                    reachable[edge.to] = true;
                    pending.push(edge.to);
                }
            }
        }
        let mut goals: [Option<&crate::access::SpawnEntranceDefinition>; 3] = [None; 3];
        for entrance in &self.entrances {
            let Some(&from) = self.entrance_nodes.get(&entrance.node) else {
                continue;
            };
            if !reachable[from]
                || !self.edges[from].iter().any(|edge| {
                    !matches!(edge.traversal, Traversal::Walk)
                        && edge.supports(false)
                        && self.allowed(from, edge, access)
                })
            {
                continue;
            }
            let distance = Vec3::from_array(entrance.position).distance_squared(origin);
            if let Some(slot) = goals.iter().position(|goal| {
                goal.is_none_or(|goal| {
                    distance
                        .total_cmp(&Vec3::from_array(goal.position).distance_squared(origin))
                        .is_lt()
                })
            }) {
                goals[slot..].rotate_right(1);
                goals[slot] = Some(entrance);
            }
        }
        self.search = search;
        goals
    }
}
#[test]
fn multiplayer_routes_exclude_disconnected_links_and_animation_only_shortcuts() {
    let path = serde_json::json!({"nodes": [
        {"index": 87, "type": 1, "origin": [50, -100, 25], "spawnflags": 0,
         "animscript": "", "links": [{"target": 19, "fDist": 100., "flags": 0,
         "negotiationLink": 0, "disconnectCount": 0}]},
        {"index": 19, "type": 1, "origin": [50, 0, 25], "spawnflags": 0,
         "animscript": "", "links": [{"target": 87, "fDist": 100., "flags": 0,
         "negotiationLink": 0, "disconnectCount": 1},
         {"target": 71, "fDist": 25., "flags": 0, "negotiationLink": 1, "disconnectCount": 0}]},
        {"index": 71, "type": 18, "origin": [75, 0, 25], "spawnflags": 0,
         "animscript": "", "links": []}
    ]});
    let nav = Navigation::from_walkable_paths(&serde_json::to_vec(&path).unwrap()).unwrap();
    let access = ZoneAccess::default();
    let (a, b) = (nav.nodes[0].point, nav.nodes[1].point);
    assert!(a.distance(Vec3::new(1.27, 0.635, 2.54)) < 1e-5);
    assert!((nav.edges[0][0].cost - 2.54).abs() < 1e-5);
    assert!(nav.direct_allowed(a, b, &access));
    assert!(!nav.direct_allowed(b, a, &access));
    assert!(nav.edges[1].is_empty());
}

#[test]
fn walking_routes_respect_directed_links_and_authored_costs() {
    let mut nav = Navigation::default();
    let access = ZoneAccess::default();
    let [start, turn, end] = [Vec3::ZERO, Vec3::Z * 4., Vec3::X * 3.];
    for point in [start, turn, end] {
        nav.nodes.push(Node {
            point,
            zone: ZoneId("zone.unassigned".into()),
            native: None,
            exterior: false,
        });
    }
    let edge = |to, cost| Edge {
        to,
        cost,
        same_zone: true,
        traversal: Traversal::Walk,
        chamber_blocked: false,
        prop_blocked: false,
        animation: None,
        blockers: vec![],
        native: None,
    };
    nav.edges = vec![vec![edge(2, 10.), edge(1, 4.)], vec![edge(2, 5.)], vec![]];
    assert!(nav.direct_allowed(start, end, &access));
    assert!(!nav.direct_allowed(end, start, &access));
    assert_eq!(nav.destination(start, end, &access), turn);
    assert_eq!(nav.destination(turn, end, &access), end);
    assert_eq!(nav.route(2, 0, start, &access, false), (end, true));
}

#[test]
fn a_leaper_only_return_jump_does_not_open_the_hallway_to_walkers() {
    let mut nav = Navigation::default();
    let mut access = ZoneAccess::default();
    for (index, point) in [Vec3::ZERO, Vec3::new(2.6, -2., 6.5)]
        .into_iter()
        .enumerate()
    {
        let zone = ZoneId(format!("zone.{index}"));
        access.reachable.insert(zone.clone());
        nav.nodes.push(Node {
            point,
            zone,
            native: None,
            exterior: false,
        });
        nav.edges.push(vec![Edge {
            to: 1 - index,
            same_zone: false,
            chamber_blocked: false,
            prop_blocked: false,
            traversal: Traversal::Jump,
            animation: Some("gap".into()),
            blockers: vec![],
            cost: 0.381,
            native: Some(NativeTraversal {
                yaw: 0.,
                disconnected: false,
                walkers: index == 0,
                leapers: true,
            }),
        }]);
    }
    let upper = nav.nodes[0].point;
    let lower = nav.nodes[1].point;
    assert_eq!(nav.route(1, 0, upper, &access, true), (upper, false));
    assert_eq!(nav.route(1, 0, upper, &access, false), (lower, true));
    assert_eq!(nav.route(0, 1, lower, &access, false), (lower, false));
}

#[cfg(feature = "dev-tools")]
#[test]
fn explicit_spawn_lane_takes_precedence_over_a_second_roll() {
    let mut nav = Navigation::default();
    let mut session = Session::default();
    for i in 0..2 {
        nav.admissions.push(i);
        nav.spawns.push(Admission {
            position: Vec3::X * i as f32,
            zone: ZoneId("zone.start".into()),
            source: i.to_string(),
            rising: true,
            find_flesh: true,
            yaw: 0.,
            desired_origin: None,
        });
    }
    for _ in 0..2 {
        nav.select_spawn(0).unwrap();
        let site = nav
            .choose_spawn(&mut session, |s| s.position == Vec3::X)
            .unwrap();
        assert_eq!(site.position, Vec3::ZERO);
        assert_eq!(nav.last_spawn, Some(0));
    }
    assert_eq!(session.spawn_cursor, 2);
}

#[test]
fn buried_quick_revive_redirects_walkers_until_the_machine_disappears() {
    const INCH: f32 = crate::assets::SOURCE_UNIT_METERS;
    // Tunnel nodes 2385, 2300 and 2401. Only the direct link crosses the machine.
    let [start, detour, end] = [
        Vec3::new(-827., 328., 227.),
        Vec3::new(-888., 340., 304.),
        Vec3::new(-1004., 319.07, 234.),
    ]
    .map(|p| p * INCH);
    let mut nav = Navigation::default();
    for (i, point) in [start, detour, end].into_iter().enumerate() {
        nav.nodes.push(Node {
            point,
            zone: ZoneId("zone.unassigned".into()),
            native: None,
            exterior: false,
        });
        nav.edges.push(
            (0..3)
                .filter(|&to| to != i)
                .map(|to| Edge {
                    to,
                    same_zone: true,
                    chamber_blocked: false,
                    prop_blocked: false,
                    traversal: Traversal::Walk,
                    animation: None,
                    blockers: vec![],
                    cost: 1.,
                    native: None,
                })
                .collect(),
        );
    }
    let pose = Transform::from_translation(Vec3::new(-926.31, 288., 216.76) * INCH)
        .with_rotation(Quat::from_rotation_y(0.010471365));
    let shape = Collider::compound(vec![(
        Vec3::new(0., 42.79, 6.02) * INCH,
        Quat::IDENTITY,
        Collider::cuboid(49.45 * INCH, 85.26 * INCH, 35.48 * INCH),
    )]);
    let access = ZoneAccess::default();
    let owner = Entity::from_raw_u32(1).unwrap();
    assert_eq!(nav.destination(start, end, &access), end);
    nav.block_clips(owner, std::iter::once((&pose, &shape)));
    assert_eq!(nav.destination(start, end, &access), detour);
    assert_eq!(nav.destination(end, start, &access), detour);
    nav.connect_paths(owner);
    assert_eq!(nav.destination(start, end, &access), end);
    assert_eq!(nav.destination(end, start, &access), start);
}

#[test]
fn town_walkers_advance_past_the_landing_of_the_car_vault() {
    let mut nav = Navigation::default();
    let [landing, turn, goal] = [
        Vec3::new(29.87, -0.7366, -21.64),
        Vec3::new(30.07, 0., -20.62),
        Vec3::new(32.13, 0., -19.53),
    ];
    nav.nodes = [landing, turn, goal]
        .into_iter()
        .map(|point| Node {
            point,
            zone: ZoneId("zone.unassigned".into()),
            native: Some(NativePathNode {
                r#type: if point == landing { 18 } else { 1 },
                spawn_flags: 0,
                on_elevator: false,
            }),
            exterior: false,
        })
        .collect();
    nav.edges.resize(3, Vec::new());
    for from in 0..2 {
        nav.edges[from].push(Edge {
            to: from + 1,
            same_zone: true,
            chamber_blocked: false,
            prop_blocked: false,
            traversal: Traversal::Walk,
            animation: None,
            blockers: vec![],
            cost: 1.,
            native: None,
        });
    }
    let access = ZoneAccess::default();
    let feet = turn.with_y(-1.4);
    assert_eq!(nav.walk_destination(feet, goal, Some(turn), &access), goal);
    assert_eq!(nav.nearest(turn.with_y(-2.), &access, true), Some(0));
}

#[test]
fn fallback_tracks_a_moving_target_with_the_same_unreachable_goal_node() {
    let mut nav = Navigation::default();
    let start = Vec3::Z * 3.;
    nav.nodes = [start, Vec3::NEG_X, Vec3::X, Vec3::ZERO]
        .into_iter()
        .map(|point| Node {
            point,
            zone: ZoneId("zone.unassigned".into()),
            native: None,
            exterior: false,
        })
        .collect();
    nav.edges.resize(4, Vec::new());
    for to in [1, 2] {
        nav.edges[0].push(Edge {
            to,
            same_zone: true,
            chamber_blocked: false,
            prop_blocked: false,
            traversal: Traversal::Walk,
            animation: None,
            blockers: vec![],
            cost: 1.,
            native: None,
        });
    }
    let access = ZoneAccess::default();
    for side in [Vec3::NEG_X, Vec3::X, Vec3::NEG_X] {
        let target = side * 0.25;
        assert_eq!(nav.nearest(target, &access, false), Some(3));
        assert_eq!(nav.destination(start, target, &access), side);
    }
    assert_eq!(nav.order.len(), 1);
}

#[test]
fn the_east_walkway_does_not_send_a_walker_back_to_the_previous_node() {
    use bevy::ecs::system::RunSystemOnce;
    let game = crate::test_support::GAME.clone();
    let mut world = World::new();
    world.insert_resource(game);
    world.init_resource::<Navigation>();
    world.run_system_once(reset).unwrap();
    let mut nav = world.resource_mut::<Navigation>();
    let mut access = ZoneAccess::default();
    access
        .reachable
        .extend(nav.nodes.iter().map(|n| n.zone.clone()));
    access.open.extend(
        nav.edges
            .iter()
            .flatten()
            .flat_map(|edge| edge.blockers.iter().cloned()),
    );
    let [origin, next, goal] = [978, 331, 964].map(|i| nav.nodes[i].point);
    let middle = Vec3::new(14.224, 8.12, -2.2352);
    assert_eq!(nav.nearest(middle, &access, true), Some(977));
    assert_eq!(nav.destination(origin, goal, &access), next);
    assert_eq!(nav.walk_destination(middle, goal, None, &access), origin);
    for x in [14.55, 14.224, 13.85, 13.4] {
        assert_eq!(
            nav.walk_destination(middle.with_x(x), goal, Some(next), &access),
            next
        );
    }
    assert_eq!(
        nav.walk_destination(middle, origin, Some(next), &access),
        origin
    );
    nav.edges[978]
        .iter_mut()
        .find(|edge| edge.to == 331)
        .unwrap()
        .chamber_blocked = true;
    nav.invalidate();
    assert_ne!(
        nav.walk_destination(middle, goal, Some(next), &access),
        next
    );
}

pub struct NavigationPlugin;
impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Navigation>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                reset.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                refresh
                    .in_set(GameStep::EnemyIntent)
                    .before(crate::enemies::lifecycle)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn reset(
    mut nav: ResMut<Navigation>,
    definition: Res<GameDefinition>,
    players: Query<(), With<Player>>,
    doors: Query<(&crate::access::DoorBlocker, &Transform, &Collider)>,
) {
    if !players.is_empty() {
        return;
    }
    nav.cache.clear();
    nav.order.clear();
    nav.admissions.clear();
    nav.last_spawn = None;
    #[cfg(feature = "dev-tools")]
    {
        nav.selected_spawn = None;
    }
    nav.revision = 0;
    nav.blocked_paths.clear();
    if !nav.nodes.is_empty() {
        for edge in nav.edges.iter_mut().flatten() {
            edge.chamber_blocked = false;
            edge.prop_blocked = false;
        }
        return;
    }
    nav.nodes = definition
        .content
        .navigation_nodes
        .iter()
        .map(|source| Node {
            point: Vec3::from_array(source.position),
            zone: source.zone.clone(),
            native: source.native,
            exterior: false,
        })
        .collect();
    assert!(
        nav.nodes.iter().all(|node| node.point.is_finite()),
        "Navigation positions must be finite"
    );
    nav.node_order();
    let ids: HashMap<_, _> = definition
        .content
        .navigation_nodes
        .iter()
        .enumerate()
        .map(|(index, source)| (&source.id, index))
        .collect();
    nav.edges = vec![Vec::new(); nav.nodes.len()];
    let walker = definition.content.enemy_named("enemy.zombie");
    let leaper = definition
        .content
        .enemies
        .iter()
        .find(|e| e.family == "leaper");
    for source in &definition.content.navigation_links {
        let &from = ids.get(&source.from).unwrap_or_else(|| {
            panic!(
                "Navigation link {:?} has missing start {:?}",
                source.id, source.from
            )
        });
        let &to = ids.get(&source.to).unwrap_or_else(|| {
            panic!(
                "Navigation link {:?} has missing end {:?}",
                source.id, source.to
            )
        });
        let mut blockers = source.blockers.clone();
        blockers.extend(source.connection.iter().cloned());
        let cost = source.cost.unwrap_or_else(|| {
            source.negotiation.as_ref().map_or_else(
                || {
                    nav.nodes[from]
                        .point
                        .distance(nav.nodes[to].point)
                        .max(0.01)
                },
                |native| native.cost,
            )
        });
        let same_zone = nav.nodes[from].zone == nav.nodes[to].zone;
        let supports = |actor: &crate::origins::content::EnemyDefinition| {
            source.source_animation.as_ref().is_some_and(|alias| {
                actor
                    .traversals
                    .get(alias)
                    .is_some_and(|clips| !clips.is_empty())
            })
        };
        nav.edges[from].push(Edge {
            to,
            same_zone,
            chamber_blocked: false,
            prop_blocked: false,
            traversal: source.traversal,
            animation: source.source_animation.clone(),
            blockers,
            cost,
            native: source.negotiation.as_ref().map(|native| NativeTraversal {
                yaw: native.start.yaw,
                disconnected: native.disconnect_count != 0,
                walkers: walker.is_none_or(supports),
                leapers: leaper.is_some_and(supports),
            }),
        });
    }
    // Origins already supplies its own authored door links.
    if definition.map != crate::maps::MapId::Origins {
        for (door, pose, shape) in &doors {
            for (from, slot) in nav.paths_through(pose, shape) {
                let blockers = &mut nav.edges[from][slot].blockers;
                if !blockers.contains(&door.0) {
                    blockers.push(door.0.clone());
                }
            }
        }
    }
    nav.spawns = definition
        .access
        .spawns
        .iter()
        .map(|spawn| Admission {
            position: Vec3::from_array(spawn.position),
            zone: spawn.zone.clone(),
            source: spawn.id.clone(),
            rising: spawn.rising,
            find_flesh: spawn.find_flesh,
            yaw: spawn.yaw,
            desired_origin: spawn.desired_origin.map(Vec3::from_array),
        })
        .collect();
    nav.entrances = definition.access.entrances.clone();
    nav.entrance_nodes = nav
        .entrances
        .iter()
        .map(|entrance| {
            let &index = ids.get(&entrance.node).unwrap_or_else(|| {
                panic!(
                    "Navigation entrance references missing node {:?}",
                    entrance.node
                )
            });
            (entrance.node.clone(), index)
        })
        .collect();
    nav.index_approaches(leaper.is_some());
    info!(
        "Native navigation: {} authored nodes, {} directed links, {} spawns",
        nav.nodes.len(),
        nav.edges.iter().map(Vec::len).sum::<usize>(),
        nav.spawns.len()
    );
}
pub(crate) fn blocked_walk_turn(
    query: &SpatialQuery,
    center: Vec3,
    next: Vec3,
    radius: f32,
    filter: &SpatialQueryFilter,
) -> bool {
    let delta = next - center;
    let Ok(direction) = Dir3::new(delta) else {
        return false;
    };
    // Sweep torso width, leaving ordinary step-height changes to the motor.
    query
        .cast_shape(
            &Collider::cuboid(radius * 2., radius, radius * 2.),
            center,
            Quat::IDENTITY,
            direction,
            &ShapeCastConfig {
                ignore_origin_penetration: true,
                ..ShapeCastConfig::from_max_distance(delta.length())
            },
            filter,
        )
        .is_some_and(|hit| hit.normal1.y < 0.65)
}

#[cfg(test)]
fn navigation_physics_app() -> App {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = crate::test_support::fixed_physics_app();
    let game = crate::test_support::GAME.clone();
    app.insert_resource(game).init_resource::<Navigation>();
    app.world_mut().run_system_once(reset).unwrap();
    app
}

#[test]
fn chamber_paths_reopen_only_when_all_blockers_are_gone() {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = navigation_physics_app();
    let nav = app.world().resource::<Navigation>();
    let [start, end] = [1539, 1540].map(|i| nav.nodes[i].point);
    let mut access = ZoneAccess::default();
    access.reachable.insert(nav.nodes[1539].zone.clone());
    assert!(nav.direct_allowed(start, end, &access));
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(0.25, 3., 3.),
            Transform::from_translation((start + end) * 0.5),
        ))
        .id();
    app.update();
    app.update();
    let world = app.world_mut();
    let owners = [(); 2].map(|_| world.spawn_empty().id());
    world
        .run_system_once(move |mut nav: ResMut<Navigation>, query: SpatialQuery| {
            let walls = HashSet::from([wall]);
            nav.refresh_chamber(&query, &walls);
            assert!(!nav.direct_allowed(start, end, &access));
            let slot = nav.edges[1539].iter().position(|e| e.to == 1540).unwrap();
            let clip = Collider::compound(vec![(
                Vec3::ZERO,
                Quat::IDENTITY,
                Collider::cuboid(0.25, 3., 3.),
            )]);
            let pose = Transform::from_translation((start + end) * 0.5);
            let paths = nav.paths_through(&pose, &clip);
            assert!(paths.contains(&(1539, slot)));
            let overhead = pose.with_translation(pose.translation + Vec3::Y * 4.);
            assert!(!nav.paths_through(&overhead, &clip).contains(&(1539, slot)));
            for owner in owners {
                nav.replace_blocked_paths(owner, Some(paths.clone()));
            }
            nav.refresh_chamber(&query, &HashSet::new());
            assert!(!nav.direct_allowed(start, end, &access));
            nav.connect_paths(owners[0]);
            assert!(!nav.direct_allowed(start, end, &access));
            nav.connect_paths(owners[1]);
            assert!(nav.direct_allowed(start, end, &access));
            nav.refresh_chamber(&query, &walls);
            nav.replace_blocked_paths(owners[0], Some(vec![(1539, slot)]));
            assert!(!nav.direct_allowed(start, end, &access));
        })
        .unwrap();
    world.run_system_once(reset).unwrap();
    let nav = world.resource::<Navigation>();
    assert!(
        nav.edges
            .iter()
            .flatten()
            .all(|e| !e.chamber_blocked && !e.prop_blocked)
    );
}

#[test]
fn a_zombie_rounds_the_east_pack_walkway_before_turning_into_the_next_leg() {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = navigation_physics_app();
    // End of the east monster clip at x 10.77, z -4.521.
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(0.61, 6.9, 3.962),
        Transform::from_xyz(10.465, 11.17, -2.54),
        CollisionLayers::new(crate::environment::MONSTER_CLIP_LAYER, LayerMask::ALL),
    ));
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(|mut nav: ResMut<Navigation>, query: SpatialQuery| {
            let mut access = ZoneAccess::default();
            access
                .reachable
                .extend(nav.nodes.iter().map(|node| node.zone.clone()));
            access.open.extend(
                nav.edges
                    .iter()
                    .flatten()
                    .flat_map(|edge| edge.blockers.iter().cloned()),
            );
            let feet = Vec3::new(11.844, 8.28675, -3.626);
            let aim = nav.nodes[964].point.with_y(8.13435);
            let turn = nav.nodes[330].point;
            let next = nav.nodes[976].point;
            let filter = crate::environment::actor_solids([]);
            let obstructed = |from: Vec3, to: Vec3| {
                blocked_walk_turn(
                    &query,
                    from + Vec3::Y * 0.9144,
                    to + Vec3::Y * 0.9144,
                    0.381,
                    &filter,
                )
            };
            assert_eq!(nav.nearest(feet, &access, true), Some(330));
            assert_eq!(nav.destination(feet, aim, &access), next);
            assert!(obstructed(feet, next));
            assert!(!obstructed(feet, turn));
            assert_eq!(
                nav.chase_destination(feet, aim, Some(turn), &access, false, |p| obstructed(
                    feet, p
                )),
                turn
            );
            assert_eq!(
                nav.chase_destination(feet, aim, Some(turn), &access, false, |_| false),
                next
            );
            let entrance = crate::access::SpawnEntranceDefinition {
                node: ContentId("node.native.964".into()),
                position: aim.to_array(),
            };
            nav.entrance_nodes.insert(entrance.node.clone(), 964);
            assert_eq!(
                nav.entrance_destination(feet, &entrance, Some(turn), &access, |p| obstructed(
                    feet, p
                )),
                turn
            );
            let corner = turn.with_y(feet.y);
            assert!(!obstructed(corner, next));
            assert_eq!(
                nav.chase_destination(corner, aim, Some(turn), &access, false, |p| obstructed(
                    corner, p
                )),
                next
            );
        })
        .unwrap();
}

impl Navigation {
    fn reachable_spawns(&mut self, access: &ZoneAccess) {
        if self.walker_incoming.is_empty() || access.occupied.is_empty() {
            return;
        }
        // Flood backwards from occupied floors. A leaper-only return jump does
        // not let an ordinary zombie get back to the freight elevator hallway.
        let mut search = std::mem::take(&mut self.search);
        search.reachable.resize(self.nodes.len(), false);
        search.reachable.fill(false);
        search.pending.clear();
        for (index, node) in self.nodes.iter().enumerate() {
            if access.occupied.contains(&node.zone) && !node.native.is_some_and(|v| v.on_elevator) {
                search.reachable[index] = true;
                search.pending.push(index);
            }
        }
        if !search.pending.is_empty() {
            while let Some(to) = search.pending.pop() {
                for &(from, slot) in &self.walker_incoming[to] {
                    let edge = &self.edges[from][slot];
                    if !search.reachable[from]
                        && edge.supports(false)
                        && self.allowed(from, edge, access)
                    {
                        search.reachable[from] = true;
                        search.pending.push(from);
                    }
                }
            }
            let mut admissions = std::mem::take(&mut self.admissions);
            admissions.retain(|&i| {
                let spawn = &self.spawns[i];
                access.occupied.contains(&spawn.zone)
                    || self
                        .nearest(spawn.position, access, true)
                        .is_some_and(|node| search.reachable[node])
            });
            self.admissions = admissions;
        }
        self.search = search;
    }
}

pub(crate) fn refresh(mut nav: ResMut<Navigation>, access: Res<ZoneAccess>, mut seen: Local<u32>) {
    // A prop can cut off a walker spawn without anyone changing zones.
    if access.is_changed() {
        nav.invalidate();
    } else if *seen == nav.revision || nav.walker_incoming.is_empty() {
        return;
    }
    *seen = nav.revision;
    let nav = &mut *nav;
    nav.admissions.clear();
    nav.admissions
        .extend(nav.spawns.iter().enumerate().filter_map(|(i, spawn)| {
            (access.active.contains(&spawn.zone) && access.reachable.contains(&spawn.zone))
                .then_some(i)
        }));
    nav.reachable_spawns(&access);
}

#[test]
fn a_purchase_and_a_fresh_game_each_invalidate_routes_once() {
    let mut world = World::new();
    world.init_resource::<Navigation>();
    world.init_resource::<ZoneAccess>();
    let mut schedule = Schedule::default();
    schedule.add_systems(refresh);
    schedule.run(&mut world);
    let revision = world.resource::<Navigation>().revision;
    schedule.run(&mut world);
    assert_eq!(world.resource::<Navigation>().revision, revision);
    world
        .resource_mut::<ZoneAccess>()
        .open
        .insert(ContentId("test.door".into()));
    schedule.run(&mut world);
    assert_eq!(world.resource::<Navigation>().revision, revision + 1);
    *world.resource_mut::<ZoneAccess>() = default();
    schedule.run(&mut world);
    schedule.run(&mut world);
    assert_eq!(world.resource::<Navigation>().revision, revision + 2);
}

#[test]
fn an_exterior_entrance_does_not_unlock_its_indoor_neighbor() {
    use bevy::ecs::system::RunSystemOnce;

    let mut game = crate::test_support::GAME.clone();
    game.access = crate::origins::read(std::path::Path::new("gameplay/origins/access_spawns.json"));
    let mut world = World::new();
    world.insert_resource(game);
    world.init_resource::<Navigation>();
    world.run_system_once(reset).unwrap();
    let nav = world.resource::<Navigation>();
    let entrance = nav
        .entrances
        .iter()
        .find(|e| e.node.0 == "node.native.666")
        .unwrap();
    let start = nav.nodes[666].point;
    let landing = &nav.nodes[665];
    let mut access = ZoneAccess::default();
    assert_eq!(nav.nodes[666].zone, landing.zone);
    assert!(nav.nodes[666].accessible(&access));
    assert!(nav.entrance_traversal(start, entrance, &access).is_none());
    access.reachable.insert(landing.zone.clone());
    // Still on the approach, even though the window is less than 128 inches away.
    let approach = start + Vec3::X * 2.;
    assert!(
        nav.entrance_traversal(approach, entrance, &access)
            .is_none()
    );
    let step = nav.entrance_traversal(start, entrance, &access).unwrap();
    assert_eq!(step.end, landing.point);
}

#[test]
fn routes_can_leave_church_stairs_and_the_closed_bunker_door() {
    use bevy::ecs::system::RunSystemOnce;

    let game = crate::test_support::GAME.clone();
    let mut world = World::new();
    world.insert_resource(game);
    world.init_resource::<Navigation>();
    world.run_system_once(reset).unwrap();
    let mut nav = world.resource_mut::<Navigation>();
    let mut access = ZoneAccess::default();
    access
        .reachable
        .extend(nav.nodes.iter().map(|n| n.zone.clone()));
    access.open.extend(
        nav.edges
            .iter()
            .flatten()
            .flat_map(|e| e.blockers.iter().cloned()),
    );

    let downstairs = nav.nodes[1325].point;
    for index in 1328..=1331 {
        let feet = nav.nodes[index].point;
        assert!(nav.edges[index].is_empty());
        assert_eq!(nav.nearest(feet, &access, false), Some(index));
        assert_ne!(nav.destination(feet, downstairs, &access), feet);
    }

    let door = ContentId("connection.activate_zone_bunker_1.zone_start_a.zone_bunker_1a".into());
    assert!(access.open.remove(&door));
    nav.invalidate();
    let inside = Vec3::new(62.45, -7.8232, -110.1344);
    assert_eq!(nav.nearest(inside, &access, false), Some(2472));
    assert_eq!(nav.nearest(inside, &access, true), Some(2471));
    assert!(!nav.direct_allowed(inside, nav.nodes[2140].point, &access));
    access.open.insert(door);
    nav.invalidate();
    assert_eq!(nav.nearest(inside, &access, true), Some(2472));
}

#[test]
fn moving_a_clip_refreshes_spawn_reachability_without_a_zone_change() {
    // Walkers can mill around the alley, but its only exit crosses the prop.
    let alley = ZoneId("zone.alley".into());
    let room = ZoneId("zone.room".into());
    let mut access = ZoneAccess::default();
    access.reachable.extend([alley.clone(), room.clone()]);
    access.active.clone_from(&access.reachable);
    access.occupied.insert(room.clone());
    let mut nav = Navigation::default();
    assert!(nav.node_order().is_empty());
    for (point, zone) in [
        (Vec3::ZERO, alley.clone()),
        (Vec3::NEG_X * 4., alley.clone()),
        (Vec3::X * 4., room),
    ] {
        nav.nodes.push(Node {
            point,
            zone,
            native: None,
            exterior: false,
        });
    }
    let edge = |to, same_zone| Edge {
        to,
        same_zone,
        chamber_blocked: false,
        prop_blocked: false,
        traversal: Traversal::Walk,
        animation: None,
        blockers: vec![],
        cost: 4.,
        native: None,
    };
    nav.edges = vec![
        vec![edge(1, true), edge(2, false)],
        vec![edge(0, true)],
        vec![],
    ];
    nav.index_approaches(true);
    nav.spawns.push(Admission {
        position: Vec3::ZERO,
        zone: alley,
        source: "alley".into(),
        rising: true,
        find_flesh: true,
        yaw: 0.,
        desired_origin: None,
    });
    let mut world = World::new();
    let owner = world.spawn_empty().id();
    world.insert_resource(nav);
    world.insert_resource(access);
    let mut schedule = Schedule::default();
    schedule.add_systems(refresh);
    schedule.run(&mut world);
    assert_eq!(world.resource::<Navigation>().admissions, [0]);
    let shape = Collider::cuboid(0.5, 2., 2.);
    for (x, available) in [(2., false), (20., true), (2., false)] {
        let pose = Transform::from_xyz(x, 0.8, 0.);
        world
            .resource_mut::<Navigation>()
            .block_clips(owner, std::iter::once((&pose, &shape)));
        schedule.run(&mut world);
        let nav = world.resource::<Navigation>();
        assert_eq!(nav.admissions.contains(&0), available);
        assert_eq!(
            nav.direct_allowed(Vec3::ZERO, Vec3::X * 4., world.resource::<ZoneAccess>()),
            available
        );
    }
    world.resource_mut::<Navigation>().connect_paths(owner);
    schedule.run(&mut world);
    assert_eq!(world.resource::<Navigation>().admissions, [0]);
}
