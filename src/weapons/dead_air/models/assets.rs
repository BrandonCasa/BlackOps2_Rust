//! Imported actions. Object names identify their parent mechanism. No model
//! data or animation is inherited from the weapon handling profile.
use super::*;
use crate::maps::dead_air::stage::{asset_surface, exports::Models};
#[cfg(feature = "renzora")]
use bevy::light as bevy_light;
use bevy::{
    camera::{
        primitives::Aabb,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    world_serialization::WorldInstanceReady,
};

// Registration and availability must agree on every client, including
// headless games. Adding a file to this list also embeds it in the build.
macro_rules! catalogue {
    ($($family:ident => $file:literal),* $(,)?) => {
        fn register(_app: &mut App) {
            $(bevy::asset::embedded_asset!(_app, $file);)*
        }
        pub(super) fn path(id: &str) -> Option<&'static str> {
            match design(id)?.0.id {
                $($family => Some(concat!("embedded://", env!("CARGO_PKG_NAME"),
                    "/weapons/dead_air/models/", $file)),)*
                _ => None,
            }
        }
        #[cfg(test)]
        const FILES: &[(&str, &[u8])] = &[$(($family, include_bytes!($file))),*];
    }
}

catalogue! {
    RIPTIDE => "riptide.glb",
    CUTLASS => "cutlass.glb",
    MORSE => "morse.glb",
    HARPOON => "harpoon.glb",
    CORONA => "corona.glb",
    RELAY => "relay.glb",
    SIREN => "siren.glb",
    UNDERTOW => "undertow.glb",
}

pub(super) fn install(app: &mut App) {
    register(app);
    app.add_observer(mount).add_systems(Update, assemble);
}

fn action(name: &str, packed: bool) -> Option<Group> {
    let mut fields = name.split(['.', '_']);
    let group = match fields.next()? {
        "Body" => Group::Body,
        "Trigger" => Group::Trigger,
        "Bolt" => Group::Bolt,
        "Magazine" => Group::Magazine,
        "Pump" => Group::Pump,
        "Cylinder" => Group::Cylinder,
        "Rotor" => Group::Rotor,
        "Catch" => Group::Catch,
        "Lever" => Group::Lever,
        "Barrel" => Group::Barrel,
        "Hammer" => Group::Hammer,
        "Cell" => Group::Cell,
        "Sight" => Group::Sight,
        _ => return None,
    };
    match fields.next() {
        Some("PaP") if !packed => None,
        Some("Base") if packed => None,
        _ => Some(group),
    }
}

#[derive(Component)]
struct Pending {
    weapon: WeaponId,
    held: bool,
    carrier: Option<Entity>,
    file: Handle<Gltf>,
    datum: Entity,
    mechanism: Entity,
    brass: Entity,
}

fn mount(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    server: Res<AssetServer>,
    rigs: Query<&crate::presentation::Rig>,
    displays: Query<&DisplayWeapon>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let root = event.entity;
    let (weapon, held, carrier) = if let Ok(rig) = rigs.get(root) {
        if rig.arms || rig.knife {
            return;
        }
        (&rig.weapon, true, None)
    } else if let Ok(display) = displays.get(root) {
        (&display.weapon, false, display.carrier)
    } else {
        return;
    };
    let Some(source) = path(&weapon.0) else {
        return;
    };
    let joint = |tag: &str| {
        children
            .iter_descendants(root)
            .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == tag))
    };
    let (Some(datum), Some(mechanism), Some(brass)) =
        (joint("datum"), joint("mechanism"), joint("tag_brass"))
    else {
        warn!("Incomplete Station 09 weapon sockets for {}", weapon.0);
        return;
    };
    commands.entity(root).remove::<Assembly>().insert(Pending {
        weapon: weapon.clone(),
        held,
        carrier,
        file: server.load(source),
        datum,
        mechanism,
        brass,
    });
}

#[derive(Bundle, Clone)]
struct Draw {
    mesh: Mesh3d,
    paint: MeshMaterial3d<Surface>,
    bounds: Aabb,
    transform: Transform,
}

struct Kit {
    _source: Handle<Gltf>,
    groups: Vec<(Group, Vec<Draw>)>,
    center: f32,
}

impl Kit {
    fn load(pending: &Pending, models: &Models, materials: &mut Assets<Surface>) -> Option<Self> {
        let (_, packed) = design(&pending.weapon.0)?;
        let mut groups: Vec<(Group, Vec<Draw>)> = Vec::new();
        let mut finishes = HashMap::new();
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for part in models.read(&pending.file)? {
            let Some(group) = action(&part.name, packed) else {
                continue;
            };
            let paint = finishes.entry(part.source.id()).or_insert_with(|| {
                let mut base = part.material;
                let e = base.emissive;
                let energy = e.red.max(e.green).max(e.blue);
                if packed && energy > 0. {
                    let color = accent(&pending.weapon.0).unwrap().to_linear();
                    let gain = energy * 1.65;
                    base.emissive =
                        LinearRgba::rgb(color.red * gain, color.green * gain, color.blue * gain);
                }
                MeshMaterial3d(materials.add(asset_surface(base, pending.held)))
            });
            // Blender exports metres. Animation joints use millimetres in
            // this same local frame, with +X forward, +Y up and +Z right.
            let transform = Transform::from_scale(Vec3::splat(1000.)).mul_transform(part.transform);
            let matrix = transform.to_matrix();
            let center = matrix.transform_point3(part.bounds.center.into()).x;
            let span = matrix
                .row(0)
                .truncate()
                .abs()
                .dot(part.bounds.half_extents.into());
            min = min.min(center - span);
            max = max.max(center + span);
            let draw = Draw {
                mesh: part.mesh,
                bounds: part.bounds,
                paint: paint.clone(),
                transform,
            };
            if let Some((_, draws)) = groups.iter_mut().find(|(g, _)| *g == group) {
                draws.push(draw);
            } else {
                groups.push((group, vec![draw]));
            }
        }
        (!groups.is_empty()).then(|| Self {
            _source: pending.file.clone(),
            groups,
            center: (min + max) * 0.5,
        })
    }
}

fn assemble(
    mut commands: Commands,
    waiting: Query<(Entity, &Pending)>,
    server: Res<AssetServer>,
    models: Models,
    mut materials: ResMut<Assets<Surface>>,
    mut poses: Query<&mut Transform>,
    mut kits: Local<HashMap<(WeaponId, bool), Kit>>,
) {
    for (root, pending) in &waiting {
        let key = (pending.weapon.clone(), pending.held);
        let kit = match kits.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                if !server.is_loaded_with_dependencies(pending.file.id()) {
                    continue;
                }
                let Some(kit) = Kit::load(pending, &models, &mut materials) else {
                    continue;
                };
                entry.insert(kit)
            }
        };
        let Ok([mut datum, mut brass]) = poses.get_many_mut([pending.datum, pending.brass]) else {
            continue;
        };
        let grip = trigger(&pending.weapon);
        let pivot = if pending.held || pending.carrier.is_some() {
            grip
        } else {
            Vec3::new(kit.center, -12., 0.)
        };
        datum.translation = Vec3::new(-pivot.x, pivot.z, -pivot.y) / 25.4;
        brass.translation = Vec3::new(grip.x + 94., 0., 22.);
        if pending.held {
            commands.entity(pending.mechanism).insert(ActionRoot {
                rig: root,
                weapon: pending.weapon.clone(),
            });
        } else if let Some(owner) = pending.carrier {
            commands.entity(pending.mechanism).insert(Carried {
                owner,
                weapon: pending.weapon.clone(),
                support: None,
            });
        }
        for (group, draws) in &kit.groups {
            let pivot = commands
                .spawn((
                    ChildOf(pending.mechanism),
                    *group,
                    Transform::IDENTITY,
                    Visibility::Inherited,
                ))
                .id();
            for draw in draws {
                let mut piece = commands.spawn((ChildOf(pivot), draw.clone()));
                if pending.held {
                    piece.insert((
                        RenderLayers::layer(1),
                        NoFrustumCulling,
                        bevy_light::NotShadowCaster,
                    ));
                }
            }
        }
        commands.entity(root).remove::<Pending>().insert(Assembly {
            #[cfg(feature = "dev-tools")]
            draws: kit.groups.iter().map(|(_, pieces)| pieces.len()).sum(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_duplicate_names_and_upgrade_trims_keep_their_action() {
        for packed in [false, true] {
            assert_eq!(action("Trigger_guard.014", packed), Some(Group::Trigger));
            assert_eq!(action("Body.002", packed), Some(Group::Body));
            assert_eq!(action("Rotor_PaP_key", packed).is_some(), packed);
            assert_eq!(action("Rotor_Base_key", packed).is_some(), !packed);
            assert!(action("Camera", packed).is_none());
        }
    }

    #[test]
    fn registered_glbs_contain_complete_blender_actions_and_embedded_materials() {
        for &(id, bytes) in FILES {
            let (model, _) = design(id).unwrap();
            assert_eq!(path(id), path(model.packed));
            assert!(bytes.starts_with(b"glTF\x02\0\0\0"));
            let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
            let file: serde_json::Value = serde_json::from_slice(&bytes[20..20 + n]).unwrap();
            assert!(
                file["asset"]["generator"]
                    .as_str()
                    .unwrap()
                    .contains("Blender")
            );
            assert!(file.get("skins").is_none() && file.get("animations").is_none());
            for image in file["images"].as_array().unwrap() {
                assert!(image["bufferView"].is_number());
                assert_eq!(image["mimeType"], "image/png");
            }
            let mut assemblies = [Vec::new(), Vec::new()];
            for node in file["nodes"].as_array().unwrap() {
                assert!(node.get("children").is_none(), "{id} has a nested object");
                let name = node["name"].as_str().unwrap();
                let mesh = &file["meshes"][node["mesh"].as_u64().unwrap() as usize];
                for primitive in mesh["primitives"].as_array().unwrap() {
                    assert!(primitive["material"].is_number());
                    assert_eq!(primitive["mode"].as_u64().unwrap_or(4), 4);
                    for attr in ["POSITION", "NORMAL", "TANGENT", "TEXCOORD_0"] {
                        assert!(
                            primitive["attributes"][attr].is_number(),
                            "{id} {name} {attr}"
                        );
                    }
                }
                assert!(
                    action(name, false).or_else(|| action(name, true)).is_some(),
                    "{id} {name}"
                );
                for (i, groups) in assemblies.iter_mut().enumerate() {
                    groups.extend(action(name, i == 1));
                }
            }
            for groups in assemblies {
                assert!(groups.contains(&Group::Body) && groups.contains(&Group::Trigger));
                assert!(
                    groups
                        .iter()
                        .any(|g| matches!(g, Group::Magazine | Group::Cylinder | Group::Cell))
                );
            }
        }
    }
}
