//! Walking and player-start checks against an immutable collision snapshot.
mod scene;

use super::Point;
use crate::{
    environment::VolumeDefinition,
    origins::{Tuning, ZoneId},
};
use avian3d::{
    collision::collider::{ColliderAabb, SimpleCollider, contact_query},
    prelude::Collider,
};
use bevy::prelude::*;

pub(super) use scene::install;
pub use scene::{Collision, MapCollision, PlayerStartWatch, PreparePathCollision};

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
