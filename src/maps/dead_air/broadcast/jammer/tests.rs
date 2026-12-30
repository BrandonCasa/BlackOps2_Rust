use super::*;
use crate::{
    life::{PlayerLethalPolicy, ResolvedDamage},
    origins::{ContentId, WeaponId},
};

fn tick(app: &mut App, dt: f32) {
    app.world_mut()
        .resource_mut::<Time<Fixed>>()
        .advance_by(std::time::Duration::from_secs_f32(dt));
    app.update();
}

fn walker(world: &mut World) -> Entity {
    let pos = Vec3::new(0., 1., -10.);
    world
        .spawn((
            Zombie::new(pos, ContentId("enemy.zombie".into()), Gait::Walk),
            Transform::from_translation(pos),
            Vitality::ordinary_actor(100, 100).unwrap(),
            PopulationKind::Ordinary,
        ))
        .id()
}

#[test]
fn tower_summons_once_then_telegraphs_dodges_enrages_and_rearms_for_a_stronger_rematch() {
    let mut app = App::new();
    app.init_resource::<Session>()
        .init_resource::<Trial>()
        .init_resource::<PowerupEffects>()
        .init_resource::<Time<Fixed>>()
        .init_resource::<DamageQueue>()
        .insert_resource(Signal::Ready)
        .add_message::<Activated>()
        .add_message::<crate::actions::Rumble>()
        .add_systems(Update, (transmit, summon, fight, amplify, host).chain());
    let world = app.world_mut();
    let button = world.spawn((Console, UseSite::new("go live"))).id();
    let actor = walker(world);
    let player = world
        .spawn((
            crate::test_support::standing_player(1.8, 1.6),
            Transform::from_xyz(0., 3.9, 18.),
            Vitality::human(100, 100, 50, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
        ))
        .id();
    // Starting the main broadcast cannot start this optional fight.
    world.write_message(Activated(button));
    tick(&mut app, 0.1);
    let world = app.world_mut();
    assert!(matches!(world.resource::<Trial>().phase, Phase::Dormant));
    assert_eq!(*world.resource::<Signal>(), Signal::Live(0));
    world.insert_resource(Signal::Shield(CHARGE));
    invite(&mut world.get_mut::<UseSite>(button).unwrap());
    let pending = world.resource::<Session>().pending;
    world.resource_mut::<PowerupEffects>().insta_kill = 1.;
    world.write_message(Activated(button));
    tick(&mut app, 0.1);
    assert!(matches!(
        app.world().resource::<Trial>().phase,
        Phase::Seeking
    ));
    app.world_mut().resource_mut::<PowerupEffects>().insta_kill = 0.;
    app.world_mut().entity_mut(actor).insert(NukeTarget);
    tick(&mut app, 0.1);
    assert!(matches!(
        app.world().resource::<Trial>().phase,
        Phase::Seeking
    ));
    app.world_mut().entity_mut(actor).remove::<NukeTarget>();
    tick(&mut app, 0.1);
    let world = app.world_mut();
    assert_eq!(
        *world.get::<PopulationKind>(actor).unwrap(),
        PopulationKind::Special
    );
    let hp = world.get::<Vitality>(actor).unwrap().maximum();
    assert_eq!(hp, 15_000);
    assert!(!world.get::<UseSite>(button).unwrap().enabled);
    world.write_message(Activated(button));
    tick(&mut app, 2.3);
    let world = app.world_mut();
    assert_eq!(world.resource::<Session>().pending, pending + 1);
    let Phase::Duel {
        blast: Some(warning),
        ..
    } = world.resource::<Trial>().phase
    else {
        panic!("missing warning")
    };
    assert_eq!(warning.count, 1);
    assert_eq!(warning.targets[0], Vec3::new(0., 3.055, 18.));
    assert!(world.resource::<DamageQueue>().0.is_empty());
    world.get_mut::<Transform>(player).unwrap().translation = Vec3::new(0., 0.9, 12.);
    tick(&mut app, 2.1);
    assert!(app.world().resource::<DamageQueue>().0.is_empty());
    app.world_mut()
        .get_mut::<Vitality>(actor)
        .unwrap()
        .apply(ResolvedDamage::new(hp / 2).unwrap())
        .unwrap();
    tick(&mut app, 3.7);
    let world = app.world_mut();
    let Phase::Duel {
        blast: Some(warning),
        ..
    } = world.resource::<Trial>().phase
    else {
        panic!("missing triple warning")
    };
    assert_eq!(warning.count, 3);
    assert_eq!(world.get::<Zombie>(actor).unwrap().gait, Gait::Sprint);
    // Two overlapping rings must only produce a single lightning hit.
    world.get_mut::<Transform>(player).unwrap().translation.x = 2.25;
    tick(&mut app, 1.8);
    let world = app.world_mut();
    let impact = &world.resource::<DamageQueue>().0;
    assert_eq!(impact.len(), 1);
    assert_eq!(
        (impact[0].attacker, impact[0].target, impact[0].amount),
        (actor, player, 55)
    );
    world.resource_mut::<DamageQueue>().0.clear();
    tick(&mut app, 2.2);
    app.world_mut()
        .resource_mut::<PowerupEffects>()
        .zombie_blood = 5.;
    tick(&mut app, 1.8);
    let world = app.world_mut();
    assert!(world.resource::<DamageQueue>().0.is_empty());
    assert!(matches!(
        world.resource::<Trial>().phase,
        Phase::Duel { blast: None, .. }
    ));
    world.resource_mut::<PowerupEffects>().zombie_blood = 0.;
    let points = world.resource::<Session>().points;
    world
        .get_mut::<Vitality>(actor)
        .unwrap()
        .apply(ResolvedDamage::new(hp).unwrap())
        .unwrap();
    tick(&mut app, 0.1);
    let world = app.world_mut();
    assert_eq!(world.resource::<Trial>().wins, 1);
    assert_eq!(world.resource::<Session>().points, points + PRIZE);
    assert!(world.get::<UseSite>(button).unwrap().enabled);
    let next = walker(world);
    world.write_message(Activated(button));
    tick(&mut app, 0.1);
    assert!(app.world().get::<Vitality>(next).unwrap().maximum() > hp);
    app.world_mut().despawn(next);
    tick(&mut app, 0.1);
    assert!(app.world().get::<UseSite>(button).unwrap().enabled);
    assert_eq!(app.world().resource::<Trial>().wins, 1);
}

#[test]
fn victory_only_amplifies_player_weapon_hits_and_caps_at_five_stacks() {
    let mut app = App::new();
    app.init_resource::<Trial>()
        .init_resource::<DamageQueue>()
        .add_systems(Update, amplify);
    let player = app
        .world_mut()
        .spawn(crate::test_support::standing_player(1.8, 1.6))
        .id();
    let actor = walker(app.world_mut());
    for (wins, expected) in [(0, 100), (1, 115), (5, 175), (12, 175)] {
        let hit = Impact {
            attacker: player,
            target: actor,
            source: ImpactSource::Weapon(WeaponId("weapon.relay_zm".into())),
            category: DamageCategory::Bullet,
            region: HitRegion::Torso,
            point: None,
            amount: 100,
        };
        app.world_mut().resource_mut::<Trial>().wins = wins;
        app.world_mut().resource_mut::<DamageQueue>().0 = vec![
            hit.clone(),
            Impact {
                source: ImpactSource::Projectile(WeaponId("weapon.siren_zm".into())),
                ..hit.clone()
            },
            Impact {
                target: player,
                ..hit.clone()
            },
            Impact {
                source: ImpactSource::Powerup,
                ..hit
            },
        ];
        app.update();
        let amounts = app
            .world()
            .resource::<DamageQueue>()
            .0
            .iter()
            .map(|hit| hit.amount)
            .collect::<Vec<_>>();
        assert_eq!(amounts, [expected, expected, 100, 100]);
    }
}
