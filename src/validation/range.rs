//! Isolated live targets for explicitly opted-in, scripted validation sessions.
use super::{Controller, SessionId};
use crate::{cheats::Cheats, player::Player};
use bevy::prelude::*;
use serde_json::{Value, json};

#[derive(Resource)]
struct Range {
    session: u64,
    targets: Vec<Entity>,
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
    world.remove_resource::<Range>();
    if let Some(mut cheats) = world.get_resource_mut::<Cheats>() {
        cheats.freeze_enemies = false;
        cheats.freeze_rounds = false;
    }
}

pub(super) fn stage(
    world: &mut World,
    session: u64,
    targets: &[[f32; 3]],
    finish: bool,
) -> Result<Value, String> {
    if !world
        .get_resource::<Range>()
        .is_some_and(|r| r.session == session)
        || world.resource::<Controller>().session != Some(session)
        || world.resource::<SessionId>().0 != session
    {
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
