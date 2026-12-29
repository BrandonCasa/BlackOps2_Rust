use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Session, Zombie},
    life::{DamageOutcome, ResolvedDamage, Vitality},
    origins::content::{ContentId, DamageCategory, WeaponId},
    player::Player,
    weapons::HitRegion,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

#[derive(SystemParam)]
pub(crate) struct Attribution<'w, 's> {
    players: Query<'w, 's, &'static crate::weapons::WeaponInventory, With<Player>>,
    emitters: Query<'w, 's, &'static crate::environment::support::DamageEmitter>,
    diggers: Query<'w, 's, &'static crate::environment::digging::Digger>,
    shields: Query<
        'w,
        's,
        (
            &'static Player,
            &'static Transform,
            &'static mut crate::crafting::BuildableInventory,
        ),
    >,
    positions: Query<'w, 's, &'static Transform>,
}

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
impl ImpactSource {
    pub fn id(&self) -> &str {
        match self {
            Self::Weapon(id) | Self::Projectile(id) | Self::Status(id) => &id.0,
            Self::Enemy(id) => &id.0,
            Self::Powerup => "powerup.nuke",
            Self::Fall => "hazard.fall",
            Self::Environment(id) | Self::Robot(id) | Self::Vehicle(id) => id,
            Self::OutOfBounds => "hazard.out_of_bounds",
            Self::Perk(id) => &id.0,
        }
    }
    fn is_cherry(&self, definition: &GameDefinition) -> bool {
        matches!(self, Self::Perk(id) if definition.content.perk(id).is_some_and(|perk| perk.cherry.is_some()))
    }
    fn earns_credit(&self) -> bool {
        matches!(
            self,
            Self::Weapon(_) | Self::Projectile(_) | Self::Status(_) | Self::Perk(_)
        )
    }
    pub fn player_attributed(&self) -> bool {
        self.earns_credit() || matches!(self, Self::Powerup)
    }
}
#[derive(Clone, Debug)]
pub struct Impact {
    pub point: Option<Vec3>,
    pub attacker: Entity,
    pub target: Entity,
    pub source: ImpactSource,
    pub category: DamageCategory,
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
        self.lethal && self.impact.source.earns_credit()
    }
}
#[derive(Message, Clone, Debug)]
pub struct EnemyDeath(pub DamageReceipt);
#[derive(Message, Clone, Debug)]
pub(crate) struct DamageApplied {
    pub(crate) impact: Impact,
    pub(crate) before: u32,
    pub(crate) base_amount: u32,
    pub(crate) lethal: bool,
    pub(crate) aimed_bullet: bool,
    pub(crate) insta_kill: bool,
    cherry: bool,
}
#[derive(Resource, Default)]
pub struct DamageQueue(pub Vec<Impact>);
pub struct DamagePlugin;
impl Plugin for DamagePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                |mut queue: ResMut<DamageQueue>| queue.0.clear(),
                crate::session::clear::<DamageApplied>,
                crate::session::clear::<EnemyDeath>,
            ),
        );
        app.add_message::<DamageApplied>()
            .add_message::<EnemyDeath>()
            .init_resource::<DamageQueue>()
            .add_systems(
                FixedUpdate,
                resolve
                    .in_set(GameStep::Damage)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                reward_deaths
                    .in_set(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
pub(crate) fn resolve(
    mut commands: Commands,
    mut queue: ResMut<DamageQueue>,
    mut targets: Query<(
        &mut Vitality,
        Option<&mut crate::player_health::Recovery>,
        Option<&mut crate::combat_effects::Armor>,
        Has<crate::quest_recovery::BloodRestricted>,
        Has<crate::quest_recovery::PilotLanding>,
        Option<&crate::panzer::Panzer>,
        Has<crate::portals::Transit>,
        Has<crate::robots::RobotTransit>,
        Option<&mut crate::combat_effects::Wounds>,
    )>,
    attribution: Attribution,
    enemies: Query<&Zombie>,
    definition: Res<GameDefinition>,
    mut accepted: MessageWriter<DamageApplied>,
    life_events: (
        MessageWriter<crate::player_health::PlayerDamage>,
        MessageWriter<crate::player_health::PlayerDeath>,
        MessageWriter<crate::solo_revive::PlayerDowned>,
    ),
    perks: Query<&crate::perks::PerkInventory>,
    effects: Res<crate::powerups::PowerupEffects>,
    nuked: Query<(), With<crate::powerups::NukeTarget>>,
    mut session: ResMut<crate::gameplay::Session>,
) {
    let (mut player_damage, mut player_deaths, mut downed) = life_events;
    let Attribution {
        players,
        emitters,
        diggers,
        mut shields,
        positions,
    } = attribution;
    queue
        .0
        .sort_by_key(|impact| matches!(impact.source, ImpactSource::Enemy(_)));
    for mut impact in queue.0.drain(..) {
        let sender_alive = targets
            .get(impact.attacker)
            .is_ok_and(|(v, _, _, _, _, _, _, _, _)| {
                matches!(
                    v.state(),
                    crate::life::LifeState::Standing
                        | crate::life::LifeState::Downed
                        | crate::life::LifeState::ActorAlive
                )
            });
        let valid_source = match &impact.source {
            ImpactSource::Powerup
            | ImpactSource::Weapon(_)
            | ImpactSource::Projectile(_)
            | ImpactSource::Status(_)
            | ImpactSource::Perk(_)
            | ImpactSource::Environment(_)
            | ImpactSource::OutOfBounds
            | ImpactSource::Fall => players.contains(impact.attacker),
            ImpactSource::Enemy(id) => enemies
                .get(impact.attacker)
                .is_ok_and(|z| z.definition == *id),
            ImpactSource::Robot(_) | ImpactSource::Vehicle(_) => emitters
                .get(impact.attacker)
                .is_ok_and(|e| e.matches(&impact.source)),
        };
        if (!sender_alive
            && !matches!(
                impact.source,
                ImpactSource::Projectile(_)
                    | ImpactSource::Status(_)
                    | ImpactSource::Powerup
                    | ImpactSource::Robot(_)
                    | ImpactSource::Vehicle(_)
            )
            && !(matches!(impact.source, ImpactSource::Enemy(_))
                && matches!(impact.category, DamageCategory::Explosive)))
            || !valid_source
        {
            continue;
        }
        let Ok((
            mut health,
            mut recovery,
            mut armor,
            restricted,
            pilot_landing,
            panzer,
            transit,
            robot_transit,
            mut wounds,
        )) = targets.get_mut(impact.target)
        else {
            continue;
        };
        // Later pellets and splash can still be queued after a lethal hit.
        // Ignore them before armor, ignition or disintegration can mutate the corpse.
        if health.state() == crate::life::LifeState::ActorDead {
            continue;
        }
        if transit
            || robot_transit
            || pilot_landing
            || panzer.is_some_and(|p| {
                matches!(
                    p.phase,
                    crate::panzer::PanzerPhase::Landing | crate::panzer::PanzerPhase::Hover { .. }
                )
            })
        {
            continue;
        }
        if restricted
            && (!players.contains(impact.attacker)
                || effects.zombie_blood <= 0.
                || matches!(impact.source, ImpactSource::Powerup))
        {
            continue;
        }
        let player = players.contains(impact.target);
        if player
            && matches!(impact.source, ImpactSource::Robot(_))
            && diggers.get(impact.target).is_ok_and(|d| d.helmet)
        {
            continue;
        }
        let out_of_bounds = matches!(impact.source, ImpactSource::OutOfBounds);
        if player
            && health.state() != crate::life::LifeState::Standing
            && !(out_of_bounds && health.state() == crate::life::LifeState::Downed)
        {
            continue;
        }
        if player
            && matches!(impact.source, ImpactSource::Fall)
            && perks
                .get(impact.target)
                .is_ok_and(|owned| owned.effects(&definition).any(|p| p.fall_protection))
        {
            continue;
        }
        let tank_crush = matches!(&impact.source, ImpactSource::Vehicle(id) if id == "vehicle.tank")
            && matches!(impact.category, DamageCategory::Crush);
        if player
            && matches!(impact.category, DamageCategory::Explosive)
            && perks
                .get(impact.target)
                .is_ok_and(|owned| owned.effects(&definition).any(|p| p.explosive_protection))
        {
            continue;
        }
        if player && matches!(impact.source, ImpactSource::Enemy(_)) {
            if let (Ok(attacker), Ok((body, pose, mut shield))) = (
                positions.get(impact.attacker),
                shields.get_mut(impact.target),
            ) {
                let incoming = (attacker.translation - pose.translation)
                    .with_y(0.)
                    .normalize_or_zero();
                let facing = Quat::from_rotation_y(body.yaw) * Vec3::NEG_Z;
                let dot = incoming.dot(facing);
                if shield.shield_health > 0
                    && (if shield.shield_held {
                        dot > 0.2
                    } else {
                        dot <= -0.2
                    })
                {
                    let broken = shield.damage_shield(100);
                    if shield.shield_held || broken {
                        crate::actions::Rumble::shield(
                            &mut commands,
                            pose.translation - Vec3::Y * body.height * 0.5,
                            broken,
                        );
                    }
                    continue;
                }
            }
        }
        if player
            && matches!(impact.source, ImpactSource::Enemy(_))
            && matches!(impact.category, DamageCategory::Melee)
            && recovery
                .as_mut()
                .is_some_and(|r| !r.accepts_swipe(impact.attacker))
        {
            continue;
        }
        if player && matches!(impact.source, ImpactSource::Enemy(_)) {
            // Swipe audio precedes the invulnerability check in _zm::playswipesound.
            crate::audio::emit(
                &mut commands,
                "evt_player_swiped",
                crate::audio::SoundSource::attached(impact.target),
            );
        }
        if player
            && !out_of_bounds
            && !tank_crush
            && recovery.as_ref().is_some_and(|r| r.immunity > 0.)
        {
            continue;
        }
        if player
            && definition
                .content
                .weapons
                .iter()
                .any(|weapon| weapon.id.0 == impact.source.id() && weapon.mine.is_some())
        {
            continue;
        }
        if !matches!(impact.category, DamageCategory::Melee)
            && !matches!(
                impact.source,
                ImpactSource::Weapon(_) | ImpactSource::Projectile(_) | ImpactSource::Status(_)
            )
        {
            impact.amount = (impact.amount as f64
                * definition.tuning.global_hit_multipliers[impact.region.native_index()] as f64)
                .trunc()
                .max(1.) as u32;
        }
        if player
            && (matches!(impact.category, DamageCategory::Explosive)
                || matches!(impact.source, ImpactSource::Projectile(_)))
            && health.current().is_some_and(|health| health > 75)
        {
            impact.amount = 75;
        }
        let base_amount = impact.amount;
        if panzer.is_some()
            && matches!(impact.category, DamageCategory::Ice)
            && impact.source.id().contains("staff_water")
        {
            if let Some(armor) = armor.as_mut() {
                if armor.ice_cooldown > 0. {
                    continue;
                }
                armor.ice_cooldown = 1.;
            }
            impact.amount = if impact.source.id().contains("upgraded") {
                3300
            } else {
                2050
            };
        }
        if player && impact.source.id().contains("staff_") {
            continue;
        }
        if !player
            && matches!(impact.category, DamageCategory::Fire)
            && let ImpactSource::Weapon(id) | ImpactSource::Projectile(id) = &impact.source
            && let Some((damage, burn)) = crate::combat_effects::staff_fire_damage(id, base_amount)
        {
            impact.amount = damage;
            if panzer.is_none() && let Some(wounds) = wounds.as_mut() {
                let current = health.current().unwrap_or(0);
                if id.0.contains("upgraded")
                    && base_amount > 1
                    && damage > current
                    && session.random() % 2 == 0
                {
                    wounds.disintegrate();
                    let _ = session.random();
                    impact.amount = current;
                } else if wounds.burning <= 0. {
                    wounds.ignite(impact.attacker, id.clone(), burn);
                    impact.source = ImpactSource::Status(id.clone());
                    wounds.initial_fire = Some((0.5, impact));
                    continue;
                }
            }
        }
        let armored = armor.is_some();
        if let Some(mut armor) = armor
            && !matches!(impact.source, ImpactSource::Powerup)
        {
            let shotgun = definition
                .content
                .weapons
                .iter()
                .find(|w| w.id.0 == impact.source.id())
                .is_some_and(|w| w.mechanics.weapon_class.as_deref() == Some("spread"));
            impact.amount = armor.absorb(
                &impact,
                shotgun,
                effects.insta_kill > 0. && sender_alive && players.contains(impact.attacker),
            );
        }
        let before = health.current().unwrap_or(0);
        let aimed_bullet = matches!(impact.category, DamageCategory::Bullet)
            && players
                .get(impact.attacker)
                .is_ok_and(|inventory| inventory.ads > 0.5);
        let cherry = impact.source.is_cherry(&definition);
        let insta_kill = !player
            && !armored
            && !matches!(impact.category, DamageCategory::Ice)
            && sender_alive
            && base_amount > 0
            && base_amount < before
            && effects.insta_kill > 0.
            && (matches!(
                impact.source,
                ImpactSource::Weapon(_) | ImpactSource::Projectile(_)
            ) || cherry)
            && (!nuked.contains(impact.target) || (!cherry && aimed_bullet));
        if insta_kill {
            impact.amount = before;
        }
        let Ok(amount) = ResolvedDamage::new(impact.amount) else {
            continue;
        };
        let Ok(outcome) = (if out_of_bounds {
            health.kill_human()
        } else {
            health.apply(amount)
        }) else {
            continue;
        };
        if player {
            if matches!(outcome, DamageOutcome::Ignored { .. }) {
                continue;
            }
            let terminal = matches!(outcome, DamageOutcome::HumanDied { .. });
            let after = if terminal {
                0
            } else {
                health.current().unwrap_or(0)
            };
            if let Some(recovery) = recovery.as_mut() {
                recovery.hit(before, after, health.maximum(), &definition.player_health);
            }
            player_damage.write(crate::player_health::PlayerDamage {
                impact: impact.clone(),
                before,
                after,
                terminal,
            });
            if let DamageOutcome::Downed { episode, .. } = outcome {
                downed.write(crate::solo_revive::PlayerDowned {
                    target: impact.target,
                    attacker: impact.attacker,
                    episode,
                });
            }
            if terminal {
                player_deaths.write(crate::player_health::PlayerDeath {
                    target: impact.target,
                    attacker: impact.attacker,
                });
            }
            continue;
        }
        let lethal = match outcome {
            DamageOutcome::Hurt { .. } => false,
            DamageOutcome::ActorDied { .. } => true,
            _ => {
                continue;
            }
        };
        accepted.write(DamageApplied {
            impact,
            before,
            base_amount,
            lethal,
            aimed_bullet,
            insta_kill,
            cherry,
        });
    }
}

#[test]
fn impacts_after_a_lethal_hit_cannot_damage_the_corpses_helmet() {
    use crate::combat_effects::Armor;
    use crate::environment::support::DamageEmitter;
    let game = crate::test_support::GAME.clone();
    let mut app = App::new();
    app.insert_resource(game)
        .init_resource::<DamageQueue>()
        .init_resource::<Session>()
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

impl crate::origins::Tuning {
    pub(crate) fn zombie_kill_points(&self, region: HitRegion, melee: bool) -> u32 {
        let [_, kill, head, torso, knife] = self.combat_points;
        let bonus = if melee {
            knife
        } else {
            match region {
                HitRegion::Head | HitRegion::Helmet => head,
                HitRegion::Neck => self.combat_neck_points,
                HitRegion::Torso
                | HitRegion::UpperTorso
                | HitRegion::MidTorso
                | HitRegion::LowerTorso => torso,
                _ => 0,
            }
        };
        kill.saturating_add(bonus)
    }
}

pub(crate) fn reward_deaths(
    mut applied: MessageReader<DamageApplied>,
    mut deaths: MessageWriter<EnemyDeath>,
    definition: Res<GameDefinition>,
    mut session: ResMut<Session>,
    effects: Res<crate::powerups::PowerupEffects>,
    zombies: Query<
        (
            Has<crate::powerups::NukeTarget>,
            Has<crate::panzer::Panzer>,
            Option<&crate::rounds::PopulationKind>,
        ),
        With<Zombie>,
    >,
    mut generators: ResMut<crate::generators::Generators>,
) {
    let [hit, kill, ..] = definition.tuning.combat_points;
    for applied in applied.read() {
        let impact = &applied.impact;
        let Ok((nuked, panzer, kind)) = zombies.get(impact.target) else {
            continue;
        };
        let capture = kind == Some(&crate::rounds::PopulationKind::GeneratorDefender);
        let melee = matches!(impact.category, DamageCategory::Melee);
        let credit = impact.source.earns_credit();
        let lethal = applied.lethal;
        // A nuke still emits a death, but must not spend the round's capture budget.
        let points = if !credit {
            0
        } else if capture {
            if lethal {
                generators.capture_kill_points(session.round)
            } else {
                0
            }
        } else if panzer {
            if lethal { 750 } else { 0 }
        } else if nuked {
            if !applied.cherry && applied.aimed_bullet && (!lethal || applied.insta_kill) {
                hit
            } else {
                0
            }
        } else if lethal {
            let base = if applied.cherry {
                kill
            } else {
                definition.tuning.zombie_kill_points(impact.region, melee)
            };
            base.saturating_add(if applied.insta_kill { hit } else { 0 })
        } else {
            hit
        };
        let mut points = points.saturating_mul(effects.multiplier());
        if !capture && applied.cherry && lethal && !applied.insta_kill {
            points = points.saturating_add(40);
        }
        session.award(points);
        if !lethal {
            continue;
        }
        if credit {
            session.kills = session.kills.saturating_add(1);
            if !melee && impact.region.head() {
                session.headshots = session.headshots.saturating_add(1);
                if !capture {
                    session.challenge_headshots = session.challenge_headshots.saturating_add(1);
                }
            }
        }
        deaths.write(EnemyDeath(DamageReceipt {
            impact: impact.clone(),
            base_amount: applied.base_amount,
            lethal,
            points,
            aimed_bullet: applied.aimed_bullet,
            insta_kill: applied.insta_kill,
        }));
    }
}

#[test]
fn a_nuke_cannot_spend_the_generator_defenders_round_budget() {
    use crate::rounds::{Gait, PopulationKind};
    let mut app = App::new();
    app.insert_resource(crate::test_support::GAME.clone())
        .init_resource::<Session>()
        .init_resource::<crate::generators::Generators>()
        .init_resource::<crate::powerups::PowerupEffects>()
        .add_message::<DamageApplied>()
        .add_message::<EnemyDeath>()
        .add_systems(Update, reward_deaths);
    let start = app.world().resource::<Session>().points;
    for index in 0..12 {
        let target = app
            .world_mut()
            .spawn((
                Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk),
                PopulationKind::GeneratorDefender,
            ))
            .id();
        let source = if index == 0 {
            ImpactSource::Powerup
        } else {
            ImpactSource::Weapon(WeaponId("weapon.870mcs_zm".into()))
        };
        app.world_mut().write_message(DamageApplied {
            impact: Impact {
                point: None,
                attacker: Entity::PLACEHOLDER,
                target,
                source,
                category: if index == 0 {
                    DamageCategory::Explosive
                } else {
                    DamageCategory::Bullet
                },
                region: HitRegion::Head,
                amount: 1,
            },
            before: 1,
            base_amount: 1,
            lethal: true,
            aimed_bullet: true,
            insta_kill: false,
            cherry: false,
        });
        app.update();
        let session = app.world().resource::<Session>();
        assert_eq!(session.points - start, index.min(10) * 10);
        assert_eq!(
            (
                session.kills,
                session.headshots,
                session.challenge_headshots
            ),
            (index, index, 0)
        );
    }
}
