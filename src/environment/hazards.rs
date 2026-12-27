use super::triggers::{MapTrigger, TRIGGER_LAYER, TriggerDefinition, TriggerState};
use crate::{
    access::{ZONE_SENSOR_LAYER, ZoneAccess, ZoneSensor},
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

#[derive(Component)]
pub(super) struct NativeKillBrush;
pub(crate) type BoundarySites<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static BoundaryVolume>,
        Option<&'static TriggerState>,
        Option<&'static ZoneSensor>,
    ),
    Or<(With<BoundaryVolume>, With<ZoneSensor>)>,
>;
pub(crate) fn playable(
    spatial: &SpatialQuery,
    shape: &Collider,
    pose: &Transform,
    access: &ZoneAccess,
    volumes: &BoundarySites,
) -> bool {
    let filter = SpatialQueryFilter::from_mask(TRIGGER_LAYER | ZONE_SENSOR_LAYER);
    let mut reachable = false;
    let mut forbidden = false;
    for id in spatial.shape_intersections(shape, pose.translation, pose.rotation, &filter) {
        let Ok((kind, state, zone)) = volumes.get(id) else {
            continue;
        };
        if state.is_some_and(|s| !s.enabled) {
            continue;
        }
        match kind {
            Some(BoundaryVolume::Safe) => return true,
            Some(BoundaryVolume::Lethal) => forbidden = true,
            None => reachable |= zone.is_some_and(|z| access.reachable.contains(&z.zone)),
        }
    }
    reachable && !forbidden
}

#[derive(Component)]
pub struct BoundaryMonitor {
    remaining: f32,
    warning: bool,
}

impl Default for BoundaryMonitor {
    fn default() -> Self {
        Self {
            warning: false,
            remaining: 3.,
        }
    }
}

impl BoundaryMonitor {
    fn check(&mut self, inside: bool) -> bool {
        if !inside && !self.warning {
            self.warning = true;
            self.remaining = 0.5;
            return false;
        }
        *self = default();
        !inside
    }
}

pub(super) fn boundary(trigger: &TriggerDefinition) -> Option<BoundaryVolume> {
    use BoundaryVolume::*;
    Some(match trigger.source.get("script_noteworthy")?.as_str() {
        "kill_brush" => Lethal,
        "life_brush" => Safe,
        _ => return None,
    })
}

pub(super) fn spawn(mut commands: Commands, existing: Query<(), With<NativeKillBrush>>) {
    if existing.is_empty() {
        for (center, extent) in [
            (Vec3::new(1643., 96., -2168.), Vec3::new(256., 512., 1200.)),
            (Vec3::new(-1277., 184., -892.), Vec3::new(148., 128., 88.)),
        ] {
            let size = extent * 0.0254;
            commands.spawn((
                Transform::from_translation(center * 0.0254),
                NativeKillBrush,
                BoundaryVolume::Lethal,
                crate::gameplay::SessionEntity,
                Sensor,
                CollisionLayers::new(TRIGGER_LAYER, LayerMask::NONE),
                Collider::cuboid(size.x, size.y, size.z),
            ));
        }
    }
}

fn hurt(
    q: &mut DamageQueue,
    target: Entity,
    amount: u32,
    category: DamageCategory,
    source: ImpactSource,
) {
    q.0.push(Impact {
        target,
        attacker: target,
        amount,
        source,
        region: HitRegion::Torso,
        point: None,
        category,
    });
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
    mut queue: ResMut<DamageQueue>,
) {
    for (id, t, c, h, mut timer) in &mut players {
        if matches!(h.state(), LifeState::Standing | LifeState::Downed) {
            timer.remaining -= time.delta_secs();
            if timer.remaining <= 0. && timer.check(playable(&spatial, c, t, &access, &volumes)) {
                hurt(
                    &mut queue,
                    id,
                    h.maximum(),
                    DamageCategory::Environmental,
                    ImpactSource::OutOfBounds,
                );
            }
        }
    }
}

pub(super) fn damage(
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    volumes: Query<(&DamageVolume, Option<&MapTrigger>, Option<&TriggerState>)>,
    players: Query<(Entity, &Transform, &Collider, &Vitality), With<Player>>,
    mut clocks: Local<HashMap<(Entity, Entity), f32>>,
    mut queue: ResMut<DamageQueue>,
) {
    let previous = std::mem::take(&mut *clocks);
    if volumes.is_empty() {
        return;
    }
    let mask = SpatialQueryFilter::from_mask(TRIGGER_LAYER);
    for (id, t, c, h) in &players {
        if h.state() != LifeState::Standing {
            continue;
        }
        for site in spatial.shape_intersections(c, t.translation, t.rotation, &mask) {
            let Ok((v, name, state)) = volumes.get(site) else {
                continue;
            };
            let period = v.interval;
            if !(1..=i32::MAX as u32).contains(&v.amount)
                || !period.is_finite()
                || period <= 0.
                || state.is_some_and(|s| !s.enabled)
            {
                continue;
            }
            let key = (id, site);
            let mut left = previous.get(&key).copied().unwrap_or_default() - time.delta_secs();
            if left <= 0. {
                let tag = name
                    .map(|n| n.0.clone())
                    .unwrap_or_else(|| "hazard.environment".into());
                hurt(
                    &mut queue,
                    id,
                    v.amount,
                    v.category,
                    ImpactSource::Environment(tag),
                );
                left = period - (-left).rem_euclid(period);
            }
            clocks.insert(key, left);
        }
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
