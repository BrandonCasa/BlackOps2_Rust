//! The classic match awards. Tombstone retrieval belongs to multiplayer,
//! where the machine survives the solo cleanup.
use super::*;
use crate::{
    achievements::{Achievements, earn},
    damage::DamageApplied,
    solo_revive::PerkInventory,
};
use std::collections::BTreeSet;

pub(super) fn install(app: &mut App) {
    app.init_resource::<Progress>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Progress>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            observe
                .after(GameStep::Zombies)
                .before(GameStep::Rounds)
                .run_if(in_state(GameState::Playing)),
        );
}

#[derive(Resource, Default)]
struct Progress {
    earned: BTreeSet<&'static str>,
    equipment: BTreeSet<Recipe>,
    hurt: bool,
    powered: bool,
    perks: BTreeSet<crate::origins::PerkId>,
}

fn observe(
    mut commands: Commands,
    mut progress: ResMut<Progress>,
    mut achievements: ResMut<Achievements>,
    mut damage: MessageReader<DamageApplied>,
    players: Query<(Entity, &PerkInventory), With<Player>>,
    game: Res<GameDefinition>,
    assembly: Res<Assembly>,
    power: Res<Power>,
    access: Res<ZoneAccess>,
    sleepers: Res<inert::Sleepers>,
    doors: Query<&doors::Door>,
    towers: Query<&tower::Tower>,
    buses: Query<&bus::Bus>,
    fog: Query<&fog::Fog>,
    actors: Query<&avogadro::Avogadro>,
    states: Query<&world::WorldState>,
) {
    let Ok((player, perks)) = players.single() else {
        return;
    };
    progress.hurt |= damage
        .read()
        .any(|d| d.impact.target == player && d.impact.source.id() == "avogadro");
    if let Some(recipe) = assembly.equipment
        && matches!(
            recipe,
            Recipe::Turret | Recipe::Trap | Recipe::Turbine | Recipe::Shield
        )
    {
        progress.equipment.insert(recipe);
    }
    if assembly.taken.contains(&Recipe::JetGun) {
        progress.equipment.insert(Recipe::JetGun);
    }
    progress.powered |= power.on;
    if !progress.powered {
        progress.perks.extend(perks.owned.iter().cloned());
    }

    let opened = states.single().is_ok_and(|w| w.burns == 0)
        && game
            .access
            .doors
            .iter()
            .all(|d| access.opened(&d.connection))
        && doors.iter().all(doors::Door::opened_once);
    let fog = fog.single().ok();
    for (test, id, name) in [
        (
            towers.single().is_ok_and(|t| t.complete.is_some()),
            "ZM_TRANSIT_SIDEQUEST",
            "Tower of Babble",
        ),
        (
            buses.single().is_ok_and(bus::Bus::upgraded),
            "ZM_UNDEAD_MANS_PARTY_BUS",
            "Undead Man's Party Bus",
        ),
        (
            opened,
            "ZM_DONT_FIRE_UNTIL_YOU_SEE",
            "Don't Fire Until You See",
        ),
        (
            sleepers.largest_pulse >= 10,
            "ZM_THE_LIGHTS_OF_THEIR_EYES",
            "The Lights of Their Eyes",
        ),
        (
            progress.equipment.len() >= 4,
            "ZM_STANDARD_EQUIPMENT_MAY_VARY",
            "Standard Equipment May Vary",
        ),
        (
            !progress.hurt && actors.single().is_ok_and(|a| a.defeated > 0),
            "ZM_YOU_HAVE_NO_POWER_OVER_ME",
            "You Have No Power Over Me",
        ),
        (
            fog.is_some_and(|f| f.escaped > 0),
            "ZM_I_DONT_THINK_THEY_EXIST",
            "I Don't Think They Exist",
        ),
        (
            fog.is_some_and(|f| f.portals > 0),
            "ZM_FUEL_EFFICIENT",
            "Fuel Efficient",
        ),
        (progress.perks.len() >= 2, "ZM_HAPPY_HOUR", "Happy Hour"),
    ] {
        if test && progress.earned.insert(id) {
            earn(&mut achievements, id, name);
            audio::voice(&mut commands, "earn_acheivement", player);
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let state = world.resource::<Progress>();
    result["achievements"] = serde_json::json!(state.earned);
}
