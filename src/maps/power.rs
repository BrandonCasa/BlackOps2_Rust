use super::{
    assembly::{Assembly, Recipe},
    motion::Motion,
    *,
};
use crate::{
    access::ZoneAccess,
    audio::{self, SoundSource},
    environment::brushes::MapBrush,
    native_fx::Exploders,
};
use std::f32::consts::FRAC_PI_2;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            setup.in_set(SessionSetup::World),
        )
        .add_systems(
            FixedUpdate,
            (operate, move_reactor, outages).chain().in_set(UseMap),
        );
    }
}

pub(super) fn outages(
    map: Res<MapId>,
    mut commands: Commands,
    time: Res<Time>,
    mut power: ResMut<Power>,
    mut events: MessageReader<EmpPulse>,
    players: Query<&Transform, With<crate::player::Player>>,
    mut zombies: Query<(&Transform, &mut crate::enemies::Zombie)>,
) {
    let dt = time.delta_secs();
    if power.jammed != 0. || !power.outages.is_empty() {
        power.jammed = (power.jammed - dt).max(0.);
        power.outages.retain_mut(|(_, _, remaining)| {
            *remaining -= dt;
            *remaining > 0.
        });
    }
    for pulse in events.read() {
        power.outages.push((pulse.center, pulse.radius, 90.));
        if players
            .iter()
            .any(|p| p.translation.distance_squared(pulse.center) < pulse.radius.powi(2))
        {
            power.jammed = 90.;
        }
        if *map == MapId::TranZit {
            continue;
        }
        for (pose, mut zombie) in &mut zombies {
            if pose.translation.distance_squared(pulse.center) <= (600. * INCH).powi(2) {
                zombie.knockdown(20.);
                sound(&mut commands, "zmb_zombie_go_inert", pose.translation);
            }
        }
    }
}

const SWITCH_TIME: f32 = 0.3;
const CORE_TIME: f32 = 30.;

#[derive(Component)]
pub(super) struct Switch {
    pub(super) elapsed: Option<f32>,
    closing: f32,
    sound: Option<Entity>,
    core: Option<Vec3>,
}

#[derive(Component)]
struct Lever(Transform);

#[derive(Component)]
struct ReactorPart {
    origin: Vec3,
    door: bool,
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut effects: ResMut<Exploders>,
    mut brushes: Query<(Entity, &MapBrush, &mut Transform)>,
) {
    let transit = game.map == MapId::TranZit;
    if game.map == MapId::DieRise {
        effects.set(10, true);
    }
    let trigger = game.site(if transit {
        "powerswitch_buildable_trigger_power"
    } else {
        "use_elec_switch"
    });
    let mut site = UseSite::new("turn on the power");
    site.enabled = !transit;
    commands.spawn((
        SessionEntity,
        trigger.pose,
        site,
        Switch {
            elapsed: None,
            closing: 0.,
            sound: None,
            core: transit.then(|| game.site("core_mover").pose.translation),
        },
    ));
    for object in game.sites.iter() {
        if object.class() == "script_model"
            && (object.named("elec_switch")
                || object
                    .get("targetname")
                    .starts_with("powerswitch_p6_zm_buildable_pswitch_"))
        {
            let e = object.spawn(&mut commands, &game, &server);
            if transit {
                commands.entity(e).insert(Visibility::Hidden);
            }
            if object.model().ends_with("_hand") || object.model().ends_with("_body") {
                commands
                    .entity(e)
                    .insert(SwitchPart(object.model().to_owned()));
            } else {
                commands.entity(e).insert(Lever(object.pose));
            }
        } else if transit
            && (object.get("script_noteworthy") == "core_entity"
                || object.named("reactor_core_door"))
        {
            let e = match object.class() {
                "script_model" => object.spawn(&mut commands, &game, &server),
                "script_brushmodel" => {
                    let id = format!("brush.native.{}", object.id);
                    let Some((e, _, mut pose)) = brushes.iter_mut().find(|(_, b, _)| b.id == id)
                    else {
                        continue;
                    };
                    *pose = object.pose;
                    e
                }
                _ => continue,
            };
            commands.entity(e).insert(ReactorPart {
                origin: object.pose.translation,
                door: object.named("reactor_core_door"),
            });
        }
    }
}

#[derive(Component)]
struct SwitchPart(String);

fn operate(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut events: MessageReader<Activated>,
    mut power: ResMut<Power>,
    assembly: Res<Assembly>,
    mut switches: Query<(Entity, &mut Switch, &mut UseSite)>,
    mut levers: Query<(&Lever, &mut Transform, &mut Visibility)>,
    mut parts: Query<(&SwitchPart, &mut Transform, &mut Visibility), Without<Lever>>,
    mut effects: ResMut<Exploders>,
    mut access: ResMut<ZoneAccess>,
) {
    let Ok((entity, mut switch, mut site)) = switches.single_mut() else {
        return;
    };
    let Ok((lever, mut pose, mut visible)) = levers.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    switch.closing = (switch.closing - dt).max(0.);
    let transit = game.map == MapId::TranZit;
    if transit {
        let ready = assembly.built(Recipe::Switch);
        *visible = if ready || assembly.installed("p6_zm_buildable_pswitch_lever") {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for (part, _, mut vis) in &mut parts {
            *vis = if ready || assembly.installed(&part.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        site.enabled = ready && switch.elapsed.is_none();
    }
    if events.read().any(|a| a.0 == entity) && site.enabled {
        switch.elapsed = Some(0.);
        site.enabled = false;
        sound(&mut commands, "zmb_switch_flip", pose.translation);
        match game.map {
            MapId::DieRise => sound(&mut commands, "evt_poweron_front", pose.translation),
            MapId::Buried => sound(&mut commands, "zmb_poweron", pose.translation),
            _ => {}
        }
    }
    let Some(prev) = switch.elapsed else {
        return;
    };
    let elapsed = prev + dt;
    switch.elapsed = Some(elapsed);
    let fraction = Motion::linear(SWITCH_TIME).sample(elapsed);
    let turn = if power.on { 1. - fraction } else { fraction };
    pose.rotation = lever.0.rotation * Quat::from_rotation_x(-FRAC_PI_2 * turn);
    for (part, mut hand, _) in &mut parts {
        if part.0.ends_with("_hand") {
            let rest = game
                .sites
                .iter()
                .find(|s| s.class() == "script_model" && s.model() == part.0)
                .unwrap()
                .pose;
            let delta = pose.rotation * lever.0.rotation.inverse();
            hand.rotation = delta * rest.rotation;
            hand.translation = pose.translation + delta * (rest.translation - lever.0.translation);
        }
    }
    if elapsed < SWITCH_TIME {
        return;
    }
    if prev < SWITCH_TIME {
        if !power.on {
            let (name, point) = match game.map {
                MapId::DieRise => (
                    "maps/zombie/fx_zmb_pswitch_spark",
                    Transform::from_translation(Vec3::new(2886., 1296., 132.) * INCH)
                        .with_rotation(Quat::from_rotation_y(240f32.to_radians())),
                ),
                MapId::Buried => (
                    "maps/zombie/fx_zmb_pswitch_spark",
                    Transform::from_translation(
                        pose.translation + Vec3::new(0., -60., -12.) * INCH,
                    )
                    .with_rotation(pose.rotation),
                ),
                _ => (
                    "env/electrical/fx_elec_wire_spark_burst",
                    game.site("elec_switch_fx").pose,
                ),
            };
            crate::native_fx::emit(&mut commands, name, point);
            sound(&mut commands, "zmb_turn_on", pose.translation);
        }
        if let Some(core) = switch.core {
            if let Some(looping) = switch.sound.take() {
                audio::fade_out(&mut commands, looping, 0.5);
            }
            sound(&mut commands, "zmb_power_rise_start", core);
            switch.sound = Some(audio::emit_loop(
                &mut commands,
                "zmb_power_rise_loop",
                SoundSource::World(core),
            ));
            if power.on {
                sound(&mut commands, "zmb_power_off_quad", pose.translation);
            }
        }
    }
    if let Some(core) = switch.core {
        if elapsed < SWITCH_TIME + CORE_TIME {
            return;
        }
        if let Some(looping) = switch.sound.take() {
            audio::fade_out(&mut commands, looping, 0.5);
        }
        sound(&mut commands, "zmb_power_rise_stop", core);
        if !power.on {
            switch.sound = Some(audio::emit_loop(
                &mut commands,
                "zmb_power_on_loop",
                SoundSource::World(core),
            ));
        }
        switch.closing = 1.;
        site.prompt(
            if power.on {
                "turn on the power"
            } else {
                "turn off the power"
            },
            0.,
        );
    }
    power.on = !power.on;
    switch.elapsed = None;
    if power.on {
        access.set_flag(&game.content, &game.access, "power_on");
        access.set_flag(&game.content, &game.access, "electric_door");
        if game.map == MapId::DieRise {
            effects.set(10, false);
            effects.set(11, true);
        }
    } else {
        access.flags.remove("power_on");
    }
}

fn move_reactor(
    power: Res<Power>,
    switches: Query<&Switch>,
    mut parts: Query<(&ReactorPart, &mut Transform)>,
) {
    let Ok(switch) = switches.single() else {
        return;
    };
    let elapsed = switch.elapsed.unwrap_or(0.) - SWITCH_TIME;
    let fraction = Motion::linear(CORE_TIME).sample(elapsed);
    let height = 160. * INCH * if power.on { 1. - fraction } else { fraction };
    let door = -128. * INCH * Motion::linear(1.).sample(elapsed).max(switch.closing);
    for (part, mut pose) in &mut parts {
        pose.translation = part.origin + Vec3::Y * if part.door { door } else { height };
    }
}
