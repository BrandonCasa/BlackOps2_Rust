//! A launcher's ammunition can be a separate model or part of its skinned mesh.
use super::HiddenTag;
use crate::{
    animation::RestPose,
    weapons::{WeaponAction, WeaponInventory},
};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Round {
    pub owner: Entity,
    pub local: bool,
}

pub(super) fn skinned(weapon: &str, joint: &str) -> bool {
    matches!(
        (weapon, joint),
        ("usrpg_mp", "tag_clip") | ("crossbow_mp", "tag_bullet" | "tag_bullet1")
    )
}

pub(super) fn update(
    inventories: Query<&WeaponInventory>,
    mut rounds: Query<
        (
            &Round,
            &mut Transform,
            Has<RestPose>,
            Option<&mut Visibility>,
        ),
        Without<HiddenTag>,
    >,
) {
    for (round, mut pose, joint, visible) in &mut rounds {
        let Ok(inventory) = inventories.get(round.owner) else {
            continue;
        };
        // The replacement round moves into the socket during the first-person
        // clip. The third-person attachment stays empty until the ammo transfer.
        let loaded = inventory.active().is_some_and(|gun| gun.magazine > 0);
        let inserting = round.local && matches!(inventory.action, WeaponAction::Reloading { .. });
        if joint {
            // Animation restores the bind pose before sampling on each frame.
            // A bone's visibility flag alone would leave weighted vertices behind.
            if !loaded && !inserting {
                pose.scale = Vec3::ZERO;
            }
        } else if let Some(mut visible) = visible {
            visible.set_if_neq(if loaded || inserting {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(
    world: &World,
    entity: Entity,
    tag: &str,
    worn: &super::Worn,
) -> Option<serde_json::Value> {
    use serde_json::json;

    fn meshes(world: &World, entity: Entity) -> (usize, usize) {
        let mesh = world.get::<Mesh3d>(entity).is_some();
        let shown = mesh
            && world
                .get::<InheritedVisibility>(entity)
                .is_some_and(|v| v.get());
        let mut count = (usize::from(mesh), usize::from(shown));
        if let Some(children) = world.get::<Children>(entity) {
            for child in children.iter() {
                let (all, visible) = meshes(world, child);
                count.0 += all;
                count.1 += visible;
            }
        }
        count
    }

    let attachment =
        world.get::<Round>(entity).is_some() && world.get::<super::Model>(entity).is_some();
    if !attachment
        && (!worn.local
            || !matches!(
                tag,
                "tag_clip"
                    | "tag_clip1"
                    | "tag_clip_full"
                    | "tag_bullet"
                    | "tag_bullet1"
                    | "tag_bolt"
                    | "j_bolt"
                    | "j_slide"
                    | "j_round"
                    | "j_rechamber"
                    | "j_reload"
                    | "j_barrel"
                    | "j_charging_handle"
                    | "j_ammo"
                    | "j_wire"
            ))
    {
        return None;
    }
    let global = world.get::<GlobalTransform>(entity)?;
    let visible = world
        .get::<InheritedVisibility>(entity)
        .is_some_and(|v| v.get())
        && global.affine().matrix3.determinant() != 0.;
    if attachment {
        let (count, shown) = meshes(world, entity);
        return Some(json!({
            "tag": if worn.id == "knife_ballistic_mp" { "blade" } else { "rocket" },
            "model": tag, "world": global.translation().to_array(),
            "visible": visible && shown > 0, "meshes": count, "shown": shown,
            "axis": global.affine().transform_vector3(Vec3::X).to_array(),
        }));
    }
    let rest = &world.get::<RestPose>(entity)?.0;
    let pose = world.get::<Transform>(entity)?;
    Some(json!({
        "tag": tag, "local": pose.translation.to_array(), "rotation": pose.rotation.to_array(),
        "world": global.translation().to_array(), "visible": visible,
        "shift": rest.translation.distance(pose.translation), "angle": rest.rotation.angle_between(pose.rotation),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        multiplayer::arsenal::Gun,
        weapons::{WeaponEmission, WeaponIntent},
    };
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn fired_blade_returns_in_the_view_animation_before_the_world_ammo_transfer() {
        let knife = Gun::new("knife_ballistic_mp").definition().unwrap();
        let mut held = WeaponInventory::default();
        held.grant(&knife).unwrap();
        let mut world = World::new();
        let owner = world.spawn(held).id();
        let [view, remote] = [true, false].map(|local| {
            world
                .spawn((
                    Round { owner, local },
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id()
        });
        let check = |world: &mut World, expected| {
            world.run_system_once(update).unwrap();
            assert_eq!(
                [view, remote].map(
                    |entity| *world.get::<Visibility>(entity).unwrap() == Visibility::Inherited
                ),
                expected
            );
        };
        check(&mut world, [true, true]);
        let step = |world: &mut World, input| {
            world.get_mut::<WeaponInventory>(owner).unwrap().tick(
                1. / 60.,
                input,
                std::slice::from_ref(&knife),
            )
        };
        let events = step(
            &mut world,
            WeaponIntent {
                pressed: true,
                held: true,
                ..default()
            },
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, WeaponEmission::Shot(_)))
        );
        check(&mut world, [false, false]);
        for _ in 0..30 {
            step(&mut world, default());
        }
        assert!(matches!(
            world.get::<WeaponInventory>(owner).unwrap().action,
            WeaponAction::Reloading { empty: true, .. }
        ));
        check(&mut world, [true, false]);
        for _ in 0..66 {
            step(&mut world, default());
        }
        check(&mut world, [true, true]);
    }

    #[test]
    fn empty_launcher_masks_only_the_loaded_round_after_pose_sampling() {
        assert!(skinned("usrpg_mp", "tag_clip"));
        assert!(skinned("crossbow_mp", "tag_bullet1"));
        assert!(skinned("crossbow_mp", "tag_bullet"));
        assert!(!skinned("crossbow_mp", "tag_clip"));
        assert!(!skinned("mp7_mp", "tag_clip"));
        let rpg = Gun::new("usrpg_mp").definition().unwrap();
        let mut held = WeaponInventory::default();
        held.grant(&rpg).unwrap();
        held.set_ammo(&rpg, 0, None, 0).unwrap();
        let mut world = World::new();
        let owner = world.spawn(held).id();
        let rest = Transform::from_xyz(14., 0., 2.);
        let joint = world
            .spawn((Round { owner, local: true }, RestPose(rest), rest))
            .id();
        world.run_system_once(update).unwrap();
        assert_eq!(world.get::<Transform>(joint).unwrap().scale, Vec3::ZERO);
        let sampled = Transform::from_xyz(18., 14., -4.);
        world.entity_mut(joint).insert(sampled);
        world
            .get_mut::<WeaponInventory>(owner)
            .unwrap()
            .set_ammo(&rpg, 1, None, 0)
            .unwrap();
        world.run_system_once(update).unwrap();
        assert_eq!(*world.get::<Transform>(joint).unwrap(), sampled);
    }
}
