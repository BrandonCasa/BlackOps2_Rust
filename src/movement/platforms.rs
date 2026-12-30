use crate::{
    GameState,
    gameplay::GameStep,
    life::{LifeState, Vitality},
    maps::OnVehicle,
    player::Player,
    tank::TankPassenger,
};
use avian3d::prelude::*;
use avian3d::{
    collider_tree::{ColliderTreeProxyKey, ColliderTrees, MovedProxies},
    collision::collider::{ColliderAabbMargin, EnlargedAabb},
};
use bevy::prelude::*;

#[derive(Component)]
pub struct MovingPlatform;

#[derive(Component)]
pub(crate) struct PassengerDeck {
    previous: Transform,
    current: Transform,
}

impl PassengerDeck {
    pub(crate) fn new(pose: Transform) -> Self {
        Self {
            previous: pose,
            current: pose,
        }
    }

    pub(crate) fn render_pose(&self, t: f32) -> Transform {
        Transform {
            translation: self.previous.translation.lerp(self.current.translation, t),
            rotation: self.previous.rotation.slerp(self.current.rotation, t),
            scale: self.current.scale,
        }
    }
}

#[derive(Component, Default)]
pub struct PlatformSupport {
    pub entity: Option<Entity>,
    local_point: Vec3,
    previous_point: Vec3,
    velocity: Vec3,
}

impl PlatformSupport {
    pub(crate) fn carried_velocity(&self) -> Vec3 {
        if self.entity.is_some() {
            self.velocity
        } else {
            Vec3::ZERO
        }
    }

    pub(crate) fn deck_solids(
        &self,
        filter: &SpatialQueryFilter,
        passengers: &DeckPassengers,
    ) -> Option<SpatialQueryFilter> {
        (self.entity.is_some() && !passengers.is_empty()).then(|| {
            let mut solids = filter.clone();
            solids.excluded_entities.extend(passengers);
            solids
        })
    }
}

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct SyncPlatforms;

type RidingActors = Or<(With<Player>, With<OnVehicle>)>;

// Tank passengers move during enemy intent. Only the bus synchronizes its
// actors before player movement, but neither should push a rider off the deck.
pub(crate) type DeckPassengers<'w, 's> =
    Query<'w, 's, Entity, Or<(With<OnVehicle>, With<TankPassenger>)>>;

pub struct PlatformPlugin;

impl Plugin for PlatformPlugin {
    fn build(&self, app: &mut App) {
        deck_interpolation(app);
        app.register_required_components::<Player, PlatformSupport>()
            .add_systems(
                FixedUpdate,
                sync::<Or<(With<MovingPlatform>, With<OnVehicle>)>>
                    .in_set(SyncPlatforms)
                    .in_set(GameStep::Movement)
                    .before(carry)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                carry
                    .in_set(GameStep::Movement)
                    .before(crate::player::move_player)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                // Enemy sweeps in this tick must see where the player is now,
                // including any displacement from a moving platform.
                (track, sync::<With<Player>>)
                    .in_set(GameStep::Movement)
                    .after(crate::player::move_player)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                // The early sync marks Position and Rotation as changed, so Avian
                // would discard later Transform edits during writeback. Keep the
                // rider's walk, the Panzer pull and the lava pit recovery.
                sync::<RidingActors>
                    .after(GameStep::Combat)
                    .before(GameStep::Damage)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

// Physics runs in PostUpdate, after the default interpolation pass.
// Preserve both fixed poses and use the same render fraction as the eye.
fn deck_interpolation(app: &mut App) {
    app.add_systems(First, restore_decks)
        .add_systems(FixedLast, remember_decks)
        .add_systems(
            PostUpdate,
            render_decks
                .after(PhysicsSystems::Writeback)
                .before(bevy::transform::TransformSystems::Propagate),
        );
}

fn restore_decks(mut decks: Query<(&PassengerDeck, &mut Transform)>) {
    for (deck, mut pose) in &mut decks {
        pose.set_if_neq(deck.current);
    }
}

fn remember_decks(mut decks: Query<(&mut PassengerDeck, &Transform)>) {
    for (mut deck, pose) in &mut decks {
        deck.previous = deck.current;
        deck.current = *pose;
    }
}

fn render_decks(time: Res<Time<Fixed>>, mut decks: Query<(&PassengerDeck, &mut Transform)>) {
    let t = time.overstep_fraction();
    for (deck, mut pose) in &mut decks {
        if deck.previous != deck.current {
            *pose = deck.render_pose(t);
        }
    }
}

fn sync<F: bevy::ecs::query::QueryFilter>(
    mut bodies: Query<
        (
            Entity,
            &Collider,
            &ColliderTreeProxyKey,
            &mut ColliderAabb,
            &mut EnlargedAabb,
            &ColliderAabbMargin,
            Option<&CollisionMargin>,
        ),
        (F, Without<ColliderDisabled>, Changed<Transform>),
    >,
    mut physics: PhysicsTransformHelper,
    mut trees: ResMut<ColliderTrees>,
    mut moved: ResMut<MovedProxies>,
    config: Res<NarrowPhaseConfig>,
    length_unit: Res<PhysicsLengthUnit>,
) {
    // FixedUpdate runs before Avian syncs transforms in PostUpdate.
    for (entity, shape, key, mut bounds, mut enlarged, margin, collision_margin) in &mut bodies {
        if *key == ColliderTreeProxyKey::PLACEHOLDER {
            continue;
        }
        let (position, rotation) = physics
            .update_physics_transform(entity)
            .expect("Kinematic body physics pose");
        *bounds = shape.aabb(
            position.0,
            rotation.0,
            length_unit.0 * config.contact_tolerance + collision_margin.map_or(0., |m| m.0),
        );
        if enlarged.update(&bounds, margin.0) {
            let tree = trees.tree_for_type_mut(key.tree_type());
            tree.resize_proxy_aabb(key.id(), enlarged.get().into());
            if moved.insert(*key) {
                tree.moved_proxies.push(key.id());
            }
        }
    }
}

pub(crate) fn carry(
    time: Res<Time<Fixed>>,
    passengers: DeckPassengers,
    platforms: Query<&Transform, (With<MovingPlatform>, Without<Player>)>,
    mut players: Query<
        (
            Entity,
            &Vitality,
            &Collider,
            &mut Transform,
            &mut PlatformSupport,
        ),
        With<Player>,
    >,
    slide: MoveAndSlide,
    sensors: crate::environment::SceneSensors,
) {
    for (entity, health, collider, mut pose, mut support) in &mut players {
        if !matches!(health.state(), LifeState::Standing | LifeState::Downed) {
            support.entity = None;
            continue;
        }
        let Some(platform) = support.entity else {
            continue;
        };
        let Ok(platform_pose) = platforms.get(platform) else {
            support.entity = None;
            continue;
        };
        let point = platform_pose
            .compute_affine()
            .transform_point3(support.local_point);
        let displacement = point - support.previous_point;
        support.velocity = displacement / time.delta_secs();
        if displacement.length_squared() < 0.0000001 {
            continue;
        }
        let result = slide.move_and_slide(
            collider,
            pose.translation,
            Quat::IDENTITY,
            support.velocity,
            time.delta(),
            &MoveAndSlideConfig::default(),
            &crate::environment::player_solids(
                [entity, platform]
                    .into_iter()
                    .chain(&sensors)
                    .chain(&passengers),
            ),
            |_| MoveAndSlideHitResponse::Accept,
        );
        if result
            .position
            .distance_squared(pose.translation + displacement)
            > 0.0001
        {
            debug!(?platform, from=?pose.translation, ?displacement, to=?result.position,
                "Moving platform carry encountered an obstruction");
        }
        pose.translation = result.position;
    }
}

fn track(
    definition: Res<crate::assets::GameDefinition>,
    query: SpatialQuery,
    decks: Query<(Entity, &Transform, &Collider), With<PassengerDeck>>,
    sensors: crate::environment::SceneSensors,
    passengers: DeckPassengers,
    platforms: Query<&Transform, (With<MovingPlatform>, Without<Player>)>,
    mut players: Query<(
        Entity,
        &mut Player,
        &Collider,
        &Transform,
        &mut PlatformSupport,
    )>,
) {
    for (entity, mut player, collider, pose, mut support) in &mut players {
        let deck = support.entity.and_then(|id| decks.get(id).ok());
        let on_deck = deck.is_some();
        if !player.grounded && !on_deck && (support.entity.is_none() || player.velocity.y > 1e-3) {
            support.entity = None;
            continue;
        }
        // A jumping passenger stays in the vehicle's frame only while the
        // same deck is underfoot. A passerby cannot be picked up midair.
        let probe = if on_deck && !player.grounded {
            let tuning = &definition.tuning;
            tuning.jump_speed.powi(2) / (2. * tuning.gravity) + tuning.physics.ground_probe
        } else {
            0.3
        };
        // A box sweep can touch a seat or a door jamb before it sees
        // the floor. Check the surface below a rider's centre first.
        let floor = deck
            .and_then(|(id, platform, hull)| {
                let (_, normal) = hull.cast_ray(
                    platform.translation,
                    platform.rotation,
                    pose.translation,
                    Vec3::NEG_Y,
                    player.height * 0.5 + probe,
                    false,
                )?;
                (normal.y >= 0.5).then_some((id, platform))
            })
            .or_else(|| {
                let hit = query.cast_shape(
                    collider,
                    pose.translation,
                    Quat::IDENTITY,
                    Dir3::NEG_Y,
                    &ShapeCastConfig::from_max_distance(probe),
                    &crate::environment::player_solids(
                        std::iter::once(entity).chain(&sensors).chain(&passengers),
                    ),
                )?;
                if !player.grounded && (support.entity != Some(hit.entity) || hit.normal1.y < 0.5) {
                    return None;
                }
                Some((hit.entity, platforms.get(hit.entity).ok()?))
            });
        let Some((platform_id, platform)) = floor else {
            if on_deck && !player.grounded {
                player.velocity += support.velocity.with_y(0.);
            }
            support.entity = None;
            continue;
        };
        let point = pose.translation - Vec3::Y * (player.height * 0.5);
        if support.entity != Some(platform_id) {
            support.velocity = Vec3::ZERO;
        }
        support.entity = Some(platform_id);
        support.local_point = platform.compute_affine().inverse().transform_point3(point);
        support.previous_point = point;
    }
}

#[cfg(test)]
fn platform_test_app() -> App {
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    let mut app = crate::test_support::physics_app();
    app.insert_resource(Time::<Fixed>::from_hz(60.))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(7)));
    app
}

#[test]
fn riding_motion_survives_physics_writeback_at_different_frame_rates() {
    use bevy::time::TimeUpdateStrategy;

    #[derive(Resource, Default)]
    struct Motion {
        carry: f32,
        walk: f32,
    }

    let mut app = platform_test_app();
    let tick = app.world().resource::<Time<Fixed>>().timestep();
    app.init_resource::<Motion>().add_systems(
        FixedUpdate,
        (
            |motion: Res<Motion>, mut rider: Single<&mut Transform, With<OnVehicle>>| {
                if motion.carry != 0. {
                    rider.translation.x += motion.carry;
                    rider.rotate_y(motion.carry);
                }
            },
            sync::<With<OnVehicle>>,
            |motion: Res<Motion>, mut rider: Single<&mut Transform, With<OnVehicle>>| {
                if motion.walk != 0. {
                    rider.translation.z += motion.walk;
                    rider.rotate_y(motion.walk);
                }
            },
            sync::<RidingActors>,
        )
            .chain(),
    );
    app.finish();
    let rider = app
        .world_mut()
        .spawn((
            OnVehicle,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(0.762, 1.8288, 0.762),
            Transform::IDENTITY,
        ))
        .id();
    app.update();
    app.update();

    let mut expected = Vec3::ZERO;
    for (ticks, carry, walk) in [
        (1, 0.1, 0.04),
        (3, 0.1, 0.04),
        (1, 0., 0.04),
        (3, 0.1, 0.),
        (1, 0., 0.),
    ] {
        app.insert_resource(Motion { carry, walk });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(tick * ticks));
        app.update();
        expected += Vec3::new(carry, 0., walk) * ticks as f32;
        let pose = app.world().get::<Transform>(rider).unwrap();
        let facing = Quat::from_rotation_y(expected.x + expected.z) * Vec3::X;
        assert!(pose.translation.abs_diff_eq(expected, 1e-5));
        assert!((pose.rotation * Vec3::X).abs_diff_eq(facing, 1e-5));
        assert!(
            app.world()
                .get::<Position>(rider)
                .unwrap()
                .0
                .abs_diff_eq(expected, 1e-5)
        );
        assert!(
            (app.world().get::<Rotation>(rider).unwrap().0 * Vec3::X).abs_diff_eq(facing, 1e-5)
        );
    }
}

#[test]
fn passengers_block_walking_without_shoving_a_stationary_rider() {
    use crate::life::PlayerLethalPolicy;
    use bevy::ecs::system::RunSystemOnce;
    let mut app = platform_test_app();
    app.insert_resource(crate::test_support::GAME.clone());
    app.finish();
    let deck = app
        .world_mut()
        .spawn((
            MovingPlatform,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(4., 0.2, 8.),
            Transform::from_xyz(0., -0.1, 0.),
        ))
        .id();
    let rider = app
        .world_mut()
        .spawn((
            crate::test_support::standing_player(1.8, 1.62),
            crate::player::player_bounds(0.35, 1.8),
            Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
            PlatformSupport::default(),
            Transform::from_xyz(0., 0.91, 0.),
        ))
        .id();
    let actor = |z| {
        (
            RigidBody::Kinematic,
            Collider::cuboid(0.762, 1.8288, 0.762),
            Transform::from_xyz(0.68, 0.9, z),
        )
    };
    app.world_mut().spawn((actor(0.), TankPassenger::default()));
    app.world_mut().spawn((actor(1.5), OnVehicle));
    app.world_mut().spawn(actor(-1.5));
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(0.762, 2., 1.),
        Transform::from_xyz(0.68, 1., -3.),
    ));
    app.update();
    app.update();
    app.world_mut().run_system_once(track).unwrap();
    app.world_mut()
        .run_system_once(
            move |slide: MoveAndSlide,
                  passengers: DeckPassengers,
                  support: Single<&PlatformSupport>| {
                assert_eq!(support.entity, Some(deck));
                let filter = crate::environment::player_solids([rider]);
                let solids = support.deck_solids(&filter, &passengers);
                let start = Vec3::Y * 0.89;
                let shape = crate::player::player_bounds(0.35, 1.8);
                let advance = |origin, velocity| {
                    crate::movement::physics::move_and_slide(
                        &slide,
                        &slide.spatial_query,
                        crate::player::MotionShape {
                            collider: &shape,
                            radius: 0.35,
                            step_height: 0.4572,
                            grounded: true,
                        },
                        origin,
                        velocity,
                        std::time::Duration::from_secs_f32(0.1),
                        &filter,
                        solids.as_ref(),
                        &default(),
                    )
                    .slide
                    .position
                };
                for z in [0., 1.5] {
                    let settled = advance(start.with_z(z), Vec3::ZERO);
                    assert!(settled.y >= 0.9 && settled.x.abs() < 1e-4, "{settled}");
                    let blocked = advance(settled - Vec3::X * 0.3, Vec3::X * 4.);
                    assert!((-0.07..-0.045).contains(&blocked.x), "{blocked}");
                }
                // An unboarded actor and a world wall both still resolve overlaps.
                for z in [-1.5, -3.] {
                    let settled = advance(start.with_z(z), Vec3::ZERO);
                    assert!(settled.x < -0.045, "{settled}");
                }
            },
        )
        .unwrap();

    // The deck deliberately moves the player even while a passenger overlaps.
    let world = app.world_mut();
    world.get_mut::<Transform>(deck).unwrap().translation.x += 0.1;
    let mut time = world.resource_mut::<Time<Fixed>>();
    let tick = time.timestep();
    time.advance_by(tick);
    world.run_system_once(carry).unwrap();
    let position = world.get::<Transform>(rider).unwrap().translation;
    assert!(
        position.abs_diff_eq(Vec3::new(0.1, 0.91, 0.), 1e-4),
        "{position}"
    );
}

#[test]
fn deck_and_eye_interpolate_together_between_physics_ticks() {
    let mut app = platform_test_app();
    app.add_systems(
        FixedUpdate,
        (
            |time: Res<Time<Fixed>>, mut bus: Single<&mut Transform, With<PassengerDeck>>| {
                bus.translation.x = time.elapsed_secs() * 8.;
                bus.rotation = Quat::from_rotation_y(time.elapsed_secs());
            },
            sync::<With<MovingPlatform>>,
        )
            .chain(),
    );
    deck_interpolation(&mut app);
    app.finish();
    let deck = app
        .world_mut()
        .spawn((
            PassengerDeck::new(Transform::IDENTITY),
            MovingPlatform,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(8., 1., 2.),
            Transform::default(),
        ))
        .id();
    for _ in 0..30 {
        app.update();
        let time = app.world().resource::<Time<Fixed>>();
        let t = (time.elapsed_secs() - time.timestep().as_secs_f32()
            + time.overstep().as_secs_f32())
        .max(0.);
        let pose = app.world().get::<GlobalTransform>(deck).unwrap();
        assert!(
            (pose.translation().x - t * 8.).abs() < 1e-4,
            "at {t}: {:?}",
            pose.translation()
        );
        assert!((pose.rotation() * Vec3::X).abs_diff_eq(Quat::from_rotation_y(t) * Vec3::X, 1e-4));
    }
}
