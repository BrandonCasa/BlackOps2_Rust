//! Living actors temporarily hand their existing skeleton to the normal ragdoll solver.
use super::{Cheats, Gun, tools};
use crate::enemies::ragdoll::{self, Limb, PhysicalRagdoll};
use crate::{GameState, enemies::Zombie};
use avian3d::prelude::*;
use bevy::{ecs::system::SystemState, prelude::*};

#[derive(Component)]
pub(crate) struct LivingRagdoll {
    pub(crate) profile: Option<crate::origins::content::EnemyRagdoll>,
    released: Option<f32>,
    original_position: Vec3,
    root_offset: Option<Vec3>,
    animations: Vec<(Entity, AnimationPlayer)>,
}

pub(crate) fn profile<'a>(
    game: &'a crate::assets::GameDefinition,
    zombie: &Zombie,
    living: Option<&'a LivingRagdoll>,
) -> Option<&'a crate::origins::content::EnemyRagdoll> {
    living.and_then(|actor| actor.profile.as_ref()).or_else(|| {
        game.content
            .enemies
            .iter()
            .find(|enemy| enemy.id == zombie.definition)
            .and_then(|enemy| enemy.ragdoll.as_ref())
    })
}

fn sandbox_profile(
    world: &mut World,
    owner: Entity,
) -> Option<crate::origins::content::EnemyRagdoll> {
    // The Panzer has no authored death ragdoll. Use the existing humanoid joint
    // limits, fitted to this actor's actual skeleton at the moment of the grab.
    let game = world.resource::<crate::assets::GameDefinition>();
    let mut profile = game
        .content
        .enemies
        .iter()
        .find(|enemy| enemy.id.0 == "enemy.zombie")?
        .ragdoll
        .clone()?;
    let mut rigs = world.query::<&crate::enemies::ActorRig>();
    for bone in &mut profile.bones {
        let start = rigs
            .iter(world)
            .find_map(|rig| rig.socket(owner, &bone.joint))?;
        let end = rigs
            .iter(world)
            .find_map(|rig| rig.socket(owner, &bone.end_joint))?;
        let start = world.get::<GlobalTransform>(start)?;
        let end = world.get::<GlobalTransform>(end)?;
        let length = start.translation().distance(end.translation()) * 0.5;
        let scale = (length / bone.half_length).clamp(0.5, 3.);
        bone.half_length = length;
        bone.radius *= scale;
        bone.mass *= scale * scale * scale;
        bone.base = (start.to_matrix()
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(1. / crate::assets::SOURCE_UNIT_METERS),
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::ZERO,
            ))
        .to_cols_array();
    }
    Some(profile)
}

#[derive(Resource)]
pub(crate) struct PhysicsGun {
    pub held: Option<Entity>,
    pub distance: f32,
    // The picked surface point stays attached as the limb turns.
    grip: Option<(Entity, Vec3)>,
    pub(super) hit: Vec3,
}
impl Default for PhysicsGun {
    fn default() -> Self {
        Self {
            held: None,
            distance: 4.,
            grip: None,
            hit: Vec3::ZERO,
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        drive
            .run_if(active)
            .after(PhysicsSystems::Writeback)
            .before(crate::enemies::ragdoll::apply_pose)
            .run_if(in_state(GameState::Playing)),
    )
    .add_systems(
        PhysicsSchedule,
        pull.after(PhysicsStepSystems::First)
            .before(PhysicsStepSystems::BroadPhase)
            .run_if(in_state(GameState::Playing))
            .run_if(holding),
    );
}
fn holding(gun: Res<PhysicsGun>) -> bool {
    gun.held.is_some()
}

fn active(actors: Query<(), With<LivingRagdoll>>) -> bool {
    !actors.is_empty()
}

pub(super) fn grab(world: &mut World) {
    if world.resource::<PhysicsGun>().held.is_some() {
        return;
    }
    let Some((player, origin, direction, _)) = tools::aim(world) else {
        return;
    };
    let mut query = SystemState::<(
        crate::hit_regions::RayTargets,
        SpatialQuery,
        Query<(&Limb, &Position, &Rotation)>,
    )>::new(world);
    let (actors, spatial, limbs) = query.get(world).expect("game physics is installed");
    let alive = crate::hit_regions::cast(&actors, &spatial, player, origin, direction, 30.);
    let mut range = alive.as_ref().map_or(30., |hit| hit.hit.distance);
    if let Some(wall) = spatial.cast_ray_predicate(
        origin,
        direction,
        range,
        true,
        &crate::environment::solids([player]),
        &|entity| !actors.contains(entity),
    ) {
        range = wall.distance;
    }
    if let Some(hit) = spatial.cast_ray_predicate(
        origin,
        direction,
        range,
        true,
        &ragdoll::client_physics_filter(),
        &|entity| limbs.contains(entity),
    ) && let Ok((limb, position, rotation)) = limbs.get(hit.entity)
    {
        let owner = limb.owner;
        let point = origin + *direction * hit.distance;
        let local = rotation.0.inverse() * (point - position.0);
        if let Some(mut living) = world.get_mut::<LivingRagdoll>(owner) {
            living.released = None;
        }
        // Wake the connected bodies before the first spring impulse.
        world.entity_mut(hit.entity).remove::<Sleeping>();
        *world.resource_mut::<PhysicsGun>() = PhysicsGun {
            held: Some(owner),
            distance: hit.distance.clamp(1.5, 30.),
            grip: Some((hit.entity, local)),
            hit: point,
        };
        return;
    }
    let Some(hit) = alive else {
        world.resource_mut::<Cheats>().notice = "Aim at an enemy or body within 30 metres".into();
        return;
    };
    let owner = hit.target;
    if world.get::<Zombie>(owner).is_none()
        || world
            .get::<crate::hit_regions::SkeletalReady>(owner)
            .is_none()
    {
        world.resource_mut::<Cheats>().notice = "This enemy's native ragdoll is not ready".into();
        return;
    }
    if let Some(mut living) = world.get_mut::<LivingRagdoll>(owner) {
        living.released = None;
    } else {
        let authored = profile(
            world.resource::<crate::assets::GameDefinition>(),
            world.get::<Zombie>(owner).unwrap(),
            None,
        )
        .is_some();
        let profile = if authored {
            None
        } else {
            let Some(profile) = sandbox_profile(world, owner) else {
                world.resource_mut::<Cheats>().notice = "This enemy's skeleton is not ready".into();
                return;
            };
            Some(profile)
        };
        let mut rigs = world.query::<(Entity, &crate::enemies::ActorRig, &mut AnimationPlayer)>();
        let mut animations = Vec::new();
        for (entity, rig, mut player) in rigs.iter_mut(world) {
            if rig.owner() == owner {
                animations.push((entity, player.clone()));
                player.pause_all();
            }
        }
        let position = world
            .get::<Transform>(owner)
            .expect("skeletal actor pose")
            .translation;
        world.entity_mut(owner).insert((
            LivingRagdoll {
                profile,
                released: None,
                original_position: position,
                root_offset: None,
                animations,
            },
            ColliderDisabled,
            crate::enemies::ClientRagdollRequested,
        ));
        world
            .resource_mut::<crate::barriers::Barriers>()
            .release(owner);
        // A Panzer cannot keep grappling the player while its body is being carried.
        if let Some(mut panzer) = world.get_mut::<crate::panzer::Panzer>(owner) {
            panzer.captured = None;
            panzer.phase = crate::panzer::PanzerPhase::Pursuit;
        }
        let mut captured = world.query::<&mut crate::panzer::CapturedByPanzer>();
        for mut capture in captured.iter_mut(world) {
            if capture.0 == Some(owner) {
                capture.0 = None;
            }
        }
    }
    *world.resource_mut::<PhysicsGun>() = PhysicsGun {
        held: Some(owner),
        distance: hit.hit.distance.clamp(1.5, 30.),
        grip: None,
        hit: hit.hit.point,
    };
}

pub(super) fn release(world: &mut World) {
    let owner = world.resource_mut::<PhysicsGun>().held.take();
    if let Some(owner) = owner
        && let Some(mut actor) = world.get_mut::<LivingRagdoll>(owner)
    {
        actor.released = Some(0.);
    }
    world.resource_mut::<PhysicsGun>().grip = None;
}

fn pull(
    mut commands: Commands,
    mut gun: ResMut<PhysicsGun>,
    time: Res<Time<Physics>>,
    players: Query<(Entity, &crate::player::Player, &Transform)>,
    actors: Query<(Option<&PhysicalRagdoll>, Has<LivingRagdoll>), With<Zombie>>,
    mut limbs: Query<(Forces, &Limb, &ComputedMass, &ComputedAngularInertia)>,
    query: SpatialQuery,
    rigid: Query<&RigidBody>,
    stumbling: Query<(), With<ragdoll::motion::Stumble>>,
) {
    let Some(owner) = gun.held else { return };
    let Ok((ragdoll, living)) = actors.get(owner) else {
        *gun = default();
        return;
    };
    let Some(ragdoll) = ragdoll else {
        if !living {
            *gun = default();
        }
        return;
    };
    let Ok((player, view, pose)) = players.single() else {
        return;
    };
    let Some((origin, direction)) = tools::sightline(view, pose) else {
        return;
    };
    let dt = time.delta_secs();
    if dt <= 0. {
        return;
    }
    if gun.grip.is_none() {
        // The living hit used skinned hitboxes. Project it onto the closest
        // capsule segment once, including the far end of a forearm or shin.
        gun.grip = ragdoll
            .bodies()
            .filter_map(|entity| {
                let (body, limb, _, _) = limbs.get(entity).ok()?;
                let local = body.rotation().inverse() * (gun.hit - body.position());
                let axis = Vec3::X * local.x.clamp(0., limb.length);
                let radial = local - axis;
                Some((
                    entity,
                    axis + radial.clamp_length_max(limb.radius),
                    radial.length() - limb.radius,
                ))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(e, local, _)| (e, local));
    }
    let Some((entity, local)) = gun.grip else {
        return;
    };
    let Ok((mut body, limb, mass, inertia)) = limbs.get_mut(entity) else {
        return;
    };
    if !living && stumbling.contains(owner) {
        commands.entity(owner).remove::<ragdoll::motion::Stumble>();
    }
    let distance = query
        .cast_ray_predicate(
            origin,
            direction,
            gun.distance,
            true,
            &crate::environment::solids([player, owner]),
            &|e| !rigid.get(e).is_ok_and(|body| *body == RigidBody::Dynamic),
        )
        .map_or(gun.distance, |wall| (wall.distance - 0.18).max(0.));
    let target = origin + *direction * distance;
    let rotation = body.rotation();
    let point = body.position() + rotation * local;
    gun.hit = point;
    // Implicit point spring: damp the picked point, including its tangential
    // speed. Invert the point mobility so a wrist grab cannot inject the same
    // spin as an impulse through a much heavier torso.
    let omega = 40.;
    let error = (target - point).clamp_length_max(1.25);
    let dv = (error * omega * omega
        - body.velocity_at_point(point) * (2. * omega + dt * omega * omega))
        * (dt / (1. + dt * omega).powi(2));
    let lever = local - Vec3::X * (limb.length * 0.5);
    let response = |axis: Vec3| {
        axis * mass.inverse() + (inertia.inverse_tensor() * lever.cross(axis)).cross(lever)
    };
    let mobility = Mat3::from_cols(response(Vec3::X), response(Vec3::Y), response(Vec3::Z));
    // Offset the chain's weight as the dangling limb aligns with gravity.
    let impulse = rotation * (mobility.inverse() * (rotation.inverse() * dv))
        + Vec3::Y * (ragdoll::GRAVITY * dt * limb.carried_mass);
    body.apply_linear_impulse_at_point(impulse.clamp_length_max(mass.value() * 18.), point);
}

fn drive(
    world: &mut World,
    mut spatial: Local<SystemState<SpatialQuery>>,
    mut actors: Local<QueryState<Entity, With<LivingRagdoll>>>,
    mut owners: Local<Vec<Entity>>,
) {
    if world.resource::<Cheats>().gun != Gun::Physics {
        release(world);
    }
    let held = world.resource::<PhysicsGun>().held;
    let dt = world.resource::<Time<Virtual>>().delta_secs();
    owners.clear();
    owners.extend(actors.iter(world));
    for &owner in owners.iter() {
        let pelvis = world
            .get::<PhysicalRagdoll>(owner)
            .and_then(|ragdoll| ragdoll.bodies().next());
        let Some(pelvis) = pelvis else {
            // Loading/hidden rigs cannot leave an actor indefinitely suspended.
            let waiting = {
                let mut living = world.get_mut::<LivingRagdoll>(owner).unwrap();
                let elapsed = living.released.get_or_insert(0.);
                *elapsed += dt;
                *elapsed
            };
            if waiting > 2. {
                restore(world, owner);
            }
            continue;
        };
        let Some(pelvis_position) = world.get::<Position>(pelvis).map(|pose| pose.0) else {
            continue;
        };
        let offset = {
            let mut living = world.get_mut::<LivingRagdoll>(owner).unwrap();
            let initial = living.original_position;
            *living.root_offset.get_or_insert(initial - pelvis_position)
        };
        set_position(world, owner, pelvis_position + offset);
        if held != Some(owner) {
            let elapsed = {
                let mut living = world.get_mut::<LivingRagdoll>(owner).unwrap();
                let elapsed = living.released.get_or_insert(0.);
                *elapsed += dt;
                *elapsed
            };
            let query = spatial.get(world).expect("game physics is installed");
            let floor = query
                .cast_ray_predicate(
                    pelvis_position + Vec3::Y * 0.5,
                    Dir3::NEG_Y,
                    1.3,
                    true,
                    &crate::environment::actor_solids([owner]),
                    &|entity| world.get::<RigidBody>(entity) != Some(&RigidBody::Dynamic),
                )
                .filter(|hit| hit.normal.y > 0.5)
                .map(|hit| pelvis_position + Vec3::Y * (0.5 - hit.distance));
            let settled = world
                .get::<LinearVelocity>(pelvis)
                .is_some_and(|velocity| velocity.0.length_squared() < 1.5_f32.powi(2));
            if elapsed >= 0.45
                && (settled || elapsed >= 3.)
                && let Some(feet) = floor
            {
                let center = world
                    .get::<Zombie>(owner)
                    .and_then(|zombie| {
                        world
                            .resource::<crate::assets::GameDefinition>()
                            .content
                            .enemies
                            .iter()
                            .find(|enemy| enemy.id == zombie.definition)
                            .map(|enemy| crate::enemies::body_center(enemy, zombie.crawler()))
                    })
                    .unwrap_or(Vec3::Y * 0.85);
                let center = if world.get::<crate::panzer::Panzer>(owner).is_some() {
                    Vec3::Y * 1.2
                } else {
                    center
                };
                let game = world.resource::<crate::assets::GameDefinition>();
                let supported = world.get::<Collider>(owner).and_then(|shape| {
                    crate::enemies::resolve_floor_overlap(
                        &query,
                        shape,
                        feet + center + Vec3::Y * 0.04,
                        &crate::environment::actor_solids([owner]),
                        &game.tuning,
                    )
                });
                if let Some(position) = supported {
                    set_position(world, owner, position);
                    restore(world, owner);
                    continue;
                }
            }
            if elapsed > 20. {
                // An actor dropped outside the map returns to its last valid place.
                let original = world.get::<LivingRagdoll>(owner).unwrap().original_position;
                set_position(world, owner, original);
                restore(world, owner);
            }
        }
    }
}

fn set_position(world: &mut World, owner: Entity, position: Vec3) {
    if let Some(mut pose) = world.get_mut::<Transform>(owner) {
        pose.translation = position;
    }
    if let Some(mut pose) = world.get_mut::<Position>(owner) {
        pose.0 = position;
    }
}

pub(super) fn restore(world: &mut World, owner: Entity) {
    let Some(living) = world
        .get_entity_mut(owner)
        .ok()
        .and_then(|mut actor| actor.take::<LivingRagdoll>())
    else {
        return;
    };
    crate::enemies::ragdoll::remove_living(world, owner);
    for (entity, animation) in living.animations {
        if let Ok(mut rig) = world.get_entity_mut(entity) {
            rig.insert(animation);
        }
    }
    world.entity_mut(owner).remove::<(
        ColliderDisabled,
        crate::tank::TankMotion,
        crate::quest_recovery::PilotLanding,
    )>();
    if let Some(mut zombie) = world.get_mut::<Zombie>(owner) {
        zombie.resume_after_physics();
    }
    if world.resource::<PhysicsGun>().held == Some(owner) {
        *world.resource_mut::<PhysicsGun>() = default();
    }
}

pub(super) fn restore_all(world: &mut World) {
    let mut actors = world.query_filtered::<Entity, With<LivingRagdoll>>();
    let owners: Vec<_> = actors.iter(world).collect();
    for owner in owners {
        restore(world, owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_keeps_the_living_actor_suspended_until_recovery_restores_animation_and_ai() {
        let mut world = World::new();
        world.init_resource::<PhysicsGun>();
        let node = AnimationNodeIndex::new(0);
        let mut animation = AnimationPlayer::default();
        animation.play(node).repeat();
        let saved = animation.clone();
        animation.pause_all();
        let rig = world.spawn(animation).id();
        let mut zombie = Zombie::new(
            Vec3::ZERO,
            crate::origins::ContentId("enemy.test".into()),
            crate::rounds::Gait::Run,
        );
        zombie.action = crate::origins::content::EnemyAnimation::Run;
        zombie.elapsed = 1.;
        zombie.stunned = 5.;
        let actor = world
            .spawn((
                zombie,
                ColliderDisabled,
                LivingRagdoll {
                    profile: None,
                    released: None,
                    original_position: Vec3::ZERO,
                    root_offset: None,
                    animations: vec![(rig, saved)],
                },
            ))
            .id();
        world.resource_mut::<PhysicsGun>().held = Some(actor);
        release(&mut world);
        assert!(
            world
                .get::<LivingRagdoll>(actor)
                .unwrap()
                .released
                .is_some()
        );
        assert!(
            world
                .get::<AnimationPlayer>(rig)
                .unwrap()
                .animation(node)
                .unwrap()
                .is_paused()
        );
        restore(&mut world, actor);
        assert!(world.get::<LivingRagdoll>(actor).is_none());
        assert!(world.get::<ColliderDisabled>(actor).is_none());
        assert!(
            !world
                .get::<AnimationPlayer>(rig)
                .unwrap()
                .animation(node)
                .unwrap()
                .is_paused()
        );
        let zombie = world.get::<Zombie>(actor).unwrap();
        assert_eq!(zombie.action, crate::origins::content::EnemyAnimation::Idle);
        assert_eq!(zombie.elapsed, 0.);
        assert_eq!(zombie.stunned, 0.);
        assert!(world.resource::<PhysicsGun>().held.is_none());
    }
}
