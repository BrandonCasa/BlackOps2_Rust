use super::native::{self, NativeText, SafeAnchor, rect};
use crate::{
    assets::GameDefinition,
    maps::{Assembly, DenizenAttack, MapId, Part, Profile, Recipe},
    player::Player,
};
use bevy::prelude::*;

#[derive(Component)]
enum Inventory {
    Held(usize),
    Equipment,
    Navcard,
    Part(Part),
}

#[derive(Component, Default)]
struct DisplayedIcon(String);

#[derive(Component)]
struct Scratch(u8);

pub(super) fn install(app: &mut App) {
    app.add_systems(
        Update,
        (inventory, scratches).run_if(not(crate::maps::origins_only)),
    );
}

pub(super) fn equipment(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
) {
    for index in 0..3 {
        let x = index as f32 * 50.;
        parent.spawn((
            Inventory::Held(index),
            DisplayedIcon::default(),
            SafeAnchor::left(x),
            rect(x, 574., 50., 50.),
            ImageNode::default(),
            Visibility::Hidden,
        ));
    }
    parent.spawn((
        Inventory::Equipment,
        DisplayedIcon::default(),
        SafeAnchor::right(1237.),
        rect(1237., 625., 32., 32.),
        ImageNode::default(),
        Visibility::Hidden,
    ));
    if game.map == MapId::TranZit {
        for (index, name) in [
            "fullscreen_claw_left",
            "fullscreen_claw_right",
            "fullscreen_claw_bottom",
        ]
        .into_iter()
        .enumerate()
        {
            parent.spawn((
                Scratch(index as u8),
                native::image(game, server, name),
                rect(0., 0., 1280., 720.),
                Visibility::Hidden,
                Pickable::IGNORE,
            ));
        }
    }
}

pub(super) fn scoreboard(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
) {
    use Recipe::*;
    let groups: [(&str, &[Recipe]); 4] = match game.map {
        MapId::TranZit => [
            ("Bus Upgrades", &[Plow, Ladder, Hatch]),
            ("Power & Pack-a-Punch", &[Switch, Pack]),
            ("Equipment", &[Turbine, Shield, Turret, Trap, JetGun]),
            ("Navcard", &[Table]),
        ],
        MapId::DieRise => [
            ("Elevator Key", &[Keys]),
            ("Trample Steam", &[Trample]),
            ("Sliquifier", &[Sliquifier]),
            ("Navcard", &[Table]),
        ],
        MapId::Buried => [
            ("Items", &[Keys, Booze, Candy, Chalk, Lantern]),
            ("Tower", &[Maxis, Richtofen, Tpo]),
            ("Equipment", &[Turbine, Trample, Resonator, Chopper]),
            ("Navcard", &[Table]),
        ],
        MapId::Origins => unreachable!(),
    };
    let mut parts = game.map.parts();
    parent.spawn((
        Inventory::Navcard,
        DisplayedIcon::default(),
        ImageNode::default(),
        rect(46., 196., 96., 96.),
        Visibility::Hidden,
    ));
    for ((title, recipes), (left, width)) in groups.into_iter().zip([
        (0., 162.25_f32),
        (177.25, 215.25),
        (407.5, 334.25),
        (752., 103.),
    ]) {
        parent.spawn((
            rect(left, 0., width, 32.),
            BackgroundColor(Color::linear_rgba(0., 0., 0., 0.7)),
        ));
        parent.spawn((
            rect(left, 38., width, 103.),
            BackgroundColor(Color::linear_rgba(0., 0., 0., 0.7)),
        ));
        parent.spawn((
            NativeText {
                style: "extraSmall",
                ..NativeText::new(title, 20.).color(Color::linear_rgba(1., 1., 1., 0.5))
            },
            rect(left + 4., 6., width - 4., 20.),
        ));
        let mut items: Vec<_> = parts
            .extract_if(.., |part| recipes.contains(&part.recipe))
            .collect();
        items.sort_by_key(|part| recipes.iter().position(|r| *r == part.recipe));
        let rows = if items.len() as f32 * 50. <= width {
            1
        } else {
            2
        };
        let cols = items.len().div_ceil(rows);
        let size = ((width - 4.) / cols as f32).min(50.);
        for (i, part) in items.into_iter().enumerate() {
            let x = left + (width - size * cols as f32) * 0.5 + (i % cols) as f32 * size;
            let y = 38. + (103. - rows as f32 * size) * 0.5 + (i / cols) as f32 * size;
            let image = native::image(game, server, &part.icon);
            parent
                .spawn((
                    Node {
                        border: UiRect::all(px(1.)),
                        ..rect(x, y, size - 1., size - 1.)
                    },
                    BorderColor::all(Color::linear_rgba(1., 1., 1., 0.1)),
                    BackgroundColor(Color::linear_rgba(0., 0., 0., 0.3)),
                ))
                .with_children(|parent| {
                    parent.spawn((
                        Inventory::Part(part),
                        image,
                        rect(0., 0., size - 3., size - 3.),
                    ));
                });
        }
    }
    assert!(
        parts.is_empty(),
        "missing scoreboard recipe on {}",
        game.map.title()
    );
}

fn inventory(
    assembly: Option<Res<Assembly>>,
    profile: Option<Res<Profile>>,
    game: Option<Res<GameDefinition>>,
    server: Res<AssetServer>,
    mut slots: Query<(
        Ref<Inventory>,
        &mut ImageNode,
        &mut Visibility,
        Option<&mut DisplayedIcon>,
    )>,
) {
    let (Some(game), Some(assembly)) = (game, assembly) else {
        return;
    };
    let card_changed = profile.as_ref().is_some_and(|p| p.is_changed());
    for (slot, mut image, mut visible, displayed) in &mut slots {
        if !assembly.is_changed() && !slot.is_added() && !card_changed {
            continue;
        }
        let icon = match &*slot {
            Inventory::Navcard => match profile.as_ref().and_then(|p| p.card) {
                Some(MapId::TranZit) => Some("zom_hud_icon_sq_keycard"),
                Some(MapId::DieRise) => Some("zom_hud_icon_sq_keycard_highrise"),
                Some(MapId::Buried) => Some("zom_hud_icon_buried_keycard"),
                _ => None,
            },
            Inventory::Held(index) => assembly.held[*index].as_ref().map(|p| p.icon.as_str()),
            Inventory::Equipment => assembly.equipment.and_then(|recipe| match recipe {
                Recipe::Turbine => Some("zm_turbine_icon"),
                Recipe::Shield => Some("zm_riotshield_icon"),
                Recipe::Trap => Some("zm_etrap_icon"),
                Recipe::Turret => Some("zm_turret_icon"),
                Recipe::Trample => Some("zom_hud_trample_steam_complete"),
                Recipe::Chopper => Some("zom_hud_icon_buildable_chopper"),
                Recipe::Resonator => Some("zom_hud_icon_buildable_woof_chains"),
                _ => None,
            }),
            Inventory::Part(part) => {
                let active = assembly.built(part.recipe)
                    || assembly.installed(&part.model)
                    || assembly
                        .held
                        .iter()
                        .flatten()
                        .any(|item| item.model == part.model);
                let color = Color::linear_rgba(1., 1., 1., if active { 1. } else { 0.35 });
                if image.color != color {
                    image.color = color;
                }
                continue;
            }
        };
        if let (Some(name), Some(mut displayed)) = (icon, displayed) {
            if displayed.0 != name {
                image.image = native::image(&game, &server, name).image;
                displayed.0.clear();
                displayed.0.push_str(name);
            }
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
}

fn scratches(
    players: Query<&DenizenAttack, With<Player>>,
    mut swipes: Query<(&Scratch, &mut ImageNode, &mut Visibility)>,
) {
    let attack = players.single().ok();
    for (scratch, mut image, mut visible) in &mut swipes {
        if let Some(hit) = attack.filter(|a| a.scratch == scratch.0 && a.flash > 0.) {
            image.color.set_alpha((hit.flash / 0.25).min(1.));
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
}
