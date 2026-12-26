//! Achievement observers read successful actions, drops and round events.
use super::*;
use crate::{
    achievements::Achievements,
    damage::EnemyDeath,
    interactions::{InteractionFocus, Usable},
    origins::InteractionAction,
    powerups::PowerupCollected,
    rounds::{RoundEnding, RoundStarted},
    stations::{Station, Stations},
};

fn earn(state: &mut Achievements, id: &str, title: &str) {
    if !state.earned.contains(id) {
        crate::achievements::earn(state, id, title);
    }
}

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Progress>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                crate::session::reset::<Progress>.in_set(SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                (goals, purchases, maze)
                    .after(GameStep::Rounds)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Resource, Default)]
struct Progress {
    resonator: u32,
    accepted: u32,
    collections: u32,
    bought_lsat: bool,
    in_maze: Option<u32>,
    rewound: Option<u32>,
}

fn goals(
    mut achievements: ResMut<Achievements>,
    mut progress: ResMut<Progress>,
    town: Res<sloth::Town>,
    layout: Res<layout::Layout>,
    quest: Res<quest::Quest>,
    machine: Res<time_bomb::TimeMachine>,
    mut mansion: ResMut<ghosts::Mansion>,
    mut deaths: MessageReader<EnemyDeath>,
    mut collected: MessageReader<PowerupCollected>,
    live: Query<(), With<crate::powerups::Pickup>>,
) {
    let bottle = collected.read().any(|p| p.0.0 == "powerup.random_perk");
    if mansion.bottle.is_some_and(|e| !live.contains(e)) {
        mansion.bottle = None;
        if bottle {
            earn(
                &mut achievements,
                "ZM_DLC3_ECTOPLASMIC_RESIDUE",
                "Ectoplasmic Residue",
            );
        }
    }
    for kill in deaths.read() {
        if kill.0.impact.source.id() == "weapon.equip_subwoofer_zm" {
            progress.resonator += 1;
            if progress.resonator == 10 {
                earn(
                    &mut achievements,
                    "ZM_DLC3_DEATH_FROM_BELOW",
                    "Death From Below",
                );
            }
        }
    }
    if town.is_changed() && town.broken.len() >= 8 {
        earn(
            &mut achievements,
            "ZM_DLC3_IM_YOUR_HUCKLEBERRY",
            "I'm Your Huckleberry",
        );
    }
    if town.is_changed() && town.sweets > 0 {
        earn(&mut achievements, "ZM_DLC3_CANDYGRAM", "Candygram");
    }
    if machine.is_changed() && machine.blasts > 0 {
        earn(
            &mut achievements,
            "ZM_DLC3_REVISIONIST_HISTORIAN",
            "Revisionist Historian",
        );
    }
    if layout.is_changed() && layout.teleported() {
        earn(
            &mut achievements,
            "ZM_DLC3_WHEN_THE_REVOLUTION_COMES",
            "When the Revolution Comes",
        );
    }
    if quest.is_changed() && quest.complete() {
        earn(&mut achievements, "ZM_DLC3_BURIED_SIDEQUEST", "Mined Games");
    }
}

fn purchases(
    mut achievements: ResMut<Achievements>,
    mut progress: ResMut<Progress>,
    account: Res<exchange::Account>,
    session: Res<Session>,
    focus: Res<InteractionFocus>,
    stations: Res<Stations>,
    walls: Query<&Usable>,
    machines: Query<&Station>,
    players: Query<&WeaponInventory, With<Player>>,
) {
    if progress.accepted == focus.accepted {
        return;
    }
    progress.accepted = focus.accepted;
    let collected = stations.collections > progress.collections;
    progress.collections = stations.collections;
    let Some(target) = focus.target else { return };
    let Ok(inventory) = players.single() else {
        return;
    };
    if walls.get(target).is_ok_and(|wall| {
        matches!(&wall.source.action, InteractionAction::Weapon {weapon,..} if weapon.0=="weapon.lsat_zm")
    }) && inventory.owned().any(|(_, w)| w.definition.0 == "weapon.lsat_zm") {
        progress.bought_lsat = true;
    }
    if !collected || !matches!(machines.get(target), Ok(Station::PackAPunch)) {
        return;
    }
    if !account.accessed && session.round == 1 {
        earn(
            &mut achievements,
            "ZM_DLC3_AWAKEN_THE_GAZEBO",
            "Awaken the Gazebo",
        );
    }
    if progress.bought_lsat
        && inventory
            .owned()
            .any(|(_, w)| w.definition.0 == "weapon.lsat_upgraded_zm")
    {
        // This misspelling is the shipped achievement ID.
        earn(
            &mut achievements,
            "ZM_DLC3_FSIRT_AGAINST_THE_WALL",
            "FSIRT Against the Wall",
        );
    }
}

fn maze(
    mut achievements: ResMut<Achievements>,
    mut progress: ResMut<Progress>,
    mut started: MessageReader<RoundStarted>,
    mut ended: MessageReader<RoundEnding>,
    mut rewinds: MessageReader<time_bomb::Rewound>,
    session: Res<Session>,
    access: Res<ZoneAccess>,
) {
    if rewinds.read().count() > 0 {
        progress.rewound = Some(session.round);
        progress.in_maze = None;
    }
    for start in started.read() {
        progress.in_maze = (start.round >= 20).then_some(start.round);
    }
    if progress.in_maze.is_some() && !access.occupied.iter().any(|zone| zone.0 == "zone.maze") {
        progress.in_maze = None;
    }
    for end in ended.read() {
        if progress.in_maze.take() == Some(end.round) && progress.rewound != Some(end.round - 1) {
            earn(
                &mut achievements,
                "ZM_DLC3_MAZED_AND_CONFUSED",
                "Mazed and Confused",
            );
        }
    }
}
