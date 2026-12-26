//! High Maintenance. The two paths share the lift puzzle, lion shots and tower.
use super::*;
use crate::{
    damage::EnemyDeath,
    environment::{
        brushes::MapBrush,
        support::{EnvironmentOwner, EnvironmentalHit, ShootableEnvironment},
    },
    gameplay::Zombie,
    movement::platforms::PlatformSupport,
    native_fx,
    projectiles::ProjectileImpact,
    solo_revive::PerkInventory,
};
use avian3d::collision::collider::contact_query;
use avian3d::prelude::{CollisionLayers, LayerMask, Sensor};

mod markers;
mod orbs;
mod pads;
mod signals;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tower>()
            .init_resource::<signals::Sequence>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    (
                        crate::session::reset::<Tower>,
                        crate::session::reset::<signals::Sequence>,
                    )
                        .in_set(SessionSetup::Prepare),
                    (markers::setup, orbs::setup, pads::setup, signals::setup)
                        .chain()
                        .in_set(SessionSetup::World),
                ),
            )
            .add_systems(crate::session::SessionTeardown, markers::restore)
            .add_systems(
                FixedUpdate,
                (
                    (
                        markers::touch,
                        markers::display,
                        orbs::refresh,
                        pads::placements,
                    )
                        .chain()
                        .after(GameStep::Movement)
                        .before(crate::interactions::SelectInteraction),
                    (orbs::use_ball, pads::load).chain().in_set(UseMap),
                    (
                        orbs::impacts,
                        orbs::count_dead,
                        pads::flings,
                        pads::animate,
                        signals::legs,
                        signals::advance,
                        signals::play,
                    )
                        .chain()
                        .after(GameStep::Rewards)
                        .before(GameStep::Zombies),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize)]
enum Stage {
    #[default]
    Power,
    Elevators,
    Dragons,
    Lions,
    Spheres,
    Launchers,
    Fireball,
    Tower,
    Reward,
    Complete,
}

#[derive(Resource, Default)]
struct Tower {
    stage: Stage,
    side: Option<Side>,
    prior: Option<Side>,
    lifts: [bool; 4],
    order: [usize; 4],
    symbols: usize,
    shot: [bool; 2],
    spun: [u8; 2],
    taken: bool,
    carrying: Option<usize>,
    corpses: usize,
    generators: [bool; 2],
    launched: usize,
    positioned: usize,
    winds: [&'static str; 4],
    strikes: usize,
    attempts: usize,
    failed_round: Option<u32>,
    leg_delay: f32,
    tiles: Vec<(&'static str, &'static str, usize, Vec3, Vec3)>,
}

impl Tower {
    fn permits(&self, side: Side) -> bool {
        self.prior != Some(side) && self.side.is_none_or(|s| s == side)
    }
}

fn target(shape: Collider) -> impl Bundle {
    (
        shape,
        Sensor,
        CollisionLayers::new(16u32, LayerMask::NONE),
        EnvironmentOwner::Quest,
        ShootableEnvironment,
    )
}

fn flash(commands: &mut Commands, pose: Transform) {
    native_fx::emit(commands, "maps/zombie_highrise/fx_highrise_sq_flash", pose);
}

fn named<'a>(game: &'a GameDefinition, label: &'a str) -> impl Iterator<Item = &'a Site> {
    game.sites.iter().filter(move |s| s.named(label))
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let Some(tower) = world.get_resource::<Tower>() else {
        return;
    };
    result["high_maintenance"] = serde_json::json!({
        "stage":tower.stage, "side":tower.side, "prior":tower.prior,
        "lifts":tower.lifts,"order":tower.order,"symbols":tower.symbols,
        "shot":tower.shot,"spun":tower.spun,"carrying":tower.carrying,
        "corpses":tower.corpses,"generators":tower.generators,
        "launched":tower.launched,"positioned":tower.positioned,
        "winds":tower.winds,"tiles":tower.tiles,"strikes":tower.strikes,
        "attempts":tower.attempts,"failed_round":tower.failed_round
    });
    let data = &mut result["high_maintenance"];
    markers::inspect(world, data);
    orbs::inspect(world, data);
    pads::inspect(world, data);
    signals::inspect(world, data);
}
