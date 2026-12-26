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
};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub use ground::{Collision, Ground};

/// Stable content IDs are scoped to this export, not the current entity or
/// graph index. One component makes a complete link edit a single undo step.
#[derive(Component, Default, Clone, Debug, PartialEq, Serialize, Deserialize, Reflect)]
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
    surfaces: ground::CollisionSurfaces,
    authored: ground::AuthoredSurfaces,
) {
    let Ok(Some(paths)) = edits.single() else { return };
    if paths.is_empty() || !navigation.nodes.is_empty() {
        return;
    }
    let checked = Ground::new(&game, &surfaces, &authored)
        .and_then(|ground| Graph::from_game(&game)?.edited(paths, &ground));
    match checked {
        Ok(graph) => {
            graph.commit(paths, &mut game);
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

#[derive(Clone, Debug)]
pub struct Graph {
    pub points: Vec<Point>,
    pub outgoing: Vec<Vec<Link>>,
    indices: HashMap<String, usize>,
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

impl Graph {
    pub fn from_game(game: &GameDefinition) -> Result<Self, String> {
        let mut graph = Self {
            points: Vec::with_capacity(game.content.navigation_nodes.len()),
            outgoing: Vec::with_capacity(game.content.navigation_nodes.len()),
            indices: HashMap::with_capacity(game.content.navigation_nodes.len()),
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
        let node = shown.editable(selected)?;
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
        let checked = self.edited(&next, ground)?;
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

    /// Validate the same sparse data for a live gesture, a reopened scene and
    /// a game launch. The source graph remains immutable on any failure.
    pub fn edited(&self, paths: &ZombiePaths, ground: &Ground) -> Result<Self, String> {
        let mut graph = self.clone();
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
        for (index, node) in graph.points.iter().enumerate().filter(|(i, _)| touched[*i]) {
            ground
                .check_node(node)
                .map_err(|why| format!("{}: {why}", node.id))?;
            if let Some(other) = graph.points.iter().enumerate().find_map(|(i, point)| {
                (i != index
                    && (node.position.y - point.position.y).abs() < ground.height()
                    && node.position.xz().distance_squared(point.position.xz()) < 0.25 * 0.25)
                    .then_some(point)
            }) {
                return Err(format!(
                    "Too close to {}. Place walking nodes at least 25 cm apart.",
                    other.id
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
            if start.zone != end.zone || !self.walk_reaches(start.anchor, end.anchor) {
                return Err("That path would cross a zone, door or one-way obstacle. Choose nodes in the same walking area.".into());
            }
            graph.outgoing[from].push(Link {
                to,
                kind: LinkKind::Authored,
            });
        }
        // A cut must have a detour. This covers every affected source route,
        // including directed routes from spawn entrances, without baking paths.
        for (a, b) in &paths.unlinked {
            if !graph.walk_reaches(self.index(a)?, self.index(b)?) {
                return Err(format!(
                    "No detour from {a} to {b}. Make a replacement path first."
                ));
            }
        }
        for index in self.points.len()..graph.points.len() {
            let node = &graph.points[index];
            if !graph.walk_reaches(index, node.anchor) || !graph.walk_reaches(node.anchor, index) {
                return Err(format!(
                    "{} needs a way in and a way back to the original graph.",
                    node.id
                ));
            }
        }
        // Validate each direction independently. The motor has different
        // climb and descent limits. A walk up is not necessarily a walk down.
        for (from, links) in graph.outgoing.iter().enumerate() {
            for &Link { to, kind } in links {
                if touched[from] || touched[to] || kind == LinkKind::Authored {
                    let a = &graph.points[from];
                    let b = &graph.points[to];
                    ground
                        .check_walk(a.position, b.position)
                        .map_err(|why| format!("{} to {}: {why}", a.id, b.id))?;
                }
            }
        }
        Ok(graph)
    }

    /// Keep original row order, costs, blocker names, negotiations and
    /// animation aliases intact. Only touched walk costs need remeasurement.
    fn commit(self, paths: &ZombiePaths, game: &mut GameDefinition) {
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
