use crate::{
    environment,
    life::{LifeState, Vitality},
    player::Player,
    weapons::HitRegion as R,
};
use avian3d::prelude::*;
use bevy::{math::Affine3A, prelude::*};
use std::sync::OnceLock;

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
    pub region: R,
    pub joint: Entity,
    pub bounds: [[f32; 3]; 2],
    pub sphere: [f32; 4],
}
struct JointBox {
    frame: Affine3A,
    lo: Vec3,
    hi: Vec3,
    center: Vec3,
    r2: f32,
}
pub struct HitVolume {
    pub id: String,
    pub region: R,
    pub start: Vec3,
    pub end: Vec3,
    geometry: OnceLock<Collider>,
    joint: Option<JointBox>,
}

#[derive(Default, Component)]
pub struct Hitboxes {
    pub disabled: Vec<R>,
    pub volumes: Vec<HitVolume>,
}

#[derive(Copy, Clone)]
pub struct RegionHit {
    pub region: R,
    pub distance: f32,
    pub point: Vec3,
}

#[derive(Copy, Clone)]
pub struct ActorHit {
    pub target: Entity,
    pub hit: RegionHit,
}

impl JointBox {
    fn intersect(&self, pose: &Transform, from: Vec3, dir: Vec3, len: f32) -> Option<f32> {
        let world = pose.compute_affine();
        let local = (world * self.frame).inverse();
        let p = local.transform_point3(from);
        let d = local.transform_vector3(dir) * len;
        let norm = d.length_squared();
        if norm == 0. {
            return None;
        }
        let t = ((self.center - p).dot(d) / norm).clamp(0., 1.);
        if (p + d * t).distance_squared(self.center) >= self.r2 {
            return None;
        }
        let contains = |q: Vec3| q.cmpge(self.lo).all() && q.cmple(self.hi).all();
        if contains(p) {
            if !contains(p + d) {
                return None;
            }
            let inv = world.inverse();
            return (inv
                .transform_point3(from)
                .xz()
                .dot(inv.transform_vector3(dir).xz())
                < 0.)
                .then_some(0.);
        }
        let mut first = 0f32;
        let mut last = 1f32;
        for i in 0..3 {
            let a = self.lo[i] - p[i];
            let b = self.hi[i] - p[i];
            if d[i] == 0. {
                if a > 0. || b < 0. {
                    return None;
                }
                continue;
            }
            let (near, far) = if d[i] > 0. { (a, b) } else { (b, a) };
            first = first.max(near / d[i]);
            last = last.min(far / d[i]);
            if first >= last {
                return None;
            }
        }
        Some(first * len)
    }
}

impl HitVolume {
    fn midpoint(&self) -> Vec3 {
        (self.start + self.end) * 0.5
    }
    fn collider(&self) -> &Collider {
        self.geometry.get_or_init(|| {
            let b = self.joint.as_ref().expect("unbound hit volume");
            let (s, q, _) = b.frame.to_scale_rotation_translation();
            let size = s.abs() * (b.hi - b.lo);
            let shape = Collider::cuboid(size.x, size.y, size.z);
            Collider::compound(vec![(self.start, q, shape)])
        })
    }
}

impl Hitboxes {
    fn capsule(&mut self, id: String, region: R, x: f32, z: f32, a: f32, b: f32, r: f32) {
        let [start, end] = [a, b].map(|y| Vec3::new(x, y, z));
        let geometry = OnceLock::from(Collider::capsule_endpoints(r, start, end));
        self.volumes.push(HitVolume {
            id,
            region,
            start,
            end,
            geometry,
            joint: None,
        })
    }
    pub fn humanoid(height: f32, radius: f32) -> Self {
        let mut set = Self::default();
        set.capsule(
            "body.0".into(),
            R::Head,
            0.,
            0.,
            height * 0.35,
            height * 0.4,
            radius * 0.6,
        );
        set.capsule(
            "body.1".into(),
            R::Torso,
            0.,
            0.,
            height * -0.12,
            height * 0.2,
            radius,
        );
        set.capsule(
            "body.2".into(),
            R::Leg,
            0.,
            0.,
            height * -0.4,
            height * -0.2,
            radius * 0.65,
        );
        set.capsule(
            "body.3".into(),
            R::Arm,
            radius,
            0.,
            height * 0.1,
            height * 0.25,
            radius * 0.5,
        );
        set
    }
    pub fn panzer() -> Self {
        let mut set = Self::humanoid(2.4, 0.5);
        set.volumes.pop();
        for (x, r) in [(0.6, R::LeftArm), (-0.6, R::RightArm)] {
            set.capsule(format!("panzer.{r:?}"), r, x, 0., 0.25, 0.6, 0.2)
        }
        set.capsule(
            "panzer.powerplant".into(),
            R::Powerplant,
            0.,
            0.4,
            0.4,
            0.65,
            0.15,
        );
        set
    }
    fn enabled(&self) -> impl Iterator<Item = &HitVolume> {
        self.volumes.iter().filter(|v| {
            let r = v.region;
            !self.disabled.iter().any(|&off| {
                off == r
                    || match off {
                        R::Head => r.head(),
                        R::Leg => r.leg(),
                        R::LeftArm => r.left_arm(),
                        R::RightArm => r.right_arm(),
                        _ => false,
                    }
            })
        })
    }
    pub fn nearest_region(&self, transform: &Transform, point: Vec3) -> R {
        let p = transform.compute_affine().inverse().transform_point3(point);
        self.enabled()
            .min_by(|a, b| {
                p.distance_squared(a.midpoint())
                    .total_cmp(&p.distance_squared(b.midpoint()))
            })
            .map_or(R::None, |v| v.region)
    }
    pub fn aim_points(&self, transform: &Transform, region: R) -> impl Iterator<Item = Vec3> + '_ {
        let matrix = transform.compute_affine();
        self.volumes.iter().filter_map(move |v| {
            (v.region == region).then(|| matrix.transform_point3(v.midpoint()))
        })
    }
    pub fn cast(
        &self,
        transform: &Transform,
        origin: Vec3,
        direction: Dir3,
        range: f32,
    ) -> Option<RegionHit> {
        Some(self.cast_part(transform, origin, direction, range)?.1)
    }
    pub(crate) fn cast_part(
        &self,
        transform: &Transform,
        origin: Vec3,
        direction: Dir3,
        range: f32,
    ) -> Option<(&str, RegionHit)> {
        let mut best: Option<(&str, RegionHit)> = None;
        for v in self.enabled() {
            let distance = match &v.joint {
                Some(b) => b.intersect(transform, origin, *direction, range),
                None => v
                    .collider()
                    .cast_ray(
                        transform.translation,
                        transform.rotation,
                        origin,
                        *direction,
                        range,
                        true,
                    )
                    .map(|x| x.0),
            };
            if let Some(distance) = distance
                && best.is_none_or(|(_, h)| distance.total_cmp(&h.distance).is_lt())
            {
                best = Some((
                    &v.id,
                    RegionHit {
                        distance,
                        region: v.region,
                        point: origin + *direction * distance,
                    },
                ))
            }
        }
        best
    }
    fn thickness(&self, t: &Transform, p: Vec3, d: Vec3, len: f32) -> f32 {
        let skeletal = self.volumes.iter().any(|v| v.joint.is_some());
        let mut spans = Vec::new();
        let mut lo = f32::INFINITY;
        let mut hi = 0f32;
        let q = p + d * len;
        for v in self.enabled() {
            let c = v.collider();
            let Some((a, _)) = c.cast_ray(t.translation, t.rotation, p, d, len, true) else {
                continue;
            };
            let b = if c.contains_point(t.translation, t.rotation, q) {
                len
            } else if let Some((back, _)) = c.cast_ray(t.translation, t.rotation, q, -d, len, true)
            {
                len - back
            } else {
                continue;
            };
            if b <= a {
                continue;
            }
            if skeletal {
                lo = lo.min(a);
                hi = hi.max(b)
            } else {
                spans.push((a, b))
            }
        }
        // Joint boxes count the entire span, capsules count only their union.
        if skeletal {
            return (hi - lo).max(0.);
        }
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut sum = 0.;
        lo = 0.;
        for (a, b) in spans {
            if a > hi {
                sum += hi - lo;
                lo = a
            }
            hi = hi.max(b);
        }
        sum + (hi - lo)
    }
}
pub type RayTargets<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Vitality,
        &'static Transform,
        &'static Hitboxes,
    ),
    Without<Player>,
>;
fn contacts<'a>(
    actors: &'a RayTargets,
    owner: Entity,
    p: Vec3,
    d: Dir3,
    len: f32,
) -> impl Iterator<Item = ActorHit> + 'a {
    actors.iter().filter_map(move |(target, h, t, b)| {
        if target == owner || h.state() != LifeState::ActorAlive {
            return None;
        }
        Some(ActorHit {
            target,
            hit: b.cast(t, p, d, len)?,
        })
    })
}
pub fn cast(
    targets: &RayTargets,
    world: &SpatialQuery,
    shooter: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
) -> Option<ActorHit> {
    let candidate = contacts(targets, shooter, origin, direction, range)
        .min_by(|x, y| x.hit.distance.total_cmp(&y.hit.distance))?;
    let mask = environment::solids([shooter]);
    let wall = world.cast_ray_predicate(origin, direction, range, true, &mask, &|id| {
        !targets.contains(id)
    });
    wall.is_none_or(|w| w.distance > candidate.hit.distance)
        .then_some(candidate)
}
pub fn melee(
    targets: &RayTargets,
    world: &SpatialQuery,
    shooter: Entity,
    eye: Vec3,
    rotation: Quat,
    range: f32,
    [width, height]: [f32; 2],
) -> Option<ActorHit> {
    let f = rotation * Vec3::NEG_Z;
    let start = eye - f * (10. * 0.0254);
    let center = eye + f * range;
    let right = rotation * Vec3::X;
    let up = rotation * Vec3::Y;
    for (u, v) in [
        (0., 0.),
        (0.5, 0.),
        (-0.5, 0.),
        (0., 0.5),
        (0., -0.5),
        (1., 1.),
        (-1., 1.),
        (1., -1.),
        (-1., -1.),
    ] {
        let line = center + right * (u * width) + up * (v * height) - start;
        if let Ok(dir) = Dir3::new(line)
            && let Some(mut result) = cast(targets, world, shooter, start, dir, line.length())
        {
            result.hit.distance = eye.distance(result.hit.point);
            return Some(result);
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
    pub target: Option<Entity>,
    pub region: R,
    pub exit: bool,
}
pub struct BulletTrace {
    pub hits: Vec<(ActorHit, f32)>,
    pub impacts: Vec<BulletImpact>,
    pub distance: f32,
}

impl BulletTrace {
    fn flesh(&mut self, id: Entity, h: RegionHit, normal: Vec3, exit: bool) {
        self.impacts.push(BulletImpact {
            point: h.point,
            normal,
            surface: 7,
            target: Some(id),
            region: h.region,
            exit,
        })
    }
}
pub fn penetrating(
    targets: &RayTargets,
    surfaces: &PenetrationSurfaces,
    world: &SpatialQuery,
    shooter: Entity,
    origin: Vec3,
    direction: Dir3,
    range: f32,
    depths: Option<&[f32; 32]>,
) -> BulletTrace {
    let mut sorted: Vec<_> = contacts(targets, shooter, origin, direction, range).collect();
    sorted.sort_by(|x, y| x.hit.distance.total_cmp(&y.hit.distance));
    let mut trace = BulletTrace {
        distance: range,
        impacts: vec![],
        hits: vec![],
    };
    let mut cursor = 0.;
    let mut passes = 0;
    let mut power = 1.;
    let d = *direction;
    let mask = environment::solids([shooter]);
    let at = |s: f32| origin + d * s;
    for i in 0..=sorted.len() {
        let next = sorted.get(i);
        let until = next.map_or(range, |a| a.hit.distance);
        while cursor < until {
            let Some(w) = world.cast_ray_predicate(
                at(cursor),
                direction,
                until - cursor,
                true,
                &mask,
                &|id| !targets.contains(id),
            ) else {
                break;
            };
            cursor += w.distance;
            trace.distance = cursor;
            let info = surfaces.get(w.entity).ok();
            let bits = info.map_or(0, |(_, _, f)| f.0);
            let surface = ((bits >> 20) & 63) as u8;
            let mut mark = |s, normal, exit| {
                if bits & 256 == 0 {
                    trace.impacts.push(BulletImpact {
                        surface,
                        point: at(s),
                        normal,
                        exit,
                        target: None,
                        region: R::None,
                    });
                }
            };
            mark(cursor, w.normal, false);
            let (Some(table), Some((shape, transform, _))) = (depths, info) else {
                return trace;
            };
            let allowance = if surface == 20 {
                100. * 0.0254
            } else {
                table.get(surface as usize).copied().unwrap_or_default()
            };
            let cosine = -w.normal.dot(d);
            if passes >= 5 || allowance <= 0. || cosine < 0.125 {
                return trace;
            }
            let inset = 0.135 * 0.0254 / cosine;
            let t = transform.compute_transform();
            let Some((travel, n)) = shape.cast_ray(
                t.translation,
                t.rotation,
                at(cursor + inset),
                d,
                range - cursor - inset,
                false,
            ) else {
                return trace;
            };
            let width = inset + travel;
            power -= width.max(0.0254) / allowance;
            if power <= 0. {
                return trace;
            }
            cursor += width;
            mark(cursor, n, true);
            cursor += 0.01 * 0.0254;
            passes += 1;
            trace.distance = range;
        }
        let Some(&actor) = next else { break };
        if until < cursor {
            continue;
        }
        trace.hits.push((actor, power));
        trace.flesh(actor.target, actor.hit, -d, false);
        if passes >= 5 || depths.is_none() {
            trace.distance = until;
            break;
        }
        let Ok((_, _, pose, boxes)) = targets.get(actor.target) else {
            break;
        };
        passes += 1;
        power -= boxes.thickness(pose, origin, d, range).max(0.0254) / (100. * 0.0254);
        if power <= 0. {
            trace.distance = until;
            break;
        }
        if let Some(h) = boxes.cast(pose, at(range), -direction, range) {
            trace.flesh(actor.target, h, d, true)
        }
    }
    trace
}

#[derive(Default, Resource)]
pub struct HitEvidence {
    pub pose_updates: u64,
    pub bound_volumes: u64,
    pub regions: std::collections::BTreeSet<String>,
    pub hits: Vec<serde_json::Value>,
}
pub struct HitRegionsPlugin;
impl Plugin for HitRegionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HitEvidence>().add_systems(
            PostUpdate,
            sync_joints.after(bevy::transform::TransformSystems::Propagate),
        );
    }
}

fn sync_joints(
    rigs: Query<&HitRig>,
    poses: Query<&GlobalTransform>,
    mut stats: ResMut<HitEvidence>,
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
) {
    let axes = Affine3A::from_scale_rotation_translation(
        Vec3::splat(1. / crate::assets::SOURCE_UNIT_METERS),
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        Vec3::ZERO,
    );
    for rig in &rigs {
        if rig.bindings.is_empty() {
            continue;
        }
        let Ok((root, mut set, heavy)) = actors.get_mut(rig.owner) else {
            continue;
        };
        let list = &mut set.volumes;
        if !rig.active {
            list.retain(|v| rig.bindings.iter().all(|b| b.id != v.id));
            continue;
        }
        let local = root.affine().inverse();
        let mut cursor = 0;
        for b in &rig.bindings {
            let [lo, hi] = b.bounds.map(Vec3::from_array);
            let Some((frame, start)) = poses.get(b.joint).ok().and_then(|t| {
                let m = local * t.affine() * axes;
                let p = m.transform_point3((lo + hi) * 0.5);
                (p.is_finite() && m.matrix3.determinant() != 0.).then_some((m, p))
            }) else {
                list.retain(|v| v.id != b.id);
                continue;
            };
            let [x, y, z, r2] = b.sphere;
            let joint = Some(JointBox {
                frame,
                lo,
                hi,
                center: Vec3::new(x, y, z),
                r2,
            });
            let index = if list.get(cursor).is_some_and(|v| v.id == b.id) {
                Some(cursor)
            } else {
                list.iter().position(|v| v.id == b.id)
            };
            match index {
                Some(i) => {
                    cursor = i + 1;
                    let v = &mut list[i];
                    v.geometry.take();
                    v.joint = joint;
                    v.end = start;
                    v.start = start;
                }
                None => {
                    if heavy && b.region == R::Head {
                        list.retain(|v| v.region == R::Powerplant || v.joint.is_some())
                    }
                    list.push(HitVolume {
                        region: b.region,
                        id: b.id.clone(),
                        start,
                        end: start,
                        joint,
                        geometry: OnceLock::new(),
                    });
                    stats.regions.insert(format!("{:?}", b.region));
                    stats.bound_volumes += 1;
                }
            }
            stats.pose_updates += 1;
        }
    }
}

#[cfg(test)]
use crate::weapons::HitRegion;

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
