//! Isolated live targets for explicitly opted-in, scripted validation sessions.
use super::{Controller, SessionId};
use crate::{cheats::Cheats, player::Player};
use bevy::prelude::*;
use serde_json::{Value, json};

#[derive(Resource)]
struct Range {
    session: u64,
    targets: Vec<Entity>,
    audio: bool,
    pickup: Option<Entity>,
}

pub(super) fn initialize(world: &mut World) {
    initialize_if(
        world,
        std::env::var("ORIGINS_VALIDATOR_RANGE").as_deref() == Ok("1"),
    );
}

fn initialize_if(world: &mut World, enabled: bool) {
    close(world);
    if !enabled || !super::owns_input(world) {
        return;
    }
    let session = world.resource::<SessionId>().0;
    if world.resource::<Controller>().session != Some(session) {
        return;
    }
    let Some(mut cheats) = world.get_resource_mut::<Cheats>() else {
        return;
    };
    cheats.freeze_enemies = true;
    cheats.freeze_rounds = true;
    world.insert_resource(Range {
        session,
        targets: Vec::new(),
        audio: std::env::var("ORIGINS_VALIDATOR_AUDIO").as_deref() == Ok("1"),
        pickup: None,
    });
}

// Retire only the exact generations this fixture spawned. Surviving targets
// never receive a synthetic Impact, EnemyDeath, reward or kill credit.
fn retire(world: &mut World) {
    let targets = std::mem::take(&mut world.resource_mut::<Range>().targets);
    for entity in targets {
        if let Ok(target) = world.get_entity_mut(entity) {
            target.despawn();
        }
    }
}

pub(super) fn close(world: &mut World) {
    if !world.contains_resource::<Range>() {
        return;
    }
    retire(world);
    if let Some(pickup) = world.remove_resource::<Range>().and_then(|r| r.pickup)
        && let Ok(entity) = world.get_entity_mut(pickup)
    {
        entity.despawn();
    }
    if let Some(mut cheats) = world.get_resource_mut::<Cheats>() {
        cheats.freeze_enemies = false;
        cheats.freeze_rounds = false;
    }
}

fn active(world: &World, session: u64) -> bool {
    world
        .get_resource::<Range>()
        .is_some_and(|r| r.session == session)
        && world.resource::<Controller>().session == Some(session)
        && world.resource::<SessionId>().0 == session
}

pub(super) fn audio_enabled(world: &World) -> bool {
    world
        .get_resource::<Range>()
        .is_some_and(|r| r.audio && active(world, r.session))
}

// One ordinary powerup per isolated session. Move its actual attached source,
// then let the normal pickup radius and timer handle collection and expiry.
pub(super) fn audio_pickup(
    world: &mut World,
    session: u64,
    distance: f32,
) -> Result<Value, String> {
    if !active(world, session)
        || !audio_enabled(world)
        || !world.resource::<Cheats>().freeze_rounds
        || !world.resource::<Cheats>().freeze_enemies
    {
        return Err("Audio probe requires an opted-in isolated scripted range".into());
    }
    world
        .run_system_cached_with(place_pickup, distance)
        .map_err(|e| e.to_string())?
}

fn place_pickup(
    In(distance): In<f32>,
    mut commands: Commands,
    mut fixture: ResMut<Range>,
    game: Res<crate::assets::GameDefinition>,
    server: Res<AssetServer>,
    players: Query<(&Player, &Transform), Without<crate::powerups::Pickup>>,
    mut pickups: Query<&mut Transform, With<crate::powerups::Pickup>>,
) -> Result<Value, String> {
    let (player, pose) = players.single().map_err(|e| e.to_string())?;
    let alias = if game
        .content
        .powerups
        .iter()
        .any(|p| p.id.0 == "powerup.fire_sale")
    {
        "fire_sale"
    } else {
        "double_points"
    };
    let origin = if distance == 0. {
        pose.translation - Vec3::Y * (player.height * 0.5)
    } else {
        player.eye(pose) + Vec3::X * distance
    };
    let entity = match fixture.pickup {
        Some(pickup) => {
            pickups
                .get_mut(pickup)
                .map_err(|_| "Audio pickup was already consumed or expired")?
                .translation = origin;
            pickup
        }
        None if distance == 0. => return Err("Place the audio pickup before collecting it".into()),
        None => {
            let pickup = crate::powerups::spawn_named(&mut commands, &game, &server, alias, origin)
                .ok_or("Missing audio pickup presentation")?;
            fixture.pickup = Some(pickup);
            pickup
        }
    };
    Ok(json!({"pickup":entity.to_bits(), "id":alias, "position":origin.to_array()}))
}

pub(super) fn stage(
    world: &mut World,
    session: u64,
    targets: &[[f32; 3]],
    finish: bool,
) -> Result<Value, String> {
    if !active(world, session) {
        return Err("The shooting range requires an opted-in scripted session".into());
    }
    if finish {
        close(world);
        return Ok(json!({"closed":true, "targets":[]}));
    }
    let cheats = world.resource::<Cheats>();
    if !cheats.freeze_enemies || !cheats.freeze_rounds || cheats.one_hit || cheats.ammo {
        return Err("Range isolation was lost or damage/ammunition cheats are active".into());
    }
    let player = world
        .query_filtered::<&Transform, With<Player>>()
        .single(world)
        .map_err(|e| e.to_string())?
        .translation;
    let feet: Vec<_> = targets.iter().copied().map(Vec3::from_array).collect();
    for (i, point) in feet.iter().enumerate() {
        if !(1.0..=128.).contains(&player.xz().distance(point.xz()))
            || (player.y - point.y).abs() > 20.
            || feet[..i].iter().any(|p| point.distance(*p) < 0.65)
        {
            return Err("Targets must be separated and within range of the player".into());
        }
    }
    retire(world);
    // Old shots and fields finish through their normal lifetime and audio/FX
    // teardown. The caller advances real ticks before asking to stage again.
    let pending = world
        .query_filtered::<Entity, Or<(
            With<crate::projectiles::WeaponProjectile>,
            With<crate::staff_fields::ElementalField>,
            With<crate::equipment::Grenade>,
        )>>()
        .iter(world)
        .count();
    if pending > 0
        || world
            .get_resource::<crate::equipment::BlastQueue>()
            .is_some_and(|b| !b.0.is_empty())
        || world
            .get_resource::<crate::powerups::PowerupEffects>()
            .is_some_and(|p| p.insta_kill > 0.)
    {
        return Ok(json!({"busy":true, "pending":pending, "targets":[]}));
    }
    let mut ids = Vec::new();
    for point in feet {
        let direction = player - point;
        let yaw = (-direction.z).atan2(direction.x);
        let entity = match crate::cheats::spawn_range_target(world, point, yaw) {
            Ok(entity) => entity,
            Err(message) => {
                retire(world);
                return Err(message.into());
            }
        };
        world.resource_mut::<Range>().targets.push(entity);
        ids.push(entity.to_bits());
    }
    Ok(json!({"busy":false, "targets":ids}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_opt_in_and_a_matching_scripted_session() {
        let mut world = World::new();
        world.init_resource::<Cheats>();
        world.insert_resource(SessionId(7));
        world.insert_resource(Controller::new(1, default(), 1, 1));
        initialize_if(&mut world, true);
        assert!(!world.contains_resource::<Range>());
        world.resource_mut::<Controller>().session = Some(6);
        initialize_if(&mut world, true);
        assert!(!world.contains_resource::<Range>());
        world.resource_mut::<Controller>().session = Some(7);
        initialize_if(&mut world, false);
        assert!(stage(&mut world, 7, &[], true).is_err());
        assert!(!world.resource::<Cheats>().freeze_enemies);
        initialize_if(&mut world, true);
        assert!(world.resource::<Cheats>().freeze_rounds);
        assert!(world.resource::<Cheats>().freeze_enemies);
        assert!(stage(&mut world, 6, &[], true).is_err());
        world.resource_mut::<Controller>().session = None;
        assert!(stage(&mut world, 7, &[], true).is_err());
        world.resource_mut::<Controller>().session = Some(7);
        world.resource_mut::<SessionId>().0 = 8;
        assert!(stage(&mut world, 7, &[], true).is_err());
        world.resource_mut::<SessionId>().0 = 7;
        let old = world.spawn_empty().id();
        world.despawn(old);
        let unrelated = world.spawn_empty().id();
        let target = world.spawn_empty().id();
        world.resource_mut::<Range>().targets = vec![old, target];
        assert!(stage(&mut world, 7, &[], true).is_ok());
        assert!(world.get_entity(unrelated).is_ok());
        assert!(world.get_entity(target).is_err());
        assert!(!world.resource::<Cheats>().freeze_rounds);
        assert!(!world.resource::<Cheats>().freeze_enemies);
        assert!(!world.contains_resource::<Range>());
    }

    #[test]
    fn audio_probe_is_bounded_and_owned_by_the_scripted_range() {
        for distance_m in [-2., 1., f32::NAN, f32::INFINITY, 41.] {
            assert!(
                super::super::Command::AudioProbe { distance_m }
                    .validate()
                    .is_err()
            );
        }
        for distance_m in [0., 2., 40.] {
            assert!(
                super::super::Command::AudioProbe { distance_m }
                    .validate()
                    .is_ok()
            );
        }
        let mut world = World::new();
        world.init_resource::<Cheats>();
        world.insert_resource(SessionId(7));
        world.insert_resource(Controller::new(1, default(), 1, 1));
        world.resource_mut::<Controller>().session = Some(7);
        initialize_if(&mut world, true);
        world.resource_mut::<Range>().audio = false;
        assert!(audio_pickup(&mut world, 7, 3.).is_err());
        world.resource_mut::<Range>().audio = true;
        assert!(audio_enabled(&world));
        assert!(audio_pickup(&mut world, 6, 3.).is_err());
        let pickup = world.spawn_empty().id();
        world.resource_mut::<Range>().pickup = Some(pickup);
        close(&mut world);
        assert!(!audio_enabled(&world));
        assert!(world.get_entity(pickup).is_err());
    }

    #[test]
    fn range_requests_are_bounded() {
        for (targets, close) in [
            (vec![[0.; 3]; 3], false),
            (vec![[f32::NAN; 3]], false),
            (vec![[1.; 3]], true),
        ] {
            assert!(
                super::super::Command::Range { targets, close }
                    .validate()
                    .is_err()
            );
        }
    }
}
