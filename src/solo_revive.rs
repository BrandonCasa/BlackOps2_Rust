use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::GameStep,
    interactions::InteractionRejection,
    life::*,
    origins::{PerkId, WeaponId},
    player::Player,
    player_health::{HealthUpdate, PlayerDeath, Recovery},
    weapons::WeaponInventory,
};
use bevy::prelude::*;
use std::time::Duration;

#[derive(serde::Deserialize, Clone)]
pub struct PistolRank {
    pub weapon: WeaponId,
    pub rank: u32,
}

#[derive(serde::Deserialize, Clone)]
pub struct SoloReviveProfile {
    pub perk: PerkId,
    pub seconds: f32,
    pub bleedout_seconds: f32,
    pub bleedout_poll_seconds: f32,
    pub maximum_purchases: u32,
    pub downed_weapon: WeaponId,
    pub reserve_clips: u32,
    pub pistol_ranks: Vec<PistolRank>,
    pub pistol_replace_below: u32,
    pub downed_height: f32,
    pub downed_eye: f32,
    pub downed_speed: f32,
}

#[derive(Default, Component)]
pub struct PerkInventory {
    pub owned: std::collections::BTreeSet<PerkId>,
    pub solo_purchases: u32,
    pub earned_slots: u32,
}

impl PerkInventory {
    pub fn purchase_limit(&self) -> usize {
        4 + self.earned_slots.min(4) as usize
    }
    pub fn can_buy_solo(&self, profile: &SoloReviveProfile) -> Result<(), InteractionRejection> {
        match (
            self.owned.contains(&profile.perk),
            self.solo_purchases < profile.maximum_purchases,
        ) {
            (true, _) => Err(InteractionRejection::Duplicate),
            (_, false) => Err(InteractionRejection::Unavailable),
            _ => Ok(()),
        }
    }
    pub fn buy_solo(&mut self, profile: &SoloReviveProfile) -> Result<(), InteractionRejection> {
        self.can_buy_solo(profile)?;
        self.solo_purchases += 1;
        self.owned.insert(profile.perk.clone());
        Ok(())
    }
}

#[derive(Clone, Message)]
pub struct PlayerDowned {
    pub target: Entity,
    pub attacker: Entity,
    pub episode: DownedEpisode,
}

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
#[allow(dead_code)]
pub(crate) enum ReviveMethod {
    Normal,
    QuickRevive,
    Drone,
    Staff,
}

#[derive(Message)]
pub(crate) struct RemoteRevive {
    pub player: Entity,
    pub reviver: Entity,
    pub method: ReviveMethod,
}

#[derive(Copy, Clone, Message)]
pub(crate) struct PlayerRevived {
    pub player: Entity,
    pub reviver: Entity,
    pub method: ReviveMethod,
    pub zombie_blood: bool,
}

#[derive(Component)]
pub struct SoloEpisode {
    pub remaining: f32,
    pub episode: DownedEpisode,
    clock: BleedoutClock,
    key: SelfReviveToken,
    killer: Entity,
    loan: WeaponId,
    issued: u32,
    original: WeaponInventory,
    helper: Option<(Entity, ReviveMethod)>,
}

pub(crate) fn reset(world: &mut World) {
    world.insert_resource(crate::perks::PerkEvidence::default());
    world.insert_resource(crate::player_health::HealthEvidence::default());
    world.resource_mut::<Messages<PlayerRevived>>().clear();
    world.resource_mut::<Messages<RemoteRevive>>().clear();
}
pub struct SoloRevivePlugin;

impl Plugin for SoloRevivePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<PlayerRevived>()
            .add_message::<RemoteRevive>()
            .add_message::<PlayerDowned>()
            .add_systems(
                crate::session::SessionTeardown,
                (crate::session::clear::<PlayerDowned>, reset),
            )
            .add_systems(
                FixedUpdate,
                (
                    eligibility
                        .after(crate::interactions::interact)
                        .in_set(GameStep::Interactions),
                    (begin, finish, cleanup)
                        .chain()
                        .before(HealthUpdate)
                        .in_set(GameStep::PlayerLife),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn eligibility(
    game: Res<GameDefinition>,
    mut q: Query<(&mut Vitality, &PerkInventory), With<Player>>,
) {
    for (mut h, p) in &mut q {
        if h.state() != LifeState::Standing {
            continue;
        }
        let solo = p.owned.contains(&game.solo_revive.perk) || crate::maps::has_whos_who(p);
        h.set_player_policy(if solo {
            PlayerLethalPolicy::SoloSelfRevive
        } else {
            PlayerLethalPolicy::SoloOrLastEligiblePlayer
        });
    }
}

pub(crate) fn begin(
    mut cmd: Commands,
    mut events: MessageReader<PlayerDowned>,
    game: Res<GameDefinition>,
    mut q: Query<(&mut WeaponInventory, &mut Vitality, &mut PerkInventory), With<Player>>,
) {
    let p = &game.solo_revive;
    let catalog = &game.content.weapons;
    for e in events.read() {
        let id = e.target;
        let Ok((mut guns, mut h, mut perks)) = q.get_mut(id) else {
            continue;
        };
        if crate::maps::has_whos_who(&perks) || Some(e.episode) != h.downed_episode() {
            continue;
        }
        guns.cancel_action();
        guns.set_third_slot(false, catalog);
        let selected = guns
            .owned()
            .filter_map(|(_, g)| p.pistol_ranks.iter().find(|r| r.weapon == g.definition))
            .filter(|r| r.rank > p.pistol_replace_below)
            .min_by_key(|r| std::cmp::Reverse(r.rank))
            .map(|r| &r.weapon)
            .unwrap_or(&p.downed_weapon);
        let def = catalog
            .iter()
            .find(|g| &g.id == selected)
            .expect("validated downed weapon");
        let (kit, issued) = guns.last_stand(def, p.reserve_clips, def.id == p.downed_weapon);
        let remaining = if perks.owned.contains(&p.perk) {
            p.seconds
        } else {
            f32::INFINITY
        };
        perks.owned.clear();
        let timing = BleedoutTiming::new(
            Duration::from_secs_f32(p.bleedout_seconds),
            Duration::from_secs_f32(p.bleedout_poll_seconds),
        )
        .expect("validated bleedout timing");
        cmd.entity(id).insert(SoloEpisode {
            clock: BleedoutClock::new(id, *h, timing).expect("admitted solo episode"),
            key: h
                .begin_self_revive(id, e.episode)
                .expect("Downed solo player can begin their revival"),
            killer: e.attacker,
            helper: None,
            remaining,
            episode: e.episode,
            loan: def.id.clone(),
            issued,
            original: std::mem::replace(&mut *guns, kit),
        });
    }
}

pub(crate) fn finish(
    mut cmd: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    buff: Res<crate::powerups::PowerupEffects>,
    mut requests: MessageReader<RemoteRevive>,
    mut deaths: MessageWriter<PlayerDeath>,
    mut success: MessageWriter<PlayerRevived>,
    mut q: Query<
        (
            Entity,
            &mut SoloEpisode,
            &mut Vitality,
            &mut Recovery,
            &mut WeaponInventory,
        ),
        With<Player>,
    >,
) {
    for r in requests.read() {
        if let Ok((_, mut s, ..)) = q.get_mut(r.player) {
            s.helper.get_or_insert((r.reviver, r.method));
            s.remaining = 0.;
        }
    }
    for (id, mut s, mut h, mut recovery, mut guns) in &mut q {
        if Some(s.episode) != h.downed_episode() {
            continue;
        }
        s.remaining = (s.remaining - time.delta_secs()).max(0.);
        match s
            .clock
            .tick(id, Some(*h), time.delta())
            .expect("Bleedout belongs to the current downed episode")
        {
            Some(_) => {
                if matches!(s.clock.expire(id, &mut h), ExpiryOutcome::Terminated { .. }) {
                    cmd.entity(id).remove::<SoloEpisode>();
                    deaths.write(PlayerDeath {
                        attacker: s.killer,
                        target: id,
                    });
                }
                continue;
            }
            None if s.remaining > 0. => continue,
            _ => (),
        }
        let hp = game.player_health.maximum;
        let restore = ReviveRestoration::new(hp, hp).expect("Source player maximum is valid");
        h.complete_self_revive(id, s.key, restore)
            .expect("Revival belongs to the current downed episode");
        let catalog = &game.content.weapons;
        let def = catalog
            .iter()
            .find(|g| g.id == s.loan)
            .expect("Downed weapon remains in the source weapon catalog");
        let spent = s.issued.saturating_sub(guns.total_ammunition(def));
        std::mem::swap(&mut *guns, &mut s.original);
        guns.debit_ammunition(def, spent);
        guns.cancel_action();
        guns.set_third_slot(false, catalog);
        *recovery = default();
        if let Some((reviver, method)) = s.helper {
            success.write(PlayerRevived {
                reviver,
                method,
                player: id,
                zombie_blood: buff.zombie_blood > 0.,
            });
        }
        cmd.entity(id).remove::<SoloEpisode>();
    }
}

fn cleanup(mut cmd: Commands, q: Query<(Entity, &SoloEpisode, &Vitality), With<Player>>) {
    for (id, s, h) in &q {
        if Some(s.episode) != h.downed_episode() {
            cmd.entity(id).remove::<SoloEpisode>();
        }
    }
}

#[test]
fn a_remote_revive_allows_buying_quick_revive_again() {
    use std::path::Path;

    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let mut game: GameDefinition = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let catalog: Catalog = crate::origins::read(Path::new("gameplay/origins/weapons.json"));
    game.content.weapons = catalog.weapons;
    let mut perks = PerkInventory::default();
    perks.buy_solo(&game.solo_revive).unwrap();
    assert!(perks.can_buy_solo(&game.solo_revive).is_err());
    let mut health = Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloSelfRevive).unwrap();
    health.apply(ResolvedDamage::new(100).unwrap()).unwrap();
    let episode = health.downed_episode().unwrap();
    let mut app = App::new();
    app.insert_resource(game)
        .init_resource::<Time<Fixed>>()
        .init_resource::<crate::powerups::PowerupEffects>()
        .add_message::<PlayerDowned>()
        .add_message::<PlayerRevived>()
        .add_message::<PlayerDeath>()
        .add_message::<RemoteRevive>()
        .add_systems(Update, (begin, finish).chain());
    let player = app
        .world_mut()
        .spawn((
            Player {
                yaw: 0.,
                pitch: 0.,
                height: 1.8,
                eye_height: 1.62,
                grounded: true,
                crouched: false,
                prone: false,
                velocity: Vec3::ZERO,
            },
            health,
            perks,
            WeaponInventory::default(),
        ))
        .id();
    app.world_mut().write_message(PlayerDowned {
        target: player,
        attacker: Entity::PLACEHOLDER,
        episode,
    });
    app.world_mut().write_message(RemoteRevive {
        player,
        reviver: Entity::PLACEHOLDER,
        method: ReviveMethod::Drone,
    });
    app.update();
    let world = app.world();
    assert_eq!(
        world.get::<Vitality>(player).unwrap().state(),
        LifeState::Standing
    );
    let perks = world.get::<PerkInventory>(player).unwrap();
    assert_eq!(perks.solo_purchases, 1);
    assert!(
        perks
            .can_buy_solo(&world.resource::<GameDefinition>().solo_revive)
            .is_ok()
    );
}
