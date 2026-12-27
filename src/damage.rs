use crate::{
    GameState,
    assets::GameDefinition,
    combat_effects::{Armor, Wounds},
    gameplay::{GameStep, Session, Zombie},
    life::{DamageOutcome as Outcome, LifeState as State, ResolvedDamage, Vitality},
    origins::content::{ContentId, DamageCategory as Kind, WeaponId},
    panzer::{Panzer, PanzerPhase},
    player::Player,
    player_health::{HealthEvidence, PlayerDamage, PlayerDeath, Recovery},
    powerups::{NukeTarget, PowerupEffects},
    rounds::PopulationKind,
    solo_revive::{PerkInventory, PlayerDowned},
    weapons::{HitRegion, WeaponInventory},
};
use bevy::{ecs::system::SystemParam, prelude::*};

#[derive(Clone, Debug)]
pub enum ImpactSource {
    Weapon(WeaponId),
    Projectile(WeaponId),
    Status(WeaponId),
    Enemy(ContentId),
    Fall,
    Environment(String),
    Robot(String),
    Vehicle(String),
    OutOfBounds,
    Powerup,
    Perk(crate::origins::PerkId),
}
use ImpactSource as S;
impl ImpactSource {
    pub fn id(&self) -> &str {
        match self {
            S::Fall => "hazard.fall",
            S::Powerup => "powerup.nuke",
            S::OutOfBounds => "hazard.out_of_bounds",
            S::Enemy(x) => &x.0,
            S::Perk(x) => &x.0,
            S::Robot(x) | S::Environment(x) | S::Vehicle(x) => x,
            S::Status(x) | S::Projectile(x) | S::Weapon(x) => &x.0,
        }
    }
    fn cherry(&self, g: &GameDefinition) -> bool {
        let S::Perk(p) = self else { return false };
        g.content
            .perks
            .iter()
            .any(|k| k.cherry.is_some() && k.id == *p)
    }
    fn direct(&self) -> bool {
        matches!(self, S::Projectile(_) | S::Weapon(_))
    }
    fn credit(&self) -> bool {
        self.direct() || matches!(self, S::Status(_) | S::Perk(_))
    }
    pub fn player_attributed(&self) -> bool {
        self.credit() || matches!(self, S::Powerup)
    }
}

#[derive(Clone, Debug)]
pub struct Impact {
    pub point: Option<Vec3>,
    pub attacker: Entity,
    pub target: Entity,
    pub source: S,
    pub category: Kind,
    pub region: HitRegion,
    pub amount: u32,
}

#[derive(Clone, Debug)]
pub struct DamageReceipt {
    pub impact: Impact,
    pub base_amount: u32,
    pub lethal: bool,
    pub points: u32,
    pub aimed_bullet: bool,
    pub insta_kill: bool,
}

impl DamageReceipt {
    pub fn can_supply_soul(&self) -> bool {
        self.lethal && self.impact.source.credit()
    }
}

#[derive(Message, Debug, Clone)]
pub struct EnemyDeath(pub DamageReceipt);
#[derive(Message, Debug, Clone)]
pub(crate) struct DamageApplied {
    pub(crate) impact: Impact,
    pub(crate) before: u32,
    pub(crate) base_amount: u32,
    pub(crate) lethal: bool,
    pub(crate) aimed_bullet: bool,
    pub(crate) insta_kill: bool,
}

#[derive(Default, Resource)]
pub struct DamageQueue(pub Vec<Impact>);
pub struct DamagePlugin;
impl Plugin for DamagePlugin {
    fn build(&self, a: &mut App) {
        a.init_resource::<DamageQueue>()
            .add_message::<DamageApplied>()
            .add_message::<EnemyDeath>()
            .add_systems(
                crate::session::SessionTeardown,
                (
                    crate::session::clear::<DamageApplied>,
                    crate::session::clear::<EnemyDeath>,
                    |mut q: ResMut<DamageQueue>| q.0.clear(),
                ),
            )
            .add_systems(
                FixedUpdate,
                (
                    resolve.in_set(GameStep::Damage),
                    (score, reward_deaths).chain().in_set(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(SystemParam)]
pub(crate) struct Attribution<'w, 's> {
    people: Query<'w, 's, &'static WeaponInventory, With<Player>>,
    hazards: Query<'w, 's, &'static crate::environment::support::DamageEmitter>,
    dig: Query<'w, 's, &'static crate::environment::digging::Digger>,
    gear: Query<
        'w,
        's,
        (
            &'static Player,
            &'static Transform,
            &'static mut crate::crafting::BuildableInventory,
        ),
    >,
    pose: Query<'w, 's, &'static Transform>,
}

impl Attribution<'_, '_> {
    fn blocks(&mut self, h: &Impact, c: &mut Commands) -> bool {
        let Ok((p, t, mut bag)) = self.gear.get_mut(h.target) else {
            return false;
        };
        let Ok(src) = self.pose.get(h.attacker) else {
            return false;
        };
        let dir = (src.translation - t.translation)
            .with_y(0.)
            .normalize_or_zero();
        let front = (Quat::from_rotation_y(p.yaw) * Vec3::NEG_Z).dot(dir);
        let covers = if bag.shield_held {
            front > 0.2
        } else {
            front <= -0.2
        };
        if !covers || bag.shield_health == 0 {
            return false;
        }
        bag.shield_health = bag.shield_health.saturating_sub(100);
        let broken = bag.shield_health == 0;
        if broken || bag.shield_held {
            crate::actions::Rumble::shield(c, t.translation - Vec3::Y * p.height * 0.5, broken)
        }
        if broken {
            bag.shield_held = false;
            bag.owned.remove("tomb_shield_zm");
        }
        true
    }
}
pub(crate) fn resolve(
    mut c: Commands,
    mut q: ResMut<DamageQueue>,
    mut bodies: Query<(
        &mut Vitality,
        Option<&mut Recovery>,
        Option<&mut Armor>,
        Has<crate::quest_recovery::BloodRestricted>,
        Has<crate::quest_recovery::PilotLanding>,
        Option<&Panzer>,
        Has<crate::portals::Transit>,
        Has<crate::robots::RobotTransit>,
        Option<&mut Wounds>,
    )>,
    mut a: Attribution,
    zombies: Query<&Zombie>,
    g: Res<GameDefinition>,
    mut stats: ResMut<HealthEvidence>,
    mut hits: MessageWriter<DamageApplied>,
    (mut hurt, mut deaths, mut downs): (
        MessageWriter<PlayerDamage>,
        MessageWriter<PlayerDeath>,
        MessageWriter<PlayerDowned>,
    ),
    perks: Query<&PerkInventory>,
    mut log: ResMut<crate::perk_effects::EffectEvidence>,
    fx: Res<PowerupEffects>,
    marked: Query<(), With<NukeTarget>>,
    mut game: ResMut<Session>,
) {
    // Resolve player fire first so a lethal shot can cancel a queued swipe.
    q.0.sort_by_key(|h| matches!(h.source, S::Enemy(_)));
    for mut h in q.0.drain(..) {
        let (attacker, target) = (h.attacker, h.target);
        let valid = match &h.source {
            S::Enemy(k) => zombies.get(attacker).is_ok_and(|z| z.definition == *k),
            S::Vehicle(_) | S::Robot(_) => {
                a.hazards.get(attacker).is_ok_and(|v| v.matches(&h.source))
            }
            _ => a.people.contains(attacker),
        };
        if !valid {
            continue;
        }
        let alive = bodies.get(attacker).is_ok_and(|v| {
            matches!(
                v.0.state(),
                State::ActorAlive | State::Standing | State::Downed
            )
        });
        let enemy = matches!(h.source, S::Enemy(_));
        let blast = matches!(h.category, Kind::Explosive);
        let melee = matches!(h.category, Kind::Melee);
        let persistent = matches!(
            h.source,
            S::Vehicle(_) | S::Robot(_) | S::Status(_) | S::Powerup | S::Projectile(_)
        );
        if !(alive || persistent || enemy && blast) {
            continue;
        }
        let Ok((mut hp, mut recovery, mut armor, blood, landing, boss, travel, ride, wounds)) =
            bodies.get_mut(target)
        else {
            continue;
        };
        if landing
            || travel
            || ride
            || hp.state() == State::ActorDead
            || boss.is_some_and(|b| {
                matches!(b.phase, PanzerPhase::Landing | PanzerPhase::Hover { .. })
            })
        {
            continue;
        }
        if blood
            && (fx.zombie_blood <= 0.
                || !a.people.contains(attacker)
                || matches!(h.source, S::Powerup))
        {
            continue;
        }
        let human = a.people.contains(target);
        let fatal = matches!(h.source, S::OutOfBounds);
        if human {
            if matches!(h.source, S::Robot(_)) && a.dig.get(target).is_ok_and(|d| d.helmet) {
                continue;
            }
            if !(hp.state() == State::Standing || fatal && hp.state() == State::Downed) {
                stats.terminal_rejections += 1;
                continue;
            }
            if let Ok(inv) = perks.get(target) {
                let mut owned = g.content.perks.iter().filter(|p| inv.owned.contains(&p.id));
                if matches!(h.source, S::Fall) && owned.clone().any(|p| p.fall_protection) {
                    log.record(serde_json::json!({"event":"fall_protected","amount":h.amount}));
                    continue;
                }
                if blast && owned.any(|p| p.explosive_protection) {
                    log.record(
                        serde_json::json!({"event":"explosive_protected","target":target.to_bits(),
                                "amount":h.amount,"source":h.source.id()}),
                    );
                    continue;
                }
            }
            if enemy {
                if a.blocks(&h, &mut c) {
                    continue;
                }
                if melee
                    && recovery
                        .as_mut()
                        .is_some_and(|r| !r.accepts_swipe(attacker))
                {
                    stats.immunity_rejections += 1;
                    continue;
                }
                crate::audio::emit(
                    &mut c,
                    "evt_player_swiped",
                    crate::audio::SoundSource::attached(target),
                );
            }
            let crush = matches!(h.category, Kind::Crush)
                && matches!(&h.source,S::Vehicle(v) if v=="vehicle.tank");
            if !fatal && !crush && recovery.as_ref().is_some_and(|r| r.immunity > 0.) {
                stats.immunity_rejections += 1;
                continue;
            }
            if g.content
                .weapons
                .iter()
                .any(|w| w.mine.is_some() && w.id.0 == h.source.id())
            {
                continue;
            }
        }
        if !melee && !h.source.direct() && !matches!(h.source, S::Status(_)) {
            let scale = g.tuning.global_hit_multipliers[h.region.native_index()];
            h.amount = (h.amount as f64 * scale as f64).trunc().max(1.) as u32;
        }
        let before = hp.current().unwrap_or_default();
        if human && before > 75 && (blast || matches!(h.source, S::Projectile(_))) {
            h.amount = 75
        }
        let base_amount = h.amount;
        let ice = matches!(h.category, Kind::Ice);
        if ice && boss.is_some() && h.source.id().contains("staff_water") {
            if let Some(gear) = armor.as_mut() {
                if gear.ice_cooldown > 0. {
                    continue;
                }
                gear.ice_cooldown = 1.;
            }
            h.amount = if h.source.id().contains("upgraded") {
                3300
            } else {
                2050
            };
        }
        if human && h.source.id().contains("staff_") {
            continue;
        }
        if !human
            && matches!(h.category, Kind::Fire)
            && let S::Projectile(k) | S::Weapon(k) = &h.source
            && let Some((amount, burn)) = crate::combat_effects::staff_fire_damage(k, base_amount)
        {
            h.amount = amount;
            if boss.is_none()
                && let Some(mut w) = wounds
            {
                if base_amount > 1
                    && amount > before
                    && k.0.contains("upgraded")
                    && game.random() % 2 == 0
                {
                    w.disintegrate();
                    let _ = game.random();
                    h.amount = before;
                } else if w.burning <= 0. {
                    w.ignite(attacker, k.clone(), burn);
                    h.source = S::Status(k.clone());
                    w.initial_fire = Some((0.5, h));
                    continue;
                }
            }
        }
        let boosted = alive && fx.insta_kill > 0.;
        if let Some(gear) = armor.as_mut()
            && !matches!(h.source, S::Powerup)
        {
            let spread = g
                .content
                .weapons
                .iter()
                .find(|w| w.id.0 == h.source.id())
                .is_some_and(|w| w.mechanics.weapon_class.as_deref() == Some("spread"));
            h.amount = gear.absorb(&h, spread, boosted && a.people.contains(attacker));
        }
        let aimed_bullet =
            matches!(h.category, Kind::Bullet) && a.people.get(attacker).is_ok_and(|i| i.ads > 0.5);
        let cherry = h.source.cherry(&g);
        let insta_kill = boosted
            && !human
            && !ice
            && armor.is_none()
            && (1..before).contains(&base_amount)
            && (cherry || h.source.direct())
            && (!marked.contains(target) || aimed_bullet && !cherry);
        if insta_kill {
            h.amount = before
        }
        let Ok(d) = ResolvedDamage::new(h.amount) else {
            continue;
        };
        let result = if fatal { hp.kill_human() } else { hp.apply(d) };
        let Ok(out) = result else { continue };
        if !human {
            if matches!(out, Outcome::Hurt { .. } | Outcome::ActorDied { .. }) {
                hits.write(DamageApplied {
                    impact: h,
                    before,
                    base_amount,
                    aimed_bullet,
                    insta_kill,
                    lethal: matches!(out, Outcome::ActorDied { .. }),
                });
            }
            continue;
        }
        if matches!(out, Outcome::Ignored { .. }) {
            stats.terminal_rejections += 1;
            continue;
        }
        let terminal = matches!(out, Outcome::HumanDied { .. });
        let after = if terminal {
            0
        } else {
            hp.current().unwrap_or_default()
        };
        if let Some(mut r) = recovery {
            r.hit(before, after, hp.maximum(), &g.player_health);
        }
        hurt.write(PlayerDamage {
            impact: h,
            before,
            after,
            terminal,
        });
        if let Outcome::Downed { episode, .. } = out {
            downs.write(PlayerDowned {
                target,
                attacker,
                episode,
            });
        }
        if terminal {
            deaths.write(PlayerDeath { target, attacker });
        }
    }
}

fn defender(pop: &Query<&PopulationKind>, id: Entity) -> bool {
    matches!(pop.get(id), Ok(PopulationKind::GeneratorDefender))
}

fn score(
    mut inbox: MessageReader<DamageApplied>,
    mut out: MessageWriter<EnemyDeath>,
    g: Res<GameDefinition>,
    mut game: ResMut<Session>,
    fx: Res<PowerupEffects>,
    marked: Query<(), With<NukeTarget>>,
    bosses: Query<(), With<Panzer>>,
    actors: Query<(), With<Zombie>>,
    pop: Query<&PopulationKind>,
    mut generators: ResMut<crate::generators::Generators>,
) {
    let [hit, kill, head, body, knife] = g.tuning.combat_points;
    for event in inbox.read() {
        let h = &event.impact;
        let id = h.target;
        if !actors.contains(id) {
            continue;
        }
        let dead = event.lethal;
        let capture = defender(&pop, id);
        let cherry = h.source.cherry(&g);
        let credit = dead && h.source.player_attributed();
        let raw = match () {
            _ if capture && credit => generators.capture_kill_points(game.round),
            _ if capture => 0,
            _ if bosses.contains(id) => {
                if credit {
                    750
                } else {
                    0
                }
            }
            _ if !h.source.credit() => 0,
            _ if marked.contains(id) => {
                if event.aimed_bullet && !cherry && (!dead || event.insta_kill) {
                    hit
                } else {
                    0
                }
            }
            _ if !dead => hit,
            _ => {
                let extra = match h.region {
                    _ if cherry => 0,
                    _ if matches!(h.category, Kind::Melee) => knife,
                    r if r.head() => head,
                    HitRegion::Neck => g.tuning.combat_neck_points,
                    HitRegion::UpperTorso | HitRegion::LowerTorso | HitRegion::Torso => body,
                    _ => 0,
                };
                kill.saturating_add(extra)
                    .saturating_add(if event.insta_kill { hit } else { 0 })
            }
        };
        let mut points = raw.saturating_mul(fx.multiplier());
        if dead && cherry && !capture && !event.insta_kill {
            points = points.saturating_add(40)
        }
        if dead {
            out.write(EnemyDeath(DamageReceipt {
                impact: h.clone(),
                points,
                lethal: true,
                base_amount: event.base_amount,
                insta_kill: event.insta_kill,
                aimed_bullet: event.aimed_bullet,
            }));
        } else {
            game.award(points);
        }
    }
}
pub(crate) fn reward_deaths(
    mut events: MessageReader<EnemyDeath>,
    mut game: ResMut<Session>,
    pop: Query<&PopulationKind>,
) {
    for EnemyDeath(r) in events.read() {
        let h = &r.impact;
        if !h.source.credit() {
            continue;
        }
        game.kills = game.kills.saturating_add(1);
        game.award(r.points);
        if !h.region.head() || matches!(h.category, Kind::Melee) {
            continue;
        }
        game.headshots = game.headshots.saturating_add(1);
        if !defender(&pop, h.target) {
            game.challenge_headshots = game.challenge_headshots.saturating_add(1)
        }
    }
}

#[cfg(test)]
use crate::origins::content::DamageCategory;

#[test]
fn impacts_after_a_lethal_hit_cannot_damage_the_corpses_helmet() {
    use crate::combat_effects::Armor;
    use crate::environment::support::DamageEmitter;
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let mut app = App::new();
    app.insert_resource(game)
        .init_resource::<DamageQueue>()
        .init_resource::<Session>()
        .init_resource::<crate::player_health::HealthEvidence>()
        .init_resource::<crate::perk_effects::EffectEvidence>()
        .init_resource::<crate::powerups::PowerupEffects>()
        .add_message::<DamageApplied>()
        .add_message::<crate::player_health::PlayerDamage>()
        .add_message::<crate::player_health::PlayerDeath>()
        .add_message::<crate::solo_revive::PlayerDowned>()
        .add_systems(Update, resolve);
    let emitter = DamageEmitter::Vehicle("vehicle.tank".into());
    let source = emitter.source();
    let attacker = app.world_mut().spawn(emitter).id();
    let target = app
        .world_mut()
        .spawn((
            Vitality::ordinary_actor(1, 1000).unwrap(),
            Armor::panzer(1000),
        ))
        .id();
    for region in [HitRegion::Torso, HitRegion::Head] {
        app.world_mut()
            .resource_mut::<DamageQueue>()
            .0
            .push(Impact {
                point: None,
                attacker,
                target,
                source: source.clone(),
                category: DamageCategory::Crush,
                region,
                amount: 500,
            });
    }
    app.update();
    assert_eq!(
        app.world().get::<Vitality>(target).unwrap().state(),
        crate::life::LifeState::ActorDead
    );
    let armor = app.world().get::<Armor>(target).unwrap();
    assert_eq!(armor.helmet, armor.helmet_maximum);
}
