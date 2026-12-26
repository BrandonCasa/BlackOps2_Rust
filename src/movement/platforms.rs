use crate::{
    GameState,
    gameplay::GameStep,
    life::{LifeState, Vitality},
    player::Player,
};
use avian3d::prelude::*;
use avian3d::{
    collider_tree::{ColliderTreeProxyKey, ColliderTrees, MovedProxies},
    collision::collider::{ColliderAabbMargin, EnlargedAabb},
};
use bevy::prelude::*;

#[derive(Component)]
pub struct MovingPlatform;

#[derive(Component, Default)]
pub struct PlatformSupport {
    pub entity: Option<Entity>,
    local_point: Vec3,
    previous_point: Vec3,
}

pub struct PlatformPlugin;

impl Plugin for PlatformPlugin {
    fn build(&self, app: &mut App) {
        app.register_required_components::<Player, PlatformSupport>()
            .add_systems(
                FixedUpdate,
                sync.in_set(GameStep::Movement)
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
                track
                    .in_set(GameStep::Movement)
                    .after(crate::player::move_player)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn sync(
    mut platforms: Query<
        (
            Entity,
            &Collider,
            &ColliderTreeProxyKey,
            &mut ColliderAabb,
            &mut EnlargedAabb,
            &ColliderAabbMargin,
            Option<&CollisionMargin>,
        ),
        (
            Or<(With<MovingPlatform>, With<crate::maps::OnVehicle>)>,
            Without<ColliderDisabled>,
            Changed<Transform>,
        ),
    >,
    mut physics: PhysicsTransformHelper,
    mut trees: ResMut<ColliderTrees>,
    mut moved: ResMut<MovedProxies>,
    config: Res<NarrowPhaseConfig>,
    length_unit: Res<PhysicsLengthUnit>,
) {
    // FixedUpdate runs before Avian syncs transforms in PostUpdate.
    for (entity, shape, key, mut bounds, mut enlarged, margin, collision_margin) in &mut platforms {
        if *key == ColliderTreeProxyKey::PLACEHOLDER {
            continue;
        }
        let (position, rotation) = physics
            .update_physics_transform(entity)
            .expect("Moving platform physics pose");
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
    passengers: Query<Entity, With<crate::maps::OnVehicle>>,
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
        support.previous_point = point;
        if displacement.length_squared() < 0.0000001 {
            continue;
        }
        let result = slide.move_and_slide(
            collider,
            pose.translation,
            Quat::IDENTITY,
            displacement / time.delta_secs().max(0.00001),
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
    query: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    passengers: Query<Entity, With<crate::maps::OnVehicle>>,
    platforms: Query<&Transform, (With<MovingPlatform>, Without<Player>)>,
    mut players: Query<(Entity, &Player, &Collider, &Transform, &mut PlatformSupport)>,
) {
    for (entity, player, collider, pose, mut support) in &mut players {
        if !player.grounded && (support.entity.is_none() || player.velocity.y > 1e-3) {
            if let Some(platform) = support.entity {
                debug!(?platform, position=?pose.translation, velocity=?player.velocity,
                    "Moving platform support released while airborne");
            }
            support.entity = None;
            continue;
        }
        let point = pose.translation;
        let hit = query.cast_shape(
            collider,
            point,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(0.3),
            &crate::environment::player_solids(
                std::iter::once(entity).chain(&sensors).chain(&passengers),
            ),
        );
        let Some((hit, platform)) =
            hit.and_then(|hit| platforms.get(hit.entity).ok().map(|pose| (hit, pose)))
        else {
            if let Some(platform) = support.entity {
                debug!(?platform, position=?pose.translation, velocity=?player.velocity,
                    floor=?hit.map(|h|(h.entity,h.distance,h.normal1)),
                    "Moving platform support changed floor");
            }
            support.entity = None;
            continue;
        };
        // A descending platform can briefly outrun an existing rider's ground probe.
        if !player.grounded && (support.entity != Some(hit.entity) || hit.normal1.y < 0.5) {
            support.entity = None;
            continue;
        }
        support.entity = Some(hit.entity);
        support.local_point = platform.compute_affine().inverse().transform_point3(point);
        support.previous_point = point;
    }
}
