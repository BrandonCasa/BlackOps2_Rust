//! The Bowie rig has a skinned launch blade. The other rigs use a separate projectile.
use super::{
    GameDefinition, RenderOnly, Rig, WeaponAnimation, WeaponDefinition, WeaponId, WeaponInventory,
    camo,
};
use crate::{
    animation::RestPose, rendering::native_weapon_view::NativeWeaponViewOwner,
    weapons::WeaponAction,
};
use bevy::{prelude::*, world_serialization::WorldInstanceReady};

#[derive(Component)]
pub(super) struct LoadedBlade {
    owner: Entity,
    weapon: WeaponId,
    rig: Entity,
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

/// The launcher rig carries its own offhand knife, including the Bowie
/// variant. Keep the matching arm and weapon tracks on the same melee clip.
pub(super) fn held_melee(weapon: &WeaponDefinition) -> Option<&WeaponDefinition> {
    (weapon.id.0.starts_with("weapon.knife_ballistic_")
        && weapon.id.0.ends_with("_zm")
        && weapon
            .animation_actions
            .contains_key(&WeaponAnimation::Melee))
    .then_some(weapon)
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
    let mut socket = None;
    let mut integrated = false;
    for child in children.iter_descendants(event.entity) {
        let Ok(name) = names.get(child) else { continue };
        match name.as_str() {
            "tag_clip" => socket = Some(child),
            "tag_blade" => integrated = true,
            _ => {}
        }
    }
    let Some(socket) = socket else { return };
    let binding = LoadedBlade {
        owner: rig.owner,
        weapon: rig.weapon.clone(),
        rig: event.entity,
    };
    if integrated {
        // The Bowie model has both tags. Its launch blade vertices are
        // weighted to tag_clip, not to the extra tag_blade locator.
        commands
            .entity(socket)
            .insert((binding, Visibility::Hidden));
        return;
    }
    // The socket already inherits the model's inch conversion. Undo the static
    // glTF blade's Y-up basis once, keeping the base of the blade on the socket.
    let mut blade = commands.spawn((
        Name::new("Loaded ballistic knife blade"),
        binding,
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
    rigs: Query<&Rig>,
    mut blades: Query<(&LoadedBlade, &mut Visibility)>,
    #[cfg(feature = "dev-tools")] validator: Option<Res<crate::validation::Controller>>,
) {
    for (blade, mut visible) in &mut blades {
        let shown = inventories.get(blade.owner).is_ok_and(|inventory| {
            show(
                inventory,
                &blade.weapon,
                rigs.get(blade.rig).ok().and_then(|rig| rig.playback),
            )
        });
        // Only the paused comparison may mask a loaded blade. A failed
        // diagnostic must never leave the actual weapon hidden on resume.
        #[cfg(feature = "dev-tools")]
        let shown = shown
            && (validator.as_ref().is_none_or(|v| !v.inspecting_frame())
                || crate::rendering::RenderFeature::BallisticBlade.enabled());
        visible.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn show(inventory: &WeaponInventory, id: &WeaponId, playback: Option<WeaponAnimation>) -> bool {
    // The reload clip moves the replacement from offscreen into the hilt
    // before the ammunition transfer. Cancelling the action cancels that blade.
    let inserting = matches!(inventory.action, WeaponAction::Reloading { .. })
        && matches!(
            playback,
            Some(WeaponAnimation::Reload | WeaponAnimation::ReloadEmpty)
        );
    inventory
        .active()
        .is_some_and(|gun| gun.definition == *id && (gun.magazine > 0 || inserting))
}

pub(super) fn hide_empty_joints(
    mut joints: Query<(&Visibility, &mut Transform), (With<LoadedBlade>, With<RestPose>)>,
) {
    // A hidden joint still deforms the mesh. Animation restores its rest pose
    // before each sample, so only collapse the empty skinned blade this frame.
    for (visibility, mut pose) in &mut joints {
        if *visibility == Visibility::Hidden {
            pose.scale = Vec3::ZERO;
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;

    let camera = world
        .query_filtered::<&GlobalTransform, With<super::GameCamera>>()
        .single(world)
        .ok()
        .copied();
    let mut rigs = world.query::<(&Rig, &InheritedVisibility)>();
    let mut rows = Vec::new();
    for (entity, blade, parent, global, visible) in world
        .query::<(
            Entity,
            &LoadedBlade,
            &ChildOf,
            &GlobalTransform,
            &InheritedVisibility,
        )>()
        .iter(world)
    {
        let integrated = world.get::<RestPose>(entity).is_some();
        let socket = if integrated { entity } else { parent.parent() };
        let model = if integrated { blade.rig } else { entity };
        let Some(pose) = world.get::<Transform>(socket) else {
            continue;
        };
        let rig = world.get::<Rig>(blade.rig);
        let relevant = |r: &Rig| r.owner == blade.owner && r.weapon == blade.weapon;
        let arms_clip = rigs
            .iter(world)
            .find(|(r, _)| relevant(r) && r.arms && !r.left)
            .and_then(|(r, _)| r.selected_clip.as_ref())
            .map(|id| &id.0);
        let spare_knife = rigs
            .iter(world)
            .any(|(r, visible)| relevant(r) && r.knife && visible.get());
        let (draws, shown_draws) = crate::rendering::animated_models::surface_counts(world, model);
        let mut meshes = 0;
        let mut shown = 0;
        let mut offhand = None;
        let mut muzzle = None;
        let mut stack = vec![(blade.rig, integrated)];
        while let Some((child, on_blade)) = stack.pop() {
            if let Some(nodes) = world.get::<Children>(child) {
                stack.extend(nodes.iter().map(|e| (e, on_blade || e == model)));
            }
            if let (Some(name), Some(pose)) = (
                world.get::<Name>(child),
                world.get::<GlobalTransform>(child),
            ) {
                match name.as_str() {
                    "tag_knife_fx" => offhand = Some(pose.translation()),
                    "tag_flash" => muzzle = Some(pose.translation()),
                    _ => {}
                }
            }
            if on_blade && world.get::<Mesh3d>(child).is_some() {
                meshes += 1;
                shown += usize::from(
                    world
                        .get::<InheritedVisibility>(child)
                        .is_some_and(|v| v.get()),
                );
            }
        }
        let rest = world.get::<RestPose>(socket);
        let scale = global.affine().matrix3.x_axis.length();
        let camera_space = camera.map(|camera| {
            camera
                .affine()
                .inverse()
                .transform_point3(global.translation())
        });
        let offhand_view = camera.zip(offhand).map(|(camera, position)| {
            camera
                .affine()
                .inverse()
                .transform_point3(position)
                .to_array()
        });
        rows.push(json!({
            "weapon": blade.weapon.0, "meshes": meshes,
            "comparison_enabled": crate::rendering::RenderFeature::BallisticBlade.enabled(),
            "arms_clip": arms_clip, "spare_knife": spare_knife,
            "integrated": integrated, "entity": entity.to_bits(),
            "draws": draws, "shown_draws": shown_draws,
            "animation": rig.and_then(|r| r.playback.map(|p| format!("{p:?}"))),
            "sample": rig.and_then(|r| r.source_sample),
            "scale": scale, "view": camera_space.map(|p| p.to_array()),
            "offhand_view": offhand_view, "muzzle": muzzle.map(|p| p.to_array()),
            "axis": global.affine().matrix3.x_axis.to_array(),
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
    fn only_the_six_zombies_knife_variants_have_a_launch_blade() {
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
    fn ballistic_swipe_uses_the_held_knife_and_requires_an_authored_clip() {
        let mut held = knife("weapon.knife_ballistic_bowie_zm");
        assert!(held_melee(&held).is_none());
        held.animation_actions.insert(
            WeaponAnimation::Melee,
            crate::origins::ContentId("viewmodel_b_knife_melee_swipe".into()),
        );
        assert_eq!(held_melee(&held).unwrap().id, held.id);
        held.id = WeaponId("weapon.m1911_zm".into());
        assert!(held_melee(&held).is_none());
    }

    #[test]
    fn incoming_blade_follows_reload_but_cannot_survive_an_interruption() {
        let knife = knife("weapon.knife_ballistic_zm");
        let mut inventory = WeaponInventory::default();
        inventory.grant(&knife).unwrap();
        for action in [
            WeaponAnimation::Idle,
            WeaponAnimation::SprintLoop,
            WeaponAnimation::Melee,
            WeaponAnimation::Unequip,
        ] {
            assert!(show(&inventory, &knife.id, Some(action)));
        }
        inventory.set_ammo(&knife, 0, None, 2).unwrap();
        inventory.action = WeaponAction::Reloading {
            remaining: 1.0,
            empty: true,
            transferred: false,
        };
        assert!(!show(
            &inventory,
            &knife.id,
            Some(WeaponAnimation::LastShot)
        ));
        assert!(show(&inventory, &knife.id, Some(WeaponAnimation::Reload)));
        assert_eq!(inventory.active().unwrap().magazine, 0);
        inventory.action = WeaponAction::Ready;
        assert!(!show(&inventory, &knife.id, Some(WeaponAnimation::Reload)));
    }

    #[test]
    fn hiding_bowie_blade_collapses_only_its_skinned_joint() {
        let mut world = World::new();
        let knife = knife("weapon.knife_ballistic_bowie_zm");
        let pose = Transform::from_xyz(4., 0., 0.);
        let joint = world
            .spawn((
                LoadedBlade {
                    owner: Entity::PLACEHOLDER,
                    weapon: knife.id,
                    rig: Entity::PLACEHOLDER,
                },
                pose,
                RestPose(pose),
                Visibility::Hidden,
            ))
            .id();
        let hilt = world.spawn((pose, RestPose(pose), Visibility::Hidden)).id();
        world.run_system_once(hide_empty_joints).unwrap();
        assert_eq!(world.get::<Transform>(joint).unwrap().scale, Vec3::ZERO);
        assert_eq!(world.get::<Transform>(hilt).unwrap().scale, Vec3::ONE);
        // The animation system starts the next tick at the authored rest scale.
        world
            .entity_mut(joint)
            .insert((pose, Visibility::Inherited));
        world.run_system_once(hide_empty_joints).unwrap();
        assert_eq!(*world.get::<Transform>(joint).unwrap(), pose);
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
                .spawn((
                    LoadedBlade {
                        owner,
                        weapon,
                        rig: Entity::PLACEHOLDER,
                    },
                    Visibility::Hidden,
                ))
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
