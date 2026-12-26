//! Local inspection of the immutable collision bake. A triangle near a
//! placement is evidence of nearby collision, never of which object owns it.
use crate::{
    assets::{MapRoot, WorldCollider},
    renzora::map::Bound,
};
use avian3d::{
    parry::{
        bounding_volume::{Aabb as Region, BoundingVolume},
        partitioning::TraversalAction,
    },
    prelude::{Collider, ColliderDisabled, Sensor},
};
use bevy::{camera::primitives::Aabb, ecs::system::SystemParam, math::Affine3A, prelude::*};

// Even a single selected BSP surface can span a whole level. Cap traversal
// as well as the resulting wireframe, including on every frame of a drag.
const MAX_GROUPS: usize = 512;
const MAX_NODES: usize = 8192;
const MAX_TRIANGLES: usize = 1024;

pub struct Comparison {
    pub export_box: Transform,
    pub current_center: Vec3,
    pub triangles: Vec<[Vec3; 3]>,
    pub limited: bool,
}

#[derive(PartialEq)]
struct Selection {
    map: Entity,
    entity: Entity,
    bounds: Aabb,
    original: Transform,
    current: GlobalTransform,
}

#[derive(SystemParam)]
pub struct BakedCollision<'w, 's> {
    map: Query<'w, 's, Entity, With<MapRoot>>,
    objects: Query<'w, 's, (&'static Bound, &'static Aabb, &'static GlobalTransform)>,
    bake: Query<
        'w,
        's,
        (&'static GlobalTransform, &'static Collider),
        (
            With<WorldCollider>,
            Without<ColliderDisabled>,
            Without<Sensor>,
        ),
    >,
    cache: Local<'s, Option<(Selection, Comparison)>>,
}

impl BakedCollision<'_, '_> {
    pub fn compare(&mut self, selected: Option<Entity>) -> Option<&Comparison> {
        let request = selected.and_then(|entity| {
            let (binding, &bounds, &current) = self.objects.get(entity).ok()?;
            Some(Selection {
                map: self.map.single().ok()?,
                entity,
                bounds,
                original: binding.original(),
                current,
            })
        });
        // scene_ready installs all groups together after the glTF arrives.
        // A different scene gets a different MapRoot, even on a direct switch.
        let Some(request) =
            request.filter(|r| r.current.affine().is_finite() && !self.bake.is_empty())
        else {
            *self.cache = None;
            return None;
        };
        if self.cache.as_ref().is_none_or(|(key, _)| *key != request) {
            let result = request.collect(self.bake.iter());
            *self.cache = Some((request, result));
        }
        self.cache.as_ref().map(|(_, comparison)| comparison)
    }
}

impl Selection {
    fn collect<'a>(
        &self,
        groups: impl Iterator<Item = (&'a GlobalTransform, &'a Collider)>,
    ) -> Comparison {
        let mut result = Comparison {
            export_box: self.original
                * Transform::from_translation(self.bounds.center.into())
                    .with_scale(Vec3::from(self.bounds.half_extents) * 2.0),
            current_center: self.current.transform_point(self.bounds.center.into()),
            triangles: Vec::new(),
            limited: false,
        };
        let mut remaining = MAX_NODES;
        for (i, (pose, collider)) in groups.enumerate() {
            if i == MAX_GROUPS {
                result.limited = true;
                break;
            }
            let Some(mesh) = collider.shape().as_trimesh() else {
                continue;
            };
            let local = pose.affine().inverse();
            if !local.is_finite() {
                continue;
            }
            // Query the two boxes independently. A long move must not include
            // everything between them or emit triangles in their overlap twice.
            let near = |pose: Affine3A| {
                let relative = local * pose;
                let center = relative.transform_point3a(self.bounds.center);
                let half = relative.matrix3.abs() * self.bounds.half_extents;
                Region::from_half_extents(center.into(), Vec3::from(half) + Vec3::splat(0.10))
            };
            let source = near(self.original.compute_affine());
            let edited = near(self.current.affine());
            mesh.bvh().traverse(|node| {
                if remaining == 0 || result.triangles.len() == MAX_TRIANGLES {
                    result.limited = true;
                    return TraversalAction::EarlyExit;
                }
                remaining -= 1;
                let bounds = node.aabb();
                if !bounds.intersects(&source) && !bounds.intersects(&edited) {
                    return TraversalAction::Prune;
                }
                if let Some(id) = node.leaf_data() {
                    let t = mesh.triangle(id);
                    result
                        .triangles
                        .push([t.a, t.b, t.c].map(|p| pose.transform_point(p)));
                }
                TraversalAction::Continue
            });
            if result.limited {
                break;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(x: f32) -> Selection {
        Selection {
            map: Entity::PLACEHOLDER,
            entity: Entity::PLACEHOLDER,
            bounds: Aabb::from_min_max(-Vec3::ONE, Vec3::ONE),
            original: Transform::IDENTITY,
            current: GlobalTransform::from_translation(Vec3::X * x),
        }
    }

    #[test]
    fn samples_both_poses_once_and_skips_the_gap() {
        let origins = [-1., 4., 9.];
        let vertices = origins
            .into_iter()
            .flat_map(|x| {
                let p = Vec3::X * x;
                [p, p + Vec3::Y, p + Vec3::Z]
            })
            .collect();
        let collider = Collider::trimesh(vertices, vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]]);
        let pose = GlobalTransform::from_translation(Vec3::X);
        let sample = |x| placement(x).collect(std::iter::once((&pose, &collider)));
        let moved = sample(10.);
        assert_eq!(moved.triangles.len(), 2);
        assert!(
            moved
                .triangles
                .iter()
                .all(|t| t[0].x == 0. || t[0].x == 10.)
        );
        assert_eq!(sample(0.).triangles.len(), 1);
        assert!(!moved.limited);
    }

    #[test]
    fn dense_groups_share_one_wireframe_budget() {
        let collider = Collider::trimesh(
            vec![Vec3::ZERO, Vec3::Y, Vec3::Z, Vec3::X],
            vec![[0, 1, 2], [0, 2, 3], [0, 3, 1]],
        );
        let pose = GlobalTransform::IDENTITY;
        let view = placement(0.).collect(std::iter::repeat((&pose, &collider)));
        assert!(view.limited);
        assert_eq!(view.triangles.len(), MAX_TRIANGLES);
    }

    #[test]
    fn caps_work_even_with_more_groups_than_visible_triangles() {
        let far = Collider::trimesh(vec![Vec3::ZERO, Vec3::Y, Vec3::Z], vec![[0, 1, 2]]);
        let pose = GlobalTransform::from_translation(Vec3::X * 8.);
        let view = placement(0.).collect(std::iter::repeat((&pose, &far)));
        assert!(view.limited);
        assert!(view.triangles.is_empty());
    }
}
