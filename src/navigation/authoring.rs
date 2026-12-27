//! Scene-local changes to the exported walking graph. The editor and Play
//! validate the same transaction. Native IDs, including endpoints consumed by
//! other systems, never shift. Unedited maps skip this entire path.
mod ground;
#[cfg(test)]
mod tests;
mod validation;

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
use validation::Check;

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

    fn extend(&mut self, from: &str, waypoint: Waypoint) -> String {
        // Deleting a branch can leave holes. Never renumber the survivors.
        let mut serial = self.added.len() + 1;
        let id = loop {
            let id = format!("node.editor.{serial:06}");
            if !self.added.contains_key(&id) {
                break id;
            }
            serial += 1;
        };
        self.added.insert(id.clone(), waypoint);
        self.linked.insert((from.into(), id.clone()));
        self.linked.insert((id.clone(), from.into()));
        id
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
    let checked = collision
        .zombie_ground(&game)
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
        self.find(id)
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

    fn check_selection(&self, selected: usize, action: Edit) -> Result<&Point, String> {
        let node = self.editable(selected)?;
        if let Some(target) = self.repair_target() {
            if target != selected || matches!(action, Edit::Connect(_) | Edit::Extend(_)) {
                return Err(format!(
                    "Repair {} before editing other paths.",
                    self.points[target].id
                ));
            }
            if let Edit::Disconnect(to) = action
                && !self.outgoing[selected]
                    .iter()
                    .any(|link| link.to == to && link.kind == LinkKind::Authored)
            {
                return Err("Repair can only cut a custom outgoing walk.".into());
            }
        }
        Ok(node)
    }

    /// The scene and undo stack change only after the whole edit succeeds.
    pub fn propose(
        &self,
        shown: &Self,
        edits: &ZombiePaths,
        ground: &Ground,
        selected: usize,
        action: Edit,
    ) -> Result<(ZombiePaths, Self, usize), String> {
        if shown.edits() != edits {
            return Err("Paths changed. Select the node again.".into());
        }
        let node = shown.check_selection(selected, action)?;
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
                let waypoint = Waypoint {
                    position: ground.snap(at)?,
                    anchor: self.points[node.anchor].id.clone(),
                };
                focus = next.extend(&node.id, waypoint);
            }
            Edit::Connect(to) | Edit::Disconnect(to) => {
                let end = shown.editable(to)?;
                if node.id == end.id {
                    return Err("Choose a different node for the other end".into());
                }
                let exists = shown.outgoing[selected].iter().any(|e| e.to == to);
                let (changes, opposite) = match (action, exists) {
                    (Edit::Connect(_), true) => {
                        return Err("That direction is already connected".into());
                    }
                    (Edit::Disconnect(_), false) => {
                        return Err("There is no link in that direction".into());
                    }
                    (_, false) => (&mut next.linked, &mut next.unlinked),
                    (_, true) => (&mut next.unlinked, &mut next.linked),
                };
                // Undoing a previous edit restores the exported link state.
                let pair = (node.id.clone(), end.id.clone());
                if !opposite.remove(&pair) {
                    changes.insert(pair);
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

    /// Keep original row order, costs, blocker names, negotiations and
    /// animation aliases intact. Only touched walk costs need remeasurement.
    fn commit(self, game: &mut GameDefinition) {
        debug_assert!(matches!(self.validation, Validation::Checked(_)));
        let paths = self.edits;
        let content = &mut game.content;
        let original_count = content.navigation_nodes.len();
        for (id, position) in &paths.moved {
            content.navigation_nodes[self.indices[id]].position = position.to_array();
        }
        for point in self.points.into_iter().skip(original_count) {
            // Generic pathnode, no spawn flags. This keeps perk machines'
            // dynamic clip tests enabled on the full native graph.
            let native = content.navigation_nodes[point.anchor]
                .native
                .map(|_| NativePathNode {
                    r#type: 1,
                    spawn_flags: 0,
                    on_elevator: false,
                });
            content.navigation_nodes.push(NavigationNode {
                id: ContentId(point.id),
                position: point.position.to_array(),
                zone: point.zone,
                native,
            });
        }
        if !paths.unlinked.is_empty() || !paths.moved.is_empty() {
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
        }
        for (a, b) in paths.linked {
            content.navigation_links.push(NavigationLink {
                id: ContentId(format!("link.editor.{a}.{b}")),
                from: ContentId(a),
                to: ContentId(b),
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
