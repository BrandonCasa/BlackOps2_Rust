use super::{
    ContentId, GameDefinition, NativePathNode, NavigationLink, NavigationNode, Traversal, ZoneId,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Deserialize)]
pub(crate) struct PathData {
    pub nodes: Vec<PathNode>,
}
#[derive(Deserialize)]
pub(crate) struct PathNode {
    pub index: u16,
    r#type: u8,
    origin: [f32; 3],
    spawnflags: i32,
    animscript: String,
    #[serde(default)]
    script_noteworthy: String,
    pub links: Vec<PathLink>,
}
#[derive(Deserialize)]
pub(crate) struct PathLink {
    pub target: u16,
    #[serde(rename = "fDist")]
    distance: f32,
    flags: u8,
    #[serde(rename = "negotiationLink")]
    pub negotiation: u8,
    #[serde(rename = "disconnectCount")]
    pub disconnect_count: u8,
}

impl PathNode {
    pub fn position(&self) -> [f32; 3] {
        let [x, y, z] = self.origin;
        [x, z, -y].map(|value| value * crate::assets::SOURCE_UNIT_METERS)
    }

    pub fn native(&self) -> NativePathNode {
        NativePathNode {
            r#type: self.r#type,
            spawn_flags: self.spawnflags,
            on_elevator: self.script_noteworthy.starts_with("elevator_")
                && self.script_noteworthy.ends_with("_moving"),
        }
    }
}

impl PathLink {
    pub fn cost(&self) -> f32 {
        self.distance * crate::assets::SOURCE_UNIT_METERS
    }
}

impl PathData {
    pub fn read(bytes: &[u8]) -> Result<(Self, HashMap<u16, usize>), String> {
        let data: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("Invalid external pathdata: {error}"))?;
        if data.nodes.is_empty() {
            return Err("External pathdata has no nodes".into());
        }
        let ids: HashMap<_, _> = data
            .nodes
            .iter()
            .enumerate()
            .map(|(slot, node)| (node.index, slot))
            .collect();
        if ids.len() != data.nodes.len() {
            return Err("External pathdata has duplicate native node IDs".into());
        }
        for node in &data.nodes {
            if node.origin.iter().any(|value| !value.is_finite()) {
                return Err(format!(
                    "Native node {} has a nonfinite position",
                    node.index
                ));
            }
            for (ordinal, link) in node.links.iter().enumerate() {
                if !ids.contains_key(&link.target)
                    || !link.distance.is_finite()
                    || link.distance < 0.
                {
                    return Err(format!(
                        "Native node {} link {ordinal} has an invalid target or cost",
                        node.index
                    ));
                }
            }
        }
        Ok((data, ids))
    }
}

/// Gameplay zones and streaming zones have independent boundaries.
pub(crate) fn bind(game: &mut GameDefinition, bytes: &[u8]) -> Result<(), String> {
    let (data, _) = PathData::read(bytes)?;
    let zones = derive_zones(game, &data)?;
    let authored: HashMap<_, _> = game
        .content
        .navigation_links
        .iter()
        .map(|link| (link.id.0.as_str(), link))
        .collect();
    let mut nodes = Vec::with_capacity(data.nodes.len());
    let mut links = Vec::with_capacity(data.nodes.iter().map(|node| node.links.len()).sum());
    for node in &data.nodes {
        let zone = zones.get(&node.index).ok_or_else(|| {
            format!(
                "Native node {} has no authored gameplay-zone owner",
                node.index
            )
        })?;
        if !game.content.zones.iter().any(|defined| defined.id == *zone) {
            return Err(format!(
                "Native node {} names unknown gameplay zone {}",
                node.index, zone.0
            ));
        }
        nodes.push(NavigationNode {
            id: ContentId(format!("node.native.{}", node.index)),
            position: node.position(),
            zone: zone.clone(),
            native: Some(node.native()),
        });
        for (ordinal, link) in node.links.iter().enumerate() {
            let id = format!("link.native.{}.{ordinal}", node.index);
            let previous = authored.get(id.as_str());
            let mut row = NavigationLink {
                id: ContentId(id.clone()),
                from: ContentId(format!("node.native.{}", node.index)),
                to: ContentId(format!("node.native.{}", link.target)),
                traversal: Traversal::Walk,
                cost: Some(link.cost()),
                connection: previous.and_then(|value| value.connection.clone()),
                blockers: previous.map_or_else(Vec::new, |value| value.blockers.clone()),
                source_animation: None,
                negotiation: None,
            };
            if link.negotiation != 0 {
                let source = previous.ok_or_else(|| format!(
                    "Native negotiation {id} ({}) requires authored source traversal and endpoint metadata; external pathdata omits radius/minimum-use-distance/overlap", node.animscript))?;
                let native = source.negotiation.as_ref().ok_or_else(|| {
                    format!("Native negotiation {id} has no source endpoint metadata")
                })?;
                if native.start.index != node.index
                    || native.end.index != link.target
                    || native.flags != link.flags
                    || native.disconnect_count != link.disconnect_count
                    || (native.cost - link.cost()).abs() > 0.0001
                {
                    return Err(format!(
                        "Authored negotiation {id} disagrees with external native link"
                    ));
                }
                row.cost = Some(native.cost);
                row.traversal = source.traversal;
                row.source_animation = source.source_animation.clone();
                row.negotiation = Some(native.clone());
                if row.source_animation.is_none() {
                    return Err(format!(
                        "Native negotiation {id} lacks source animation binding"
                    ));
                }
            }
            links.push(row);
        }
    }
    links.extend(
        game.content
            .navigation_links
            .iter()
            .filter(|link| !link.id.0.starts_with("link.native."))
            .cloned(),
    );
    nodes.extend(
        game.content
            .navigation_nodes
            .iter()
            .filter(|node| !node.id.0.starts_with("node.native."))
            .cloned(),
    );
    game.content.navigation_nodes = nodes;
    game.content.navigation_links = links;
    Ok(())
}

fn derive_zones(game: &GameDefinition, data: &PathData) -> Result<BTreeMap<u16, ZoneId>, String> {
    use avian3d::prelude::{Collider, SimpleCollider};
    use bevy::prelude::{Quat, Vec3};
    let shapes = game
        .access
        .volumes
        .iter()
        .map(|volume| {
            let vertices = volume
                .volume
                .vertices
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect::<Vec<_>>();
            let collider = Collider::convex_hull(&vertices).ok_or_else(|| {
                format!(
                    "Gameplay zone {} has an invalid source volume {}",
                    volume.zone.0, volume.volume.id
                )
            })?;
            let origin = Vec3::from_array(volume.volume.position);
            let bounds = collider.aabb(origin, Quat::IDENTITY, crate::assets::SOURCE_UNIT_METERS);
            Ok((&volume.zone, origin, bounds, collider))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut zones = game.navigation_zones.clone();
    let mut unresolved = Vec::new();
    for node in &data.nodes {
        if zones.contains_key(&node.index) {
            continue;
        }
        let position = Vec3::from_array(node.position());
        let owners: BTreeSet<_> = shapes
            .iter()
            .filter_map(|(zone, origin, bounds, shape)| {
                (position.cmpge(bounds.min).all()
                    && position.cmple(bounds.max).all()
                    && shape.contains_point(*origin, Quat::IDENTITY, position))
                .then_some(*zone)
            })
            .collect();
        if owners.len() == 1 || game.map != crate::maps::MapId::Origins {
            // Exterior nodes stay outside the gameplay volume until their negotiation.
            let zone = owners
                .into_iter()
                .next()
                .cloned()
                .unwrap_or_else(|| ZoneId("zone.unassigned".into()));
            zones.insert(node.index, zone);
        } else {
            unresolved.push(format!(
                "{}:{}",
                node.index,
                if owners.is_empty() {
                    "outside source volumes".into()
                } else {
                    owners
                        .iter()
                        .map(|zone| zone.0.as_str())
                        .collect::<Vec<_>>()
                        .join("+")
                }
            ));
        }
    }
    if !unresolved.is_empty() {
        return Err(format!(
            "{} native navigation nodes require explicit authored zone ownership: {}",
            unresolved.len(),
            unresolved
                .iter()
                .take(24)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(zones)
}

#[test]
fn native_paths_keep_directed_ids_and_convert_costs_and_axes_once() {
    let mut game: GameDefinition = super::read(std::path::Path::new("gameplay/origins/game.json"));
    game.content.navigation_nodes.clear();
    game.content.navigation_links.clear();
    game.access.volumes.clear();
    let zone = game.content.zones[0].id.clone();
    game.navigation_zones = BTreeMap::from([(19, zone.clone()), (87, zone)]);
    let mut source = serde_json::json!({"nodes": [
        {"index": 87, "type": 1, "origin": [50, -100, 25], "spawnflags": 0,
         "animscript": "", "links": [{"target": 19, "fDist": 100., "flags": 0,
         "negotiationLink": 0, "disconnectCount": 0}]},
        {"index": 19, "type": 1, "origin": [50, 0, 25], "spawnflags": 0,
         "animscript": "", "links": []}
    ]});
    bind(&mut game, &serde_json::to_vec(&source).unwrap()).unwrap();
    let nodes = &game.content.navigation_nodes;
    assert_eq!(nodes.len(), 2);
    for (actual, expected) in nodes[0].position.into_iter().zip([1.27, 0.635, 2.54]) {
        assert!((actual - expected).abs() < 1e-5);
    }
    assert_eq!(game.content.navigation_links.len(), 1);
    let edge = &game.content.navigation_links[0];
    assert_eq!(edge.from, nodes[0].id);
    assert_eq!(edge.to, nodes[1].id);
    assert!((edge.cost.unwrap() - 2.54).abs() < 1e-5);
    source["nodes"][1]["index"] = 87.into();
    assert!(
        bind(&mut game, &serde_json::to_vec(&source).unwrap())
            .unwrap_err()
            .contains("duplicate")
    );
    source["nodes"][1]["index"] = 19.into();
    source["nodes"][0]["links"][0]["target"] = 20.into();
    assert!(
        bind(&mut game, &serde_json::to_vec(&source).unwrap())
            .unwrap_err()
            .contains("invalid target")
    );
}
