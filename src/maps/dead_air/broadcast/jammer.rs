//! The Jammer rides an existing walker. Keeping its ordinary movement, hit
//! regions and death route lets the round owner account for it exactly once.
use super::*;
use crate::{
    damage::{DamageQueue, Impact, ImpactSource},
    origins::DamageCategory,
    powerups::{NukeTarget, PowerupEffects},
    rounds::PopulationKind,
    weapons::HitRegion,
};

mod panel;
mod rig;

pub(super) use panel::hud;

const RADIUS: f32 = 2.8;
const PRIZE: u32 = 2500;
const MAX_STACKS: u32 = 5;
const BOOST: u32 = 15;

#[derive(Resource, Default)]
struct Trial {
    wins: u32,
    phase: Phase,
}

impl Trial {
    fn bonus(&self) -> u32 {
        BOOST * self.wins.min(MAX_STACKS)
    }
}

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Dormant,
    Seeking,
    Duel {
        host: Entity,
        remaining: f32,
        blast: Option<Volley>,
    },
}

#[derive(Clone, Copy)]
struct Volley {
    targets: [Vec3; 3],
    count: usize,
    delay: f32,
}

impl Volley {
    fn lock(player: Vec3, enemy: Vec3, enraged: bool) -> Self {
        // Lock to the deck once. The two flank strikes close off strafing
        // at low health, leaving room to run toward or away from the boss.
        let center = player.with_y(0.);
        let side = Vec3::Y.cross(player - enemy).normalize_or(Vec3::X) * 4.5;
        Self {
            targets: [center, center - side, center + side].map(|point| {
                crate::maps::dead_air::catwalks::lane(point).unwrap_or(point) + Vec3::Y * 0.055
            }),
            count: if enraged { 3 } else { 1 },
            delay: if enraged { 1.7 } else { 2. },
        }
    }

    fn centers(&self) -> &[Vec3] {
        &self.targets[..self.count]
    }

    fn hits(&self, p: Vec3) -> bool {
        self.centers()
            .iter()
            .any(|v| v.xz().distance_squared(p.xz()) <= RADIUS * RADIUS)
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Trial>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Trial>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            (
                summon.in_set(UseMap),
                fight.in_set(GameStep::Combat),
                amplify.after(GameStep::Combat).before(GameStep::Damage),
                host.after(GameStep::Rewards).before(GameStep::Zombies),
            )
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(Update, panel::display.run_if(in_state(GameState::Playing)));
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            rig::build.in_set(SessionSetup::World),
        )
        .add_systems(Update, rig::animate.run_if(in_state(GameState::Playing)));
    }
}

pub(super) fn invite(site: &mut UseSite) {
    site.prompt("summon the Jammer", 0.9);
}

fn summon(
    mut commands: Commands,
    mut trial: ResMut<Trial>,
    signal: Res<Signal>,
    mut activations: MessageReader<Activated>,
    mut console: Query<(Entity, &mut UseSite), With<Console>>,
    mut session: ResMut<Session>,
) {
    let Ok((id, mut site)) = console.single_mut() else {
        return;
    };
    if !activations.read().any(|a| a.0 == id)
        || !matches!(*signal, Signal::Shield(_))
        || !matches!(trial.phase, Phase::Dormant)
        || !site.enabled
    {
        return;
    }
    site.enabled = false;
    // Guarantee a fresh candidate even if only a crawler remains.
    session.pending += 1;
    trial.phase = Phase::Seeking;
    sound(&mut commands, "zmb_dig_up_radio", CONSOLE);
    lightning_arc(&mut commands, id, CONSOLE + PANEL, CONSOLE + Vec3::Y * 22.);
}

fn host(
    mut commands: Commands,
    mut trial: ResMut<Trial>,
    mut session: ResMut<Session>,
    effects: Res<PowerupEffects>,
    mut actors: Query<(
        Entity,
        &Transform,
        &mut Zombie,
        &mut Vitality,
        &mut PopulationKind,
        Has<NukeTarget>,
    )>,
    mut console: Query<&mut UseSite, With<Console>>,
) {
    match trial.phase {
        Phase::Dormant => {}
        Phase::Seeking => {
            // Let outstanding drops resolve before choosing a host. New
            // drops earned during the fight still work normally.
            if effects.insta_kill > 0. {
                return;
            }
            let Some((id, pose, mut actor, mut life, mut kind, _)) = actors
                .iter_mut()
                .filter(|(_, _, z, v, k, nuked)| {
                    **k == PopulationKind::Ordinary
                        && !*nuked
                        && v.state() == LifeState::ActorAlive
                        && z.completed_emerging()
                        && !z.crawler()
                })
                .max_by(|a, b| {
                    a.1.translation
                        .distance_squared(CONSOLE)
                        .total_cmp(&b.1.translation.distance_squared(CONSOLE))
                })
            else {
                return;
            };
            let base = life.maximum().saturating_mul(5).max(15_000);
            let health = (u64::from(base) * (100 + u64::from(trial.wins.min(10)) * 35) / 100)
                .min(i32::MAX as u64) as u32;
            *life = Vitality::ordinary_actor(health, health)
                .expect("positive Jammer health in native range");
            // The normal culling pass replaces distant ordinary walkers. Keep
            // this one on the deck until the player brings it down.
            *kind = PopulationKind::Special;
            actor.gait = Gait::Run;
            trial.phase = Phase::Duel {
                host: id,
                remaining: 2.25,
                blast: None,
            };
            lightning_arc(
                &mut commands,
                id,
                pose.translation + Vec3::Y * 22.,
                pose.translation,
            );
            sound(&mut commands, "amb_thunder_flash_2d", pose.translation);
        }
        Phase::Duel { host, .. } => {
            if let Ok((_, pose, _, life, _, _)) = actors.get(host) {
                if life.state() != LifeState::ActorDead {
                    return;
                }
                trial.wins = trial.wins.saturating_add(1);
                session.award(PRIZE);
                for relay in RELAYS {
                    lightning_arc(&mut commands, host, pose.translation, relay + ANTENNA);
                }
                sound(
                    &mut commands,
                    "zmb_squest_oiptablet_get_reward",
                    pose.translation,
                );
            }
            // An externally removed host reopens the challenge without a win.
            trial.phase = Phase::Dormant;
            if let Ok(mut site) = console.single_mut() {
                invite(&mut site);
            }
        }
    }
}

fn fight(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    effects: Res<PowerupEffects>,
    mut trial: ResMut<Trial>,
    mut actors: Query<(&Transform, &Vitality, &mut Zombie)>,
    player: Query<(Entity, &Transform, &Vitality), With<Player>>,
    mut damage: ResMut<DamageQueue>,
) {
    let Phase::Duel {
        host,
        mut remaining,
        mut blast,
    } = trial.phase
    else {
        return;
    };
    let (Ok((pose, life, mut enemy)), Ok((target, player, body))) =
        (actors.get_mut(host), player.single())
    else {
        return;
    };
    if life.state() != LifeState::ActorAlive {
        return;
    }
    // Match ordinary targeting. Never resume a nearly spent warning
    // beneath a player recovering from a down or Zombie Blood.
    if body.state() != LifeState::Standing || effects.zombie_blood > 0. {
        if blast.is_some() {
            trial.phase = Phase::Duel {
                host,
                remaining: 2.25,
                blast: None,
            };
        }
        return;
    }
    let enraged = life.current().is_some_and(|hp| hp <= life.maximum() / 2);
    if enraged {
        enemy.gait = Gait::Sprint;
    }
    if blast.is_none() && enemy.stunned > 0. {
        return;
    }
    remaining -= time.delta_secs();
    if remaining <= 0. {
        if let Some(volley) = blast.take() {
            for &point in volley.centers() {
                lightning_arc(&mut commands, host, point + Vec3::Y * 22., point);
            }
            let center = volley.targets[0];
            sound(&mut commands, "wpn_lightningstaff_ball_explo", center);
            crate::actions::Rumble::explosion(&mut commands, center, [0.34, 0.22, 8.]);
            // Overlapping circles always count as a single hit.
            if volley.hits(player.translation) {
                damage.0.push(Impact {
                    attacker: host,
                    target,
                    source: ImpactSource::Enemy(enemy.definition.clone()),
                    category: DamageCategory::Lightning,
                    point: Some(center),
                    region: HitRegion::None,
                    amount: if volley.count == 3 { 55 } else { 42 },
                });
            }
            remaining = if enraged { 2.1 } else { 3.6 };
        } else {
            let volley = Volley::lock(player.translation, pose.translation, enraged);
            remaining = volley.delay;
            blast = Some(volley);
            sound(&mut commands, "evt_beacon_beep", player.translation);
        }
    }
    trial.phase = Phase::Duel {
        host,
        remaining,
        blast,
    };
}

fn amplify(
    trial: Res<Trial>,
    players: Query<(), With<Player>>,
    enemies: Query<(), With<Zombie>>,
    mut damage: ResMut<DamageQueue>,
) {
    if trial.wins == 0 || damage.0.is_empty() {
        return;
    }
    let multiplier = u64::from(100 + trial.bonus());
    for hit in &mut damage.0 {
        if players.contains(hit.attacker)
            && enemies.contains(hit.target)
            && matches!(
                hit.source,
                ImpactSource::Weapon(_) | ImpactSource::Projectile(_)
            )
        {
            hit.amount =
                ((u64::from(hit.amount) * multiplier + 50) / 100).min(i32::MAX as u64) as u32;
        }
    }
}

#[cfg(test)]
mod tests;
