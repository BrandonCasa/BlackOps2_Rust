use super::triggers::{MapTrigger, TRIGGER_LAYER};
use crate::{
    access::ZoneAccess,
    damage::{DamageQueue, Impact, ImpactSource},
    life::{LifeState, Vitality},
    origins::DamageCategory,
    player::Player,
    weapons::HitRegion,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::HashMap;

#[derive(Component)]
pub struct DamageVolume {
    pub amount: u32,
    pub interval: f32,
    pub category: DamageCategory,
}

#[derive(Component)]
pub enum BoundaryVolume {
    Safe,
    Lethal,
}
pub(crate) type BoundarySites<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static BoundaryVolume>,
        Option<&'static super::triggers::TriggerState>,
        Option<&'static crate::access::ZoneSensor>,
    ),
    Or<(With<BoundaryVolume>, With<crate::access::ZoneSensor>)>,
>;

pub(crate) fn playable(
    spatial: &SpatialQuery,
    shape: &Collider,
    pose: &Transform,
    access: &ZoneAccess,
    volumes: &BoundarySites,
) -> bool {
    let (mut safe, mut playable, mut lethal) = (false, false, false);
    for entity in spatial.shape_intersections(
        shape,
        pose.translation,
        pose.rotation,
        &SpatialQueryFilter::from_mask(TRIGGER_LAYER | crate::access::ZONE_SENSOR_LAYER),
    ) {
        match volumes.get(entity) {
            Ok((_, Some(state), _)) if !state.enabled => (),
            Ok((Some(BoundaryVolume::Safe), _, _)) => safe = true,
            Ok((Some(BoundaryVolume::Lethal), _, _)) => lethal = true,
            Ok((_, _, Some(sensor))) => playable |= access.reachable.contains(&sensor.zone),
            _ => (),
        }
    }
    safe || playable && !lethal
}

#[derive(Component)]
pub(super) struct NativeKillBrush;

#[derive(Component)]
pub struct BoundaryMonitor {
    remaining: f32,
    condemned: bool,
}
impl Default for BoundaryMonitor {
    fn default() -> Self {
        Self {
            remaining: 3.,
            condemned: false,
        }
    }
}

impl BoundaryMonitor {
    fn check(&mut self, playable: bool) -> bool {
        let lethal = self.condemned && !playable;
        self.condemned = !playable && !lethal;
        self.remaining = if self.condemned { 0.5 } else { 3. };
        lethal
    }
}

#[test]
fn getting_back_in_bounds_during_the_grace_period_cancels_damage() {
    let mut monitor = BoundaryMonitor::default();
    assert!(!monitor.check(false));
    assert_eq!(monitor.remaining, 0.5);
    assert!(!monitor.check(true));
    assert_eq!(monitor.remaining, 3.);
    assert!(!monitor.check(false));
    assert!(monitor.check(false));
    assert_eq!(monitor.remaining, 3.);
}

pub(super) fn boundary(trigger: &super::triggers::TriggerDefinition) -> Option<BoundaryVolume> {
    match trigger.source.get("script_noteworthy").map(String::as_str) {
        Some("life_brush") => Some(BoundaryVolume::Safe),
        Some("kill_brush") => Some(BoundaryVolume::Lethal),
        _ => None,
    }
}

pub(super) fn spawn(mut commands: Commands, existing: Query<(), With<NativeKillBrush>>) {
    if !existing.is_empty() {
        return;
    }
    for (position, size) in [
        ([1643., 2168., 96.], [256., 1200., 512.]),
        ([-1277., 892., 184.], [148., 88., 128.]),
    ] {
        commands.spawn((
            NativeKillBrush,
            crate::gameplay::SessionEntity,
            BoundaryVolume::Lethal,
            Collider::cuboid(size[0] * 0.0254, size[2] * 0.0254, size[1] * 0.0254),
            Sensor,
            CollisionLayers::new(TRIGGER_LAYER, LayerMask::NONE),
            Transform::from_translation(Vec3::new(position[0], position[2], -position[1]) * 0.0254),
        ));
    }
}

pub(super) fn boundaries(
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    access: Res<ZoneAccess>,
    volumes: BoundarySites,
    mut players: Query<
        (
            Entity,
            &Transform,
            &Collider,
            &Vitality,
            &mut BoundaryMonitor,
        ),
        With<Player>,
    >,
    mut damage: ResMut<DamageQueue>,
) {
    for (owner, pose, shape, health, mut monitor) in &mut players {
        if !matches!(health.state(), LifeState::Standing | LifeState::Downed) {
            continue;
        }
        monitor.remaining -= time.delta_secs();
        if monitor.remaining > 0. {
            continue;
        }
        if monitor.check(playable(&spatial, shape, pose, &access, &volumes)) {
            damage.0.push(Impact {
                point: None,
                attacker: owner,
                target: owner,
                source: ImpactSource::OutOfBounds,
                category: DamageCategory::Environmental,
                region: HitRegion::Torso,
                amount: health.maximum(),
            });
        }
    }
}

pub(super) fn damage(
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    volumes: Query<(
        &DamageVolume,
        Option<&MapTrigger>,
        Option<&super::triggers::TriggerState>,
    )>,
    players: Query<(Entity, &Transform, &Collider, &Vitality), With<Player>>,
    mut clocks: Local<HashMap<(Entity, Entity), f32>>,
    mut queue: ResMut<DamageQueue>,
) {
    if volumes.is_empty() {
        clocks.clear();
        return;
    }
    let mut active = HashMap::new();
    for (owner, pose, shape, health) in &players {
        if health.state() != LifeState::Standing {
            continue;
        }
        for entity in spatial.shape_intersections(
            shape,
            pose.translation,
            pose.rotation,
            &SpatialQueryFilter::from_mask(TRIGGER_LAYER),
        ) {
            let Ok((volume, id, state)) = volumes.get(entity) else {
                continue;
            };
            if state.is_some_and(|state| !state.enabled)
                || volume.amount == 0
                || volume.amount > i32::MAX as u32
                || !volume.interval.is_finite()
                || volume.interval <= 0.
            {
                continue;
            }
            let clock = clocks.get(&(owner, entity)).copied().unwrap_or(0.) - time.delta_secs();
            if clock <= 0. {
                queue.0.push(Impact {
                    point: None,
                    attacker: owner,
                    target: owner,
                    source: ImpactSource::Environment(
                        id.map_or_else(|| "hazard.environment".into(), |id| id.0.clone()),
                    ),
                    category: volume.category,
                    region: HitRegion::Torso,
                    amount: volume.amount,
                });
            }
            active.insert(
                (owner, entity),
                if clock <= 0. {
                    volume.interval - (-clock).rem_euclid(volume.interval)
                } else {
                    clock
                },
            );
        }
    }
    *clocks = active;
}
