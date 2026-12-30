//! View-facing tracer segments. Hit registration stays on the simulation ray.
use super::{CombatCamera, Palette};
use crate::{
    assets::SOURCE_UNIT_METERS as INCH,
    multiplayer::arsenal,
    native_fx::shooting::{TracerDefinition, origins_tracers},
};
use bevy::prelude::*;
use bevy_pbr::MeshMaterial3d;
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
    time::Duration,
};

// MP's equipment manifest currently has no individual tracer references. Use
// the shared weapon-family timings, including their per-shooter cadence.
pub(super) fn profile(id: &str) -> &'static TracerDefinition {
    static TABLE: OnceLock<BTreeMap<String, TracerDefinition>> = OnceLock::new();
    let key = id.trim_start_matches("weapon.").trim_start_matches("sf_");
    let family = match key {
        "minigun_mp" => "lmg",
        "ballista_mp" => "ballista_tracer",
        _ if key.ends_with("_dw_mp") => "pistol",
        _ => match arsenal::catalog().weapon(key).map(|w| w.category.as_str()) {
            Some("Assault Rifles") => "assaultrifle",
            Some("Pistols") => "pistol",
            Some("Submachine Guns") => "smg",
            Some("Light Machine Guns") => "lmg",
            Some("Shotguns") => "shotgun",
            Some("Sniper Rifles") => "dsr50_tracer",
            _ => "defaulttracer",
        },
    };
    &TABLE.get_or_init(origins_tracers)[family]
}

#[derive(Default)]
pub(super) struct Cadence(HashMap<Entity, u8>);

impl Cadence {
    pub(super) fn next(&mut self, owner: Entity, profile: &TracerDefinition) -> bool {
        let remaining = self.0.entry(owner).or_default();
        if *remaining == 0 || *remaining > profile.draw_interval {
            *remaining = profile.draw_interval;
        }
        *remaining = remaining.saturating_sub(1);
        *remaining == 0
    }
}

pub(super) fn forward(reference: Vec3, start: Vec3, end: Vec3) -> bool {
    let delta = end - start;
    delta.is_finite()
        && delta.length_squared() > (5. * INCH).powi(2)
        && delta.dot(end - reference) > 0.
}

#[derive(Component)]
pub(super) struct Streak {
    start: Vec3,
    end: Vec3,
    born: Duration,
    profile: &'static TracerDefinition,
}

impl Streak {
    fn pose(&self, eye: Vec3, now: Duration) -> Option<Transform> {
        let elapsed = now.saturating_sub(self.born).as_secs_f32();
        let delta = self.end - self.start;
        let dir = delta.try_normalize()?;
        let p = self.profile;
        let smoke = p.kind == "Smoke";
        let (travelled, rise, width) = if smoke {
            if elapsed >= p.fade_time {
                return None;
            }
            let fade = elapsed / p.fade_time;
            (
                0.1 * INCH * elapsed,
                2. * INCH * elapsed,
                (1. + (p.fade_scale - 1.) * fade) * (1. - fade),
            )
        } else {
            // The soft particle mask is much broader than the bright core of
            // a tracer texture. Keep the luminous portion thin near the eye.
            (p.speed * INCH * elapsed, 0., 0.2)
        };
        let length = (delta.length() - travelled).min(p.beam_length * INCH);
        if length <= f32::EPSILON {
            return None;
        }
        let tail = self.start + dir * travelled + Vec3::Y * rise;
        let right = dir
            .cross(eye - tail)
            .try_normalize()
            .unwrap_or_else(|| dir.any_orthonormal_vector());
        Some(Transform {
            translation: tail + dir * (0.5 * length),
            rotation: Quat::from_mat3(&Mat3::from_cols(right, dir, right.cross(dir))),
            scale: Vec3::new(p.beam_width.min(4.) * INCH * width, length, 1.),
        })
    }
}

pub(super) fn spawn(
    commands: &mut Commands,
    palette: &Palette,
    eye: Vec3,
    born: Duration,
    start: Vec3,
    end: Vec3,
    profile: &'static TracerDefinition,
) {
    let streak = Streak {
        start,
        end,
        born,
        profile,
    };
    if let Some(transform) = streak.pose(eye, born) {
        let material = if profile.kind == "Smoke" {
            &palette.vapor
        } else {
            &palette.tracer
        };
        commands.spawn((
            Mesh3d(palette.card.clone()),
            MeshMaterial3d(material.clone()),
            transform,
            streak,
        ));
    }
}

pub(super) fn advance(
    mut commands: Commands,
    clock: Res<Time>,
    camera: Query<&Transform, With<CombatCamera>>,
    mut active: Query<(Entity, &Streak, &mut Transform), Without<CombatCamera>>,
) {
    let Ok(view) = camera.single() else { return };
    for (entity, streak, mut pose) in &mut active {
        if let Some(next) = streak.pose(view.translation, clock.elapsed()) {
            *pose = next;
        } else {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(feature = "dev-tools")]
#[derive(Resource, Default)]
pub(super) struct Journal {
    seq: u64,
    shots: std::collections::VecDeque<serde_json::Value>,
}

#[cfg(feature = "dev-tools")]
impl Journal {
    pub(super) fn record(
        &mut self,
        owner: u32,
        left: bool,
        start: Vec3,
        end: Vec3,
        draw: bool,
        socket: bool,
    ) {
        self.seq += 1;
        if self.shots.len() == 64 {
            self.shots.pop_front();
        }
        self.shots.push_back(serde_json::json!({
            "seq": self.seq, "owner": owner, "left": left, "start": start, "end": end,
            "draw": draw, "socket": socket
        }));
    }
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let active: Vec<_> = world
        .query::<(&Streak, &Transform)>()
        .iter(world)
        .map(|(streak, pose)| {
            let offset = pose.rotation * Vec3::Y * (pose.scale.y * 0.5);
            json!({"muzzle": streak.start, "hit": streak.end, "start": pose.translation - offset,
                   "end": pose.translation + offset, "width": pose.scale.x,
                   "length": pose.scale.y, "kind": streak.profile.kind})
        })
        .collect();
    json!({"active":active, "recent":world.get_resource::<Journal>().map(|journal|&journal.shots)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaced_rifle_shots_do_not_advance_a_second_shooter() {
        let mut cadence = Cadence::default();
        let mut world = World::new();
        let a = world.spawn_empty().id();
        let b = world.spawn_empty().id();
        let rifle = profile("weapon.an94_mp");
        assert!(!cadence.next(a, rifle));
        assert!(!cadence.next(b, rifle));
        assert!(!cadence.next(a, rifle));
        assert!(cadence.next(a, rifle));
        assert!(cadence.next(b, profile("fiveseven_dw_mp")));
        assert!(!cadence.next(a, rifle));
        assert_eq!(profile("mp7_mp").draw_interval, 2);
    }

    #[test]
    fn forward_segment_starts_at_the_muzzle_and_stops_at_impact() {
        let start = Vec3::new(0.12, -0.08, -0.61);
        let streak = Streak {
            start,
            end: start + Vec3::NEG_Z * 12.,
            born: Duration::ZERO,
            profile: profile("weapon.an94_mp"),
        };
        let pose = streak.pose(Vec3::ZERO, Duration::ZERO).unwrap();
        assert!(
            (pose.translation - pose.rotation * Vec3::Y * (pose.scale.y / 2.)).distance(start)
                < 1e-5
        );
        assert!((pose.scale.y - 50. * INCH).abs() < 1e-5);
        let late = streak.pose(start, Duration::from_millis(100)).unwrap();
        assert!(late.rotation.is_finite() && late.scale.y < pose.scale.y);
        assert!(
            (late.translation + late.rotation * Vec3::Y * (late.scale.y / 2.)).distance(streak.end)
                < 1e-5
        );
        assert!(streak.pose(start, Duration::from_millis(106)).is_none());
        assert!(forward(Vec3::ZERO, start, streak.end));
        assert!(!forward(Vec3::ZERO, start, Vec3::NEG_Z * 0.28));
        assert!(!forward(Vec3::ZERO, start, start));
    }

    #[test]
    fn sniper_vapor_dissipates_even_for_a_long_miss() {
        let streak = Streak {
            start: Vec3::ZERO,
            end: Vec3::X * 120.,
            born: Duration::ZERO,
            profile: profile("dsr50_mp"),
        };
        let first = streak.pose(Vec3::Z, Duration::ZERO).unwrap();
        let later = streak.pose(Vec3::Z, Duration::from_secs(1)).unwrap();
        assert!(later.scale.x < first.scale.x && later.translation.y > first.translation.y);
        assert!(streak.pose(Vec3::Z, Duration::from_millis(1500)).is_none());
    }
}
