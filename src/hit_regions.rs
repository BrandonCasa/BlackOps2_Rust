use crate::{
    life::{LifeState, Vitality},
    player::Player,
    weapons::HitRegion,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::{collections::BTreeSet, sync::OnceLock};

#[derive(Component)]
pub(crate) struct SkeletalReady;
#[derive(Component)]
pub(crate) struct HitRig {
    pub owner: Entity,
    pub bindings: Vec<HitBinding>,
    pub active: bool,
}
pub(crate) struct HitBinding {
    pub id: String,
    pub region: HitRegion,
    pub joint: Entity,
    pub bounds: [[f32; 3]; 2],
    pub sphere: [f32; 4],
}
struct NativeVolume {
    bone: bevy::math::Affine3A,
    bounds: [Vec3; 2],
    sphere: [f32; 4],
}
pub struct HitVolume {
    pub id: String,
    pub region: HitRegion,
    pub start: Vec3,
    pub end: Vec3,
    shape: OnceLock<Collider>,
    native: Option<NativeVolume>,
}
impl HitVolume {
    fn shape(&self) -> &Collider {
        self.shape.get_or_init(|| {
            let native = self.native.as_ref().expect("unbound hit volume");
            let (scale, rotation, _) = native.bone.to_scale_rotation_translation();
            let extent = (native.bounds[1] - native.bounds[0]) * scale.abs();
            Collider::compound(vec![(
                self.start,
                rotation,
                Collider::cuboid(extent.x, extent.y, extent.z),
            )])
        })
    }
}
#[derive(Component, Default)]
pub struct Hitboxes {
    pub disabled: Vec<HitRegion>,
    pub volumes: Vec<HitVolume>,
}
#[derive(Clone, Copy)]
pub struct RegionHit {
    pub region: HitRegion,
    pub distance: f32,
    pub point: Vec3,
}
#[derive(Clone, Copy)]
pub struct ActorHit {
    pub target: Entity,
    pub hit: RegionHit,
}
impl Hitboxes {
    pub fn humanoid(height: f32, radius: f32) -> Self {
        let volumes = [
            (HitRegion::Head, height * 0.35, height * 0.4, radius * 0.6),
            (HitRegion::Torso, -height * 0.12, height * 0.2, radius),
            (HitRegion::Leg, -height * 0.4, -height * 0.2, radius * 0.65),
            (HitRegion::Arm, height * 0.1, height * 0.25, radius * 0.5),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (region, a, b, radius))| {
            let x = if region == HitRegion::Arm {
                radius * 2.
            } else {
                0.
            };
            let start = Vec3::new(x, a, 0.);
            let end = Vec3::new(x, b, 0.);
            HitVolume {
                id: format!("body.{index}"),
                region,
                start,
                end,
                shape: Collider::capsule_endpoints(radius, start, end).into(),
                native: None,
            }
        })
        .collect();
        Self {
            volumes,
            disabled: Vec::new(),
        }
    }
    pub fn panzer() -> Self {
        let mut boxes = Self::humanoid(2.4, 0.5);
        boxes.volumes.retain(|v| v.region != HitRegion::Arm);
        for (region, x) in [(HitRegion::LeftArm, 0.6), (HitRegion::RightArm, -0.6)] {
            let start = Vec3::new(x, 0.25, 0.);
            let end = Vec3::new(x, 0.6, 0.);
            boxes.volumes.push(HitVolume {
                id: format!("panzer.{region:?}"),
                region,
                start,
                end,
                shape: Collider::capsule_endpoints(0.2, start, end).into(),
                native: None,
            });
        }
        let start = Vec3::new(0., 0.4, 0.4);
        let end = Vec3::new(0., 0.65, 0.4);
        boxes.volumes.push(HitVolume {
            id: "panzer.powerplant".into(),
            region: HitRegion::Powerplant,
            start,
            end,
            shape: Collider::capsule_endpoints(0.15, start, end).into(),
            native: None,
        });
        boxes
    }
    pub fn nearest_region(&self, transform: &Transform, point: Vec3) -> HitRegion {
        let local = transform.compute_affine().inverse().transform_point3(point);
        self.volumes
            .iter()
            .filter(|v| !self.disabled_region(v.region))
            .min_by(|a, b| {
                ((a.start + a.end) * 0.5)
                    .distance_squared(local)
                    .total_cmp(&((b.start + b.end) * 0.5).distance_squared(local))
            })
            .map_or(HitRegion::None, |v| v.region)
    }
    fn disabled_region(&self, region: HitRegion) -> bool {
        self.disabled.iter().any(|disabled| {
            *disabled == region
                || (*disabled == HitRegion::Head && region.head())
                || (*disabled == HitRegion::Leg && region.leg())
                || (*disabled == HitRegion::LeftArm && region.left_arm())
                || (*disabled == HitRegion::RightArm && region.right_arm())
        })
    }
    fn occupied_distance(
        &self,
        pose: &Transform,
        origin: Vec3,
        direction: Dir3,
        range: f32,
    ) -> f32 {
        let intervals = self
            .volumes
            .iter()
            .filter(|v| !self.disabled_region(v.region))
            .filter_map(|v| {
                let shape = v.shape();
                let (start, _) = shape.cast_ray(
                    pose.translation,
                    pose.rotation,
                    origin,
                    *direction,
                    range,
                    true,
                )?;
                let end = if shape.contains_point(
                    pose.translation,
                    pose.rotation,
                    origin + *direction * range,
                ) {
                    range
                } else {
                    let (reverse, _) = shape.cast_ray(
                        pose.translation,
                        pose.rotation,
                        origin + *direction * range,
                        -*direction,
                        range,
                        true,
                    )?;
                    range - reverse
                };
                (end > start).then_some((start, end))
            });
        if self.volumes.iter().any(|volume| volume.native.is_some()) {
            // Penetration spans gaps between bones.
            return intervals
                .fold(None, |span, (start, end)| {
                    Some(span.map_or((start, end), |(a, b): (f32, f32)| {
                        (a.min(start), b.max(end))
                    }))
                })
                .map_or(0., |(start, end)| end - start);
        }
        let mut intervals: Vec<_> = intervals.collect();
        intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut total = 0.;
        let mut previous: Option<(f32, f32)> = None;
        for (start, end) in intervals {
            if let Some((a, b)) = previous {
                if start <= b {
                    previous = Some((a, b.max(end)));
                } else {
                    total += b - a;
                    previous = Some((start, end));
                }
            } else {
                previous = Some((start, end));
            }
        }
        total + previous.map_or(0., |(a, b)| b - a)
    }
    pub fn cast(
        &self,
        transform: &Transform,
        origin: Vec3,
        direction: Dir3,
        range: f32,
    ) -> Option<RegionHit> {
        self.cast_part(transform, origin, direction, range)
            .map(|(_, hit)| hit)
    }
    pub(crate) fn cast_part(
        &self,
        transform: &Transform,
        origin: Vec3,
        direction: Dir3,
        range: f32,
    ) -> Option<(&str, RegionHit)> {
        self.volumes
            .iter()
            .filter(|volume| !self.disabled_region(volume.region))
            .filter_map(|volume| {
                let distance = if let Some(native) = &volume.native {
                    native.cast(transform, origin, direction.as_vec3(), range)
                } else {
                    volume
                        .shape()
                        .cast_ray(
                            transform.translation,
                            transform.rotation,
                            origin,
                            direction.as_vec3(),
                            range,
                            true,
                        )
                        .map(|(distance, _)| distance)
                }?;
                Some((
                    volume.id.as_str(),
                    RegionHit {
                        region: volume.region,
                        distance,
                        point: origin + direction.as_vec3() * distance,
                    },
                ))
            })
            .min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))
    }
    pub fn aim_points(
        &self,
        transform: &Transform,
        region: HitRegion,
    ) -> impl Iterator<Item = Vec3> + '_ {
        let affine = transform.compute_affine();
        self.volumes
            .iter()
            .filter(move |v| v.region == region)
            .map(move |v| affine.transform_point3((v.start + v.end) * 0.5))
    }
}
impl NativeVolume {
    fn cast(&self, actor: &Transform, origin: Vec3, direction: Vec3, range: f32) -> Option<f32> {
        let inverse = (actor.compute_affine() * self.bone).inverse();
        let start = inverse.transform_point3(origin);
        let delta = inverse.transform_vector3(direction) * range;
        let center = Vec3::new(self.sphere[0], self.sphere[1], self.sphere[2]);
        let squared = delta.length_squared();
        if squared == 0. {
            return None;
        }
        let closest = start + delta * ((center - start).dot(delta) / squared).clamp(0., 1.);
        if closest.distance_squared(center) >= self.sphere[3] {
            return None;
        }
        let end = start + delta;
        let inside = |point: Vec3| {
            (0..3).all(|axis| {
                point[axis] >= self.bounds[0][axis] && point[axis] <= self.bounds[1][axis]
            })
        };
        if inside(start) {
            let inverse = actor.compute_affine().inverse();
            let local_origin = inverse.transform_point3(origin);
            let local_direction = inverse.transform_vector3(direction);
            return (inside(end)
                && local_origin.x * local_direction.x + local_origin.z * local_direction.z < 0.)
                .then_some(0.);
        }
        let mut enter: f32 = 0.;
        let mut exit: f32 = 1.;
        for axis in 0..3 {
            if delta[axis] == 0. {
                if start[axis] < self.bounds[0][axis] || start[axis] > self.bounds[1][axis] {
                    return None;
                }
            } else {
                let a = (self.bounds[0][axis] - start[axis]) / delta[axis];
                let b = (self.bounds[1][axis] - start[axis]) / delta[axis];
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
                if exit <= enter {
                    return None;
                }
            }
        }
        (enter < 1.).then_some(enter * range)
    }
}
pub trait RayFilter: bevy::ecs::query::QueryFilter {
    const ALIVE: LifeState;
}

impl RayFilter for Without<Player> {
    const ALIVE: LifeState = LifeState::ActorAlive;
}

impl RayFilter for With<Player> {
    const ALIVE: LifeState = LifeState::Standing;
}

pub type RayTargets<'w, 's, F = Without<Player>> = Query<
    'w,
    's,
    (
        Entity,
        &'static Vitality,
        &'static Transform,
        &'static Hitboxes,
    ),
    F,
>;
pub fn cast<F: RayFilter>(
    targets: &RayTargets<F>,
    world: &SpatialQuery,
    shooter: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
) -> Option<ActorHit> {
    let hit = targets
        .iter()
        .filter(|(target, health, _, _)| *target != shooter && health.state() == F::ALIVE)
        .filter_map(|(target, _, transform, hitboxes)| {
            hitboxes
                .cast(transform, origin, direction, range)
                .map(|hit| ActorHit { target, hit })
        })
        .min_by(|a, b| a.hit.distance.total_cmp(&b.hit.distance))?;
    let blocker = world.cast_ray_predicate(
        origin,
        direction,
        range,
        true,
        &crate::environment::solids([shooter]),
        &|entity| !targets.contains(entity),
    );
    if blocker.is_some_and(|b| b.distance <= hit.hit.distance) {
        None
    } else {
        Some(hit)
    }
}

#[test]
fn zombie_traces_skip_players_and_terminal_actors() {
    use crate::life::ResolvedDamage;
    use bevy::ecs::system::RunSystemOnce;

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::new(PostUpdate),
    ));
    app.finish();
    let [player, dead, live] = [1., 2., 3.].map(|distance| {
        app.world_mut()
            .spawn((
                Vitality::ordinary_actor(100, 100).unwrap(),
                Hitboxes::humanoid(1.8, 0.35),
                Transform::from_translation(Vec3::NEG_Z * distance),
            ))
            .id()
    });
    app.world_mut().entity_mut(player).insert(Player {
        yaw: 0.,
        pitch: 0.,
        velocity: Vec3::ZERO,
        height: 1.8,
        grounded: true,
        crouched: false,
        prone: false,
        eye_height: 1.62,
    });
    app.world_mut()
        .get_mut::<Vitality>(dead)
        .unwrap()
        .apply(ResolvedDamage::new(100).unwrap())
        .unwrap();
    app.update();
    app.world_mut()
        .run_system_once(
            move |targets: RayTargets, surfaces: PenetrationSurfaces, query: SpatialQuery| {
                assert!(!targets.contains(player));
                assert!(targets.contains(dead));
                let shooter = Entity::PLACEHOLDER;
                let origin = Vec3::ZERO;
                let hit = cast(&targets, &query, shooter, origin, Dir3::NEG_Z, 5.).unwrap();
                assert_eq!(hit.target, live);
                let trace = penetrating(
                    &targets,
                    &surfaces,
                    &query,
                    shooter,
                    origin,
                    Dir3::NEG_Z,
                    5.,
                    None,
                );
                assert_eq!(trace.hits.len(), 1);
                assert_eq!(trace.hits[0].0.target, live);
                let hit = melee(
                    &targets,
                    &query,
                    shooter,
                    origin,
                    Quat::IDENTITY,
                    5.,
                    [0.2; 2],
                )
                .unwrap();
                assert_eq!(hit.target, live);
            },
        )
        .unwrap();
}

#[test]
fn drone_shots_can_leave_the_shooters_own_hitboxes() {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::new(PostUpdate),
    ));
    app.finish();
    let [shooter, target] = [Vec3::ZERO, Vec3::NEG_Z * 5.].map(|position| {
        app.world_mut()
            .spawn((
                Vitality::ordinary_actor(200, 200).unwrap(),
                Hitboxes::humanoid(0.8, 0.4),
                Collider::sphere(0.4),
                Transform::from_translation(position),
            ))
            .id()
    });
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(
            move |actors: RayTargets, surfaces: PenetrationSurfaces, query: SpatialQuery| {
                let hit = cast(&actors, &query, shooter, Vec3::ZERO, Dir3::NEG_Z, 9.7536).unwrap();
                assert_eq!(hit.target, target);
                let trace = penetrating(
                    &actors,
                    &surfaces,
                    &query,
                    shooter,
                    Vec3::ZERO,
                    Dir3::NEG_Z,
                    9.7536,
                    None,
                );
                assert_eq!(trace.hits[0].0.target, target);
            },
        )
        .unwrap();
}

pub fn melee<F: RayFilter>(
    targets: &RayTargets<F>,
    world: &SpatialQuery,
    shooter: Entity,
    eye: Vec3,
    rotation: Quat,
    range: f32,
    [width, height]: [f32; 2],
) -> Option<ActorHit> {
    let forward = rotation * Vec3::NEG_Z;
    let right = rotation * Vec3::X;
    let up = rotation * Vec3::Y;
    let origin = eye - forward * (10. * 0.0254);
    for [x, y] in [
        [0., 0.],
        [0.5, 0.],
        [-0.5, 0.],
        [0., 0.5],
        [0., -0.5],
        [1., 1.],
        [-1., 1.],
        [1., -1.],
        [-1., -1.],
    ] {
        let delta = eye + forward * range + right * (x * width) + up * (y * height) - origin;
        let Ok(direction) = Dir3::new(delta) else {
            continue;
        };
        if let Some(mut hit) = cast(targets, world, shooter, origin, direction, delta.length()) {
            hit.hit.distance = hit.hit.point.distance(eye);
            return Some(hit);
        }
    }
    None
}
pub type PenetrationSurfaces<'w, 's> = Query<
    'w,
    's,
    (
        &'static Collider,
        &'static GlobalTransform,
        &'static crate::movement::physics::SurfaceFlags,
    ),
>;
pub struct BulletImpact {
    pub point: Vec3,
    pub normal: Vec3,
    pub surface: u8,
    pub target: Entity,
    pub region: HitRegion,
    pub exit: bool,
}
pub struct BulletTrace {
    pub hits: Vec<(ActorHit, f32)>,
    pub impacts: Vec<BulletImpact>,
    pub distance: f32,
}
pub fn penetrating<F: RayFilter>(
    targets: &RayTargets<F>,
    surfaces: &PenetrationSurfaces,
    world: &SpatialQuery,
    shooter: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
    depths: Option<&[f32; 32]>,
) -> BulletTrace {
    let mut actors: Vec<_> = targets
        .iter()
        .filter(|(target, health, _, _)| *target != shooter && health.state() == F::ALIVE)
        .filter_map(|(target, _, pose, boxes)| {
            boxes
                .cast(pose, origin, direction, range)
                .map(|hit| ActorHit { target, hit })
        })
        .collect();
    actors.sort_by(|a, b| a.hit.distance.total_cmp(&b.hit.distance));
    let mut result = BulletTrace {
        hits: Vec::new(),
        impacts: Vec::new(),
        distance: range,
    };
    let mut distance = 0.;
    let mut penetrations = 0;
    let mut energy = 1.;
    for actor in actors.into_iter().map(Some).chain(std::iter::once(None)) {
        let limit = actor.map_or(range, |actor| actor.hit.distance);
        while distance < limit {
            let Some(blocker) = world.cast_ray_predicate(
                origin + *direction * distance,
                direction,
                limit - distance,
                true,
                &crate::environment::solids([shooter]),
                &|entity| !targets.contains(entity),
            ) else {
                break;
            };
            let entry = distance + blocker.distance;
            let surface = surfaces
                .get(blocker.entity)
                .map_or(0, |(_, _, flags)| ((flags.0 >> 20) & 0x3f) as u8);
            result.distance = entry;
            let no_impact = surfaces
                .get(blocker.entity)
                .is_ok_and(|(_, _, flags)| flags.0 & 0x100 != 0);
            if !no_impact {
                result.impacts.push(BulletImpact {
                    point: origin + *direction * entry,
                    normal: blocker.normal,
                    surface,
                    target: blocker.entity,
                    region: HitRegion::None,
                    exit: false,
                });
            }
            let Some(depths) = depths else {
                return result;
            };
            if penetrations >= 5 {
                return result;
            }
            let Ok((shape, pose, flags)) = surfaces.get(blocker.entity) else {
                return result;
            };
            let surface = ((flags.0 >> 20) & 0x3f) as usize;
            let depth = if surface == 20 {
                100. * 0.0254
            } else {
                depths.get(surface).copied().unwrap_or(0.)
            };
            if depth <= 0. {
                return result;
            }
            let incidence = -blocker.normal.dot(*direction);
            if incidence < 0.125 {
                return result;
            }
            let step = 0.135 * 0.0254 / incidence;
            let pose = pose.compute_transform();
            let Some((exit, normal)) = shape.cast_ray(
                pose.translation,
                pose.rotation,
                origin + *direction * (entry + step),
                *direction,
                range - entry - step,
                false,
            ) else {
                return result;
            };
            let thickness = exit + step;
            energy -= thickness.max(0.0254) / depth;
            if energy <= 0. {
                return result;
            }
            if !no_impact {
                result.impacts.push(BulletImpact {
                    point: origin + *direction * (entry + thickness),
                    normal,
                    surface: surface as u8,
                    target: blocker.entity,
                    region: HitRegion::None,
                    exit: true,
                });
            }
            result.distance = range;
            penetrations += 1;
            distance = entry + thickness + 0.01 * 0.0254;
        }
        let Some(actor) = actor else { break };
        if actor.hit.distance < distance {
            continue;
        }
        result.hits.push((actor, energy));
        result.impacts.push(BulletImpact {
            point: actor.hit.point,
            normal: -*direction,
            surface: 7,
            target: actor.target,
            region: actor.hit.region,
            exit: false,
        });
        if depths.is_none() || penetrations >= 5 {
            result.distance = actor.hit.distance;
            break;
        }
        let Ok((_, _, pose, boxes)) = targets.get(actor.target) else {
            break;
        };
        energy -= boxes
            .occupied_distance(pose, origin, direction, range)
            .max(0.0254)
            / (100. * 0.0254);
        penetrations += 1;
        if energy <= 0. {
            result.distance = actor.hit.distance;
            break;
        }
        if let Some(exit) = boxes.cast(pose, origin + *direction * range, -direction, range) {
            result.impacts.push(BulletImpact {
                point: exit.point,
                normal: *direction,
                surface: 7,
                target: actor.target,
                region: exit.region,
                exit: true,
            });
        }
    }
    result
}
#[derive(Resource, Default)]
pub struct HitEvidence {
    pub pose_updates: u64,
    pub bound_volumes: u64,
    pub regions: BTreeSet<String>,
    pub hits: Vec<serde_json::Value>,
}
pub struct HitRegionsPlugin;
impl Plugin for HitRegionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HitEvidence>().add_systems(
            PostUpdate,
            capture.after(bevy::transform::TransformSystems::Propagate),
        );
    }
}
fn capture(
    rigs: Query<&HitRig>,
    joints: Query<&GlobalTransform>,
    mut actors: Query<
        (&GlobalTransform, &mut Hitboxes, Has<crate::panzer::Panzer>),
        (
            With<SkeletalReady>,
            Or<(
                Without<crate::enemies::ragdoll::PhysicalRagdoll>,
                With<crate::cheats::physics::LivingRagdoll>,
            )>,
        ),
    >,
    mut evidence: ResMut<HitEvidence>,
) {
    for rig in &rigs {
        if rig.bindings.is_empty() {
            continue;
        }
        let Ok((owner, mut hitboxes, panzer)) = actors.get_mut(rig.owner) else {
            continue;
        };
        if !rig.active {
            hitboxes
                .volumes
                .retain(|volume| !rig.bindings.iter().any(|binding| binding.id == volume.id));
            continue;
        }
        let inverse = owner.affine().inverse();
        // Each rig normally appends its volumes in binding order. Check the ID
        // before using that order, since joints can appear late or be removed.
        let mut next = 0;
        for binding in &rig.bindings {
            let Ok(joint) = joints.get(binding.joint) else {
                hitboxes.volumes.retain(|volume| volume.id != binding.id);
                continue;
            };
            // Bounds use Y-up metres. OAT joint offsets use native inches.
            let bone = inverse
                * joint.affine()
                * bevy::math::Affine3A::from_scale_rotation_translation(
                    Vec3::splat(1. / crate::assets::SOURCE_UNIT_METERS),
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    Vec3::ZERO,
                );
            let bounds = binding.bounds.map(Vec3::from_array);
            let center = (bounds[0] + bounds[1]) * 0.5;
            let start = bone.transform_point3(center);
            // Native ray tests invert the joint transform. A collapsed joint
            // must also lose the volume captured before it was hidden.
            if !start.is_finite() || bone.matrix3.determinant() == 0. {
                hitboxes.volumes.retain(|volume| volume.id != binding.id);
                continue;
            }
            let native = Some(NativeVolume {
                bone,
                bounds,
                sphere: binding.sphere,
            });
            let volumes = &mut hitboxes.volumes;
            let index = if volumes.get(next).is_some_and(|v| v.id == binding.id) {
                Some(next)
            } else {
                volumes.iter().position(|v| v.id == binding.id)
            };
            if let Some(index) = index {
                next = index + 1;
                let volume = &mut volumes[index];
                volume.start = start;
                volume.end = start;
                volume.shape.take();
                volume.native = native;
            } else {
                if panzer && binding.region == HitRegion::Head {
                    volumes.retain(|v| v.native.is_some() || v.region == HitRegion::Powerplant);
                }
                volumes.push(HitVolume {
                    id: binding.id.clone(),
                    region: binding.region,
                    start,
                    end: start,
                    shape: OnceLock::new(),
                    native,
                });
                evidence.bound_volumes += 1;
                evidence.regions.insert(format!("{:?}", binding.region));
            }
            evidence.pose_updates += 1;
        }
    }
}

#[test]
fn capture_tracks_late_joints_without_reordering_or_duplicating_volumes() {
    let mut app = App::new();
    app.add_plugins(HitRegionsPlugin);
    let owner = app
        .world_mut()
        .spawn((
            GlobalTransform::IDENTITY,
            SkeletalReady,
            Hitboxes::default(),
        ))
        .id();
    let first = app.world_mut().spawn_empty().id();
    let second = app
        .world_mut()
        .spawn(GlobalTransform::from_translation(Vec3::Y))
        .id();
    let binding = |id: &str, joint| HitBinding {
        id: id.into(),
        region: HitRegion::Torso,
        joint,
        bounds: [[-0.1; 3], [0.1; 3]],
        sphere: [0., 0., 0., 0.03],
    };
    let rig = app
        .world_mut()
        .spawn(HitRig {
            owner,
            bindings: vec![binding("first", first), binding("second", second)],
            active: true,
        })
        .id();
    app.update();
    app.world_mut()
        .entity_mut(first)
        .insert(GlobalTransform::from_translation(Vec3::X));
    app.update();
    app.world_mut()
        .entity_mut(second)
        .insert(GlobalTransform::from_translation(Vec3::Z));
    app.update();
    let volumes = &app.world().get::<Hitboxes>(owner).unwrap().volumes;
    assert_eq!(volumes.len(), 2);
    assert_eq!(
        (volumes[0].id.as_str(), volumes[0].start),
        ("second", Vec3::Z)
    );
    assert_eq!(
        (volumes[1].id.as_str(), volumes[1].start),
        ("first", Vec3::X)
    );
    assert_eq!(app.world().resource::<HitEvidence>().pose_updates, 5);
    app.world_mut().get_mut::<HitRig>(rig).unwrap().active = false;
    app.update();
    assert!(
        app.world()
            .get::<Hitboxes>(owner)
            .unwrap()
            .volumes
            .is_empty()
    );
    app.world_mut().get_mut::<HitRig>(rig).unwrap().active = true;
    app.update();
    app.update();
    let volumes = &app.world().get::<Hitboxes>(owner).unwrap().volumes;
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes[0].start, Vec3::X);
    assert_eq!(volumes[1].start, Vec3::Z);
}

#[test]
fn a_removed_or_collapsed_joint_cannot_leave_a_stale_hitbox() {
    let mut app = App::new();
    app.add_plugins(HitRegionsPlugin);
    let owner = app
        .world_mut()
        .spawn((
            GlobalTransform::IDENTITY,
            SkeletalReady,
            Hitboxes::default(),
        ))
        .id();
    let joint = app.world_mut().spawn(GlobalTransform::IDENTITY).id();
    app.world_mut().spawn(HitRig {
        owner,
        active: true,
        bindings: vec![HitBinding {
            id: "arm".into(),
            region: HitRegion::RightArm,
            joint,
            bounds: [[-0.1; 3], [0.1; 3]],
            sphere: [0., 0., 0., 0.03],
        }],
    });
    for (pose, expected) in [
        (Some(GlobalTransform::IDENTITY), 1),
        (None, 0),
        (Some(GlobalTransform::IDENTITY), 1),
        (Some(GlobalTransform::from_scale(Vec3::ZERO)), 0),
        (Some(GlobalTransform::IDENTITY), 1),
    ] {
        if let Some(pose) = pose {
            app.world_mut().entity_mut(joint).insert(pose);
        } else {
            app.world_mut()
                .entity_mut(joint)
                .remove::<GlobalTransform>();
        }
        app.update();
        assert_eq!(
            app.world().get::<Hitboxes>(owner).unwrap().volumes.len(),
            expected
        );
    }
}
