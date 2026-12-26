//! Map-specific survivor lines use the same non-repeating pools and speaker
//! reservations as weapon, perk and box dialogue.
use super::*;
use crate::life::{LifeState, Vitality};

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        respond
            .after(GameStep::Interactions)
            .before(GameStep::Combat)
            .run_if(in_state(GameState::Playing)),
    );
}

#[derive(Component)]
struct Prompts {
    announcements: Vec<u8>,
    broadcast_in: f32,
    bank: Option<Volume>,
    bank_check: f32,
    lab: Option<Volume>,
    fog: bool,
    equipped: Option<Recipe>,
    part: Option<u32>,
    attached: usize,
    jet: bool,
}

fn setup(mut commands: Commands, game: Res<GameDefinition>) {
    let lab = game.sites.iter().find(|s| {
        s.get("script_noteworthy") == "local_electric_door" && s.get("target") == "lab_secret_hatch"
    });
    commands.spawn((
        SessionEntity,
        Prompts {
            announcements: Vec::with_capacity(10),
            broadcast_in: 0.,
            bank: Some(Volume::new(game.site("zone_ban"))),
            bank_check: 0.,
            lab: lab.map(Volume::new),
            fog: false,
            equipped: None,
            part: None,
            attached: 0,
            jet: false,
        },
    ));
}

fn item(recipe: Recipe) -> Option<&'static str> {
    match recipe {
        Recipe::Turbine => Some("turbine"),
        Recipe::Shield => Some("shield"),
        Recipe::Trap => Some("trap"),
        Recipe::Turret => Some("turret"),
        Recipe::JetGun => Some("jetgun"),
        _ => None,
    }
}

fn respond(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    mut hints: Query<&mut Prompts>,
    mut towers: Query<&mut tower::Tower>,
    players: Query<(Entity, &Transform, &Vitality, &Collider), With<Player>>,
    assembly: Res<Assembly>,
    power: Res<Power>,
    mut events: MessageReader<Activated>,
    benches: Query<&assembly::Bench>,
    placed: Query<&devices::Device, Added<devices::Device>>,
    fog: Query<&fog::Fog>,
) {
    let (Ok(mut state), Ok((player, pose, life, body))) = (hints.single_mut(), players.single())
    else {
        return;
    };
    if power.on {
        state.broadcast_in -= time.delta_secs();
        if state.broadcast_in <= 0. {
            if state.announcements.is_empty() {
                state.announcements.extend(0..10);
            }
            let index = session.random() as usize % state.announcements.len();
            let line = state.announcements.swap_remove(index);
            sound(
                &mut commands,
                &format!("vox_stat_pa_generic_{line}"),
                inches(-6848., 5056., 56.),
            );
            state.broadcast_in = 12.
                + (session.random() % 3) as f32
                + if state.announcements.is_empty() {
                    1.
                } else {
                    0.
                };
        }
    } else {
        state.broadcast_in = 0.;
        state.announcements.clear();
    }
    if life.state() != LifeState::Standing {
        events.clear();
        return;
    }
    if state.bank.is_some() {
        state.bank_check -= time.delta_secs();
        if state.bank_check <= 0. {
            state.bank_check += 10.;
            if state.bank.as_ref().is_some_and(|v| v.touches(pose, body)) {
                audio::voice(&mut commands, "pap_hint", player);
                state.bank = None;
            }
        }
    }
    if state.lab.as_ref().is_some_and(|v| v.touches(pose, body)) {
        audio::voice(&mut commands, "pap_hint", player);
        state.lab = None;
    }
    if let Ok(f) = fog.single()
        && f.outside != state.fog
    {
        state.fog = f.outside;
        if f.outside || session.random() % 100 < 65 {
            audio::voice(
                &mut commands,
                if f.outside {
                    "map_in_fog"
                } else {
                    "map_out_fog"
                },
                player,
            );
        }
    }

    let mut comment = |line: &str| {
        if session.random() % 100 < 45 {
            audio::voice(&mut commands, line, player);
        }
    };
    let from_bench = events
        .read()
        .find_map(|e| benches.get(e.0).ok().map(|b| b.recipe));
    let finished_jet = assembly.taken.contains(&Recipe::JetGun);
    if assembly.equipment != state.equipped || !state.jet && finished_jet {
        let selected = if !state.jet && finished_jet {
            Some(Recipe::JetGun)
        } else {
            assembly.equipment
        };
        if let Some(recipe) = selected
            && let Some(name) = item(recipe)
        {
            let bench = from_bench == Some(recipe);
            let maxis = bench
                && recipe == Recipe::Turbine
                && towers.single_mut().is_ok_and(|mut t| t.turbine_hint());
            if !maxis {
                let source = if bench { 'b' } else { 'w' };
                comment(&format!("build_pck_{source}{name}"));
            }
        }
        state.equipped = assembly.equipment;
    }
    state.jet = finished_jet;
    if assembly.attached.len() > state.attached
        && let Some(part) = assembly.attached.last()
    {
        if matches!(part.recipe, Recipe::Plow | Recipe::Ladder | Recipe::Hatch) {
            comment("find_secret");
        } else if assembly.built(part.recipe) {
            comment("build_final");
        } else {
            comment("build_add");
        }
    }
    state.attached = assembly.attached.len();
    let part = assembly.held.iter().flatten().next().map(|p| p.source);
    if part != state.part {
        if part.is_some() {
            comment(if state.part.is_some() {
                "build_swap"
            } else {
                "build_pickup"
            });
        }
        state.part = part;
    }
    for device in &placed {
        if let Some(name) = item(device.recipe) {
            comment(&format!("build_plc_{name}"));
        }
    }
}
