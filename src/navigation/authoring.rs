//! Scene-local changes to the exported walking graph. The editor and Play
//! validate the same transaction. Native IDs, including endpoints consumed by
//! other systems, never shift. Unedited maps skip this entire path.
mod ground;
#[cfg(test)]
mod tests;

use crate::{
    GameState, LevelPreview,
    assets::GameDefinition,
    origins::{ContentId, NativePathNode, NavigationLink, NavigationNode, Traversal, ZoneId},
    renzora::no_component_copy,
};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub use ground::{Collision, Ground, MapCollision, PlayerStartWatch, PreparePathCollision};

/// Stable content IDs are scoped to this export, not the current entity or
/// graph index. One component makes a complete link edit a single undo step.
#[derive(Component, Default, Clone, Debug, PartialEq, Serialize, Deserialize, Reflect)]
#[component(clone_behavior = Custom(no_component_copy))]
#[reflect(opaque)]
#[reflect(Component, Default, Serialize, Deserialize)]
#[type_path = "origins"]
#[serde(deny_unknown_fields)]
pub struct ZombiePaths {
    moved: BTreeMap<String, Vec3>,
    added: BTreeMap<String, Waypoint>,
    linked: BTreeSet<(String, String)>,
    unlinked: BTreeSet<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Waypoint {
    position: Vec3,
    /// A native node whose gameplay zone and reachability this point shares.
    anchor: String,
}

impl ZombiePaths {
    pub fn custom_ids(&self) -> impl Iterator<Item = &str> {
        self.added.keys().map(String::as_str)
    }

    /// The inspector reports the sparse changes, never a second baked graph.
    pub fn summary(&self) -> String {
        format!(
            "{} moved, {} added, +{} / -{} links",
            self.moved.len(),
            self.added.len(),
            self.linked.len(),
            self.unlinked.len()
        )
    }

    pub fn is_empty(&self) -> bool {
        self.moved.is_empty()
            && self.added.is_empty()
            && self.linked.is_empty()
            && self.unlinked.is_empty()
    }
}

pub(crate) fn register(app: &mut App) {
    app.register_type::<ZombiePaths>();
    if app
        .world()
        .get_resource::<renzora_project_api::EditorSession>()
        .is_some_and(|s| s.is_editor())
    {
        ground::install(app);
    }
}

pub(crate) fn install_game(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        apply_paths.before(crate::session::SessionSetup::Initialize),
    );
}

/// The definition and route table live across match restarts. Update the
/// definition once, before navigation::reset builds its spatial index, route
/// cache and exterior approaches. Tank placement and entrances read it too.
fn apply_paths(
    edits: Query<Option<&ZombiePaths>, With<LevelPreview>>,
    navigation: Res<super::Navigation>,
    mut game: ResMut<GameDefinition>,
    collision: MapCollision,
) {
    if !navigation.nodes.is_empty() {
        return;
    }
    let Ok(active) = edits.single() else {
        if edits.iter().flatten().any(|paths| !paths.is_empty()) {
            error!("Zombie paths require exactly one Zombies Map. Using the original graph.");
        }
        return;
    };
    let Some(paths) = active.filter(|p| !p.is_empty()) else {
        return;
    };
    let checked = Ground::new(&game, &collision)
        .and_then(|ground| Graph::from_game(&game)?.edited(paths, &ground));
    match checked {
        Ok(graph) => {
            graph.commit(&mut game);
            info!(
                "Applied zombie paths: {} moved, {} new nodes, {} added and {} removed directed links",
                paths.moved.len(),
                paths.added.len(),
                paths.linked.len(),
                paths.unlinked.len()
            );
        }
        Err(reason) => error!("Rejected invalid zombie paths. Using the original graph. {reason}"),
    }
}

#[derive(Clone, Debug)]
pub struct Point {
    pub id: String,
    pub zone: ZoneId,
    pub position: Vec3,
    pub fixed: Option<&'static str>,
    pub custom: bool,
    /// Index of the corresponding node in the unchanged graph.
    anchor: usize,
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum LinkKind {
    Walk,
    Authored,
    Traversal,
    Gated,
    ZoneBoundary,
}

#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub to: usize,
    pub kind: LinkKind,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub points: Vec<Point>,
    pub outgoing: Vec<Vec<Link>>,
    indices: HashMap<String, usize>,
    edits: ZombiePaths,
    validation: Validation,
}

#[derive(Clone, Debug, Default)]
enum Validation {
    #[default]
    Original,
    Checked(std::sync::Arc<()>),
    /// Structurally safe to display. Never authorizes a partial check.
    Repair(usize),
}

#[derive(Clone, Copy, Debug)]
pub enum Edit {
    Move(Vec3),
    Extend(Vec3),
    Connect(usize),
    Disconnect(usize),
    Remove,
    ResetPosition,
}

/// Only the editor's single-operation transaction can narrow validation.
/// Scene loads, changed collision, undo and Play always check everything.
#[derive(Clone, Copy)]
enum Check<'a> {
    All,
    Repair(&'a str),
    Node(&'a str),
    Link(&'a str, &'a str),
    Cut,
}

impl Check<'_> {
    fn segment(self, a: &str, b: &str) -> bool {
        match self {
            Self::All | Self::Repair(_) => true,
            Self::Node(id) => a == id || b == id,
            Self::Link(from, to) => a == from && b == to,
            Self::Cut => false,
        }
    }
}

impl Graph {
    pub fn edits(&self) -> &ZombiePaths {
        &self.edits
    }

    pub fn repair_target(&self) -> Option<usize> {
        match &self.validation {
            Validation::Repair(index) => Some(*index),
            _ => None,
        }
    }

    pub fn from_game(game: &GameDefinition) -> Result<Self, String> {
        let mut graph = Self {
            points: Vec::with_capacity(game.content.navigation_nodes.len()),
            outgoing: Vec::with_capacity(game.content.navigation_nodes.len()),
            indices: HashMap::with_capacity(game.content.navigation_nodes.len()),
            ..default()
        };
        for (index, source) in game.content.navigation_nodes.iter().enumerate() {
            graph.push(Point {
                id: source.id.0.clone(),
                zone: source.zone.clone(),
                position: source.position.into(),
                fixed: if source.native.is_some_and(|n| matches!(n.r#type, 17 | 18)) {
                    Some("Animated traversal endpoint")
                } else if source.zone.0 == "zone.unassigned" {
                    Some("Outside the playable zones")
                } else {
                    None
                },
                custom: false,
                anchor: index,
            })?;
        }
        for link in &game.content.navigation_links {
            let from = graph.index(&link.from.0)?;
            let to = graph.index(&link.to.0)?;
            let kind = if link.traversal != Traversal::Walk
                || link.negotiation.is_some()
                || link.source_animation.is_some()
            {
                graph.points[from].fixed = Some("Animated traversal endpoint");
                graph.points[to].fixed = Some("Animated traversal endpoint");
                LinkKind::Traversal
            } else if link.connection.is_some() || !link.blockers.is_empty() {
                graph.points[from].fixed = Some("Door or blocker endpoint");
                graph.points[to].fixed = Some("Door or blocker endpoint");
                LinkKind::Gated
            } else if graph.points[from].zone != graph.points[to].zone {
                LinkKind::ZoneBoundary
            } else {
                LinkKind::Walk
            };
            graph.outgoing[from].push(Link { to, kind });
        }
        for entrance in &game.access.entrances {
            let at = graph.index(&entrance.node.0)?;
            graph.points[at].fixed = Some("Spawn entrance");
        }
        for barrier in &game.content.barriers {
            for node in [&barrier.entry, &barrier.exit] {
                let at = graph.index(&node.0)?;
                graph.points[at].fixed = Some("Barricade endpoint");
            }
        }
        Ok(graph)
    }

    fn push(&mut self, point: Point) -> Result<(), String> {
        if self
            .indices
            .insert(point.id.clone(), self.points.len())
            .is_some()
        {
            return Err(format!("Duplicate path node {}", point.id));
        }
        self.points.push(point);
        self.outgoing.push(Vec::new());
        Ok(())
    }

    fn index(&self, id: &str) -> Result<usize, String> {
        self.indices
            .get(id)
            .copied()
            .ok_or_else(|| format!("No such path node {id}"))
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.indices.get(id).copied()
    }

    /// A saved wall or terrain edit can invalidate an otherwise helpful
    /// waypoint. Permit framing its location without adopting the bad graph.
    pub fn inspection_point(&self, paths: &ZombiePaths, id: &str, ground: &Ground) -> Option<Vec3> {
        let point = if let Some(i) = self.find(id) {
            paths
                .moved
                .get(id)
                .copied()
                .unwrap_or(self.points[i].position)
        } else {
            paths.added.get(id)?.position
        };
        ground.near_map(point).then_some(point)
    }

    fn editable(&self, node: usize) -> Result<&Point, String> {
        let point = self
            .points
            .get(node)
            .ok_or("Select an existing path node")?;
        if let Some(reason) = point.fixed {
            return Err(format!(
                "{} is fixed. {reason}. Choose a walking node.",
                point.id
            ));
        }
        Ok(point)
    }

    /// A change is proposed against the displayed graph. Its complete result
    /// must pass validation before either the scene or the undo stack changes.
    pub fn propose(
        &self,
        shown: &Self,
        edits: &ZombiePaths,
        ground: &Ground,
        selected: usize,
        action: Edit,
    ) -> Result<(ZombiePaths, Self, usize), String> {
        if !std::ptr::eq(shown.edits(), edits) && shown.edits() != edits {
            return Err("Paths changed. Select the node again.".into());
        }
        let node = shown.editable(selected)?;
        if let Some(target) = shown.repair_target() {
            if target != selected || matches!(action, Edit::Connect(_) | Edit::Extend(_)) {
                return Err(format!(
                    "Repair {} before editing other paths.",
                    shown.points[target].id
                ));
            }
            if let Edit::Disconnect(to) = action
                && !shown.outgoing[selected]
                    .iter()
                    .any(|link| link.to == to && link.kind == LinkKind::Authored)
            {
                return Err("Repair can only cut a custom outgoing walk.".into());
            }
        }
        let mut next = edits.clone();
        let mut focus = node.id.clone();
        match action {
            Edit::Move(at) => {
                let position = ground.snap(at)?;
                if let Some(new) = next.added.get_mut(&node.id) {
                    new.position = position;
                } else if self.points[node.anchor].position == position {
                    next.moved.remove(&node.id);
                } else {
                    next.moved.insert(node.id.clone(), position);
                }
            }
            Edit::Extend(at) => {
                let position = ground.snap(at)?;
                let anchor = self.points[node.anchor].id.clone();
                let mut serial = next.added.len() + 1;
                loop {
                    focus = format!("node.editor.{serial:06}");
                    if !next.added.contains_key(&focus) {
                        break;
                    }
                    serial += 1;
                }
                next.added
                    .insert(focus.clone(), Waypoint { position, anchor });
                next.linked.insert((node.id.clone(), focus.clone()));
                next.linked.insert((focus.clone(), node.id.clone()));
            }
            Edit::Connect(to) | Edit::Disconnect(to) => {
                let end = shown.editable(to)?;
                if node.id == end.id {
                    return Err("Choose a different node for the other end".into());
                }
                let pair = (node.id.clone(), end.id.clone());
                let exists = shown.outgoing[selected].iter().any(|e| e.to == to);
                if matches!(action, Edit::Connect(_)) {
                    if exists {
                        return Err("That direction is already connected".into());
                    }
                    if !next.unlinked.remove(&pair) {
                        next.linked.insert(pair);
                    }
                } else {
                    if !exists {
                        return Err("There is no link in that direction".into());
                    }
                    if !next.linked.remove(&pair) {
                        next.unlinked.insert(pair);
                    }
                }
            }
            Edit::Remove => {
                let Some(old) = next.added.remove(&node.id) else {
                    return Err("Keep native nodes. Reroute their walking links instead.".into());
                };
                next.linked.retain(|(a, b)| a != &node.id && b != &node.id);
                focus = old.anchor;
            }
            Edit::ResetPosition => {
                if next.moved.remove(&node.id).is_none() {
                    return Err("Only moved native nodes have an original position".into());
                }
            }
        }
        let unchanged = match &shown.validation {
            Validation::Original => edits.is_empty(),
            Validation::Checked(v) => std::sync::Arc::ptr_eq(v, &ground.version),
            Validation::Repair(_) => false,
        };
        let scope = if unchanged {
            match action {
                Edit::Move(_) | Edit::Extend(_) | Edit::ResetPosition => Check::Node(&focus),
                Edit::Connect(to) => Check::Link(&node.id, &shown.points[to].id),
                Edit::Disconnect(_) | Edit::Remove => Check::Cut,
            }
        } else {
            Check::All
        };
        let checked = self.resolve(&next, ground, scope)?;
        let selected = checked.index(&focus)?;
        Ok((next, checked, selected))
    }

    /// Reachability here deliberately excludes every jump, gate and zone
    /// boundary. A walking shortcut must already be possible with doors shut.
    fn walk_reaches(&self, start: usize, goal: usize) -> bool {
        if start == goal {
            return true;
        }
        let mut seen = vec![false; self.points.len()];
        seen[start] = true;
        let mut open = vec![start];
        while let Some(node) = open.pop() {
            for &link in &self.outgoing[node] {
                if !matches!(link.kind, LinkKind::Walk | LinkKind::Authored) || seen[link.to] {
                    continue;
                }
                if link.to == goal {
                    return true;
                }
                seen[link.to] = true;
                open.push(link.to);
            }
        }
        false
    }

    fn check_detours(&self, source_count: usize) -> Result<(), String> {
        if self.edits.added.is_empty() && self.edits.unlinked.is_empty() {
            return Ok(());
        }
        // One component pass for every custom node, instead of two graph
        // searches per waypoint. A group shares paths in both directions.
        let groups = self.walk_components();
        for (index, node) in self.points.iter().enumerate().skip(source_count) {
            if groups[index] != groups[node.anchor] {
                return Err(format!(
                    "{} needs a way in and a way back to the original graph.",
                    node.id
                ));
            }
        }
        for (a, b) in &self.edits.unlinked {
            let (from, to) = (self.index(a)?, self.index(b)?);
            // Crossing components is fine for a genuinely one-way detour.
            if groups[from] != groups[to] && !self.walk_reaches(from, to) {
                return Err(format!(
                    "No detour from {a} to {b}. Make a replacement path first."
                ));
            }
        }
        Ok(())
    }

    // Iterative Kosaraju. Long custom chains must not consume the thread
    // stack. Neither pass can use zone boundaries, closed doors or jumps.
    fn walk_components(&self) -> Vec<usize> {
        let count = self.points.len();
        let mut seen = vec![false; count];
        let mut reverse = vec![Vec::new(); count];
        let mut order = Vec::with_capacity(count);
        let mut stack = Vec::new();
        for root in 0..count {
            if seen[root] {
                continue;
            }
            stack.push((root, false));
            while let Some((node, finishing)) = stack.pop() {
                if finishing {
                    order.push(node);
                } else if !std::mem::replace(&mut seen[node], true) {
                    stack.push((node, true));
                    for link in &self.outgoing[node] {
                        if matches!(link.kind, LinkKind::Walk | LinkKind::Authored) {
                            reverse[link.to].push(node);
                            if !seen[link.to] {
                                stack.push((link.to, false));
                            }
                        }
                    }
                }
            }
        }
        let mut group = vec![usize::MAX; count];
        let mut open = Vec::new();
        for root in order.into_iter().rev() {
            if group[root] != usize::MAX {
                continue;
            }
            group[root] = root;
            open.push(root);
            while let Some(node) = open.pop() {
                for &previous in &reverse[node] {
                    if group[previous] == usize::MAX {
                        group[previous] = root;
                        open.push(previous);
                    }
                }
            }
        }
        group
    }

    /// Validate the same sparse data for a live gesture, a reopened scene and
    /// a game launch. The source graph remains immutable on any failure.
    pub fn edited(&self, paths: &ZombiePaths, ground: &Ground) -> Result<Self, String> {
        self.resolve(paths, ground, Check::All)
    }

    /// Explicit recovery after a collision failure. Reconstruct only a
    /// sound, bounded topology. The next edit must validate the whole map.
    pub fn repair_view(
        &self,
        paths: &ZombiePaths,
        ground: &Ground,
        target: &str,
    ) -> Result<Self, String> {
        self.resolve(paths, ground, Check::Repair(target))
    }

    fn resolve(
        &self,
        paths: &ZombiePaths,
        ground: &Ground,
        check: Check<'_>,
    ) -> Result<Self, String> {
        let mut graph = self.clone();
        graph.edits = paths.clone();
        let mut touched = vec![false; self.points.len()];
        for (id, &position) in &paths.moved {
            let node = self.index(id)?;
            self.editable(node)?;
            graph.points[node].position = position;
            touched[node] = true;
        }
        for (id, added) in &paths.added {
            if !id.strip_prefix("node.editor.").is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
            }) {
                return Err(format!("Invalid custom path node ID {id}"));
            }
            let anchor = self.index(&added.anchor)?;
            let parent = self.editable(anchor)?;
            graph.push(Point {
                id: id.clone(),
                zone: parent.zone.clone(),
                position: added.position,
                fixed: None,
                custom: true,
                anchor,
            })?;
            touched.push(true);
        }
        for (index, node) in graph.points.iter().enumerate() {
            let inspect = match check {
                Check::Repair(_) => {
                    if touched[index] && !ground.near_map(node.position) {
                        return Err(format!("{} lies outside the loaded map.", node.id));
                    }
                    false
                }
                Check::All => touched[index],
                Check::Node(id) => node.id == id,
                _ => false,
            };
            if !inspect {
                continue;
            }
            if touched[index] {
                ground
                    .check_node(node)
                    .map_err(|why| format!("{}: {why}", node.id))?;
            }
            // Resetting a native node can overlap a custom waypoint placed
            // where it used to be. Compare that pair on reset too.
            if let Some(other) = graph.points.iter().enumerate().find_map(|(i, point)| {
                (i != index
                    && (touched[index] || touched[i])
                    && (node.position.y - point.position.y).abs() < ground.height()
                    && node.position.xz().distance_squared(point.position.xz()) < 0.25 * 0.25)
                    .then_some(point)
            }) {
                return Err(format!(
                    "{} is too close to {}. Place walking nodes at least 25 cm apart.",
                    node.id, other.id
                ));
            }
        }
        for (a, b) in &paths.unlinked {
            let from = self.index(a)?;
            let to = self.index(b)?;
            self.editable(from)?;
            self.editable(to)?;
            let edges = &mut graph.outgoing[from];
            let Some(slot) = edges
                .iter()
                .position(|e| e.to == to && e.kind == LinkKind::Walk)
            else {
                return Err(format!(
                    "Cannot cut {a} to {b}. Only walking links inside a single zone can be removed."
                ));
            };
            edges.remove(slot);
            if edges.iter().any(|edge| edge.to == to) {
                return Err(format!("Ambiguous source link {a} to {b}"));
            }
        }
        for (a, b) in &paths.linked {
            let from = graph.index(a)?;
            let to = graph.index(b)?;
            let start = graph.editable(from)?;
            let end = graph.editable(to)?;
            if from == to
                || graph.outgoing[from].iter().any(|edge| edge.to == to)
                || paths.unlinked.contains(&(a.clone(), b.clone()))
            {
                return Err(format!("Invalid or duplicate link {a} to {b}"));
            }
            let new_route = matches!(check, Check::All | Check::Repair(_) | Check::Link(..))
                && check.segment(a, b);
            if start.zone != end.zone || (new_route && !self.walk_reaches(start.anchor, end.anchor))
            {
                return Err(format!(
                    "{a} to {b} would cross a zone, door or one-way obstacle. Choose nodes in the same walking area."
                ));
            }
            graph.outgoing[from].push(Link {
                to,
                kind: LinkKind::Authored,
            });
        }
        // Moving points or adding connections cannot destroy reachability.
        // Extend always attaches a new waypoint in both directions.
        if matches!(check, Check::All | Check::Repair(_) | Check::Cut) {
            graph.check_detours(self.points.len())?;
        }
        if let Check::Repair(id) = check {
            let index = graph.index(id)?;
            graph.editable(index)?;
            if !touched[index] && !paths.linked.iter().any(|(a, b)| a == id || b == id) {
                return Err("Find a moved node, a waypoint or the end of an added walk.".into());
            }
            graph.validation = Validation::Repair(index);
            return Ok(graph);
        }
        // Validate each direction independently. The motor has different
        // climb and descent limits. A walk up is not necessarily a walk down.
        for (from, links) in graph.outgoing.iter().enumerate() {
            for &Link { to, kind } in links {
                if touched[from] || touched[to] || kind == LinkKind::Authored {
                    let a = &graph.points[from];
                    let b = &graph.points[to];
                    if !check.segment(&a.id, &b.id) {
                        continue;
                    }
                    ground
                        .check_walk(
                            a.position,
                            b.position,
                            // A moved native walk is a new segment too. Keep
                            // true boundary links passable between their zones.
                            matches!(kind, LinkKind::Walk | LinkKind::Authored).then_some(&a.zone),
                        )
                        .map_err(|why| format!("{} to {}: {why}", a.id, b.id))?;
                }
            }
        }
        graph.validation = Validation::Checked(ground.version.clone());
        Ok(graph)
    }

    /// Keep original row order, costs, blocker names, negotiations and
    /// animation aliases intact. Only touched walk costs need remeasurement.
    fn commit(self, game: &mut GameDefinition) {
        debug_assert!(matches!(self.validation, Validation::Checked(_)));
        let paths = &self.edits;
        let content = &mut game.content;
        let original_count = content.navigation_nodes.len();
        for (id, position) in &paths.moved {
            content.navigation_nodes[self.indices[id]].position = position.to_array();
        }
        for point in &self.points[original_count..] {
            // Generic pathnode, no spawn flags. This keeps perk machines'
            // dynamic clip tests enabled on the full native graph.
            let native = content.navigation_nodes[point.anchor]
                .native
                .map(|_| NativePathNode {
                    r#type: 1,
                    spawn_flags: 0,
                });
            content.navigation_nodes.push(NavigationNode {
                id: ContentId(point.id.clone()),
                position: point.position.to_array(),
                zone: point.zone.clone(),
                native,
            });
        }
        let cuts: BTreeSet<_> = paths
            .unlinked
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        content.navigation_links.retain_mut(|link| {
            let from = &link.from.0;
            let to = &link.to.0;
            if paths.moved.contains_key(from) || paths.moved.contains_key(to) {
                link.cost = None; // navigation::reset measures the new distance
            }
            !cuts.contains(&(from.as_str(), to.as_str()))
        });
        for (a, b) in &paths.linked {
            content.navigation_links.push(NavigationLink {
                id: ContentId(format!("link.editor.{a}.{b}")),
                from: ContentId(a.clone()),
                to: ContentId(b.clone()),
                traversal: Traversal::Walk,
                cost: None,
                connection: None,
                blockers: Vec::new(),
                source_animation: None,
                negotiation: None,
            });
        }
    }
}
