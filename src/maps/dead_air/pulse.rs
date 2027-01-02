//! Recover three storm fuses to fire a ship-wide degaussing sweep.
//! The illuminated band and the damage front share one fixed-step clock.
use super::{
    catwalks::PULSE,
    stage::{self, Surface, rig::Model},
    wings,
};
use crate::{
    GameState,
    combat_effects::lightning_arc,
    damage::{DamageQueue, Impact, ImpactSource},
    gameplay::{GameStep, Session, SessionEntity, Zombie},
    hud::native::{NativeText, rect},
    life::{LifeState, Vitality},
    maps::{Activated, UseMap, UseSite, sound},
    origins::DamageCategory,
    session::SessionSetup,
    weapons::HitRegion,
};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::prelude::*;
use bevy_pbr::MeshMaterial3d;

pub(super) const FUSES: [Vec3; 3] = [
    Vec3::new(-53.59, wings::RISE + 1.23, 6.),
    Vec3::new(53.59, 1.23 - wings::RISE, 6.),
    Vec3::new(-8., 1.23, -19.54),
];

#[derive(Component)]
struct Fuse(usize);

#[derive(Component, Default)]
struct Bank {
    loaded: u8,
    fired: Option<u32>,
}

#[derive(Component)]
struct Beam;

// Each pass can hit a target once, even if it runs alongside the wave.
#[derive(Component)]
struct Sweep {
    elapsed: f32,
    hit: bevy::ecs::entity::EntityHashSet,
}

const PASS: f32 = 2.5;
const PASSES: u32 = 3;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (operate.in_set(UseMap), sweep.in_set(GameStep::Combat))
            .run_if(in_state(GameState::Playing)),
    );
    app.add_systems(Update, status.run_if(in_state(GameState::Playing)));
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            hardware.after(setup).in_set(SessionSetup::World),
        );
    }
}

#[derive(Component)]
struct FuseCount;

pub(crate) fn scoreboard(parent: &mut ChildSpawnerCommands) {
    for (i, (title, brief)) in [
        (
            "PULSE   /   0 OF 3",
            "Find three fuses on the rails.
Fire from the stern gallery.",
        ),
        (
            "UNDERTOW",
            "Buy it on the stern gallery.
Shoot its vortex with Relay-9.",
        ),
        (
            "THE JAMMER",
            "Return to the tower after the rush.
Dodge the pink strike zones.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        parent
            .spawn((
                rect(i as f32 * 291., 310., 282., 98.),
                BackgroundColor(Color::linear_rgba(0., 0., 0., 0.76)),
            ))
            .with_children(|panel| {
                let mut header = panel.spawn((
                    NativeText::new(title, 22.).color(Color::srgb_u8(220, 192, 121)),
                    rect(14., 8., 254., 25.),
                ));
                if i == 0 {
                    header.insert(FuseCount);
                }
                panel.spawn((NativeText::new(brief, 21.), rect(14., 37., 254., 50.)));
            });
    }
}

fn status(bank: Query<Ref<Bank>>, mut labels: Query<&mut NativeText, With<FuseCount>>) {
    let (Ok(bank), Ok(mut label)) = (bank.single(), labels.single_mut()) else {
        return;
    };
    if !bank.is_changed() && !label.is_added() {
        return;
    }
    label.value = match (bank.fired, bank.loaded.count_ones()) {
        (Some(_), _) => "PULSE   /   RECHARGING".into(),
        (_, 3) => "PULSE   /   READY".into(),
        (_, n) => format!("PULSE   /   {n} OF 3"),
    };
}

fn setup(mut commands: Commands) {
    for (i, p) in FUSES.into_iter().enumerate() {
        let mut site = UseSite::new("");
        site.prompt("salvage storm fuse  [+250]", 0.35);
        commands.spawn((
            SessionEntity,
            Fuse(i),
            site,
            Transform::from_translation(p),
            Visibility::Inherited,
        ));
    }
    let mut panel = UseSite::new("");
    panel.hint("PULSE   /   Find 3 storm fuses on the outer rails");
    commands.spawn((
        SessionEntity,
        Bank::default(),
        panel,
        Transform::from_translation(PULSE),
    ));
    commands.spawn((SessionEntity, Beam, Transform::IDENTITY, Visibility::Hidden));
}

fn operate(
    mut commands: Commands,
    mut actions: MessageReader<Activated>,
    mut session: ResMut<Session>,
    mut panel: Single<(Entity, &mut Bank, &mut UseSite, Has<Sweep>)>,
    fuses: Query<&Fuse>,
) {
    let (entity, bank, site, active) = &mut *panel;
    if bank.fired.is_some_and(|round| round != session.round) && !*active {
        bank.fired = None;
        site.prompt("fire three pulse sweeps  [Free]", 0.4);
    }
    for activation in actions.read() {
        if let Ok(fuse) = fuses.get(activation.0) {
            let bit = 1 << fuse.0;
            if bank.loaded & bit != 0 {
                continue;
            }
            bank.loaded |= bit;
            let at = FUSES[fuse.0];
            session.award(250);
            lightning_arc(&mut commands, *entity, at, PULSE);
            sound(&mut commands, "zmb_squest_elec_switch", at);
            commands.entity(activation.0).despawn();
            match bank.loaded.count_ones() {
                1 => site.hint("PULSE   /   1 of 3 fuses   /   Search the outer rails"),
                2 => site.hint("PULSE   /   2 of 3 fuses   /   Search the outer rails"),
                _ => site.prompt("fire three pulse sweeps  [Free]", 0.4),
            }
        } else if activation.0 == *entity && bank.loaded == 7 && bank.fired.is_none() && !*active {
            bank.fired = Some(session.round);
            site.hint("PULSE   /   Recharging until next round");
            sound(&mut commands, "amb_thunder_flash_2d", PULSE);
            commands.entity(*entity).insert(Sweep {
                elapsed: 0.,
                hit: default(),
            });
        }
    }
}

fn sweep(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    session: Res<Session>,
    player: Single<Entity, With<crate::player::Player>>,
    mut active: Query<(Entity, &mut Sweep)>,
    mut beams: Query<(&mut Transform, &mut Visibility), With<Beam>>,
    zombies: Query<(Entity, &Transform, &Vitality, &Zombie), Without<Beam>>,
    mut damage: ResMut<DamageQueue>,
) {
    let Ok((source, mut wave)) = active.single_mut() else {
        return;
    };
    let Ok((mut pose, mut vis)) = beams.single_mut() else {
        return;
    };
    let before = wave.elapsed;
    wave.elapsed += time.delta_secs();
    let pass = (wave.elapsed / PASS) as u32;
    if pass >= PASSES {
        commands.entity(source).remove::<Sweep>();
        *vis = Visibility::Hidden;
        return;
    }
    if (before / PASS) as u32 != pass {
        wave.hit.clear();
        sound(&mut commands, "wpn_lightningstaff_ball_explo", PULSE);
    }
    // Sweep in alternating directions, starting behind the player at the stern.
    let direction = if pass.is_multiple_of(2) { 1. } else { -1. };
    let z = direction * (20. - 40. * (wave.elapsed % PASS) / PASS);
    pose.translation.z = z;
    *vis = Visibility::Inherited;
    for (target, position, life, zombie) in &zombies {
        let p = position.translation;
        if (p.z - z).abs() > 0.48
            || !zombie.completed_emerging()
            || life.state() != LifeState::ActorAlive
            || !wave.hit.insert(target)
        {
            continue;
        }
        lightning_arc(&mut commands, target, p.with_y(8.), p);
        damage.0.push(Impact {
            attacker: *player,
            target,
            point: Some(p),
            source: ImpactSource::Environment("trap.pulse".into()),
            category: DamageCategory::Lightning,
            region: HitRegion::None,
            amount: 650 + 30 * session.round,
        });
    }
}

fn hardware(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    fuses: Query<(Entity, &Fuse)>,
    beam: Single<Entity, With<Beam>>,
) {
    let mut model = Model::default();
    let end = Vec3::Y * 0.19;
    model.tube(-end, end, 0.085, 0x146ffde);
    for side in [-1., 1.] {
        let tip = end * side;
        model.tube(tip, tip * 1.5, 0.12, 0xc87530);
        for r in [1., 1.32] {
            model.hoop(tip * r, Vec3::Y, 0.12, 0.02, 0xffe47e);
        }
    }
    for x in [-0.11, 0.11] {
        model.beam(Vec3::X * x - end, Vec3::X * x + end, 0.023, 0x272035);
    }
    let fuse = Mesh3d(meshes.add(model.build()));
    let metal = MeshMaterial3d(surfaces.add(stage::surface(Color::WHITE)));
    for (entity, _) in &fuses {
        commands
            .entity(entity)
            .insert((fuse.clone(), metal.clone()));
    }

    let mut line = Model::default();
    for y in [0.07, 0.43, 0.82] {
        line.panel(Vec3::Y * y, Vec3::new(48., 0.035, 0.12), 0x13effea);
        for side in [-1., 1.] {
            let h = y - side * wings::RISE;
            line.beam(
                Vec3::new(24. * side, y, 0.),
                Vec3::new(30. * side, h, 0.),
                0.065,
                0x13effea,
            );
            line.panel(
                Vec3::new(41.9 * side, h, 0.),
                Vec3::new(23.8, 0.035, 0.12),
                0x13effea,
            );
        }
    }
    commands
        .entity(*beam)
        .insert((Mesh3d(meshes.add(line.build())), metal));
}

#[test]
fn all_fuses_unlock_three_passes_and_only_one_use_per_round() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.init_resource::<Session>()
        .init_resource::<Time<Fixed>>()
        .init_resource::<DamageQueue>()
        .add_message::<Activated>()
        .insert_resource(crate::test_support::GAME.clone())
        .init_resource::<crate::powerups::PowerupEffects>()
        .add_message::<crate::damage::DamageApplied>()
        .add_message::<crate::player_health::PlayerDamage>()
        .add_message::<crate::player_health::PlayerDeath>()
        .add_message::<crate::solo_revive::PlayerDowned>()
        .add_systems(Update, (operate, sweep, crate::damage::resolve).chain());
    let world = app.world_mut();
    world.run_system_once(setup).unwrap();
    world.spawn((
        crate::test_support::standing_player(1.8, 1.6),
        crate::weapons::WeaponInventory::default(),
        Vitality::human(
            100,
            100,
            50,
            crate::life::PlayerLethalPolicy::SoloOrLastEligiblePlayer,
        )
        .unwrap(),
    ));
    let start = Vec3::new(0., 1., 20.);
    let target = world
        .spawn((
            Zombie::new(
                start,
                crate::origins::ContentId("enemy.zombie".into()),
                crate::rounds::Gait::Walk,
            ),
            Transform::from_translation(start),
            Vitality::ordinary_actor(100, 100).unwrap(),
        ))
        .id();
    let console = world
        .query_filtered::<Entity, With<Bank>>()
        .single(world)
        .unwrap();
    let fuses: Vec<_> = world
        .query_filtered::<Entity, With<Fuse>>()
        .iter(world)
        .collect();
    let activate = |app: &mut App, e| {
        app.world_mut().write_message(Activated(e));
        app.update();
    };
    activate(&mut app, console);
    assert!(app.world().get::<Sweep>(console).is_none());
    for fuse in fuses {
        activate(&mut app, fuse);
    }
    activate(&mut app, console);
    assert!(app.world().get::<Sweep>(console).is_some());
    assert_eq!(
        app.world().get::<Vitality>(target).unwrap().state(),
        LifeState::ActorDead
    );
    app.world_mut()
        .resource_mut::<Time<Fixed>>()
        .advance_by(std::time::Duration::from_secs_f32(PASS));
    for _ in 0..PASSES {
        app.update();
    }
    activate(&mut app, console);
    assert!(app.world().get::<Sweep>(console).is_none());
    app.world_mut().resource_mut::<Session>().round += 1;
    activate(&mut app, console);
    assert!(app.world().get::<Sweep>(console).is_some());
}
