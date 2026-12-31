use super::{Soldier, equipment::Throw, health, players::feet, presentation::Effect};
use crate::{
    life::{ResolvedDamage, Vitality},
    movement::MotionFeedback,
    multiplayer::rules::{KillCause, MatchRules, Phase},
    player::Player,
    player_health::Recovery,
    weapons::WeaponInventory,
};
use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Elimination {
    pub killer: Option<u32>,
    pub victim: u32,
    pub cause: KillCause,
    pub remaining: f32,
}

#[derive(Resource, Default, Clone, Serialize, Deserialize)]
pub struct KillFeed(pub Vec<Elimination>);

#[derive(Component, Default)]
pub(super) struct Wounds {
    alive_seconds: f32,
    healing: f32,
    pub attackers: Vec<(u32, u32)>,
}

#[derive(Clone, Copy)]
pub(super) enum Affliction {
    Flash(f32),
    Concussion(f32),
    Emp(f32),
    Reveal(f32),
}

#[derive(Message)]
pub(super) struct Impact {
    pub target: Entity,
    pub attacker: Option<u32>,
    pub origin: Vec3,
    pub amount: u32,
    pub cause: KillCause,
    pub status: Option<Affliction>,
}

impl Impact {
    pub fn hit(target: Entity, attacker: u32, origin: Vec3, amount: u32, cause: KillCause) -> Self {
        Self {
            target,
            attacker: Some(attacker),
            origin,
            amount,
            cause,
            status: None,
        }
    }

    pub fn world(target: Entity, amount: u32) -> Self {
        Self {
            target,
            attacker: None,
            origin: Vec3::ZERO,
            amount,
            cause: KillCause::Explosive,
            status: None,
        }
    }
}

fn shielded(held: &WeaponInventory, yaw: f32, incoming: Vec3) -> bool {
    let Some((slot, _)) = held
        .owned()
        .find(|(_, weapon)| weapon.definition.0 == "weapon.riotshield_mp")
    else {
        return false;
    };
    let front = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    let dot = front.dot(incoming.normalize_or_zero());
    if slot == held.active_slot() {
        dot > 0.52
    } else {
        dot < -0.62
    }
}

#[test]
fn either_slot_protects_the_back_when_stowed_and_the_front_when_raised() {
    use crate::multiplayer::arsenal::Gun;

    let rifle = Gun::new("an94_mp").definition().unwrap();
    let shield = Gun::new("riotshield_mp").definition().unwrap();
    for order in [[&rifle, &shield], [&shield, &rifle]] {
        let mut held = WeaponInventory::default();
        for weapon in order {
            held.grant(weapon).unwrap();
        }
        held.equip_from_menu(&rifle);
        assert!(shielded(&held, 0., Vec3::Z));
        assert!(!shielded(&held, 0., Vec3::NEG_Z));
        held.equip_from_menu(&shield);
        assert!(!shielded(&held, 0., Vec3::Z));
        assert!(shielded(&held, 0., Vec3::NEG_Z));
        assert!(!shielded(&held, 0., Vec3::X));
    }
}

fn apply_affliction(soldier: &mut Soldier, status: Affliction) {
    let duration = if soldier.loadout.has_perk("tactical_mask") {
        0.12
    } else {
        1.
    };
    let state = &mut soldier.status;
    match status {
        Affliction::Flash(seconds) => state.flash = state.flash.max(seconds * duration),
        Affliction::Concussion(seconds) => {
            state.concussion = state.concussion.max(seconds * duration)
        }
        Affliction::Emp(seconds) => state.emp = state.emp.max(seconds),
        Affliction::Reveal(seconds) => {
            if !soldier.loadout.has_perk("cold_blooded") {
                state.spotted = state.spotted.max(seconds);
            }
        }
    }
}

pub(super) fn resolve(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut rules: ResMut<MatchRules>,
    mut impacts: MessageReader<Impact>,
    mut effects: MessageWriter<Effect>,
    mut feed: ResMut<KillFeed>,
    mut players: Query<(
        Entity,
        &mut Soldier,
        &Player,
        &Transform,
        &mut Vitality,
        &mut Wounds,
        &mut Recovery,
        &mut MotionFeedback,
        &WeaponInventory,
        &mut Throw,
    )>,
) {
    let dt = time.delta_secs();
    feed.0.retain_mut(|line| {
        line.remaining -= dt;
        line.remaining > 0.
    });
    if rules.phase != Phase::Playing {
        impacts.clear();
        return;
    }
    for (_, mut soldier, _, _, mut life, mut wounds, mut recovery, ..) in &mut players {
        soldier.hit_marker = (soldier.hit_marker - 5. * dt).max(0.);
        soldier.damage_flash = (soldier.damage_flash - 1.8 * dt).max(0.);
        let state = &mut soldier.status;
        for timer in [
            &mut state.flash,
            &mut state.concussion,
            &mut state.emp,
            &mut state.spotted,
            &mut state.radar,
            &mut state.counter_radar,
            &mut state.satellite,
        ] {
            *timer = (*timer - dt).max(0.);
        }
        if health(&life) == 0 {
            continue;
        }
        wounds.alive_seconds += dt;
        recovery.age += dt;
        if !rules.settings.hardcore && recovery.age >= 5. && health(&life) < life.maximum() {
            wounds.healing += dt * life.maximum() as f32;
            let whole = wounds.healing.trunc() as u32;
            wounds.healing -= whole as f32;
            let _ = life.regenerate(whole);
            if health(&life) == life.maximum() {
                wounds.attackers.clear();
            }
        }
    }
    for impact in impacts.read() {
        let Ok((
            entity,
            mut soldier,
            player,
            pose,
            mut life,
            mut wounds,
            mut recovery,
            mut feedback,
            held,
            mut hand,
        )) = players.get_mut(impact.target)
        else {
            continue;
        };
        let id = soldier.id;
        let before = health(&life);
        if before == 0 || !rules.can_damage(impact.attacker, id) {
            continue;
        }
        let incoming = impact.origin - pose.translation;
        if (impact.cause == KillCause::Streak && wounds.alive_seconds < 3.)
            || matches!(
                impact.cause,
                KillCause::Gun | KillCause::Headshot | KillCause::Axe | KillCause::Melee
            ) && shielded(held, player.yaw, incoming)
        {
            continue;
        }
        if let Some(status) = impact.status {
            apply_affliction(&mut soldier, status);
        }
        if impact.amount == 0 {
            continue;
        }
        let amount = if impact.attacker.is_some()
            && impact.cause == KillCause::Explosive
            && soldier.loadout.has_perk("flak_jacket")
        {
            (impact.amount as f32 * 0.35).ceil() as u32
        } else {
            impact.amount
        };
        let Ok(damage) = ResolvedDamage::new(amount) else {
            continue;
        };
        if life.apply(damage).is_err() {
            continue;
        }
        recovery.age = 0.;
        wounds.healing = 0.;
        let flinch = if soldier.perk(&rules, "toughness") {
            0.25
        } else {
            1.
        };
        let direction = (Quat::from_rotation_y(-player.yaw) * incoming).normalize_or_zero();
        feedback.damage(Vec2::new(-2.5, 4. * direction.x) * flinch);
        soldier.damage_flash = 1.;
        effects.write(Effect::Blood {
            position: pose.translation,
            direction: -incoming.normalize_or_zero(),
        });
        let attacker = impact.attacker.filter(|source| *source != id);
        let remaining = health(&life);
        let mut supplies = None;
        if remaining == 0 {
            let position = feet(player, pose);
            // The accepted lethal hit can end the round or match. Settle its
            // assists while scoring is still open, before kill changes phase.
            for (helper, damage) in wounds.attackers.drain(..) {
                if Some(helper) != attacker
                    && rules.player(helper).is_some_and(|p| p.team != soldier.team)
                {
                    rules.damage_assist(helper, 100 * damage / life.maximum());
                }
            }
            if rules.kill(impact.attacker, id, position, impact.cause) {
                hand.interrupt(&mut commands, &mut soldier, pose.translation);
                soldier.killer = attacker;
                soldier.respawn = 1.5;
                soldier.status.remote = None;
                commands
                    .entity(entity)
                    .insert((Visibility::Hidden, ColliderDisabled));
                if feed.0.len() == 5 {
                    feed.0.remove(0);
                }
                feed.0.push(Elimination {
                    killer: attacker,
                    victim: id,
                    cause: impact.cause,
                    remaining: 5.,
                });
                if !rules.mode.party() {
                    super::equipment::drop_kit(&mut commands, &soldier, held, position);
                    supplies = Some(position);
                }
            }
        } else if let Some(source) = attacker {
            let dealt = before.saturating_sub(remaining);
            if let Some((_, total)) = wounds
                .attackers
                .iter_mut()
                .find(|(helper, _)| *helper == source)
            {
                *total += dealt;
            } else {
                wounds.attackers.push((source, dealt));
            }
        }
        if let Some(source) = attacker
            && let Some((_, mut attacker, ..)) =
                players.iter_mut().find(|(_, s, ..)| s.id == source)
        {
            attacker.hit_marker = 1.;
            if let Some(position) = supplies
                && attacker.loadout.has_perk("scavenger")
            {
                super::equipment::drop_supplies(&mut commands, id, position);
            }
        }
    }
}

#[cfg(test)]
mod scoring_tests {
    use super::*;
    use crate::multiplayer::{
        combat::{Battle, players::Pawn},
        rules::Mode,
    };
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn final_kill_credits_damage_assists_before_closing_the_round_or_match() {
        for (mode, phase) in [
            (Mode::TeamDeathmatch, Phase::Finished),
            (Mode::SearchAndDestroy, Phase::Intermission),
            (Mode::FreeForAll, Phase::Finished),
        ] {
            let mut rules = MatchRules::new(mode, &[]);
            if phase == Phase::Finished {
                rules.settings.score_limit = 1;
            }
            let mut world = World::new();
            world.insert_resource(Time::<Fixed>::from_hz(60.));
            world.init_resource::<Messages<Impact>>();
            world.init_resource::<Messages<Effect>>();
            world.init_resource::<KillFeed>();
            let battle = Battle {
                tuning: default(),
                headless: true,
                tick: 0,
            };
            let [_, victim, _] = [0, 1, 2].map(|id| {
                let team = u8::from(mode.team_based() && id == 1);
                assert!(rules.join(id, team));
                world
                    .spawn(Pawn::new(
                        &battle,
                        id,
                        format!("P{id}"),
                        team,
                        Vec3::ZERO,
                        0.,
                        default(),
                        false,
                    ))
                    .id()
            });
            world.insert_resource(rules);
            // A rejected attacker must not consume the wounds. The finisher
            // also dealt earlier damage and hits the same target twice.
            for (id, amount) in [(0, 10), (2, 40), (99, 100), (0, 50), (0, 50)] {
                world.write_message(Impact::hit(victim, id, Vec3::ZERO, amount, KillCause::Gun));
            }
            world.run_system_once(resolve).unwrap();
            let rules = world.resource::<MatchRules>();
            assert_eq!(rules.phase, phase);
            assert_eq!(rules.players[&1].deaths, 1);
            let helper = &rules.players[&2];
            let credit = if mode.team_based() {
                assert_eq!(rules.scores[0], 1);
                (1, 25, 25, 25)
            } else {
                (0, 0, 0, 0)
            };
            assert_eq!(
                (helper.assists, helper.score, helper.xp, helper.streak),
                credit
            );
            let killer = &rules.players[&0];
            assert_eq!((killer.kills, killer.assists), (1, 0));
        }
    }
}
