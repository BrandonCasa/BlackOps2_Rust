use super::triggers::TRIGGER_LAYER;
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
    spatial.shape_intersections_callback(
        shape,
        pose.translation,
        pose.rotation,
        &SpatialQueryFilter::from_mask(TRIGGER_LAYER | crate::access::ZONE_SENSOR_LAYER),
        |entity| {
            match volumes.get(entity) {
                Ok((_, Some(state), _)) if !state.enabled => (),
                Ok((Some(BoundaryVolume::Safe), _, _)) => safe = true,
                Ok((Some(BoundaryVolume::Lethal), _, _)) => lethal = true,
                Ok((_, _, Some(sensor))) => playable |= access.reachable.contains(&sensor.zone),
                _ => (),
            }
            !safe
        },
    );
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
