//! Share the loaded Avian world between zombie paths and Player Start.
//! Match each motor's collision mask and treat purchase doors as closed.
use super::{Ground, Solid};
use crate::{
    assets::{GameDefinition, MapRoot, WorldCollider, WorldContents, world_collision_layers},
    environment::{actor_solids, player_solids},
    renzora::HeightfieldChild,
};
use avian3d::prelude::{Collider, LayerMask, RigidBody};
use bevy::{ecs::system::SystemParam, prelude::*};
use renzora_physics_api::physics::{
    CollisionShapeData, ResolvedCollider, ResolvedShape, RuntimePhysics2d,
};

type BakedPart<'a> = (
    Entity,
    Ref<'a, GlobalTransform>,
    Ref<'a, WorldContents>,
    Ref<'a, Collider>,
);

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
            Option<Ref<'static, GlobalTransform>>,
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
    fn is_static(&self, entity: Entity, sensor: bool, memberships: u32, mask: LayerMask) -> bool {
        !sensor
            && mask & memberships != 0
            && std::iter::once(entity)
                .chain(self.parents.iter_ancestors(entity))
                .find_map(|e| self.bodies.get(e).ok())
                .is_none_or(|body| *body == RigidBody::Static)
    }

    fn unresolved(&self, mask: LayerMask) -> bool {
        self.pending
            .iter()
            .any(|(e, shape)| self.is_static(e, shape.is_sensor, shape.layers().memberships, mask))
    }

    // The heightfield's origin and physical shape live on its generated
    // Avian child. Validate and watch the very same part for changes.
    fn parts(&self, mask: LayerMask) -> impl Iterator<Item = Result<Part<'_>, &'static str>> {
        self.shapes
            .iter()
            .filter_map(move |(entity, shape, pose, collider, field)| {
                if !self.is_static(entity, shape.sensor, shape.layers.memberships, mask) {
                    return None;
                }
                let (entity, pose, collider) = if let Some(collider) = collider {
                    let Some(pose) = pose else {
                        return Some(Err("A static map collider has no world transform"));
                    };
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

    fn append_to(&self, ground: &mut Ground, mask: LayerMask) -> Result<(), String> {
        if self.unresolved(mask) {
            return Err("A map collider is unresolved. Check its mesh and try again.".into());
        }
        for part in self.parts(mask) {
            let part = part?;
            // Affine decomposition requires a nonsingular transform.
            let pose = part.pose.affine();
            if !pose.is_finite() || pose.matrix3.determinant() == 0. {
                return Err("A static collider has an invalid transform".into());
            }
            let (scale, rotation, position) = part.pose.to_scale_rotation_translation();
            if !scale.is_finite() || scale.abs().min_element() < 1e-6 || !rotation.is_normalized() {
                return Err(
                    "Check the scale and rotation of the static collider and its parents".into(),
                );
            }
            // Sync the snapshot if the editor hasn't stepped Avian yet.
            let mut shape = (*part.collider).clone();
            shape.set_scale(scale, 10);
            if shape.scale() != scale {
                return Err("The static collider cannot be scaled to its world transform".into());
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
    baked: Query<'w, 's, BakedPart<'static>, With<WorldCollider>>,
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
        self.changed(player_solids([]).mask, &mut watch.0)
    }

    pub fn validate_player_start(&self, game: &GameDefinition, feet: Vec3) -> Result<Vec3, String> {
        self.build(
            game,
            player_solids([]).mask,
            game.tuning.radius,
            game.tuning.standing_height,
        )?
        .player_start(feet)
    }

    pub(crate) fn zombie_ground(&self, game: &GameDefinition) -> Result<Ground, String> {
        let actor = game
            .content
            .enemies
            .iter()
            .find(|e| e.id.0 == "enemy.zombie")
            .and_then(|enemy| enemy.physics)
            .ok_or("Missing zombie dimensions in enemies.json")?;
        let mut result = self.build(game, actor_solids([]).mask, actor.radius, actor.height)?;
        for zone in &game.access.volumes {
            result
                .zones
                .push((zone.zone.clone(), Solid::hull(&zone.volume)?));
        }
        Ok(result)
    }

    fn build(
        &self,
        game: &GameDefinition,
        mask: LayerMask,
        radius: f32,
        height: f32,
    ) -> Result<Ground, String> {
        let mut result = Ground::empty(&game.tuning, radius, height);
        result
            .world
            .extend(self.baked_parts(mask).map(|(_, pose, _, shape)| {
                Solid::new((*shape).clone(), pose.translation(), pose.rotation())
            }));
        if result.world.is_empty() {
            return Err("Wait for the map collision to load".into());
        }
        self.authored.append_to(&mut result, mask)?;
        for door in &game.access.doors {
            for volume in &door.blocks {
                result.doors.push(Solid::hull(volume)?);
            }
        }
        Ok(result)
    }

    fn baked_parts(&self, mask: LayerMask) -> impl Iterator<Item = BakedPart<'_>> {
        self.baked.iter().filter(move |(_, _, contents, _)| {
            mask & world_collision_layers(contents.0).memberships != 0
        })
    }

    fn changed(&self, mask: LayerMask, watch: &mut CollisionWatch) -> bool {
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
        for (entity, pose, contents, shape) in self.baked_parts(mask) {
            visit(
                entity,
                pose.is_changed() || contents.is_changed() || shape.is_changed(),
            );
        }
        let mut pending = self.authored.unresolved(mask);
        for part in self.authored.parts(mask) {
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

pub(crate) fn install(app: &mut App) {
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
    if !scene.changed(actor_solids([]).mask, &mut preview.0)
        && !game.is_changed()
        && cached.is_some()
    {
        return;
    }
    commands
        .entity(root)
        .try_insert(Collision(scene.zombie_ground(&game)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn snapshot(world: &mut World) -> Result<Ground, String> {
        snapshot_for(world, actor_solids([]).mask)
    }

    fn snapshot_for(world: &mut World, mask: LayerMask) -> Result<Ground, String> {
        world
            .run_system_once(move |authored: AuthoredSurfaces| {
                let mut ground = Ground::fixture("zone.start");
                authored.append_to(&mut ground, mask)?;
                Ok(ground)
            })
            .unwrap()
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
        assert!(blocked(&mut world, player_solids([]).mask));
        assert!(!blocked(&mut world, actor_solids([]).mask));
        world
            .get_mut::<ResolvedCollider>(wall)
            .unwrap()
            .layers
            .memberships = crate::environment::MONSTER_CLIP_LAYER;
        assert!(!blocked(&mut world, player_solids([]).mask));
        assert!(blocked(&mut world, actor_solids([]).mask));
    }

    #[test]
    fn a_static_collider_needs_a_valid_transform_before_paths_can_be_checked() {
        let mut world = World::new();
        let wall = world
            .spawn((
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. }),
                Collider::sphere(1.),
            ))
            .id();
        assert!(snapshot(&mut world).is_err());
        for scale in [Vec3::ZERO, Vec3::splat(f32::NAN)] {
            world
                .entity_mut(wall)
                .insert(GlobalTransform::from(Transform::from_scale(scale)));
            assert!(snapshot(&mut world).is_err());
        }
        world.entity_mut(wall).insert(GlobalTransform::IDENTITY);
        assert_eq!(snapshot(&mut world).unwrap().world.len(), 2);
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
                probe.current = !scene.changed(actor_solids([]).mask, &mut watch);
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
}
