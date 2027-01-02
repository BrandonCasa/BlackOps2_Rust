//! Host-owned Station 09 drops. The fixed-size snapshot supports late joins
//! without replaying previous pickup stings or losing active team bonuses.
use super::{Survival, Survivor, Walker};
use crate::{
    assets::GameDefinition,
    life::{DamageOutcome, LifeState, ResolvedDamage, Vitality},
    maps::dead_air::salvage::{self, ALL, Effects, Salvage},
    weapons::HitRegion,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Drop {
    position: Vec3,
    remaining: f32,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct Team {
    pub(super) effects: Effects,
    drops: [Option<Drop>; 3],
    arc: Option<(u8, Vec3, Vec3)>,
    #[serde(skip)]
    kills: u32,
    #[serde(skip)]
    count: u32,
    #[serde(skip)]
    round: u32,
    #[serde(skip)]
    next: usize,
}

impl Team {
    pub(super) fn valid(&self) -> bool {
        (0. ..=1.3).contains(&self.effects.cooldown)
            && self.arc.is_none_or(|(slot, a, b)| {
                slot < 4 && a.is_finite() && b.is_finite() && a.distance_squared(b) <= 36.01
            })
            && self
                .effects
                .remaining
                .iter()
                .zip(ALL)
                .all(|(&t, kind)| (0. ..=kind.duration()).contains(&t))
            && self
                .drops
                .iter()
                .flatten()
                .all(|d| d.position.is_finite() && (0. ..=26.5).contains(&d.remaining))
    }

    pub(super) fn kill(&mut self, round: u32, region: HitRegion, feet: Vec3) -> u32 {
        if self.round != round {
            self.count = 0;
            self.round = round;
        }
        // One crate per twelve team kills, up to three per round. Cycle the
        // bonuses independently of the host's round and encounter RNG.
        self.kills += 1;
        if self.kills >= 12 && self.count < 3 && self.drops[self.next].is_none() {
            self.drops[self.next] = Some(Drop {
                position: feet + Vec3::Y * 1.016,
                remaining: 26.5,
            });
            self.kills = 0;
            self.count += 1;
            self.next = (self.next + 1) % ALL.len();
        }
        self.effects.headshot(region, 1)
    }
}

pub(super) fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut survival: ResMut<Survival>,
    mut players: Query<(Entity, &mut Survivor, &Transform, &Vitality), Without<Walker>>,
    mut enemies: Query<(Entity, &Transform, &mut Vitality), With<Walker>>,
    spatial: SpatialQuery,
) {
    if survival.over || survival.round == 0 {
        return;
    }
    let round = survival.round;
    let Some(team) = &mut survival.salvage else {
        return;
    };
    let dt = time.delta_secs();
    team.effects.tick(dt);
    for (drop, kind) in team.drops.iter_mut().zip(ALL) {
        let Some(item) = drop else { continue };
        item.remaining -= dt;
        if item.remaining <= 0. {
            *drop = None;
        } else if players.iter().any(|(_, s, pose, life)| {
            let feet = pose.translation - Vec3::Y * (s.player.height * 0.5);
            life.state() == LifeState::Standing
                && feet.distance_squared(item.position) <= 1.6256_f32.powi(2)
        }) {
            team.effects.take(kind);
            *drop = None;
        }
    }
    let field = team.effects.active(Salvage::StaticField) && team.effects.cooldown <= 0.;
    let mut candidate = None;
    let mut best = 36.;
    for (owner, mut s, pose, life) in &mut players {
        if life.state() != LifeState::Standing {
            continue;
        }
        if team.effects.active(Salvage::HotFeed)
            && let Some(gun) = s.inventory.definition(&game.content.weapons)
        {
            team.effects.rounds_supplied += salvage::top_off(&mut s.inventory, gun);
        }
        if !field {
            continue;
        }
        let from = pose.translation - Vec3::Y * 0.36;
        for (target, zombie, health) in &enemies {
            let to = zombie.translation + Vec3::Y * 0.94;
            let delta = to - from;
            if delta.length_squared() <= best
                && health.state() == LifeState::ActorAlive
                && !crate::equipment::blast_blocked(&spatial, from, delta, owner, target, |e| {
                    enemies.contains(e)
                })
            {
                best = delta.length_squared();
                candidate = Some((target, s.id, from, to));
            }
        }
    }
    if let Some((target, id, from, to)) = candidate {
        team.effects.cooldown = 1.3;
        team.effects.zaps += 1;
        team.arc = Some((id, from, to));
        let (_, _, mut health) = enemies.get_mut(target).unwrap();
        let charge = ResolvedDamage::new(250 + 18 * round).unwrap();
        if matches!(health.apply(charge), Ok(DamageOutcome::ActorDied { .. })) {
            commands.entity(target).despawn();
            survival.remaining = survival.remaining.saturating_sub(1);
        }
    } else if field {
        team.effects.cooldown = 0.1;
    }
}

pub(super) fn install(app: &mut App) {
    salvage::install_visuals(app);
    app.add_systems(PreUpdate, display);
}

fn display(
    mut commands: Commands,
    survival: Res<Survival>,
    mut effects: ResMut<Effects>,
    mut visible: Query<(Entity, &Salvage, &mut Transform, &mut Visibility)>,
    players: Query<(Entity, &Survivor), Without<Salvage>>,
    client: Option<Res<crate::multiplayer::network::Client>>,
    mut baseline: Local<bool>,
) {
    if !survival.is_changed() {
        return;
    }
    let team = survival.salvage.as_ref();
    let mut drops = team.map_or([None; 3], |team| team.drops);
    for (entity, &kind, mut pose, mut visibility) in &mut visible {
        let i = kind as usize;
        if let Some(item) = drops[i].take() {
            pose.translation = item.position;
            pose.rotation = Quat::from_rotation_y(26.5 - item.remaining);
            *visibility = if item.remaining < 4. && (item.remaining * 6.) as u32 % 2 == 0 {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        } else {
            let collected = team.is_some_and(|t| t.effects.collected[i] > effects.collected[i]);
            let burst = if collected {
                "misc/fx_zombie_powerup_grab"
            } else {
                "misc/fx_zombie_powerup_off"
            };
            crate::native_fx::emit(&mut commands, burst, *pose);
            commands.entity(entity).despawn();
        }
    }
    for (item, kind) in drops.into_iter().zip(ALL) {
        if let Some(item) = item {
            let entity = commands
                .spawn((
                    kind,
                    Transform::from_translation(item.position),
                    Visibility::Inherited,
                ))
                .id();
            crate::native_fx::attach(
                &mut commands,
                "misc/fx_zombie_powerup_on",
                entity,
                Transform::IDENTITY,
            );
        }
    }
    let Some(team) = team else {
        *effects = default();
        *baseline = false;
        return;
    };
    if *baseline {
        let local = client.as_deref().map_or(Some(0), |peer| peer.slot());
        for kind in ALL {
            let i = kind as usize;
            if team.effects.collected[i] > effects.collected[i]
                && let Some((entity, _)) = players.iter().find(|(_, s)| Some(s.id) == local)
            {
                crate::audio::emit(
                    &mut commands,
                    kind.sound(),
                    crate::audio::SoundSource::attached(entity),
                );
            }
        }
        if team.effects.zaps > effects.zaps
            && let Some((slot, from, to)) = team.arc
            && let Some((entity, _)) = players.iter().find(|(_, s)| s.id == slot)
        {
            crate::combat_effects::lightning_arc(&mut commands, entity, from, to);
        }
    }
    *baseline = true;
    *effects = team.effects.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn salvage_drop_cycle_is_bounded_and_validates_received_state() {
        let mut team = Team::default();
        for _ in 0..36 {
            assert_eq!(team.kill(1, HitRegion::Head, Vec3::ZERO), 0);
        }
        assert!(team.drops.iter().all(Option::is_some));
        team.effects.take(Salvage::Headline);
        assert_eq!(team.kill(1, HitRegion::Head, Vec3::ZERO), 150);
        team.drops[0] = None;
        for _ in 0..12 {
            team.kill(1, HitRegion::LowerTorso, Vec3::X);
        }
        assert!(team.drops[0].is_none());
        team.kill(2, HitRegion::LowerTorso, Vec3::X);
        assert_eq!(team.drops[0].unwrap().position.x, 1.);
        assert!(team.valid());
        team.effects.remaining[0] = f32::NAN;
        assert!(!team.valid());
    }

    #[test]
    fn one_crew_member_collects_and_the_team_zaps_only_one_walker() {
        let mut app = crate::test_support::fixed_physics_app();
        let game = super::super::tests::station();
        let mut team = Team::default();
        for _ in 0..12 {
            team.kill(1, HitRegion::None, Vec3::from_array(game.spawn));
        }
        let world = app.world_mut();
        world.spawn(Survivor::spawn(0, "Captain".into(), &game));
        let other = world.spawn(Survivor::spawn(1, "Mate".into(), &game)).id();
        let remote = Vec3::from_array(game.spawn_points[1]) - 5. * Vec3::X;
        let close = world
            .spawn((
                Walker::new(1),
                Transform::from_translation(remote),
                Vitality::ordinary_actor(500, 500).unwrap(),
            ))
            .id();
        world.insert_resource(game);
        world.insert_resource(Survival {
            round: 1,
            salvage: Some(team),
            ..default()
        });
        world.run_system_once(tick).unwrap();
        world.run_system_once(tick).unwrap();
        let team = world.resource::<Survival>().salvage.as_ref().unwrap();
        assert_eq!(team.effects.collected, [1, 0, 0]);
        assert_eq!(team.effects.zaps, 1);
        assert!(team.drops[0].is_none());
        assert_eq!(
            team.arc.unwrap().0,
            world.get::<Survivor>(other).unwrap().id
        );
        assert_eq!(world.get::<Vitality>(close).unwrap().current(), Some(232));
    }
}
