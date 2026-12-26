//! Share the loaded Avian world between zombie paths and Player Start.
//! Match each motor's collision mask and treat purchase doors as closed.
use super::Point;
use crate::{
    assets::{GameDefinition, MapRoot, WorldCollider, WorldContents},
    environment::VolumeDefinition,
    origins::{Tuning, ZoneId},
    renzora::HeightfieldChild,
};
use avian3d::collision::collider::{ColliderAabb, SimpleCollider, contact_query};
use avian3d::prelude::{Collider, RigidBody};
use bevy::{ecs::system::SystemParam, prelude::*};
use renzora_physics_api::physics::{
    CollisionShapeData, ResolvedCollider, ResolvedShape, RuntimePhysics2d,
};

#[derive(Clone, Copy)]
struct Layers {
    baked: u32,
    authored: u32,
}

const ZOMBIE: Layers = Layers {
    baked: 1 | 0x20000,
    authored: 1 | crate::environment::MONSTER_CLIP_LAYER,
};
const PLAYER: Layers = Layers {
    baked: 1 | 0x10000,
    authored: 1 | crate::environment::PLAYER_INGRESS_LAYER,
};

type CollisionSurfaces<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, GlobalTransform>,
        Ref<'static, WorldContents>,
        Ref<'static, Collider>,
    ),
    With<WorldCollider>,
>;

// The Renzora backend has resolved mesh geometry, shape offsets, rotations
// and layers by Update's physics sync. Use its actual Avian collider. A
// sensor or moving object must not become a permanent wall.
#[derive(SystemParam)]
struct AuthoredSurfaces<'w, 's> {
    shapes: Query<
        'w,
        's,
        (
            Entity,
            Ref<'static, ResolvedCollider>,
            Ref<'static, GlobalTransform>,
            Option<Ref<'static, Collider>>,
            Option<&'static HeightfieldChild>,
        ),
        Without<RuntimePhysics2d>,
    >,
    fields: Query<
        'w,
        's,
        (Ref<'static, GlobalTransform>, Ref<'static, Collider>),
        Without<ResolvedCollider>,
    >,
    parents: Query<'w, 's, &'static ChildOf>,
    bodies: Query<'w, 's, &'static RigidBody>,
    pending: Query<
        'w,
        's,
        (Entity, &'static CollisionShapeData),
        (Without<ResolvedCollider>, Without<RuntimePhysics2d>),
    >,
}

struct Part<'a> {
    entity: Entity,
    shape: Ref<'a, ResolvedCollider>,
    pose: Ref<'a, GlobalTransform>,
    collider: Ref<'a, Collider>,
}

impl AuthoredSurfaces<'_, '_> {
    fn is_static(&self, entity: Entity, sensor: bool, memberships: u32, layers: Layers) -> bool {
        !sensor
            && memberships & layers.authored != 0
            && std::iter::once(entity)
                .chain(self.parents.iter_ancestors(entity))
                .find_map(|e| self.bodies.get(e).ok())
                .is_none_or(|body| *body == RigidBody::Static)
    }

    fn unresolved(&self, layers: Layers) -> bool {
        self.pending.iter().any(|(e, shape)| {
            self.is_static(e, shape.is_sensor, shape.layers().memberships, layers)
        })
    }

    // The heightfield's origin and physical shape live on its generated
    // Avian child. Validate and watch the very same part for changes.
    fn parts(&self, layers: Layers) -> impl Iterator<Item = Result<Part<'_>, &'static str>> {
        self.shapes
            .iter()
            .filter_map(move |(entity, shape, pose, collider, field)| {
                if !self.is_static(entity, shape.sensor, shape.layers.memberships, layers) {
                    return None;
                }
                let (entity, pose, collider) = if let Some(collider) = collider {
                    (entity, pose, collider)
                } else if matches!(shape.shape, ResolvedShape::Heightfield(_)) {
                    let Some(part) = field.and_then(|field| {
                        self.fields.get(field.0).ok().map(|(p, c)| (field.0, p, c))
                    }) else {
                        return Some(Err("The terrain collider is not ready"));
                    };
                    part
                } else {
                    return Some(Err(
                        "A static map collider is not ready. Check the physics setup.",
                    ));
                };
                Some(Ok(Part {
                    entity,
                    shape,
                    pose,
                    collider,
                }))
            })
    }

    fn append_to(&self, ground: &mut Ground, layers: Layers) -> Result<(), String> {
        if self.unresolved(layers) {
            return Err("A map collider is unresolved. Check its mesh and try again.".into());
        }
        for part in self.parts(layers) {
            let part = part?;
            let (scale, rotation, position) = part.pose.to_scale_rotation_translation();
            if !scale.is_finite()
                || scale.abs().min_element() < 1e-6
                || !position.is_finite()
                || !rotation.is_finite()
            {
                return Err("A static collider has an invalid transform".into());
            }
            // Sync the snapshot if the editor hasn't stepped Avian yet.
            let mut shape = (*part.collider).clone();
            if shape.scale() != scale {
                shape.set_scale(scale, 10);
            }
            ground.world.push(Solid::new(shape, position, rotation));
        }
        Ok(())
    }
}

/// The same loaded map is used by path editing, Player Start and Play.
/// No second scene load, simulation tick or spatial tree is required.
#[derive(SystemParam)]
pub struct MapCollision<'w, 's> {
    baked: CollisionSurfaces<'w, 's>,
    authored: AuthoredSurfaces<'w, 's>,
}

#[derive(Default)]
struct CollisionWatch {
    parts: Vec<Entity>,
    pending: Option<bool>,
}

/// Keep one per inspector, and call player_start_changed while visible.
#[derive(Default)]
pub struct PlayerStartWatch(CollisionWatch);

impl MapCollision<'_, '_> {
    pub fn player_start_changed(&self, watch: &mut PlayerStartWatch) -> bool {
        self.changed(PLAYER, &mut watch.0)
    }

    pub fn validate_player_start(&self, game: &GameDefinition, feet: Vec3) -> Result<Vec3, String> {
        Ground::build(
            game,
            self,
            PLAYER,
            game.tuning.radius,
            game.tuning.standing_height,
        )?
        .player_start(feet)
    }

    fn changed(&self, layers: Layers, watch: &mut CollisionWatch) -> bool {
        // A body removal, reparent or streamed terrain replacement can
        // change which parts are solid without changing the number of
        // resolved shapes. Reuse the identity list on unchanged frames.
        let mut count = 0;
        let mut dirty = false;
        let mut visit = |entity, changed| {
            if let Some(previous) = watch.parts.get_mut(count) {
                dirty |= *previous != entity;
                *previous = entity;
            } else {
                dirty = true;
                watch.parts.push(entity);
            }
            dirty |= changed;
            count += 1;
        };
        for (entity, pose, contents, shape) in &self.baked {
            if contents.0 & layers.baked != 0 {
                visit(
                    entity,
                    pose.is_changed() || contents.is_changed() || shape.is_changed(),
                );
            }
        }
        let mut pending = self.authored.unresolved(layers);
        for part in self.authored.parts(layers) {
            match part {
                Ok(part) => visit(
                    part.entity,
                    part.shape.is_changed() || part.pose.is_changed() || part.collider.is_changed(),
                ),
                Err(_) => pending = true,
            }
        }
        dirty |= watch.parts.len() != count;
        watch.parts.truncate(count);
        dirty |= watch.pending.replace(pending) != Some(pending);
        dirty
    }
}

/// Finish refreshing collision before accepting a viewport gesture.
#[derive(SystemSet, Clone, Debug, Hash, PartialEq, Eq)]
pub struct PreparePathCollision;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        prepare
            .in_set(PreparePathCollision)
            .after(bevy::transform::TransformSystems::Propagate),
    );
}

/// Reuse the map collision shared by Preview and Simulate. The validation
/// cache only lives while editing paths, and disappears with its scene.
#[derive(Component)]
pub struct Collision(pub Result<Ground, String>);

#[derive(Component, Default)]
struct Preview(CollisionWatch);

impl Collision {
    pub fn request(world: &mut World) -> Result<Entity, String> {
        let root = world
            .query_filtered::<Entity, With<MapRoot>>()
            .single(world)
            .map_err(|_| "Wait for the map collision to load")?;
        world
            .entity_mut(root)
            .remove::<Collision>()
            .insert(Preview::default());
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
    mut roots: Query<(Entity, Option<&Collision>, &mut Preview), With<MapRoot>>,
    game: Option<Res<GameDefinition>>,
    scene: MapCollision,
) {
    let (Ok((root, cached, mut preview)), Some(game)) = (roots.single_mut(), game) else {
        return;
    };
    if scene.baked.is_empty() {
        if cached.is_some() {
            commands.entity(root).try_remove::<Collision>();
        }
        return;
    }
    if !scene.changed(ZOMBIE, &mut preview.0) && !game.is_changed() && cached.is_some() {
        return;
    }
    commands
        .entity(root)
        .try_insert(Collision(Ground::new(&game, &scene)));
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
    /// A scene rebuild or collider edit yields a new immutable snapshot.
    /// A previous successful edit can only attest to this exact geometry.
    pub(super) version: std::sync::Arc<()>,
    #[cfg(test)]
    pub(super) walks_checked: std::sync::atomic::AtomicUsize,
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
    pub(super) fn new(game: &GameDefinition, scene: &MapCollision) -> Result<Self, String> {
        let actor = game
            .content
            .enemies
            .iter()
            .find(|e| e.id.0 == "enemy.zombie")
            .and_then(|enemy| enemy.physics)
            .ok_or("Missing zombie dimensions in enemies.json")?;
        let mut result = Self::build(game, scene, ZOMBIE, actor.radius, actor.height)?;
        for zone in &game.access.volumes {
            result
                .zones
                .push((zone.zone.clone(), Solid::hull(&zone.volume)?));
        }
        Ok(result)
    }

    fn build(
        game: &GameDefinition,
        scene: &MapCollision,
        layers: Layers,
        radius: f32,
        height: f32,
    ) -> Result<Self, String> {
        let mut result = Self::empty(&game.tuning, radius, height);
        result.world.extend(
            scene
                .baked
                .iter()
                .filter(|(_, _, contents, _)| contents.0 & layers.baked != 0)
                .map(|(_, pose, _, shape)| {
                    Solid::new((*shape).clone(), pose.translation(), pose.rotation())
                }),
        );
        if result.world.is_empty() {
            return Err("Wait for the map collision to load".into());
        }
        scene.authored.append_to(&mut result, layers)?;
        for door in &game.access.doors {
            for volume in &door.blocks {
                result.doors.push(Solid::hull(volume)?);
            }
        }
        Ok(result)
    }

    fn empty(tuning: &Tuning, radius: f32, height: f32) -> Self {
        // The motor steps over low lips. Sweep its entire width above step
        // height and check ground support separately, including on stairs.
        let step = tuning.step_height;
        let skin = tuning.physics.skin_width;
        Self {
            version: std::sync::Arc::new(()),
            #[cfg(test)]
            walks_checked: std::sync::atomic::AtomicUsize::new(0),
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

    pub(super) fn near_map(&self, point: Vec3) -> bool {
        let margin = Vec3::splat(self.height);
        point.is_finite()
            && self.world.iter().any(|part| {
                point.cmpge(part.bounds.min - margin).all()
                    && point.cmple(part.bounds.max + margin).all()
            })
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
        if !self.in_zone(&node.zone, floor) {
            return Err(format!(
                "Outside {}. Keep the node in its gameplay zone.",
                node.zone.0
            ));
        }
        self.clear(floor, floor)?;
        Ok(floor)
    }

    fn in_zone(&self, target: &ZoneId, floor: Vec3) -> bool {
        let probe = floor + Vec3::Y * (self.height * 0.5);
        self.zones.iter().any(|(zone, part)| {
            zone == target
                && probe.cmpge(part.bounds.min).all()
                && probe.cmple(part.bounds.max).all()
                && part
                    .shape
                    .contains_point(part.position, part.rotation, probe)
        })
    }

    pub(super) fn check_node(&self, node: &Point) -> Result<(), String> {
        let floor = self.landing(node, node.position)?;
        if (floor.y - node.position.y).abs() > self.skin * 2. {
            return Err("Place walking nodes on the floor".into());
        }
        Ok(())
    }

    fn player_start(&self, feet: Vec3) -> Result<Vec3, String> {
        let floor = self.floor(feet, self.height)?;
        if floor.y > feet.y + 2. * self.skin {
            return Err("Move Player Start above the floor".into());
        }
        // player::player_bounds is a box. On an incline, its uphill corner
        // meets the floor before the centre does. Sweep just the sole so a
        // low but otherwise valid ceiling does not block the probe.
        let width = self.radius * 2.;
        let sole = Collider::cuboid(width, self.skin * 2., width);
        let high = feet + Vec3::Y * (self.step + self.skin);
        let bounds = sole.swept_aabb(high, Quat::IDENTITY, floor, Quat::IDENTITY, 0.);
        let mut support = floor.y;
        for part in self.world.iter().filter(|s| s.bounds.intersects(&bounds)) {
            let Some(hit) = contact_query::time_of_impact(
                &sole,
                high,
                Quat::IDENTITY,
                Vec3::NEG_Y,
                &part.shape,
                part.position,
                part.rotation,
                Vec3::ZERO,
                high.y - floor.y,
            )
            .map_err(|_| "Unsupported floor collider")?
            else {
                continue;
            };
            let at = high.y - hit.time_of_impact;
            if at > support + self.skin
                && (hit.time_of_impact <= self.skin
                    || (part.rotation * hit.normal2).y < self.min_normal)
            {
                return Err("Move Player Start clear of a wall or steep edge".into());
            }
            support = support.max(at);
        }
        // Preserve raised starts. The swept volume of an upright box
        // dropping straight down is a single taller box.
        let start = feet.with_y(feet.y.max(support));
        let height = self.height + (start.y - support);
        let center = start.with_y(support + height * 0.5);
        self.clear_shape(
            &Collider::cuboid(width, height, width),
            center,
            Vec3::ZERO,
            "Player Start is blocked by a wall, ceiling or closed door",
        )?;
        Ok(start)
    }

    fn clear(&self, a: Vec3, b: Vec3) -> Result<(), String> {
        let start = a + Vec3::Y * ((self.height + self.step) * 0.5);
        self.clear_shape(
            &self.torso,
            start,
            b - a,
            "A solid or a closed door blocks a standing zombie",
        )
    }

    fn clear_shape(
        &self,
        shape: &Collider,
        start: Vec3,
        delta: Vec3,
        reason: &str,
    ) -> Result<(), String> {
        let bounds = shape.swept_aabb(start, Quat::IDENTITY, start + delta, Quat::IDENTITY, 0.);
        for part in self
            .world
            .iter()
            .chain(&self.doors)
            .filter(|part| part.bounds.intersects(&bounds))
        {
            let blocked = if delta == Vec3::ZERO {
                contact_query::intersection_test(
                    shape,
                    start,
                    Quat::IDENTITY,
                    &part.shape,
                    part.position,
                    part.rotation,
                )
            } else {
                contact_query::time_of_impact(
                    shape,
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
                return Err(reason.into());
            }
        }
        Ok(())
    }

    pub(super) fn check_walk(&self, a: Vec3, b: Vec3, zone: Option<&ZoneId>) -> Result<(), String> {
        #[cfg(test)]
        self.walks_checked
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
        let spacing = self
            .radius
            .min((self.step_down - self.skin) / max_grade.max(1.));
        if !spacing.is_finite() || spacing <= 0. {
            return Err("Invalid zombie step or slope settings".into());
        }
        let steps = (distance / spacing).ceil().max(1.) as u32;
        let mut previous = start;
        for i in 1..=steps {
            let sample = start.lerp(goal, i as f32 / steps as f32).with_y(previous.y);
            let next = self.floor(sample, self.step_down + self.skin)?;
            if i < steps
                && let Some(zone) = zone
                && !self.in_zone(zone, next)
            {
                return Err(format!(
                    "This shortcut leaves {}. Follow the walking area.",
                    zone.0
                ));
            }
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
        snapshot_for(world, ZOMBIE)
    }

    fn snapshot_for(world: &mut World, layers: Layers) -> Result<Ground, String> {
        world
            .run_system_once(move |authored: AuthoredSurfaces| {
                let mut ground = Ground::fixture("zone.start");
                authored.append_to(&mut ground, layers)?;
                Ok(ground)
            })
            .unwrap()
    }

    #[test]
    fn player_start_checks_support_full_standing_clearance_and_preserves_a_safe_drop() {
        let mut ground = Ground::fixture("zone.start");
        let standing = ground.player_start(Vec3::ZERO).unwrap();
        assert!((standing.y - ground.skin).abs() < 1e-4);
        let raised = Vec3::Y * 0.4;
        assert_eq!(ground.player_start(raised).unwrap(), raised);
        for unsupported in [Vec3::NAN, Vec3::Y * 3., Vec3::NEG_Y * 0.15, Vec3::X * 20.] {
            assert!(ground.player_start(unsupported).is_err());
        }
        assert!(ground.player_start(Vec3::X * 4.).is_err(), "closed door");
        // The centre ray is clear, but the edge of the player box clips.
        ground.world.push(Solid::new(
            Collider::cuboid(0.1, 2., 2.),
            Vec3::new(ground.radius, 1., 0.),
            Quat::IDENTITY,
        ));
        assert!(ground.player_start(Vec3::ZERO).is_err());
        ground.world.pop();
        ground.world.push(Solid::new(
            Collider::cuboid(2., 0.1, 2.),
            Vec3::Y * 2.05,
            Quat::IDENTITY,
        ));
        assert!(ground.player_start(Vec3::ZERO).is_ok());
        assert!(ground.player_start(raised).is_err());
    }

    #[test]
    fn player_start_supports_the_uphill_corner_of_the_standing_box() {
        let mut ground = Ground::fixture("zone.start");
        for angle in [0.38_f32, 0.9] {
            ground.world[0] = Solid::new(
                Collider::cuboid(8., 0.25, 3.),
                Vec3::NEG_Y * (0.125 / angle.cos()),
                Quat::from_rotation_z(angle),
            );
            let supported = ground.player_start(Vec3::ZERO);
            if angle.cos() < ground.min_normal {
                assert!(supported.is_err());
            } else {
                let expected = ground.radius * angle.tan() + ground.skin;
                assert!((supported.unwrap().y - expected).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn player_and_zombie_colliders_use_their_own_static_masks() {
        let mut world = World::new();
        let mut shape = ResolvedCollider::new(ResolvedShape::Cuboid {
            half_extents: Vec3::ONE,
        });
        shape.layers.memberships = crate::environment::PLAYER_INGRESS_LAYER;
        let wall = world
            .spawn((
                GlobalTransform::from_translation(Vec3::Y),
                Collider::cuboid(2., 2., 2.),
                shape,
            ))
            .id();
        let blocked = |world: &mut World, layers| {
            snapshot_for(world, layers)
                .unwrap()
                .player_start(Vec3::ZERO)
                .is_err()
        };
        assert!(blocked(&mut world, PLAYER));
        assert!(!blocked(&mut world, ZOMBIE));
        world
            .get_mut::<ResolvedCollider>(wall)
            .unwrap()
            .layers
            .memberships = crate::environment::MONSTER_CLIP_LAYER;
        assert!(!blocked(&mut world, PLAYER));
        assert!(blocked(&mut world, ZOMBIE));
    }

    #[test]
    fn static_map_shapes_block_walks_but_triggers_and_dynamic_children_do_not() {
        let mut world = World::new();
        let collider = || Collider::cuboid(0.5, 2., 2.);
        let pose = GlobalTransform::from(
            Transform::from_xyz(0., 1., 0.).with_scale(Vec3::new(2., 1., 1.)),
        );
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
        let walk = |ground: &Ground| ground.check_walk(Vec3::NEG_X * 2., Vec3::X * 2., None);
        assert!(walk(&snapshot(&mut world).unwrap()).is_ok());
        let wall = world
            .spawn((pose, collider(), shape, RigidBody::Static))
            .id();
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
    fn the_preview_tracks_real_solid_parts_even_when_the_resolved_shape_count_is_unchanged() {
        #[derive(Resource, Default)]
        struct Probe {
            current: bool,
            player_changed: bool,
        }
        let mut app = App::new();
        app.init_resource::<Probe>().add_systems(
            Update,
            |scene: MapCollision,
             mut probe: ResMut<Probe>,
             mut watch: Local<CollisionWatch>,
             mut player: Local<PlayerStartWatch>| {
                probe.current = !scene.changed(ZOMBIE, &mut watch);
                probe.player_changed = scene.player_start_changed(&mut player);
            },
        );
        let current = |app: &mut App| {
            app.update();
            app.world().resource::<Probe>().current
        };
        let shape = ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. });
        let parent = app.world_mut().spawn(RigidBody::Dynamic).id();
        let part = app
            .world_mut()
            .spawn((
                GlobalTransform::IDENTITY,
                Collider::sphere(1.),
                shape,
                ChildOf(parent),
            ))
            .id();
        assert!(!current(&mut app));
        assert!(current(&mut app));
        app.world_mut().entity_mut(parent).remove::<RigidBody>();
        assert!(!current(&mut app));
        assert!(current(&mut app));
        app.world_mut()
            .entity_mut(part)
            .insert(Collider::sphere(2.));
        assert!(!current(&mut app));
        assert!(current(&mut app));

        let pending = app.world_mut().spawn(CollisionShapeData::default()).id();
        assert!(!current(&mut app));
        app.world_mut()
            .entity_mut(pending)
            .insert(RigidBody::Dynamic);
        assert!(!current(&mut app));
        assert!(current(&mut app));
        app.world_mut().despawn(pending);

        let terrain = app
            .world_mut()
            .spawn((
                GlobalTransform::IDENTITY,
                ResolvedCollider::new(ResolvedShape::Heightfield(default())),
            ))
            .id();
        let child = |app: &mut App| {
            app.world_mut()
                .spawn((
                    GlobalTransform::IDENTITY,
                    Collider::cuboid(1., 1., 1.),
                    ChildOf(terrain),
                ))
                .id()
        };
        let _unrelated = child(&mut app);
        assert!(snapshot(app.world_mut()).is_err());
        let original = child(&mut app);
        app.world_mut()
            .entity_mut(terrain)
            .insert(HeightfieldChild(original));
        assert!(!current(&mut app));
        assert!(current(&mut app));
        app.world_mut().despawn(original);
        let replacement = child(&mut app);
        app.world_mut()
            .entity_mut(terrain)
            .insert(HeightfieldChild(replacement));
        assert_ne!(original, replacement);
        assert!(!current(&mut app));
        assert!(current(&mut app));
        assert!(!app.world().resource::<Probe>().player_changed);
        let player_only = app
            .world_mut()
            .spawn((
                WorldCollider,
                WorldContents(0x10000),
                GlobalTransform::IDENTITY,
                Collider::sphere(1.),
            ))
            .id();
        assert!(current(&mut app));
        assert!(app.world().resource::<Probe>().player_changed);
        app.world_mut().despawn(player_only);
        assert!(current(&mut app));
        assert!(app.world().resource::<Probe>().player_changed);
    }

    #[test]
    fn placement_does_not_reach_through_walls_or_over_floor_gaps() {
        let mut ground = Ground::fixture("zone.start");
        ground.world.push(Solid::new(
            Collider::cuboid(0.1, 3., 2.),
            Vec3::Y,
            Quat::IDENTITY,
        ));
        let wall = Ray3d::new(
            Vec3::new(-2., 1., 0.),
            Dir3::new(Vec3::new(4., -1., 0.)).unwrap(),
        );
        assert!(ground.placement(wall).is_err());
        let floor = Ray3d::new(Vec3::new(-2., 1., 0.), Dir3::NEG_Y);
        assert!(ground.placement(floor).unwrap().y.abs() < 1e-5);
        ground.world.clear();
        for x in [-2., 2.] {
            ground.world.push(Solid::new(
                Collider::cuboid(2., 1., 2.),
                Vec3::new(x, -0.5, 0.),
                Quat::IDENTITY,
            ));
        }
        assert!(
            ground
                .check_walk(Vec3::NEG_X * 2., Vec3::X * 2., None)
                .is_err()
        );
    }

    #[test]
    fn a_shortcut_cannot_leave_and_reenter_the_same_zone() {
        let zone = ZoneId("zone.start".into());
        let mut ground = Ground::fixture(&zone.0);
        ground.zones.clear();
        for x in [-1., 1.] {
            ground.zones.push((
                zone.clone(),
                Solid::new(Collider::cuboid(1., 3., 3.), Vec3::X * x, Quat::IDENTITY),
            ));
        }
        assert!(ground.in_zone(&zone, Vec3::NEG_X));
        assert!(ground.in_zone(&zone, Vec3::X));
        assert!(ground.check_walk(Vec3::NEG_X, Vec3::X, None).is_ok());
        assert!(
            ground
                .check_walk(Vec3::NEG_X, Vec3::X, Some(&zone))
                .is_err()
        );
        // Moving an existing walk is just as capable of bypassing a zone
        // as adding an entirely new shortcut.
        let mut graph = super::super::tests::graph();
        graph.points[1].position = Vec3::X;
        let move_left = super::super::Edit::Move(Vec3::NEG_X);
        let error = graph
            .propose(&graph, &default(), &ground, 0, move_left)
            .unwrap_err();
        assert!(error.contains("leaves zone.start"), "{error}");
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
            assert_eq!(ground.check_walk(-high, high, None).is_ok(), walkable);
            assert_eq!(ground.check_walk(high, -high, None).is_ok(), walkable);
        }
    }
}
