use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    life::{LifeState, Vitality},
    origins::{PerkId, WeaponId},
    perks::PerkInventory,
    player::Player,
    weapons::WeaponInventory,
};
use bevy::prelude::*;
use std::collections::BTreeSet;
#[derive(Clone, serde::Deserialize)]
pub struct CherryDefinition {
    pub radius: [f32; 2],
    pub damage: [u32; 2],
    pub cooldown_extra: f32,
    pub stun_seconds: f32,
}
#[derive(Component, Default)]
pub struct CherryState {
    pub consecutive: u32,
    pub cooldown: f32,
    blocked: BTreeSet<WeaponId>,
    reload_fx: Option<(Entity, f32)>,
}
#[derive(Message, Clone)]
pub struct ReloadEvent {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub start: Option<(u32, u32, f32)>,
}
#[derive(Component)]
struct Shock {
    owner: Entity,
    target: Entity,
    perk: PerkId,
    amount: u32,
    remaining: f32,
    stun: f32,
}
pub struct PerkEffectsPlugin;
impl Plugin for PerkEffectsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            crate::session::clear::<ReloadEvent>,
        );
        app.add_systems(
            FixedUpdate,
            land.in_set(GameStep::Combat)
                .before(crate::equipment::resolve_blasts)
                .run_if(in_state(GameState::Playing)),
        )
        .add_message::<ReloadEvent>()
        .add_systems(
            FixedUpdate,
            (maintain, discharge, deliver)
                .chain()
                .in_set(GameStep::Combat)
                .after(crate::gameplay::combat)
                .run_if(in_state(GameState::Playing)),
        );
    }
}
fn maintain(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut players: Query<(
        &PerkInventory,
        &Vitality,
        &WeaponInventory,
        &mut CherryState,
    )>,
) {
    for (perks, health, inventory, mut state) in &mut players {
        if state.cooldown == 0. && state.reload_fx.is_none() && state.blocked.is_empty() {
            continue;
        }
        if let Some((emitter, remaining)) = &mut state.reload_fx {
            *remaining -= time.delta_secs();
            if *remaining <= 0. {
                crate::native_fx::stop(&mut commands, *emitter);
                state.reload_fx = None;
            }
        }
        let owned = perks.effects(&game).any(|p| p.cherry.is_some());
        if !owned || health.state() != LifeState::Standing {
            if let Some((emitter, _)) = state.reload_fx.take() {
                crate::native_fx::stop(&mut commands, emitter);
            }
            *state = CherryState::default();
            continue;
        }
        state
            .blocked
            .retain(|id| inventory.owned().any(|(_, w)| w.definition == *id));
        if state.cooldown > 0. {
            state.cooldown = (state.cooldown - time.delta_secs()).max(0.);
            if state.cooldown == 0. {
                state.consecutive = 0;
            }
        }
    }
}
fn discharge(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut events: MessageReader<ReloadEvent>,
    game: Res<GameDefinition>,
    mut players: Query<(
        &Player,
        &Transform,
        &Vitality,
        &PerkInventory,
        &WeaponInventory,
        &mut CherryState,
    )>,
    enemies: Query<(Entity, &Transform, &Vitality), With<crate::enemies::Zombie>>,
) {
    for event in events.read() {
        let Ok((player, pose, health, owned, inventory, mut state)) = players.get_mut(event.owner)
        else {
            continue;
        };
        let weapon = game
            .content
            .weapons
            .iter()
            .find(|w| w.dual_weapon.as_ref() == Some(&event.weapon))
            .map_or(&event.weapon, |w| &w.id);
        let Some((magazine, capacity, reload)) = event.start else {
            if inventory.hand_reload_timing(false).is_none()
                && inventory.hand_reload_timing(true).is_none()
            {
                state.blocked.remove(weapon);
            }
            continue;
        };
        let Some((perk, settings)) = owned
            .effects(&game)
            .find_map(|p| Some((&p.id, p.cherry.as_ref()?)))
        else {
            continue;
        };
        if health.state() != LifeState::Standing || !state.blocked.insert(weapon.clone()) {
            continue;
        }
        // The two hands share the reload block, but each has its own magazine.
        let fraction = (magazine as f32 / capacity.max(1) as f32).clamp(0., 1.);
        let radius = settings.radius[1] + (settings.radius[0] - settings.radius[1]) * fraction;
        let amount = (settings.damage[1] as f32
            + (settings.damage[0] as f32 - settings.damage[1] as f32) * fraction)
            .round() as u32;
        state.consecutive = state.consecutive.saturating_add(1);
        state.cooldown = reload + settings.cooldown_extra;
        let limit = match state.consecutive {
            0 | 1 => usize::MAX,
            2 => 8,
            3 => 4,
            4 => 2,
            _ => continue,
        };
        let center = pose.translation - Vec3::Y * (player.height * 0.5);
        let mut targets: Vec<_> = enemies
            .iter()
            .filter(|(_, _, v)| v.state() == LifeState::ActorAlive)
            .map(|(e, t, _)| (e, (t.translation - Vec3::Y * 0.85).distance_squared(center)))
            .filter(|(_, d)| *d <= radius * radius)
            .collect();
        targets.sort_unstable_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.0.to_bits().cmp(&b.0.to_bits()))
        });
        targets.truncate(limit);
        for (i, (target, _)) in targets.into_iter().enumerate() {
            commands.spawn((
                SessionEntity,
                Shock {
                    owner: event.owner,
                    target,
                    perk: perk.clone(),
                    amount,
                    remaining: 0.1 * (i + 1) as f32 + time.delta_secs(),
                    stun: settings.stun_seconds,
                },
            ));
        }
        crate::audio::emit(
            &mut commands,
            "zmb_cherry_explode",
            crate::audio::SoundSource::World(pose.translation),
        );
        if let Some((emitter, _)) = state.reload_fx.take() {
            crate::native_fx::stop(&mut commands, emitter);
        }
        let effect = if fraction >= 0.67 {
            "maps/zombie_alcatraz/fx_alcatraz_electric_cherry_sm"
        } else if fraction >= 0.33 {
            "maps/zombie_alcatraz/fx_alcatraz_electric_cherry_player"
        } else {
            "maps/zombie_alcatraz/fx_alcatraz_electric_cherry_lg"
        };
        let emitter = crate::native_fx::attach(
            &mut commands,
            effect,
            event.owner,
            Transform::from_translation(Vec3::NEG_Y * (player.height * 0.5)),
        );
        state.reload_fx = Some((emitter, 1.));
    }
}

#[test]
fn electric_cherry_uses_the_reloading_hands_magazine_but_blocks_both_hands() {
    let game = crate::test_support::armed_game();
    let right = game.content.weapon_named("weapon.fivesevendw_zm").unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(right).unwrap();
    let mut app = App::new();
    app.add_message::<ReloadEvent>()
        .init_resource::<Time<Fixed>>()
        .init_resource::<crate::damage::DamageQueue>()
        .add_systems(Update, (discharge, deliver).chain());
    let target = app
        .world_mut()
        .spawn((
            crate::enemies::Zombie::new(
                Vec3::ZERO,
                crate::origins::ContentId("enemy.zombie".into()),
                crate::rounds::Gait::Walk,
            ),
            Transform::default(),
            Vitality::ordinary_actor(1800, 1800).unwrap(),
        ))
        .id();
    let owner = app
        .world_mut()
        .spawn((
            crate::test_support::standing_player(1.8, 1.6),
            Transform::default(),
            Vitality::human(
                100,
                100,
                1,
                crate::life::PlayerLethalPolicy::SoloOrLastEligiblePlayer,
            )
            .unwrap(),
            PerkInventory {
                owned: [PerkId("perk.electric_cherry".into())].into(),
                ..default()
            },
            inventory,
        ))
        .id();
    for weapon in [right.dual_weapon.clone().unwrap(), right.id.clone()] {
        app.world_mut().write_message(ReloadEvent {
            owner,
            weapon,
            start: Some((0, right.magazine, 1.)),
        });
    }
    let right_id = right.id.clone();
    app.insert_resource(game).update();
    let state = app.world().get::<CherryState>(owner).unwrap();
    assert_eq!(state.consecutive, 1);
    assert_eq!(state.blocked, [right_id.clone()].into());
    let world = app.world_mut();
    let pending = world.query::<&Shock>().single(world).unwrap();
    assert_eq!(
        (pending.owner, pending.target, pending.amount),
        (owner, target, 1045)
    );
    assert!(world.resource::<crate::damage::DamageQueue>().0.is_empty());

    world.write_message(ReloadEvent {
        owner,
        weapon: right_id,
        start: None,
    });
    world
        .resource_mut::<Time<Fixed>>()
        .advance_by(std::time::Duration::from_millis(100));
    app.update();
    let world = app.world_mut();
    assert!(world.get::<CherryState>(owner).unwrap().blocked.is_empty());
    assert_eq!(world.query::<&Shock>().iter(world).count(), 0);
    let queue = &world.resource::<crate::damage::DamageQueue>().0;
    assert_eq!(queue.len(), 1);
    assert_eq!(
        (queue[0].attacker, queue[0].target, queue[0].amount),
        (owner, target, 1045)
    );
    assert!(world.get::<crate::enemies::Zombie>(target).unwrap().stunned > 0.);
}

fn deliver(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut shocks: Query<(Entity, &mut Shock)>,
    owners: Query<(&Vitality, &PerkInventory)>,
    mut enemies: Query<(&Vitality, &mut crate::enemies::Zombie)>,
    mut queue: ResMut<crate::damage::DamageQueue>,
) {
    for (entity, mut shock) in &mut shocks {
        if !owners
            .get(shock.owner)
            .is_ok_and(|(v, p)| v.state() == LifeState::Standing && p.owned.contains(&shock.perk))
        {
            commands.entity(entity).despawn();
            continue;
        }
        shock.remaining -= time.delta_secs();
        if shock.remaining > 0.00001 {
            continue;
        }
        if let Ok((health, mut zombie)) = enemies.get_mut(shock.target)
            && health.state() == LifeState::ActorAlive
        {
            if health.current().is_some_and(|h| h > shock.amount) {
                zombie.stunned = zombie.stunned.max(shock.stun);
                queue.0.retain(|impact| {
                    !matches!(impact.source, crate::damage::ImpactSource::Enemy(_))
                        || impact.attacker != shock.target
                });
            }
            queue.0.push(crate::damage::Impact {
                point: None,
                attacker: shock.owner,
                target: shock.target,
                source: crate::damage::ImpactSource::Perk(shock.perk.clone()),
                category: crate::origins::DamageCategory::Lightning,
                region: crate::weapons::HitRegion::Torso,
                amount: shock.amount,
            });
        }
        commands.entity(entity).despawn();
    }
}
#[derive(Clone, serde::Deserialize)]
pub struct DiveDefinition {
    pub radius: f32,
    pub damage: [u32; 2],
    pub minimum_drop: f32,
}
fn fall_damage(maximum: u32, percent: u32) -> u32 {
    let percent = if percent == 100 { 110 } else { percent };
    (u64::from(maximum) * u64::from(percent) / 100) as u32
}

#[test]
fn landing_damage_truncates_only_after_scaling_maximum_health() {
    for percent in 1..100 {
        assert_eq!(fall_damage(100, percent), percent);
        assert_eq!(fall_damage(250, percent), 5 * percent / 2);
    }
    assert_eq!(fall_damage(100, 100), 110);
    assert_eq!(fall_damage(250, 100), 275);
}

fn land(
    mut commands: Commands,
    session: Res<crate::session::SessionId>,
    mut landings: MessageReader<crate::movement::Landing>,
    players: Query<(&Vitality, &PerkInventory), With<Player>>,
    game: Res<GameDefinition>,
    mut damage: ResMut<crate::damage::DamageQueue>,
    mut blasts: ResMut<crate::equipment::BlastQueue>,
) {
    for landing in landings.read() {
        let Ok((health, owned)) = players.get(landing.owner) else {
            continue;
        };
        if health.state() != LifeState::Standing {
            continue;
        }
        let percent = landing.damage_percent;
        if percent > 0 {
            crate::audio::emit(
                &mut commands,
                "fly_land_damage_plr",
                crate::audio::SoundSource::attached(landing.owner),
            );
            let amount = fall_damage(health.maximum(), percent);
            damage.0.push(crate::damage::Impact {
                point: None,
                attacker: landing.owner,
                target: landing.owner,
                source: crate::damage::ImpactSource::Fall,
                category: crate::origins::DamageCategory::Environmental,
                region: crate::weapons::HitRegion::Torso,
                amount,
            });
        }
        if !landing.diving {
            continue;
        }
        for perk in owned.effects(&game) {
            if let (Some(dive), Some(drink)) = (&perk.dive, &perk.drink) {
                if landing.height < dive.minimum_drop {
                    continue;
                }
                crate::audio::emit(
                    &mut commands,
                    "zmb_phdflop_explo",
                    crate::audio::SoundSource::World(landing.position),
                );
                crate::native_fx::emit(
                    &mut commands,
                    "maps/zombie/fx_zmb_phdflopper_exp",
                    Transform::from_translation(landing.position),
                );
                blasts.0.push(crate::equipment::BlastRequest {
                    session: *session,
                    owner: landing.owner,
                    definition: drink.bottle.clone(),
                    center: landing.position + Vec3::Y * 0.15,
                    radius: dive.radius,
                    inner_radius: 0.,
                    inner_damage: dive.damage[1],
                    outer_damage: dive.damage[0],
                    direction: None,
                    category: None,
                    player_damage: None,
                    source: None,
                });
            }
        }
    }
}
