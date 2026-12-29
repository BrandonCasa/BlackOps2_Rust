//! Shared, immutable source fixtures. Keep mutations local to a test and
//! always build a fresh ECS world so system state never leaks between runs.
use crate::origins::{
    self, GameDefinition, WeaponDefinition, actors::ActorCatalog, weapons::Catalog,
};
use avian3d::prelude::PhysicsPlugins;
use bevy::prelude::*;
use std::{path::Path, sync::LazyLock};

pub(crate) static GAME: LazyLock<GameDefinition> =
    LazyLock::new(|| origins::read(Path::new("gameplay/origins/game.json")));
pub(crate) static AUDIO: LazyLock<GameDefinition> = LazyLock::new(|| {
    let mut game = GAME.clone();
    origins::audio::bind(&mut game, Path::new("gameplay/origins")).unwrap();
    game
});
pub(crate) static ARSENAL: LazyLock<Catalog> =
    LazyLock::new(|| origins::read(Path::new("gameplay/origins/weapons.json")));
pub(crate) static FX: LazyLock<crate::native_fx::Catalog> =
    LazyLock::new(|| origins::read(Path::new("gameplay/origins/fx_catalog.json")));
pub(crate) static ACTORS: LazyLock<ActorCatalog> =
    LazyLock::new(|| origins::read(Path::new("gameplay/origins/enemies.json")));

pub(crate) fn weapons() -> &'static [WeaponDefinition] {
    &ARSENAL.weapons
}

pub(crate) fn weapon(id: &str) -> &'static WeaponDefinition {
    weapons()
        .iter()
        .find(|w| w.id.0 == id)
        .unwrap_or_else(|| panic!("Missing test weapon {id}"))
}

pub(crate) fn armed_game() -> GameDefinition {
    let mut game = GAME.clone();
    game.content.weapons = weapons().to_vec();
    game
}

/// Matches the game's physics schedule. Call finish after adding test plugins.
pub(crate) fn physics_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::new(PostUpdate),
    ));
    app
}

pub(crate) fn fixed_physics_app() -> App {
    let mut app = physics_app();
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f32(1. / 64.),
    ));
    app.finish();
    app
}

/// Standing pose with the caller's collision and eye heights, in metres.
pub(crate) fn standing_player(height: f32, eye_height: f32) -> crate::player::Player {
    crate::player::Player {
        yaw: 0.,
        pitch: 0.,
        velocity: Vec3::ZERO,
        height,
        eye_height,
        grounded: true,
        crouched: false,
        prone: false,
    }
}
