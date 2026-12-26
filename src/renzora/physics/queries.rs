//! Renzora issues batches through &World. Reuse the Avian query state across batches.
use super::{HeightfieldPart, colliders::collider_for, owner_of};
use avian3d::prelude::*;
use bevy::{
    ecs::system::{SystemParam, SystemState},
    prelude::*,
};
use renzora_physics_api::physics::{
    Cast, CastBatch, CastHit, CastShape, OverlapBatch, PhysicsDim, ResolvedShape,
};
use std::sync::Mutex;

#[derive(SystemParam)]
struct Queries<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    sensors: Query<'w, 's, (), With<Sensor>>,
    colliders: Query<'w, 's, &'static Collider>,
    parts: Query<'w, 's, &'static HeightfieldPart>,
}

#[derive(Resource)]
pub(super) struct QueryState(Mutex<SystemState<Queries<'static, 'static>>>);

impl FromWorld for QueryState {
    fn from_world(world: &mut World) -> Self {
        Self(Mutex::new(SystemState::new(world)))
    }
}

fn with_queries(world: &World, run: impl FnOnce(Queries)) {
    if let Some(state) = world.get_resource::<QueryState>()
        && let Ok(mut state) = state.0.lock()
        && let Ok(queries) = state.get(world)
    {
        run(queries);
    }
}

/// Consecutive casts from one emitter usually sweep the same shape.
#[derive(Default)]
struct ShapeCache<'a>(Option<(&'a ResolvedShape, Collider)>);

impl<'a> ShapeCache<'a> {
    fn get(&mut self, shape: &'a ResolvedShape) -> Option<&Collider> {
        if self.0.as_ref().is_none_or(|(prev, _)| *prev != shape) {
            self.0 = Some((shape, collider_for(shape)?));
        }
        self.0.as_ref().map(|(_, collider)| collider)
    }
}

pub(super) fn cast(world: &World, batch: &mut CastBatch) {
    with_queries(world, |q| {
        let mut cache = ShapeCache::default();
        for (cast, hit) in batch.casts.iter().zip(&mut batch.hits) {
            if cast.dim == PhysicsDim::D3 {
                *hit = cast_one(&q, cast, &mut cache);
            }
        }
    });
}

fn cast_one<'a>(q: &Queries, cast: &'a Cast, cache: &mut ShapeCache<'a>) -> Option<CastHit> {
    let dir = Dir3::new(cast.direction).ok()?;
    let filter = SpatialQueryFilter::from_mask(cast.collides_with)
        .with_excluded_entities(cast.exclude.iter().copied());
    let solid = |entity| {
        (cast.include_sensors || !q.sensors.contains(entity))
            && !filter
                .excluded_entities
                .contains(&owner_of(&q.parts, entity))
    };
    let shape = match &cast.shape {
        CastShape::Ray => {
            let hit = q.spatial.cast_ray_predicate(
                cast.origin,
                dir,
                cast.max_distance,
                !cast.ignore_origin_penetration,
                &filter,
                &solid,
            )?;
            return Some(CastHit {
                distance: hit.distance,
                point: cast.origin + *dir * hit.distance,
                normal: hit.normal,
                entity: owner_of(&q.parts, hit.entity),
            });
        }
        CastShape::Shape(shape) => cache.get(shape)?,
        CastShape::Collider(entity) => q.colliders.get(*entity).ok()?,
    };
    let config = ShapeCastConfig {
        max_distance: cast.max_distance,
        ignore_origin_penetration: cast.ignore_origin_penetration,
        ..default()
    };
    let hit = q.spatial.cast_shape_predicate(
        shape,
        cast.origin,
        cast.rotation,
        dir,
        &config,
        &filter,
        &solid,
    )?;
    Some(CastHit {
        distance: hit.distance,
        point: hit.point1,
        normal: hit.normal1,
        entity: owner_of(&q.parts, hit.entity),
    })
}

pub(super) fn overlap(world: &World, batch: &mut OverlapBatch) {
    with_queries(world, |q| {
        let mut cache = ShapeCache::default();
        for (query, found) in batch.queries.iter().zip(&mut batch.hits) {
            if query.dim != PhysicsDim::D3 {
                continue;
            }
            let Some(shape) = cache.get(&query.shape) else {
                continue;
            };
            let filter = SpatialQueryFilter::from_mask(query.collides_with)
                .with_excluded_entities(query.exclude.iter().copied());
            q.spatial.shape_intersections_callback(
                shape,
                query.position,
                query.rotation,
                &filter,
                |entity| {
                    if query.include_sensors || !q.sensors.contains(entity) {
                        let owner = owner_of(&q.parts, entity);
                        if !filter.excluded_entities.contains(&owner) && !found.contains(&owner) {
                            found.push(owner);
                        }
                    }
                    true
                },
            );
        }
    });
}
