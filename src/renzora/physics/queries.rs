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
use std::sync::{Arc, Mutex};

#[derive(SystemParam)]
struct Queries<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    sensors: Query<'w, 's, (), With<Sensor>>,
    colliders: Query<'w, 's, &'static Collider>,
    parts: Query<'w, 's, &'static HeightfieldPart>,
}

impl Queries<'_, '_> {
    // Avian already checks the collider's layers and exclusions. Check the
    // authored owner too when a terrain shape lives on a generated child.
    fn owner(&self, entity: Entity, sensors: bool, filter: &SpatialQueryFilter) -> Option<Entity> {
        if !sensors && self.sensors.contains(entity) {
            return None;
        }
        let owner = owner_of(&self.parts, entity);
        (owner == entity || !filter.excluded_entities.contains(&owner)).then_some(owner)
    }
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
        // Float-backed buffers lack Eq, so Arc::eq walks even the same
        // allocation. Consecutive casts normally share the source geometry.
        let matches = |previous: &ResolvedShape| match (previous, shape) {
            (ResolvedShape::TriMesh(a), ResolvedShape::TriMesh(b)) => Arc::ptr_eq(a, b) || a == b,
            (ResolvedShape::Heightfield(a), ResolvedShape::Heightfield(b)) => {
                Arc::ptr_eq(a, b) || a == b
            }
            _ => previous == shape,
        };
        if self.0.as_ref().is_none_or(|(prev, _)| !matches(prev)) {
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
    if !cast.origin.is_finite() || cast.max_distance.is_nan() || cast.max_distance < 0. {
        return None;
    }
    let dir = Dir3::new(cast.direction).ok()?;
    let shape = match &cast.shape {
        CastShape::Ray => None,
        _ if !cast.rotation.is_normalized() => return None,
        CastShape::Shape(shape) => Some(cache.get(shape)?),
        CastShape::Collider(entity) => Some(q.colliders.get(*entity).ok()?),
    };
    let mut filter = SpatialQueryFilter::from_mask(cast.collides_with)
        .with_excluded_entities(cast.exclude.iter().copied());
    // Avian compares hits strictly below the limit. Renzora includes the endpoint.
    let config = ShapeCastConfig::from_max_distance(cast.max_distance.next_up());
    loop {
        let solid = |entity| q.owner(entity, cast.include_sensors, &filter).is_some();
        let (entity, distance, point, normal) = if let Some(shape) = shape {
            let hit = q.spatial.cast_shape_predicate(
                shape,
                cast.origin,
                cast.rotation,
                dir,
                &config,
                &filter,
                &solid,
            )?;
            (hit.entity, hit.distance, hit.point1, hit.normal1)
        } else {
            let hit = q.spatial.cast_ray_predicate(
                cast.origin,
                dir,
                config.max_distance,
                true,
                &filter,
                &solid,
            )?;
            (
                hit.entity,
                hit.distance,
                cast.origin + *dir * hit.distance,
                hit.normal,
            )
        };
        // A hollow ray returns the exit surface. A sweep moving deeper can
        // still hit at zero. Skip such colliders entirely, retrying only on overlap.
        if cast.ignore_origin_penetration && distance == 0. {
            filter.excluded_entities.insert(entity);
            continue;
        }
        return Some(CastHit {
            distance,
            point,
            normal,
            entity: owner_of(&q.parts, entity),
        });
    }
}

pub(super) fn overlap(world: &World, batch: &mut OverlapBatch) {
    with_queries(world, |q| {
        let mut cache = ShapeCache::default();
        for (query, found) in batch.queries.iter().zip(&mut batch.hits) {
            if query.dim != PhysicsDim::D3
                || !query.position.is_finite()
                || !query.rotation.is_normalized()
            {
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
                    // Each collider is visited once and a terrain child
                    // replaces its owner's collider entirely.
                    if let Some(owner) = q.owner(entity, query.include_sensors, &filter) {
                        found.push(owner);
                    }
                    true
                },
            );
        }
    });
}
