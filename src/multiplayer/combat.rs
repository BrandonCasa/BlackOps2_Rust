//! Fixed-step battle simulation. Only the host adjudicates hits and objectives.
//! Human, remote and bot commands all enter the same player systems.
mod bots;
mod controls;
mod damage;
mod equipment;
mod firing;
mod motion;
mod players;
mod presentation;
mod replication;
mod streaks;
#[cfg(test)]
pub(super) mod tests;

use super::{
    LevelReady,
    arsenal::Loadout,
    network::{Client, Server},
};
use crate::{
    assets::Tuning,
    life::{LifeState, Vitality},
    origins::WeaponDefinition,
};
use bevy::prelude::*;
use controls::CommandsForTick;
pub use controls::Control;
#[cfg(feature = "dev-tools")]
pub use controls::ScriptedControl;
pub use damage::{Elimination, KillFeed};
pub(super) use equipment::Throw;
pub use motion::{MovementModifiers, step_player};
#[cfg(feature = "dev-tools")]
pub use players::{choose_class, choose_streaks, inspect_players};
pub(super) use presentation::Effect;
pub use presentation::MovementCue;
#[cfg(feature = "dev-tools")]
pub(super) use presentation::inspect_trails;

pub struct CombatPlugin {
    pub headless: bool,
}

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone, Copy)]
pub enum CombatSet {
    Roster,
    Input,
    Simulation,
    Replication,
    Presentation,
}

#[derive(Resource)]
struct Battle {
    tuning: Tuning,
    headless: bool,
    tick: u64,
}

#[derive(Component)]
pub struct LocalPlayer;

#[derive(Component)]
pub struct CombatCamera;

#[derive(Component, Clone, Copy)]
pub(super) struct Muzzle {
    pub owner: Entity,
    pub left: bool,
}

#[derive(Component)]
pub struct Soldier {
    pub id: u32,
    pub team: u8,
    pub name: String,
    pub loadout: Loadout,
    pub weapons: Vec<WeaponDefinition>,
    pub grenades: u8,
    pub tactical: u8,
    pub hit_marker: f32,
    pub damage_flash: f32,
    pub respawn: f32,
    pub killer: Option<u32>,
    status: Status,
    ghost: motion::Ghost,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Status {
    remote: Option<streaks::Remote>,
    locked: Option<u64>,
    sprint_out: f32,
    flash: f32,
    concussion: f32,
    emp: f32,
    spotted: f32,
    radar: f32,
    counter_radar: f32,
    satellite: f32,
    ghosted: bool,
}

impl Soldier {
    pub(super) fn sprint_seconds(&self, weapon: &WeaponDefinition) -> [f32; 3] {
        let mut times = weapon.mechanics.sprint_seconds;
        if self.loadout.has_perk("dexterity") {
            times[2] *= 0.5;
        }
        times
    }

    pub(super) fn hearing_range(&self, enemy: &Soldier) -> f32 {
        if enemy.loadout.has_perk("dead_silence") {
            0.
        } else if self.loadout.has_perk("awareness") {
            14.
        } else {
            6.
        }
    }

    pub fn remote_camera(&self) -> bool {
        self.status.remote.is_some()
    }

    pub fn jammed(&self) -> bool {
        (self.status.emp > 0. || self.status.counter_radar > 0.)
            && !self.loadout.has_perk("hard_wired")
    }

    pub fn reveals(&self, enemy: &Soldier) -> bool {
        !self.jammed()
            && (enemy.status.spotted > 0.
                || self.status.satellite > 0.
                || self.status.radar > 0. && !enemy.status.ghosted)
    }
}

pub fn health(vitality: &Vitality) -> u32 {
    if vitality.state() == LifeState::Standing {
        vitality.current().unwrap_or_default()
    } else {
        0
    }
}

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Battle {
            tuning: Tuning::default(),
            headless: self.headless,
            tick: 0,
        })
        .add_message::<damage::Impact>()
        .add_message::<equipment::Blast>()
        .add_message::<presentation::Effect>()
        .add_message::<crate::environment::Footstep>()
        .init_resource::<KillFeed>()
        .init_resource::<presentation::ReplicaProps>()
        .init_resource::<replication::Peers>()
        .configure_sets(
            FixedUpdate,
            (
                CombatSet::Roster,
                CombatSet::Input,
                CombatSet::Simulation,
                CombatSet::Replication,
            )
                .chain(),
        )
        .add_systems(Startup, (reserve_host, bots::load_paths))
        .add_systems(
            FixedUpdate,
            (
                advance_clock,
                (
                    replication::receive_commands,
                    players::roster,
                    players::respawn,
                )
                    .chain()
                    .run_if(not(resource_exists::<Client>)),
                replication::receive_frame.run_if(resource_exists::<Client>),
            )
                .chain()
                .in_set(CombatSet::Roster)
                .run_if(resource_exists::<LevelReady>),
        )
        .add_systems(
            FixedUpdate,
            bots::think
                .in_set(CombatSet::Input)
                .run_if(resource_exists::<LevelReady>)
                .run_if(not(resource_exists::<Client>)),
        )
        .add_systems(
            FixedUpdate,
            (
                motion::move_players,
                equipment::use_equipment,
                firing::fire,
                equipment::projectiles,
                streaks::activate,
                streaks::advance,
                equipment::deployables,
                players::objectives,
                equipment::blasts,
                damage::resolve,
                players::update_mode_weapons,
            )
                .chain()
                .in_set(CombatSet::Simulation)
                .run_if(resource_exists::<LevelReady>)
                .run_if(not(resource_exists::<Client>)),
        )
        .add_systems(
            FixedUpdate,
            (
                motion::feedback,
                replication::send_frame.run_if(resource_exists::<Server>),
                replication::send_commands.run_if(resource_exists::<Client>),
            )
                .in_set(CombatSet::Replication)
                .run_if(resource_exists::<LevelReady>),
        );
        controls::install(app, self.headless);
        if !self.headless {
            presentation::install(app);
            super::rules::install_objectives(app);
        }
    }
}

fn reserve_host(battle: Res<Battle>, server: Option<ResMut<Server>>) {
    if !battle.headless
        && let Some(mut server) = server
    {
        server.reserve_host();
    }
}

fn advance_clock(mut battle: ResMut<Battle>) {
    battle.tick = battle.tick.wrapping_add(1);
}
