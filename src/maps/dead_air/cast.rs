//! Station 09 names belong to network slots. The same exported, skinned
//! survivors are used by local view hands and co-op world models.
mod wardrobe;

use crate::assets::GameDefinition;
use bevy::prelude::*;

pub(crate) const NAMES: [&str; 4] = ["Mara Venn", "Ellis Pike", "Kit Beaumont", "Dr. June Park"];

pub(crate) fn name(slot: usize) -> &'static str {
    NAMES[slot]
}

pub(crate) fn configure(game: &mut GameDefinition) {
    let [x, y, z] = game.spawn;
    game.spawn_points = vec![
        game.spawn,
        [x - 1.75, y, z],
        [x + 1.75, y, z],
        [x, y, z + 2.],
    ];
}

pub(crate) fn install(app: &mut App) {
    if app.get_sub_app(bevy::render::RenderApp).is_none() {
        return;
    }
    wardrobe::install(app);
    #[cfg(feature = "dev-tools")]
    if std::env::var_os("ORIGINS_VALIDATOR_REPORT").is_some()
        && std::env::var("ORIGINS_VALIDATOR_CAST").as_deref() == Ok("1")
    {
        app.add_systems(OnEnter(crate::GameState::Playing), line_up);
    }
}

/// Review the same four skinned models used by the network roster.
#[cfg(feature = "dev-tools")]
fn line_up(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    if game.map != crate::maps::MapId::DeadAir {
        return;
    }
    for (slot, character) in game.map.characters().into_iter().enumerate() {
        let model = format!("c_zom_tomb_{character}_fb");
        let path = crate::assets::native_scene(&game, &model)
            .cloned()
            .unwrap_or_else(|| format!("model_export/{model}_lod0.glb#Scene0"));
        commands.spawn((
            Name::new(NAMES[slot]),
            crate::gameplay::SessionEntity,
            Outfit(slot as u8),
            crate::assets::ModelLoad::RenderOnly.root(&server, &path),
            crate::animation::SceneClips::default(),
            Transform::from_xyz((slot as f32 - 1.5) * 1.4, 0.01, 9.)
                .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)),
            Visibility::Inherited,
        ));
    }
}

#[derive(Component)]
#[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
pub(crate) struct Outfit(pub(crate) u8);

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    let mut native = [0; 4];
    let custom = wardrobe::inspect(world);
    let mut actors = world.query::<(Entity, &Outfit)>();
    for (root, slot) in actors.iter(world) {
        native[usize::from(slot.0)] +=
            crate::rendering::animated_models::surface_counts(world, root).1;
    }
    let slot = world
        .get_resource::<crate::gameplay::Session>()
        .map(|s| s.character);
    serde_json::json!({"names": NAMES, "slot": slot, "character": slot.map(name),
        "visible_source_surfaces": native, "costumes": custom,
        "roster": crate::maps::MapId::DeadAir.characters(),
        "spawns": world.get_resource::<GameDefinition>().map(|g| &g.spawn_points)})
}
