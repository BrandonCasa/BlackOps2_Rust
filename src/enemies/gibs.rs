use super::{ActorRig, Zombie};
use crate::{
    GameState, assets::GameDefinition, combat_effects::Wounds, gameplay::SessionEntity,
    origins::content::EnemyGibPiece, player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Resource, Default)]
pub(super) struct GibCounter {
    player: Option<Entity>,
    count: u8,
    elapsed: f32,
    random: u64,
}
impl GibCounter {
    pub(super) fn random(&mut self) -> f32 {
        self.random = self
            .random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        (self.random >> 32) as u32 as f32 / u32::MAX as f32
    }
}
#[derive(Component, Default)]
struct ClientGibbed;
#[derive(Component)]
struct PendingGib {
    owner: Entity,
    piece: EnemyGibPiece,
    initial: Transform,
    seconds: f64,
    hat: bool,
}
#[derive(Component)]
struct BloodSpurt {
    owner: Entity,
    seconds: f64,
}
#[derive(Component)]
#[require(Visibility)]
struct GibBody {
    slot: usize,
    bullet_force_scale: f32,
    explosive_force_scale: f32,
}
#[derive(Component)]
struct LaunchForce {
    point: Vec3,
    force: Vec3,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<GibCounter>()
        .add_systems(
            Update,
            (events, launch, head_spurt)
                .chain()
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            PostUpdate,
            (bullets, explosions, forces)
                .chain()
                .after(super::ragdoll::ClientPhysicsEffects)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(super::ragdoll::client_scene),
        );
}

fn socket_pose(
    owner: Entity,
    joint: &str,
    rigs: &Query<(&ActorRig, &Visibility)>,
    poses: &Query<&GlobalTransform>,
    initial: Option<Transform>,
) -> Option<Transform> {
    let active = |(rig, visibility): &(&ActorRig, &Visibility)| {
        rig.owner == owner && rig.ready && **visibility != Visibility::Hidden
    };
    let entity = rigs
        .iter()
        .filter(active)
        .find_map(|(rig, _)| rig.socket(owner, joint))
        .or_else(|| {
            rigs.iter()
                .filter(active)
                .find_map(|(rig, _)| rig.sockets.get(joint).copied())
        })?;
    socket_transform(poses.get(entity).ok()?, initial)
}

fn socket_transform(pose: &GlobalTransform, initial: Option<Transform>) -> Option<Transform> {
    if pose.affine().matrix3.determinant().abs() < f32::EPSILON {
        // A zero-scale hip moves its knee to the hip as well as collapsing
        // its basis. Neither change represents motion for the launch.
        return initial;
    }
    // Match the basis used by actor attachments. The rigid model and its
    // hull are already Y-up and converted to metres, unlike a raw socket.
    let joint = pose.compute_transform();
    Some(
        Transform::from_translation(joint.translation)
            .with_rotation(joint.rotation * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
    )
}

#[test]
fn delayed_leg_launch_keeps_the_cut_pose_when_the_hip_collapses() {
    let hip = Transform::from_xyz(1., 2., 3.);
    let rest = Transform::from_translation(hip.translation - Vec3::Y * 0.45)
        .with_rotation(Quat::from_rotation_y(1.));
    let socket = rest
        .with_rotation(rest.rotation * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
        .with_scale(Vec3::splat(crate::assets::SOURCE_UNIT_METERS));
    let initial = socket_transform(&GlobalTransform::from(socket), None).unwrap();
    assert!(initial.rotation.abs_diff_eq(rest.rotation, 1e-5));
    assert_eq!(initial.scale, Vec3::ONE);
    let knee = socket.with_translation(rest.translation - hip.translation);
    let joint = GlobalTransform::from(hip.with_scale(Vec3::ZERO)).mul_transform(knee);
    assert_eq!(joint.translation(), hip.translation);
    assert_eq!(socket_transform(&joint, Some(initial)), Some(initial));
    let moved =
        GlobalTransform::from(hip.with_translation(hip.translation + Vec3::X)).mul_transform(knee);
    assert_eq!(
        socket_transform(&moved, Some(initial)).unwrap().translation,
        rest.translation + Vec3::X
    );
    assert!(socket_transform(&joint, None).is_none());
}

fn events(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time>,
    session: Res<crate::gameplay::Session>,
    players: Query<Entity, With<Player>>,
    mut counter: ResMut<GibCounter>,
    mut actors: Query<(Entity, &Zombie, &mut Wounds, Has<ClientGibbed>)>,
    rigs: Query<(&ActorRig, &Visibility)>,
    poses: Query<&GlobalTransform>,
) {
    let player = players.iter().next();
    if player != counter.player {
        counter.player = player;
        counter.count = 0;
        counter.elapsed = 0.;
        counter.random = session.seed;
    } else {
        counter.elapsed += time.delta_secs();
    }
    if counter.elapsed >= 0.5 {
        counter.elapsed = counter.elapsed.rem_euclid(0.5);
        counter.count = 0;
    }
    for (owner, zombie, mut wounds, mut gibbed) in &mut actors {
        if wounds.gib_events.is_empty() {
            continue;
        }
        let events = std::mem::take(&mut wounds.gib_events);
        let Some(enemy) = game
            .content
            .enemies
            .iter()
            .find(|enemy| enemy.id == zombie.definition)
        else {
            continue;
        };
        let gibs = enemy.gibs.as_ref();
        let (first_bit, pieces): (usize, &[EnemyGibPiece]) = if let Some(gibs) = gibs {
            (1, &gibs.pieces)
        } else if matches!(enemy.family.as_str(), "german" | "crusader")
            && let Some(legs) = &game.leg_pieces
        {
            (3, legs)
        } else {
            continue;
        };
        for event in events {
            if gibs.is_none() && event & ((1 << 3) | (1 << 4)) == 0 {
                continue;
            }
            if counter.count > 3 {
                continue;
            }
            counter.count += 1;
            let event = if gibbed { event & (1 << 5) } else { event };
            gibbed = true;
            commands.entity(owner).insert(ClientGibbed);
            for (index, piece) in pieces.iter().enumerate() {
                if event & (1 << (index + first_bit)) == 0 {
                    continue;
                }
                if let Some(initial) = socket_pose(owner, &piece.joint, &rigs, &poses, None) {
                    commands.spawn((
                        SessionEntity,
                        PendingGib {
                            owner,
                            piece: piece.clone(),
                            initial,
                            seconds: time.elapsed_secs_f64(),
                            hat: false,
                        },
                    ));
                }
            }
            if event & (1 << 7) != 0
                && let Some(piece) = gibs.and_then(|g| g.hat.as_ref())
                && let Some(initial) = socket_pose(owner, &piece.joint, &rigs, &poses, None)
            {
                commands.spawn((
                    SessionEntity,
                    PendingGib {
                        owner,
                        piece: piece.clone(),
                        initial,
                        seconds: time.elapsed_secs_f64(),
                        hat: true,
                    },
                ));
            }
            if event & (1 << 5) != 0
                && let Some(pose) = socket_pose(owner, "j_neck", &rigs, &poses, None)
            {
                crate::native_fx::emit(&mut commands, "impacts/fx_flesh_hit", pose);
                crate::native_fx::emit(&mut commands, "misc/fx_zombie_bloodsplat", pose);
                crate::audio::emit(
                    &mut commands,
                    "zmb_zombie_head_gib",
                    crate::audio::SoundSource::World(pose.translation),
                );
                commands.spawn((
                    SessionEntity,
                    BloodSpurt {
                        owner,
                        seconds: time.elapsed_secs_f64(),
                    },
                ));
            }
        }
    }
}

#[test]
fn normal_zombies_queue_the_selected_severed_legs_once() {
    let mut game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let id = crate::origins::ContentId("enemy.zombie".into());
    game.content.enemies.push(
        serde_json::from_value(serde_json::json!({
            "id": "enemy.zombie", "family": "german", "health": 100, "damage": 50
        }))
        .unwrap(),
    );
    let pieces = [("rlegspawn", "j_knee_ri"), ("llegspawn", "j_knee_le")].map(|(suffix, joint)| {
        EnemyGibPiece {
            presentation: crate::origins::ContentId(format!("actor.c_zom_buried_g_{suffix}")),
            joint: joint.into(),
            physics: crate::origins::NativeModelPhysics {
                mass: 3.,
                bounce: 0.4,
                friction: 0.,
                bullet_force_scale: 1.,
                explosive_force_scale: 1.,
                gravity_scale: 1.,
                center: [0.; 3],
                shapes: vec![],
            },
        }
    });
    for piece in &pieces {
        assert!(
            game.content
                .presentations
                .iter()
                .any(|p| p.id == piece.presentation && p.scene.is_some())
        );
    }
    game.leg_pieces = Some(pieces);
    let mut app = App::new();
    app.insert_resource(game)
        .init_resource::<crate::gameplay::Session>()
        .init_resource::<GibCounter>()
        .init_resource::<Time>()
        .add_systems(Update, events);
    let world = app.world_mut();
    let mut expected = Vec::new();
    for bits in [1 << 3, 1 << 4, (1 << 3) | (1 << 4)] {
        let owner = world
            .spawn(Zombie::new(
                Vec3::ZERO,
                id.clone(),
                crate::rounds::Gait::Walk,
            ))
            .id();
        let mut wounds = world.get_mut::<Wounds>(owner).unwrap();
        wounds.gib_events.extend([1 << 7, bits]);
        let mut sockets = std::collections::HashMap::new();
        for (joint, bit) in [("j_knee_ri", 3), ("j_knee_le", 4)] {
            sockets.insert(joint.into(), world.spawn(GlobalTransform::IDENTITY).id());
            if bits & (1 << bit) != 0 {
                expected.push((owner, joint.to_string()));
            }
        }
        world.spawn((
            ActorRig {
                presentation: crate::origins::ContentId("actor.c_zom_tomb_german_body_1a".into()),
                replacement: false,
                primary: true,
                owner,
                source: default(),
                socket: None,
                socket_entity: None,
                partial_root: None,
                ready: true,
                attached: true,
                sockets,
            },
            Visibility::Inherited,
        ));
    }
    app.update();
    app.update();
    let mut actual = app
        .world_mut()
        .query::<&PendingGib>()
        .iter(app.world())
        .map(|pending| (pending.owner, pending.piece.joint.clone()))
        .collect::<Vec<_>>();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

fn launch(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<GameDefinition>,
    gravity: Res<Gravity>,
    server: Res<AssetServer>,
    mut counter: ResMut<GibCounter>,
    pending: Query<(Entity, &PendingGib)>,
    rigs: Query<(&ActorRig, &Visibility)>,
    poses: Query<&GlobalTransform>,
    bodies: Query<(Entity, &GlobalTransform, &GibBody)>,
    cameras: Query<&GlobalTransform, With<crate::rendering::GameCamera>>,
    retired: Query<(), With<super::ActorCorpse>>,
) {
    if pending.is_empty() {
        return;
    }
    let Ok(camera) = cameras.single() else {
        return;
    };
    let mut occupied = bodies
        .iter()
        .map(|(entity, pose, body)| (entity, pose.translation(), body.slot))
        .collect::<Vec<_>>();
    occupied.sort_by_key(|body| body.2);
    let player = camera.translation();
    for (entity, pending) in &pending {
        if !pending.hat && time.elapsed_secs_f64() - pending.seconds < 0.016 {
            continue;
        }
        let pose = if pending.hat {
            pending.initial
        } else {
            (!retired.contains(pending.owner))
                .then(|| {
                    socket_pose(
                        pending.owner,
                        &pending.piece.joint,
                        &rigs,
                        &poses,
                        Some(pending.initial),
                    )
                })
                .flatten()
                .unwrap_or_else(|| {
                    let mut pose = pending.initial;
                    pose.translation += pose.rotation * Vec3::X * (10. * 0.0254);
                    pose
                })
        };
        let physics = &pending.piece.physics;
        let shapes = physics
            .shapes
            .iter()
            .filter_map(|points| {
                Collider::convex_hull(
                    &points
                        .iter()
                        .copied()
                        .map(Vec3::from_array)
                        .collect::<Vec<_>>(),
                )
                .map(|shape| (Vec3::ZERO, Quat::IDENTITY, shape))
            })
            .collect::<Vec<_>>();
        if shapes.len() != physics.shapes.len() {
            continue;
        }
        let Some(scene) = game
            .content
            .presentations
            .iter()
            .find(|p| p.id == pending.piece.presentation)
            .and_then(|p| p.scene.as_ref())
        else {
            continue;
        };
        let pose = Transform::from_translation(pose.translation).with_rotation(if pending.hat {
            Quat::from_rotation_x(1f32.to_radians())
        } else {
            pose.rotation
        });
        if occupied.len() > 50 {
            let mut farthest = None;
            let mut distance = 0.;
            for (index, (_, position, _)) in occupied.iter().enumerate() {
                let candidate = position.distance_squared(player);
                if candidate > distance {
                    distance = candidate;
                    farthest = Some(index);
                }
            }
            if let Some(index) = farthest {
                let (evicted, _, _) = occupied.remove(index);
                commands.entity(evicted).despawn();
            } else if occupied.len() == 256 {
                commands.entity(entity).despawn();
                continue;
            }
        }
        let slot = occupied
            .iter()
            .enumerate()
            .position(|(index, body)| index != body.2)
            .unwrap_or(occupied.len());
        let mut force = if pending.hat {
            Vec3::Y * (1.4 + counter.random() * 0.3)
        } else {
            (pose.translation - pending.initial.translation).normalize_or_zero()
                * (0.6 + counter.random() * 0.4)
                + Vec3::Y * (0.4 + counter.random() * 0.3)
        };
        let magnitude = force.length();
        force = (force.normalize_or_zero() + Vec3::Y * 0.5).normalize_or_zero()
            * (magnitude * physics.bullet_force_scale * 0.0254);
        let center = Vec3::from_array(physics.center);
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for point in physics.shapes.iter().flatten() {
            low = low.min(Vec3::from_array(*point));
            high = high.max(Vec3::from_array(*point));
        }
        let size = high - low;
        let inertia = physics.mass / 12.
            * Vec3::new(
                size.y * size.y + size.z * size.z,
                size.x * size.x + size.z * size.z,
                size.x * size.x + size.y * size.y,
            );
        let body = commands
            .spawn((
                SessionEntity,
                GibBody {
                    slot,
                    bullet_force_scale: physics.bullet_force_scale,
                    explosive_force_scale: physics.explosive_force_scale,
                },
                RigidBody::Dynamic,
                Collider::compound(shapes),
                pose,
                (
                    Mass(physics.mass),
                    AngularInertia::new(inertia),
                    CenterOfMass(center),
                    ColliderDensity(0.),
                    NoAutoMass,
                    NoAutoAngularInertia,
                    NoAutoCenterOfMass,
                ),
                (
                    Friction::new(physics.friction),
                    Restitution::new(physics.bounce),
                    GravityScale(800. * 0.0254 * physics.gravity_scale / gravity.0.length()),
                ),
                LaunchForce {
                    point: pending.initial.translation * 4.
                        - (pose.translation + pose.rotation * center) * 3.,
                    force,
                },
            ))
            .id();
        commands
            .entity(body)
            .insert(super::ragdoll::dynamic_piece(body));
        commands.spawn((
            ChildOf(body),
            WorldAssetRoot(server.load(scene.to_owned())),
            Transform::IDENTITY,
            Visibility::Inherited,
        ));
        occupied.insert(slot, (body, pose.translation, slot));
        if !pending.hat {
            crate::native_fx::attach(
                &mut commands,
                "trail/fx_trail_blood_streak",
                body,
                Transform::IDENTITY,
            );
            crate::native_fx::emit(&mut commands, "weapon/bullet/fx_flesh_gib_fatal_01", pose);
            crate::audio::emit(
                &mut commands,
                "zmb_death_gibs",
                crate::audio::SoundSource::World(pose.translation),
            );
        }
        commands.entity(entity).despawn();
    }
}
fn bullets(
    mut commands: Commands,
    game: Res<GameDefinition>,
    effects: Res<crate::native_fx::Catalog>,
    mut events: MessageReader<super::RagdollBullet>,
    query: SpatialQuery,
    mut bodies: Query<(Forces, &GibBody, &ComputedCenterOfMass)>,
) {
    for event in events.read() {
        let delta = event.end - event.origin;
        let Ok(direction) = Dir3::new(delta) else {
            continue;
        };
        let Some(hit) = query.cast_ray_predicate(
            event.origin,
            direction,
            delta.length(),
            true,
            &super::ragdoll::client_physics_filter(),
            &|entity| bodies.contains(entity),
        ) else {
            continue;
        };
        let Ok((mut body, piece, center)) = bodies.get_mut(hit.entity) else {
            continue;
        };
        let point = event.origin + direction.as_vec3() * hit.distance;
        if let Some(effect) = game
            .content
            .weapons
            .iter()
            .find(|weapon| weapon.id == event.weapon)
            .and_then(|weapon| effects.impact(weapon.mechanics.impact_type, 7, 0))
        {
            crate::native_fx::emit(
                &mut commands,
                effect,
                effects.explosion_pose(point, hit.normal),
            );
        }
        let center = body.position() + body.rotation() * center.0;
        let force = (direction.as_vec3() + Vec3::Y * 0.5).normalize_or_zero()
            * (0.8 * piece.bullet_force_scale * 0.0254);
        body.apply_force_at_point(force, point * 4. - center * 3.);
    }
}
fn explosions(
    mut events: MessageReader<super::RagdollExplosion>,
    mut random: ResMut<GibCounter>,
    query: SpatialQuery,
    actors: Query<(), With<crate::life::Vitality>>,
    mut bodies: Query<(Forces, &GibBody, &ComputedCenterOfMass)>,
) {
    for event in events.read() {
        for (mut body, piece, center) in &mut bodies {
            let center = body.position() + body.rotation() * center.0;
            let impulse = event.impulse(center, 12. * piece.explosive_force_scale);
            if impulse == Vec3::ZERO
                || !super::ragdoll::blast_visible(&query, &actors, event.center, center)
            {
                continue;
            }
            let jitter = (Vec3::new(random.random(), random.random(), random.random()) * 2.
                - Vec3::ONE)
                * (4. * 0.0254);
            body.apply_linear_impulse_at_point(impulse, center + jitter);
        }
    }
}
fn forces(mut commands: Commands, mut bodies: Query<(Entity, &LaunchForce, Forces)>) {
    for (entity, launch, mut body) in &mut bodies {
        body.apply_force_at_point(launch.force, launch.point);
        commands.entity(entity).remove::<LaunchForce>();
    }
}
fn head_spurt(
    mut commands: Commands,
    time: Res<Time>,
    pending: Query<(Entity, &BloodSpurt)>,
    rigs: Query<(&ActorRig, &Visibility)>,
    retired: Query<(), With<super::ActorCorpse>>,
) {
    for (entity, spurt) in &pending {
        if time.elapsed_secs_f64() - spurt.seconds < 0.3 {
            continue;
        }
        if !retired.contains(spurt.owner)
            && let Some(joint) = rigs
                .iter()
                .filter(|(rig, visibility)| rig.ready && **visibility != Visibility::Hidden)
                .find_map(|(rig, _)| rig.socket(spurt.owner, "j_neck"))
        {
            crate::native_fx::attach(
                &mut commands,
                "misc/fx_zombie_bloodspurt",
                joint,
                Transform::IDENTITY,
            );
        }
        commands.entity(entity).despawn();
    }
}

#[test]
fn detached_pieces_propagate_visibility_to_the_model_and_trail() {
    let mut world = World::new();
    let body = world.spawn(GibBody {
        slot: 0,
        bullet_force_scale: 1.,
        explosive_force_scale: 1.,
    });
    assert_eq!(body.get::<Visibility>(), Some(&Visibility::Inherited));
    assert!(body.contains::<InheritedVisibility>());
}
