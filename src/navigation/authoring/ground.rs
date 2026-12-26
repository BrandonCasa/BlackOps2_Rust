//! Validate against the same solid and MONSTERCLIP triangle groups the
//! actor motor sees. Test doors closed so a shortcut cannot bypass a purchase.
use super::Point;
use crate::{
    assets::{GameDefinition, MapRoot, WorldCollider, WorldContents},
    environment::VolumeDefinition,
    origins::{Tuning, ZoneId},
};
use avian3d::collision::collider::{ColliderAabb, SimpleCollider, contact_query};
use avian3d::prelude::{Collider, RigidBody};
use bevy::{ecs::system::SystemParam, prelude::*};
use renzora_physics_api::physics::{
    CollisionShapeData, ResolvedCollider, ResolvedShape, RuntimePhysics2d,
};

pub(super) type CollisionSurfaces<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlobalTransform,
        &'static WorldContents,
        &'static Collider,
    ),
    With<WorldCollider>,
>;

// The Renzora backend has resolved mesh geometry, shape offsets, rotations
// and layers by Update's physics sync. Use its actual Avian collider. A
// sensor, moving object or player-only clip must not become a permanent wall.
#[derive(SystemParam)]
pub(super) struct AuthoredSurfaces<'w, 's> {
    shapes: Query<'w, 's, (
        Entity,
        Ref<'static, ResolvedCollider>,
        Ref<'static, GlobalTransform>,
        Option<&'static Collider>,
        Option<&'static Children>,
    ), Without<RuntimePhysics2d>>,
    fields: Query<'w, 's, (&'static GlobalTransform, &'static Collider), Without<ResolvedCollider>>,
    parents: Query<'w, 's, &'static ChildOf>,
    bodies: Query<'w, 's, &'static RigidBody>,
    pending: Query<'w, 's, &'static CollisionShapeData, (Without<ResolvedCollider>, Without<RuntimePhysics2d>)>,
}

impl AuthoredSurfaces<'_, '_> {
    fn changed(&self) -> bool {
        self.shapes.iter().any(|(_, shape, pose, _, _)| shape.is_changed() || pose.is_changed())
    }

    fn append_to(&self, world: &mut Vec<Solid>) -> Result<(), String> {
        let mask = 1 | crate::environment::MONSTER_CLIP_LAYER;
        if self.pending.iter().any(|shape| !shape.is_sensor && shape.layers().memberships & mask != 0) {
            return Err("A map collider is unresolved. Check its mesh and try again.".into());
        }
        for (entity, resolved, pose, collider, children) in &self.shapes {
            if resolved.sensor || resolved.layers.memberships & mask == 0 {
                continue;
            }
            let body = std::iter::once(entity)
                .chain(self.parents.iter_ancestors(entity))
                .find_map(|e| self.bodies.get(e).ok());
            if body.is_some_and(|b| *b != RigidBody::Static) {
                continue;
            }
            let (pose, collider) = if let Some(shape) = collider {
                (&*pose, shape)
            } else if matches!(resolved.shape, ResolvedShape::Heightfield(_)) {
                // A heightfield's origin is on its generated Avian child.
                children.and_then(|children| children.iter().find_map(|e| self.fields.get(e).ok()))
                    .ok_or("The terrain collider is not ready")?
            } else {
                return Err("A static map collider is not ready. Check the physics setup.".into());
            };
            let (scale, rotation, position) = pose.to_scale_rotation_translation();
            if !scale.is_finite() || scale.abs().min_element() < 1e-6 || !position.is_finite() || !rotation.is_finite() {
                return Err("A static collider has an invalid transform".into());
            }
            // Sync the snapshot if the editor hasn't stepped Avian yet.
            let mut shape = collider.clone();
            if shape.scale() != scale {
                shape.set_scale(scale, 10);
            }
            world.push(Solid::new(shape, position, rotation));
        }
        Ok(())
    }
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        prepare.after(bevy::transform::TransformSystems::Propagate),
    );
}

/// Reuse the map collision shared by Preview and Simulate. The validation
/// cache only lives while editing paths, and disappears with its scene.
#[derive(Component)]
pub struct Collision(pub Result<Ground, String>, usize);

#[derive(Component)]
struct Preview;

impl Collision {
    pub fn request(world: &mut World) -> Result<Entity, String> {
        let root = world.query_filtered::<Entity, With<MapRoot>>()
            .single(world).map_err(|_| "Wait for the map collision to load")?;
        world.entity_mut(root).remove::<Collision>().insert(Preview);
        Ok(root)
    }

    pub fn release(world: &mut World, root: Entity) {
        if let Ok(mut entity) = world.get_entity_mut(root) {
            entity.remove::<(Collision, Preview)>();
        }
    }
}

fn prepare(
    mut commands: Commands,
    roots: Query<(Entity, Option<&Collision>), (With<MapRoot>, With<Preview>)>,
    game: Option<Res<GameDefinition>>,
    surfaces: CollisionSurfaces,
    authored: AuthoredSurfaces,
) {
    let (Ok((root, cached)), Some(game)) = (roots.single(), game) else { return };
    if surfaces.is_empty() { return; }
    let count = authored.shapes.iter().count();
    if cached.is_some_and(|cached| cached.1 == count && !authored.changed()) {
        return;
    }
    commands.entity(root).insert(Collision(Ground::new(&game, &surfaces, &authored), count));
}

struct Solid {
    shape: Collider,
    position: Vec3,
    rotation: Quat,
    bounds: ColliderAabb,
}

impl Solid {
    fn new(shape: Collider, position: Vec3, rotation: Quat) -> Self {
        let bounds = shape.aabb(position, rotation, 0.);
        Self {
            shape,
            position,
            rotation,
            bounds,
        }
    }

    fn hull(volume: &VolumeDefinition) -> Result<Self, String> {
        let vertices: Vec<_> = volume
            .vertices
            .iter()
            .copied()
            .map(Vec3::from_array)
            .collect();
        let shape = Collider::convex_hull(&vertices)
            .ok_or_else(|| format!("Invalid map volume {}", volume.id))?;
        Ok(Self::new(shape, volume.position.into(), Quat::IDENTITY))
    }
}

pub struct Ground {
    world: Vec<Solid>,
    doors: Vec<Solid>,
    zones: Vec<(ZoneId, Solid)>,
    step: f32,
    step_down: f32,
    skin: f32,
    min_normal: f32,
    radius: f32,
    height: f32,
    torso: Collider,
}

impl Ground {
    pub(super) fn new(game: &GameDefinition, surfaces: &CollisionSurfaces, authored: &AuthoredSurfaces) -> Result<Self, String> {
        let mut world: Vec<_> = surfaces
            .iter()
            .filter(|(_, contents, _)| contents.0 & (1 | 0x20000) != 0)
            .map(|(pose, _, shape)| Solid::new(shape.clone(), pose.translation(), pose.rotation()))
            .collect();
        if world.is_empty() {
            return Err("No solid actor collision loaded".into());
        }
        authored.append_to(&mut world)?;
        let actor = game
            .content
            .enemies
            .iter()
            .find(|e| e.id.0 == "enemy.zombie")
            .and_then(|enemy| enemy.physics)
            .ok_or("Missing zombie dimensions in enemies.json")?;
        let mut result = Self::empty(&game.tuning, actor.radius, actor.height);
        result.world = world;
        for door in &game.access.doors {
            for volume in &door.blocks {
                result.doors.push(Solid::hull(volume)?);
            }
        }
        for zone in &game.access.volumes {
            result
                .zones
                .push((zone.zone.clone(), Solid::hull(&zone.volume)?));
        }
        Ok(result)
    }

    fn empty(tuning: &Tuning, radius: f32, height: f32) -> Self {
        // The motor steps over low lips. Sweep its entire width above step
        // height and check ground support separately, including on stairs.
        let step = tuning.step_height;
        let skin = tuning.physics.skin_width;
        Self {
            world: Vec::new(),
            doors: Vec::new(),
            zones: Vec::new(),
            step,
            step_down: tuning.physics.step_down,
            skin,
            min_normal: tuning.physics.ground_normal_min,
            radius,
            height,
            torso: Collider::cuboid(2. * radius, height - step - 2. * skin, 2. * radius),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(zone: &str) -> Self {
        let mut result = Self::fixture_at(zone, Vec3::ZERO);
        result.doors.push(Solid::new(
            Collider::cuboid(0.1, 3., 2.),
            Vec3::new(4., 1., 0.),
            Quat::IDENTITY,
        ));
        result
    }

    #[cfg(test)]
    pub(super) fn fixture_at(zone: &str, origin: Vec3) -> Self {
        let mut result = Self::empty(&Tuning::default(), 0.381, 1.8288);
        result.world.push(Solid::new(
            Collider::cuboid(24., 1., 24.),
            origin - Vec3::Y * 0.5,
            Quat::IDENTITY,
        ));
        result.zones.push((
            ZoneId(zone.into()),
            Solid::new(Collider::cuboid(20., 4., 20.), origin, Quat::IDENTITY),
        ));
        result
    }

    #[cfg(test)]
    pub(super) fn ledge(height: f32) -> Self {
        let mut result = Self::fixture("zone.start");
        // Keep the flat floor. The upper tread starts at x = -1.
        result.world.push(Solid::new(
            Collider::cuboid(6., height, 4.),
            Vec3::new(2., height * 0.5, 0.),
            Quat::IDENTITY,
        ));
        result
    }

    pub(super) fn height(&self) -> f32 {
        self.height
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// The first surface hit wins, including walls. A click on a wall never
    /// places a waypoint on the floor on the other side.
    pub fn hit(&self, ray: Ray3d, distance: f32) -> Option<(Vec3, Vec3)> {
        let end = ray.get_point(distance);
        let bounds = ColliderAabb::from_min_max(ray.origin.min(end), ray.origin.max(end));
        self.world
            .iter()
            .filter(|part| part.bounds.intersects(&bounds))
            .filter_map(|part| {
                part.shape.cast_ray(
                    part.position,
                    part.rotation,
                    ray.origin,
                    *ray.direction,
                    distance,
                    false,
                )
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(at, normal)| (ray.get_point(at), normal))
    }

    pub fn placement(&self, ray: Ray3d) -> Result<Vec3, String> {
        let (point, normal) = self
            .hit(ray, 1000.)
            .ok_or("Aim at a solid floor inside the level")?;
        if normal.y < self.min_normal {
            return Err("Aim at walkable ground, not a wall or steep slope".into());
        }
        Ok(point)
    }

    fn floor(&self, position: Vec3, drop: f32) -> Result<Vec3, String> {
        if !position.is_finite() {
            return Err("Position must be finite".into());
        }
        let ray = Ray3d::new(position + Vec3::Y * self.step, Dir3::NEG_Y);
        let (floor, normal) = self
            .hit(ray, self.step + drop)
            .ok_or("No ground within reach")?;
        if normal.y < self.min_normal {
            return Err("Floor is too steep".into());
        }
        Ok(floor + Vec3::Y * self.skin)
    }

    pub(super) fn snap(&self, desired: Vec3) -> Result<Vec3, String> {
        // Native navigation markers may be up to one actor height above
        // the floor. Custom walking nodes always store the supported feet.
        self.floor(desired, self.height)
    }

    /// The editor previews the landing footprint only. Outgoing and
    /// incoming sweeps and reachability are checked together on release.
    pub fn landing(&self, node: &Point, desired: Vec3) -> Result<Vec3, String> {
        let floor = self.snap(desired)?;
        let probe = floor + Vec3::Y * (self.height * 0.5);
        if !self.zones.iter().any(|(zone, part)| {
            *zone == node.zone
                && part
                    .shape
                    .contains_point(part.position, part.rotation, probe)
        }) {
            return Err(format!(
                "Outside {}. Keep the node in its gameplay zone.",
                node.zone.0
            ));
        }
        self.clear(floor, floor)?;
        Ok(floor)
    }

    pub(super) fn check_node(&self, node: &Point) -> Result<(), String> {
        let floor = self.landing(node, node.position)?;
        if (floor.y - node.position.y).abs() > self.skin * 2. {
            return Err("Place walking nodes on the floor".into());
        }
        Ok(())
    }

    fn clear(&self, a: Vec3, b: Vec3) -> Result<(), String> {
        let start = a + Vec3::Y * ((self.height + self.step) * 0.5);
        let delta = b - a;
        let bounds =
            self.torso
                .swept_aabb(start, Quat::IDENTITY, start + delta, Quat::IDENTITY, 0.);
        for part in self
            .world
            .iter()
            .chain(&self.doors)
            .filter(|part| part.bounds.intersects(&bounds))
        {
            let blocked = if delta == Vec3::ZERO {
                contact_query::intersection_test(
                    &self.torso,
                    start,
                    Quat::IDENTITY,
                    &part.shape,
                    part.position,
                    part.rotation,
                )
            } else {
                contact_query::time_of_impact(
                    &self.torso,
                    start,
                    Quat::IDENTITY,
                    delta,
                    &part.shape,
                    part.position,
                    part.rotation,
                    Vec3::ZERO,
                    1.,
                )
                .map(|hit| hit.is_some())
            }
            .map_err(|_| "This collision shape cannot be tested")?;
            if blocked {
                return Err("A solid or a closed door blocks a standing zombie".into());
            }
        }
        Ok(())
    }

    pub(super) fn check_walk(&self, a: Vec3, b: Vec3) -> Result<(), String> {
        let distance = a.xz().distance(b.xz());
        // Source walk links top out below ten metres. Long extensions need
        // intermediate nodes for local steering and floor changes.
        if !distance.is_finite() || distance > 10. {
            return Err("Too far. Add a waypoint within 10 metres.".into());
        }
        let start = self.snap(a)?;
        let goal = self.snap(b)?;
        // The motor can climb 18 inches but only snaps down 9. Sample
        // closely enough that even the steepest walkable continuous slope
        // fits under its step-down limit. A ledge remains directional.
        let max_grade = (1. - self.min_normal * self.min_normal).max(0.).sqrt() / self.min_normal;
        let spacing = self.radius.min(self.step_down / max_grade.max(1.));
        if !spacing.is_finite() || spacing <= 0. {
            return Err("Invalid zombie step or slope settings".into());
        }
        let steps = (distance / spacing).ceil().max(1.) as u32;
        let mut previous = start;
        for i in 1..=steps {
            let sample = start.lerp(goal, i as f32 / steps as f32).with_y(previous.y);
            let next = self.floor(sample, self.step_down + self.skin)?;
            self.clear(previous, next)?;
            previous = next;
        }
        if (previous.y - goal.y).abs() > self.skin * 2. {
            return Err("The path ends on a different floor".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn snapshot(world: &mut World) -> Result<Ground, String> {
        world.run_system_once(|authored: AuthoredSurfaces| {
            let mut ground = Ground::fixture("zone.start");
            authored.append_to(&mut ground.world)?;
            Ok(ground)
        }).unwrap()
    }

    #[test]
    fn static_map_shapes_block_walks_but_triggers_and_dynamic_children_do_not() {
        let mut world = World::new();
        let collider = || Collider::cuboid(0.5, 2., 2.);
        let pose = GlobalTransform::from(Transform::from_xyz(0., 1., 0.).with_scale(Vec3::new(2., 1., 1.)));
        let shape = ResolvedCollider::new(ResolvedShape::Cuboid {
            half_extents: Vec3::new(0.25, 1., 1.),
        });
        let mut trigger = shape.clone();
        trigger.sensor = true;
        world.spawn((pose, collider(), trigger, RigidBody::Static));
        let mut player_only = shape.clone();
        player_only.layers.memberships = crate::environment::PLAYER_INGRESS_LAYER;
        world.spawn((pose, collider(), player_only, RigidBody::Static));
        let moving = world.spawn(RigidBody::Dynamic).id();
        world.spawn((pose, collider(), shape.clone(), ChildOf(moving)));
        let walk = |ground: &Ground| ground.check_walk(Vec3::NEG_X * 2., Vec3::X * 2.);
        assert!(walk(&snapshot(&mut world).unwrap()).is_ok());
        let wall = world.spawn((pose, collider(), shape, RigidBody::Static)).id();
        let with_wall = snapshot(&mut world).unwrap();
        assert_eq!(with_wall.world.len(), 2);
        assert_eq!(with_wall.world[1].shape.scale().x, 2.);
        assert!(walk(&with_wall).is_err());
        world.despawn(wall);
        assert!(walk(&snapshot(&mut world).unwrap()).is_ok());
        world.spawn(CollisionShapeData::default());
        assert!(snapshot(&mut world).is_err());
    }

    #[test]
    fn placement_does_not_reach_through_walls_or_over_floor_gaps() {
        let mut ground = Ground::fixture("zone.start");
        ground.world.push(Solid::new(Collider::cuboid(0.1, 3., 2.), Vec3::Y, Quat::IDENTITY));
        let wall = Ray3d::new(Vec3::new(-2., 1., 0.), Dir3::new(Vec3::new(4., -1., 0.)).unwrap());
        assert!(ground.placement(wall).is_err());
        let floor = Ray3d::new(Vec3::new(-2., 1., 0.), Dir3::NEG_Y);
        assert!(ground.placement(floor).unwrap().y.abs() < 1e-5);
        ground.world.clear();
        for x in [-2., 2.] {
            ground.world.push(Solid::new(Collider::cuboid(2., 1., 2.), Vec3::new(x, -0.5, 0.), Quat::IDENTITY));
        }
        assert!(ground.check_walk(Vec3::NEG_X * 2., Vec3::X * 2.).is_err());
    }

    #[test]
    fn uphill_and_downhill_sampling_respect_the_motor_slope_limit() {
        for angle in [0.75_f32, 0.83] {
            let mut ground = Ground::fixture("zone.start");
            ground.world.clear();
            let rise = angle.tan();
            ground.world.push(Solid::new(
                Collider::cuboid(8., 0.25, 3.),
                Vec3::NEG_Y * (0.125 / angle.cos()),
                Quat::from_rotation_z(angle),
            ));
            let high = Vec3::new(1.5, 1.5 * rise, 0.);
            let walkable = angle.cos() >= Tuning::default().physics.ground_normal_min;
            assert_eq!(ground.check_walk(-high, high).is_ok(), walkable);
            assert_eq!(ground.check_walk(high, -high).is_ok(), walkable);
        }
    }
}
