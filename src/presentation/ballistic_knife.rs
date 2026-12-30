//! The launch blade is supplied as a projectile, separate from both hand models.
use super::{GameDefinition, RenderOnly, Rig, WeaponDefinition, WeaponId, WeaponInventory, camo};
use crate::rendering::native_weapon_view::NativeWeaponViewOwner;
use bevy::{prelude::*, world_serialization::WorldInstanceReady};

#[derive(Component)]
pub(super) struct LoadedBlade {
    owner: Entity,
    weapon: WeaponId,
}

fn scene(weapon: &WeaponDefinition) -> Option<&str> {
    if !weapon.id.0.starts_with("weapon.knife_ballistic_")
        || !weapon.id.0.ends_with("_zm")
        || weapon
            .model_parts
            .iter()
            .any(|piece| piece.tag == "tag_clip")
    {
        return None;
    }
    weapon.effects.projectile_scene.as_deref()
}

pub(super) fn attach(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    game: Option<Res<GameDefinition>>,
    server: Res<AssetServer>,
    rigs: Query<&Rig>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok(rig) = rigs.get(event.entity) else {
        return;
    };
    if rig.arms || rig.knife || rig.left || rig.ads || rig.part.is_some() {
        return;
    }
    let Some(path) = game
        .as_deref()
        .and_then(|g| g.content.weapon(&rig.weapon))
        .and_then(scene)
    else {
        return;
    };
    let Some(socket) = children.iter_descendants(event.entity).find(|&child| {
        names
            .get(child)
            .is_ok_and(|name| name.as_str() == "tag_clip")
    }) else {
        return;
    };
    // The socket already inherits the model's inch conversion. Undo the static
    // glTF blade's Y-up basis once, keeping the base of the blade on the socket.
    let mut blade = commands.spawn((
        Name::new("Loaded ballistic knife blade"),
        LoadedBlade {
            owner: rig.owner,
            weapon: rig.weapon.clone(),
        },
        NativeWeaponViewOwner(rig.owner),
        RenderOnly.root(&server, path),
        Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        Visibility::Hidden,
        ChildOf(socket),
    ));
    if rig.weapon.0.ends_with("_upgraded_zm") {
        blade.insert(camo::PackCamo);
    }
}

pub(super) fn update(
    inventories: Query<&WeaponInventory>,
    mut blades: Query<(&LoadedBlade, &mut Visibility)>,
) {
    for (blade, mut visible) in &mut blades {
        let loaded = inventories
            .get(blade.owner)
            .ok()
            .and_then(WeaponInventory::active)
            .is_some_and(|gun| gun.definition == blade.weapon && gun.magazine > 0);
        visible.set_if_neq(if loaded {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use crate::animation::RestPose;
    use serde_json::json;

    let mut rows = Vec::new();
    for (entity, blade, socket, global, visible) in world
        .query::<(
            Entity,
            &LoadedBlade,
            &ChildOf,
            &GlobalTransform,
            &InheritedVisibility,
        )>()
        .iter(world)
    {
        let socket = socket.parent();
        let Some(pose) = world.get::<Transform>(socket) else {
            continue;
        };
        let mut meshes = 0;
        let mut shown = 0;
        let mut stack = vec![entity];
        while let Some(child) = stack.pop() {
            if let Some(nodes) = world.get::<Children>(child) {
                stack.extend(nodes.iter());
            }
            if world.get::<Mesh3d>(child).is_some() {
                meshes += 1;
                shown += usize::from(
                    world
                        .get::<InheritedVisibility>(child)
                        .is_some_and(|v| v.get()),
                );
            }
        }
        let rest = world.get::<RestPose>(socket);
        rows.push(json!({
            "weapon": blade.weapon.0, "meshes": meshes,
            "visible": visible.get() && shown > 0 && global.affine().matrix3.determinant() != 0.,
            "local": pose.translation.to_array(), "world": global.translation().to_array(),
            "shift": rest.map(|r| r.0.translation.distance(pose.translation)),
            "angle": rest.map(|r| r.0.rotation.angle_between(pose.rotation)),
        }));
    }
    serde_json::Value::Array(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn knife(id: &str) -> WeaponDefinition {
        let mut weapon: WeaponDefinition = serde_json::from_value(serde_json::json!({
            "id": id, "name": "Ballistic Knife", "category": "bullet", "damage": 250,
            "magazine": 1, "reserve": 4, "fire_interval": 0.5, "reload_seconds": 1.5
        }))
        .unwrap();
        weapon.effects.projectile_scene = Some("model_export/blade.glb#Scene0".into());
        weapon
    }

    #[test]
    fn only_the_six_zombies_knife_variants_use_their_existing_projectile() {
        for variant in ["", "bowie_", "no_melee_"] {
            for upgrade in ["", "upgraded_"] {
                let id = format!("weapon.knife_ballistic_{variant}{upgrade}zm");
                let mut weapon = knife(&id);
                assert_eq!(scene(&weapon), Some("model_export/blade.glb#Scene0"));
                weapon.effects.projectile_scene = None;
                assert_eq!(scene(&weapon), None);
            }
        }
        for id in [
            "weapon.knife_zm",
            "weapon.knife_ballistic_mp",
            "weapon.ray_gun_zm",
        ] {
            assert_eq!(scene(&knife(id)), None);
        }
    }

    #[test]
    fn stowed_and_empty_knives_hide_blades_even_with_spare_ammunition() {
        let knife = knife("weapon.knife_ballistic_zm");
        let mut held = WeaponInventory::default();
        held.grant(&knife).unwrap();
        let mut world = World::new();
        let owner = world.spawn(held).id();
        let blades = [
            knife.id.clone(),
            WeaponId("weapon.knife_ballistic_upgraded_zm".into()),
        ]
        .map(|weapon| {
            world
                .spawn((LoadedBlade { owner, weapon }, Visibility::Hidden))
                .id()
        });
        for loaded in [1, 0, 1] {
            world
                .get_mut::<WeaponInventory>(owner)
                .unwrap()
                .set_ammo(&knife, loaded, None, 2)
                .unwrap();
            world.run_system_once(update).unwrap();
            assert_eq!(
                blades.map(|e| *world.get::<Visibility>(e).unwrap() == Visibility::Inherited),
                [loaded == 1, false]
            );
        }
    }
}
