use super::{
    ContentId, GameDefinition, NativePathNode, NavigationLink, NavigationNode, Traversal, ZoneId,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Deserialize)]
struct PathData {
    nodes: Vec<PathNode>,
}
#[derive(Deserialize)]
struct PathNode {
    index: u16,
    r#type: u8,
    origin: [f32; 3],
    spawnflags: i32,
    animscript: String,
    #[serde(default)]
    script_noteworthy: String,
    links: Vec<PathLink>,
}
#[derive(Deserialize)]
struct PathLink {
    target: u16,
    #[serde(rename = "fDist")]
    distance: f32,
    flags: u8,
    #[serde(rename = "negotiationLink")]
    negotiation: u8,
    #[serde(rename = "disconnectCount")]
    disconnect_count: u8,
}

/// Gameplay zones and streaming zones have independent boundaries.
pub(crate) fn bind(game: &mut GameDefinition, bytes: &[u8]) -> Result<(), String> {
    let data: PathData = serde_json::from_slice(bytes)
        .map_err(|error| format!("Invalid external pathdata: {error}"))?;
    if data.nodes.is_empty() {
        return Err("External pathdata has no nodes".into());
    }
    let ids: BTreeSet<_> = data.nodes.iter().map(|node| node.index).collect();
    if ids.len() != data.nodes.len() {
        return Err("External pathdata has duplicate native node IDs".into());
    }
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
        let [x, y, z] = node.origin;
        let position = [x * 0.0254, z * 0.0254, -y * 0.0254];
        if position.iter().any(|value| !value.is_finite()) {
            return Err(format!(
                "Native node {} has a nonfinite position",
                node.index
            ));
        }
        nodes.push(NavigationNode {
            id: ContentId(format!("node.native.{}", node.index)),
            position,
            zone: zone.clone(),
            native: Some(NativePathNode {
                r#type: node.r#type,
                spawn_flags: node.spawnflags,
                on_elevator: node.script_noteworthy.starts_with("elevator_")
                    && node.script_noteworthy.ends_with("_moving"),
            }),
        });
        for (ordinal, link) in node.links.iter().enumerate() {
            if !ids.contains(&link.target) || !link.distance.is_finite() || link.distance < 0. {
                return Err(format!(
                    "Native node {} link {ordinal} has an invalid target or cost",
                    node.index
                ));
            }
            let id = format!("link.native.{}.{ordinal}", node.index);
            let previous = authored.get(id.as_str());
            let mut row = NavigationLink {
                id: ContentId(id.clone()),
                from: ContentId(format!("node.native.{}", node.index)),
                to: ContentId(format!("node.native.{}", link.target)),
                traversal: Traversal::Walk,
                cost: Some(link.distance * 0.0254),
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
                    || (native.cost - link.distance * 0.0254).abs() > 0.0001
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
        let [x, y, z] = node.origin;
        let position = Vec3::new(x, z, -y) * 0.0254;
        if !position.is_finite() {
            return Err(format!(
                "Native node {} has nonfinite source coordinates",
                node.index
            ));
        }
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
