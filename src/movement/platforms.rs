use crate::{
    GameState,
    environment::{SceneSensors, player_solids},
    gameplay::GameStep,
    life::{LifeState, Vitality},
    maps::OnVehicle,
    player::{Player, move_player},
};
use avian3d::{
    collider_tree::{ColliderTreeProxyKey, ColliderTrees, MovedProxies},
    collision::collider::{ColliderAabbMargin, EnlargedAabb},
    prelude::*,
};
use bevy::prelude::*;

#[derive(Component)]
pub struct MovingPlatform;

#[derive(Default, Component)]
pub struct PlatformSupport {
    pub entity: Option<Entity>,
    anchor: Vec3,
    last: Vec3,
}
pub struct PlatformPlugin;

impl Plugin for PlatformPlugin {
    fn build(&self, app: &mut App) {
        app.register_required_components::<Player, PlatformSupport>();
        app.add_systems(
            FixedUpdate,
            (
                sync.before(carry),
                carry.before(move_player),
                track.after(move_player),
            )
                .in_set(GameStep::Movement)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

pub(crate) fn sync(
    mut objects: Query<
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
            Or<(With<MovingPlatform>, With<OnVehicle>)>,
            Without<ColliderDisabled>,
            Changed<Transform>,
        ),
    >,
    mut poses: PhysicsTransformHelper,
    mut trees: ResMut<ColliderTrees>,
    mut moved: ResMut<MovedProxies>,
    config: Res<NarrowPhaseConfig>,
    unit: Res<PhysicsLengthUnit>,
) {
    let tolerance = config.contact_tolerance * unit.0;
    for (id, shape, key, mut aabb, mut fat, padding, extra) in &mut objects {
        if *key == ColliderTreeProxyKey::PLACEHOLDER {
            continue;
        }
        let (p, r) = poses
            .update_physics_transform(id)
            .expect("Moving platform physics pose");
        *aabb = shape.aabb(p.0, r.0, tolerance + extra.map_or(0., |x| x.0));
        if !fat.update(&aabb, padding.0) {
            continue;
        }
        let index = key.id();
        let tree = trees.tree_for_type_mut(key.tree_type());
        tree.resize_proxy_aabb(index, fat.get().into());
        if moved.insert(*key) {
            tree.moved_proxies.push(index);
        }
    }
}
type Decks<'w, 's> = Query<'w, 's, &'static Transform, (With<MovingPlatform>, Without<Player>)>;

pub(crate) fn carry(
    time: Res<Time<Fixed>>,
    riders: Query<Entity, With<OnVehicle>>,
    decks: Decks,
    mut people: Query<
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
    sensors: SceneSensors,
) {
    for (id, hp, shape, mut pose, mut link) in &mut people {
        let Some(platform) = link.entity.take() else {
            continue;
        };
        if !matches!(hp.state(), LifeState::Standing | LifeState::Downed) {
            continue;
        }
        let Ok(deck) = decks.get(platform) else {
            continue;
        };
        link.entity = Some(platform);
        let at = deck.compute_affine().transform_point3(link.anchor);
        let displacement = at - link.last;
        link.last = at;
        if displacement.length_squared() < 1e-7 {
            continue;
        }
        let filter = player_solids([id, platform].into_iter().chain(&sensors).chain(&riders));
        let from = pose.translation;
        let speed = displacement / time.delta_secs().max(1e-5);
        let to = slide
            .move_and_slide(
                shape,
                from,
                Quat::IDENTITY,
                speed,
                time.delta(),
                &default(),
                &filter,
                |_| MoveAndSlideHitResponse::Accept,
            )
            .position;
        if to.distance_squared(from + displacement) > 1e-4 {
            debug!(
                ?platform,
                ?from,
                ?displacement,
                ?to,
                "Moving platform carry encountered an obstruction"
            );
        }
        pose.translation = to
    }
}

fn track(
    query: SpatialQuery,
    sensors: SceneSensors,
    riders: Query<Entity, With<OnVehicle>>,
    decks: Decks,
    mut people: Query<(Entity, &Player, &Collider, &Transform, &mut PlatformSupport)>,
) {
    let cast = ShapeCastConfig::from_max_distance(0.3);
    for (id, p, shape, pose, mut link) in &mut people {
        let old = link.entity.take();
        let position = pose.translation;
        let velocity = p.velocity;
        if !p.grounded && (old.is_none() || velocity.y > 0.001) {
            if let Some(platform) = old {
                debug!(
                    ?platform,
                    ?position,
                    ?velocity,
                    "Moving platform support released while airborne"
                )
            }
            continue;
        }
        let filter = player_solids(std::iter::once(id).chain(&sensors).chain(&riders));
        let floor = query.cast_shape(shape, position, Quat::IDENTITY, Dir3::NEG_Y, &cast, &filter);
        if let Some(h) = floor
            && let Ok(deck) = decks.get(h.entity)
        {
            if p.grounded || old == Some(h.entity) && h.normal1.y >= 0.5 {
                link.entity = Some(h.entity);
                link.last = position;
                link.anchor = deck.compute_affine().inverse().transform_point3(position)
            }
        } else if let Some(platform) = old {
            debug!(?platform,?position,?velocity,
                floor=?floor.map(|h|(h.entity,h.distance,h.normal1)),"Moving platform support changed floor")
        }
    }
}
