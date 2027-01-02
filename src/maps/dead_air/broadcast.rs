//! Feed the three relay coils, then bring the pirate transmitter on air.
//! All kills use normal damage attribution. The rush uses the round spawner,
//! so even an activation during intermission respects the population caps.
use super::{
    CONSOLE, RELAYS,
    stage::{self, Surface},
};
use crate::{
    GameState,
    combat_effects::{Wounds, lightning_arc},
    damage::EnemyDeath,
    gameplay::{GameStep, Session, SessionEntity, Zombie},
    hud::native::{NativeText, SafeAnchor, rect},
    life::{LifeState, Vitality},
    maps::{Activated, Power, UseMap, UseSite, sound},
    player::Player,
    rounds::Gait,
    session::SessionSetup,
};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::prelude::*;
use bevy_pbr::MeshMaterial3d;

const CHARGE: u8 = 5;
const DEFENSE: u8 = 9;
const BONUS: u32 = 3750;
const RADIUS: f32 = 6.;
const TOWER_RADIUS: f32 = 8.;
const ANTENNA: Vec3 = Vec3::new(0., 2.45, 0.);
const PANEL: Vec3 = Vec3::new(0., 1.2, 0.);

// Put the fight on the deck in front of each coil and keep the full
// circumference inside the guardrails.
fn relay_ring(base: Vec3) -> Vec3 {
    base.move_towards(Vec3::ZERO, 2.5)
}

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    Tuning([u8; 3]),
    Ready,
    Live(u8),
    Shield(u8),
}

#[derive(Component)]
struct Console;

pub(super) fn install_set(app: &mut App) {
    app.add_systems(Startup, models::build);
}

pub(super) fn install(app: &mut App) {
    jammer::install(app);
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        models::install(app);
    }
    app.insert_resource(Signal::Tuning([0; 3]))
        .add_systems(
            OnEnter(GameState::StartingSession),
            setup.in_set(SessionSetup::World),
        )
        .add_systems(
            FixedUpdate,
            (
                transmit.in_set(UseMap),
                shield.in_set(GameStep::Interactions),
                harvest.after(GameStep::Rewards).before(GameStep::Zombies),
                rush.after(GameStep::Rounds),
            )
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(Update, readout.run_if(in_state(GameState::Playing)));
}

fn transmit(
    mut commands: Commands,
    mut signal: ResMut<Signal>,
    mut session: ResMut<Session>,
    mut activated: MessageReader<Activated>,
    mut console: Query<(Entity, &mut UseSite), With<Console>>,
) {
    let Ok((entity, mut site)) = console.single_mut() else {
        return;
    };
    if !activated.read().any(|a| a.0 == entity) || *signal != Signal::Ready {
        return;
    }
    site.enabled = false;
    *signal = Signal::Live(0);
    session.pending += u32::from(DEFENSE);
    sound(&mut commands, "zmb_dig_up_radio", CONSOLE);
    sound(&mut commands, "amb_thunder_flash_2d", CONSOLE);
    for base in RELAYS {
        lightning_arc(&mut commands, entity, base + ANTENNA, CONSOLE + PANEL);
    }
}

fn rush(
    signal: Res<Signal>,
    mut session: ResMut<Session>,
    mut arrivals: Query<&mut Zombie, Added<Zombie>>,
) {
    if matches!(*signal, Signal::Live(_)) {
        let interval = std::time::Duration::from_millis(900);
        if session.spawn_timer.duration() > interval {
            session.spawn_timer.set_duration(interval);
        }
        for mut zombie in &mut arrivals {
            zombie.gait = Gait::Sprint;
        }
    }
}

fn harvest(
    mut commands: Commands,
    mut signal: ResMut<Signal>,
    power: Res<Power>,
    mut session: ResMut<Session>,
    mut deaths: MessageReader<EnemyDeath>,
    zombies: Query<&Transform, With<Zombie>>,
    mut console: Query<&mut UseSite, With<Console>>,
) {
    for death in deaths.read().filter(|d| d.0.can_supply_soul()) {
        let victim = death.0.impact.target;
        let Ok(pose) = zombies.get(victim) else {
            continue;
        };
        let position = pose.translation;
        match *signal {
            Signal::Tuning(mut charges) => {
                let Some(i) = RELAYS.iter().position(|relay| {
                    relay_ring(*relay).xz().distance_squared(position.xz()) <= RADIUS * RADIUS
                }) else {
                    continue;
                };
                if charges[i] == CHARGE {
                    continue;
                }
                charges[i] += 1;
                let tip = RELAYS[i] + ANTENNA;
                lightning_arc(&mut commands, victim, position, tip);
                if charges[i] == CHARGE {
                    lightning_arc(&mut commands, victim, tip + Vec3::Y * 18., tip);
                    sound(&mut commands, "wpn_lightningstaff_ball_explo", tip);
                } else {
                    sound(&mut commands, "zmb_squest_elec_switch", tip);
                }
                *signal = Signal::Tuning(charges);
            }
            Signal::Live(n)
                if CONSOLE.xz().distance_squared(position.xz()) <= TOWER_RADIUS * TOWER_RADIUS =>
            {
                lightning_arc(&mut commands, victim, CONSOLE + PANEL, position);
                if n + 1 == DEFENSE {
                    session.award(BONUS);
                    sound(&mut commands, "zmb_squest_oiptablet_get_reward", CONSOLE);
                    for base in RELAYS {
                        lightning_arc(&mut commands, victim, CONSOLE + PANEL, base + ANTENNA);
                    }
                    *signal = Signal::Shield(CHARGE);
                    if let Ok(mut site) = console.single_mut() {
                        jammer::invite(&mut site);
                    }
                } else {
                    *signal = Signal::Live(n + 1);
                }
            }
            Signal::Shield(n) if n < CHARGE => *signal = Signal::Shield(n + 1),
            _ => {}
        }
    }
    // Ring kills count while the dishes are dark. The last lock can come
    // after the last kill, so arm the console even on a tick without deaths.
    if power.on
        && (power.is_changed() || signal.is_changed())
        && let Signal::Tuning(charges) = *signal
        && let Ok(mut site) = console.single_mut()
    {
        if charges == [CHARGE; 3] {
            *signal = Signal::Ready;
            site.prompt("go live and summon the horde", 0.65);
        } else if power.is_changed() {
            site.hint("Charge all three relays first");
        }
    }
}

fn shield(
    mut commands: Commands,
    mut signal: ResMut<Signal>,
    player: Query<(&Transform, &Vitality), With<Player>>,
    mut zombies: Query<(Entity, &Transform, &Vitality, &mut Zombie, &mut Wounds)>,
) {
    if *signal != Signal::Shield(CHARGE) {
        return;
    }
    let Ok((pose, health)) = player.single() else {
        return;
    };
    let center = pose.translation;
    if health.state() != LifeState::Standing
        || !zombies.iter().any(|(_, t, life, z, _)| {
            life.state() == LifeState::ActorAlive
                && z.stunned <= 0.
                && z.completed_emerging()
                && center.distance_squared(t.translation) <= 2.8 * 2.8
        })
    {
        return;
    }
    *signal = Signal::Shield(0);
    sound(&mut commands, "wpn_lightningstaff_ball_explo", center);
    for (entity, t, life, mut zombie, mut wounds) in &mut zombies {
        if life.state() == LifeState::ActorAlive
            && zombie.completed_emerging()
            && center.distance_squared(t.translation) <= 7. * 7.
        {
            lightning_arc(&mut commands, entity, center, t.translation);
            wounds.electrical = wounds.electrical.max(3.);
            zombie.knockdown(3.);
        }
    }
}

fn setup(mut commands: Commands, mut signal: ResMut<Signal>) {
    *signal = Signal::Tuning([0; 3]);
    let mut site = UseSite::new("Link all three dishes first");
    site.hint = true;
    commands.spawn((
        SessionEntity,
        Console,
        Transform::from_translation(CONSOLE + PANEL),
        site,
    ));
}

#[derive(Component)]
struct Frequency;

pub(crate) fn hud(parent: &mut ChildSpawnerCommands) {
    jammer::hud(parent);
    parent
        .spawn((
            SafeAnchor::left(24.),
            rect(24., 12., 221., 42.),
            BackgroundColor(Color::srgba(0.01, 0.04, 0.06, 0.50)),
            Pickable::IGNORE,
        ))
        .with_children(|panel| {
            panel.spawn((
                Frequency,
                NativeText::new("", 16.),
                rect(10., 3., 210., 36.),
                Pickable::IGNORE,
            ));
            panel.spawn((
                Meter,
                BackgroundColor(Color::NONE),
                rect(0., 0., 3., 42.),
                Pickable::IGNORE,
            ));
        });
}

#[derive(Component)]
struct Meter;

fn readout(
    signal: Res<Signal>,
    carrier: Option<Res<super::carrier::Carrier>>,
    mut labels: Query<&mut NativeText, With<Frequency>>,
    mut meters: Query<&mut BackgroundColor, With<Meter>>,
) {
    // The HUD waits for a UI camera and can appear after the first tick.
    let Ok(mut text) = labels.single_mut() else {
        return;
    };
    if !signal.is_changed() && !text.is_added() && !carrier.as_ref().is_some_and(|c| c.is_changed())
    {
        return;
    }
    let amber = Color::srgb_u8(255, 177, 68);
    let cyan = Color::srgb_u8(60, 255, 211);
    let (label, color) = if let Some(objective) = carrier.and_then(|c| c.objective()) {
        (objective, amber)
    } else {
        match *signal {
            Signal::Tuning([w, n, e]) => (
                format!(
                    "WEST {w}/{CHARGE}    N {n}/{CHARGE}    EAST {e}/{CHARGE}\nKill in amber rings"
                ),
                amber,
            ),
            Signal::Ready => (
                "SIGNAL LOCKED   /   3 OF 3\nUse the tower console".into(),
                amber,
            ),
            Signal::Live(n) => (
                format!("ON AIR   /   {n} OF {DEFENSE}\nKill zombies in the red tower ring"),
                Color::srgb_u8(255, 66, 54),
            ),
            Signal::Shield(CHARGE) => (
                "ARC SHIELD   /   READY\nStuns zombies as they close in".into(),
                cyan,
            ),
            Signal::Shield(n) => (
                format!("ARC SHIELD   /   {n} OF {CHARGE}\nKill zombies to recharge"),
                cyan,
            ),
        }
    };
    text.value = label;
    if let Ok(mut meter) = meters.single_mut() {
        meter.0 = color;
    }
}

mod jammer;
mod models;

pub(crate) fn scoreboard(parent: &mut ChildSpawnerCommands) {
    let panels = [
        (
            "01   /   TUNE IN",
            format!(
                "Link dishes west to east.\nKill {CHARGE} zombies per ring\nto tune the signal."
            ),
            Color::srgb_u8(255, 177, 68),
        ),
        (
            "02   /   GO LIVE",
            format!(
                "Use the tower console.\nKill {DEFENSE} zombies inside the\nred ring as runners rise."
            ),
            Color::srgb_u8(255, 99, 73),
        ),
        (
            "03   /   ARC SHIELD",
            format!(
                "Earn {BONUS} points and a\nshield that stuns nearby\nzombies every {CHARGE} kills."
            ),
            Color::srgb_u8(60, 255, 211),
        ),
        (
            "TIP   /   OVERLOAD",
            "Shoot a Siren beacon\nwith the Relay-9 for\ndouble blast damage.".into(),
            Color::srgb_u8(165, 218, 255),
        ),
    ];
    for (index, (title, brief, color)) in panels.into_iter().enumerate() {
        parent
            .spawn((
                rect(index as f32 * 218., 0., 210., 141.),
                BackgroundColor(Color::linear_rgba(0., 0., 0., 0.76)),
            ))
            .with_children(|panel| {
                panel.spawn((
                    NativeText::new(title, 25.).color(color),
                    rect(14., 12., 182., 30.),
                ));
                panel.spawn((NativeText::new(brief, 22.), rect(14., 51., 182., 78.)));
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        damage::{DamageReceipt, Impact, ImpactSource},
        life::PlayerLethalPolicy,
        origins::{ContentId, DamageCategory, WeaponId},
        weapons::HitRegion,
    };

    fn zombie(world: &mut World, at: Vec3) -> Entity {
        world
            .spawn((
                Zombie::new(at, ContentId("enemy.zombie".into()), Gait::Walk),
                Transform::from_translation(at),
            ))
            .id()
    }

    #[test]
    fn a_late_hud_shows_the_current_objective_without_another_kill() {
        let mut app = App::new();
        app.insert_resource(Signal::Live(3))
            .add_systems(Update, readout);
        app.update();
        let world = app.world_mut();
        world.commands().spawn_empty().with_children(hud);
        world.flush();
        app.update();
        let world = app.world_mut();
        let text = world
            .query_filtered::<&NativeText, With<Frequency>>()
            .single(world)
            .unwrap();
        assert!(text.value.contains("ON AIR   /   3 OF 9"));
        let meter = world
            .query_filtered::<&BackgroundColor, With<Meter>>()
            .single(world)
            .unwrap();
        assert_ne!(meter.0, Color::NONE);
    }

    fn kills(app: &mut App, at: Vec3, count: u8) {
        for _ in 0..count {
            let target = zombie(app.world_mut(), at);
            app.world_mut().write_message(EnemyDeath(DamageReceipt {
                impact: Impact {
                    point: None,
                    attacker: Entity::PLACEHOLDER,
                    target,
                    source: ImpactSource::Weapon(WeaponId("weapon.c96_zm".into())),
                    category: DamageCategory::Bullet,
                    region: HitRegion::Head,
                    amount: 1,
                },
                base_amount: 1,
                lethal: true,
                points: 0,
                aimed_bullet: true,
                insta_kill: false,
            }));
        }
        app.update();
    }

    fn broadcast(powered: bool) -> App {
        let mut app = App::new();
        app.init_resource::<Session>()
            .insert_resource(Power {
                on: powered,
                ..default()
            })
            .insert_resource(Signal::Tuning([0; 3]))
            .add_message::<EnemyDeath>()
            .add_message::<Activated>()
            .add_systems(Startup, setup)
            .add_systems(Update, (transmit, shield, harvest, rush).chain());
        app
    }

    #[test]
    fn precharged_rings_wait_for_power_and_arm_without_another_kill() {
        let mut app = broadcast(false);
        for relay in RELAYS {
            kills(&mut app, relay, CHARGE);
        }
        let world = app.world_mut();
        let console = world
            .query_filtered::<Entity, With<Console>>()
            .single(world)
            .unwrap();
        let site = world.get::<UseSite>(console).unwrap();
        assert!(site.hint && site.prompt.contains("dishes"));
        let pending = world.resource::<Session>().pending;
        world.write_message(Activated(console));
        app.update();
        assert_eq!(
            *app.world().resource::<Signal>(),
            Signal::Tuning([CHARGE; 3])
        );
        app.world_mut().resource_mut::<Power>().on = true;
        app.update();
        let world = app.world();
        assert_eq!(*world.resource::<Signal>(), Signal::Ready);
        assert_eq!(world.resource::<Session>().pending, pending);
        let site = world.get::<UseSite>(console).unwrap();
        assert!(site.enabled && !site.hint && site.prompt.contains("go live"));
    }

    #[test]
    fn only_ring_kills_tune_relays_and_the_broadcast_reward_recharges_anywhere() {
        let mut app = broadcast(true);
        kills(
            &mut app,
            relay_ring(RELAYS[0]) + Vec3::Z * (RADIUS + 0.1),
            1,
        );
        let world = app.world_mut();
        let console = world
            .query_filtered::<Entity, With<Console>>()
            .single(world)
            .unwrap();
        assert!(world.get::<UseSite>(console).unwrap().hint);
        assert_eq!(*world.resource::<Signal>(), Signal::Tuning([0; 3]));
        for relay in RELAYS {
            kills(&mut app, relay + Vec3::Y, CHARGE + 1);
        }
        let world = app.world_mut();
        assert_eq!(*world.resource::<Signal>(), Signal::Ready);
        assert!(!world.get::<UseSite>(console).unwrap().hint);
        let pending = world.resource::<Session>().pending;
        world.write_message(Activated(console));
        let runner = zombie(world, CONSOLE);
        world
            .entity_mut(runner)
            .insert(Vitality::ordinary_actor(1, 1).unwrap());
        kills(&mut app, RELAYS[0], 1);
        let world = app.world();
        assert_eq!(*world.resource::<Signal>(), Signal::Live(0));
        assert_eq!(world.get::<Zombie>(runner).unwrap().gait, Gait::Sprint);
        assert_eq!(
            world.resource::<Session>().pending,
            pending + u32::from(DEFENSE)
        );
        let before = world.resource::<Session>().points;
        kills(&mut app, CONSOLE, DEFENSE);
        assert_eq!(*app.world().resource::<Signal>(), Signal::Shield(CHARGE));
        assert_eq!(app.world().resource::<Session>().points, before + 3750);
        app.world_mut().spawn((
            crate::test_support::standing_player(1.8, 1.6),
            Transform::from_translation(CONSOLE + Vec3::Z),
            Vitality::human(100, 100, 50, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
        ));
        app.update();
        assert_eq!(*app.world().resource::<Signal>(), Signal::Shield(0));
        assert!(app.world().get::<Zombie>(runner).unwrap().stunned > 0.);
        kills(&mut app, Vec3::X * 20., CHARGE);
        assert_eq!(*app.world().resource::<Signal>(), Signal::Shield(CHARGE));
        assert_eq!(app.world().resource::<Session>().points, before + 3750);
    }
}
