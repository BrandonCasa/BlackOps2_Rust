use super::native::{self, NativeText, SafeAnchor, rect};
use crate::{
    assets::GameDefinition,
    input::{Action, ControlSettings},
    maps::{Assembly, BuriedVision, DenizenAttack, DenizenHint, MapId, Part, Profile, Recipe},
    player::Player,
};
use bevy::prelude::*;

pub(super) const EQUIPMENT_X: f32 = 1237.;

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

#[derive(Component)]
struct MeleeHint {
    key: bool,
}

#[derive(Component)]
struct TimeBombRound;

#[derive(Component)]
struct ReviveWaypoint;

#[derive(Component, Default)]
struct BleedoutClock(Option<u32>);

pub(super) fn install(app: &mut App) {
    app.add_systems(
        Update,
        (inventory, scratches, time_bomb, whos_who)
            .run_if(|map: Option<Res<MapId>>| map.is_some_and(|id| id.assets() != MapId::Origins)),
    );
}

pub(super) fn equipment(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
) {
    let buried = game.map == MapId::Buried;
    for index in 0..if buried { 3 } else { 1 } {
        let x = if buried {
            1280. - 230. - 48. - index as f32 * 50.
        } else {
            640. + 48. * 2.8
        };
        let mut slot = parent.spawn((
            Inventory::Held(index),
            DisplayedIcon::default(),
            rect(x, 672., 48., 48.),
            ImageNode::default(),
            Visibility::Hidden,
        ));
        if buried {
            slot.insert(SafeAnchor::right(x));
        }
    }
    if buried {
        parent
            .spawn((
                TimeBombRound,
                SafeAnchor::left(0.),
                native::image(game, server, "zm_hud_icon_time_bomb_64"),
                rect(0., 574., 50., 50.),
                Visibility::Hidden,
            ))
            .with_children(|parent| {
                parent.spawn((
                    TimeBombRound,
                    NativeText {
                        style: "normal",
                        ..NativeText::new("", 25.).centered()
                    },
                    rect(0., 12.5, 50., 25.),
                ));
            });
    }
    parent.spawn((
        Inventory::Equipment,
        DisplayedIcon::default(),
        SafeAnchor::right(EQUIPMENT_X),
        rect(EQUIPMENT_X, 625., 32., 32.),
        ImageNode::default(),
        Visibility::Hidden,
    ));
    if game.map == MapId::DieRise {
        parent.spawn((
            ReviveWaypoint,
            native::image(game, server, "waypoint_revive_zm"),
            rect(0., 0., 36., 36.),
            Visibility::Hidden,
        ));
        parent.spawn((
            BleedoutClock::default(),
            NativeText {
                style: "normal",
                ..NativeText::new("", 25.).centered()
            },
            rect(580., 632.5, 120., 25.),
            Visibility::Hidden,
        ));
    }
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
        let hint = super::origins::localized(game, "ZOMBIE_SCREECHER_ATTACH_FIRST", "");
        let (before, after) = hint
            .split_once("^3[{+melee}]^7")
            .expect("localized first Denizen encounter must include the melee binding");
        parent
            .spawn(Node {
                justify_content: JustifyContent::Center,
                ..rect(0., 300., 1280., 30.)
            })
            .with_children(|parent| {
                for (key, value) in [(false, before), (true, ""), (false, after)] {
                    let color = if key {
                        Color::linear_rgba(1., 1., 0., 0.)
                    } else {
                        Color::linear_rgba(1., 1., 1., 0.)
                    };
                    parent.spawn((
                        MeleeHint { key },
                        Node::default(),
                        NativeText {
                            style: "normal",
                            ..NativeText::new(value, 30.).color(color)
                        },
                        Visibility::Hidden,
                    ));
                }
            });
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
        MapId::Origins | MapId::DeadAir => unreachable!(),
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
    settings: Res<ControlSettings>,
    timer: Query<&DenizenHint, With<Player>>,
    mut hint: Query<(&MeleeHint, &mut NativeText, &mut Visibility), Without<Scratch>>,
    mut swipes: Query<(&Scratch, &mut ImageNode, &mut Visibility)>,
) {
    let time = timer.single().ok().map_or(0., |hint| hint.0);
    for (part, mut text, mut visible) in &mut hint {
        if time > 0. {
            if part.key && (*visible == Visibility::Hidden || settings.is_changed()) {
                text.value = settings.label(Action::Melee);
            }
            text.color.set_alpha(time);
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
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

fn whos_who(
    vision: Option<Res<crate::maps::WhosWhoVision>>,
    transforms: Query<&Transform>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::rendering::GameCamera>>,
    mut marker: Query<(&mut Node, &mut Visibility), With<ReviveWaypoint>>,
    mut clock: Query<
        (&mut BleedoutClock, &mut NativeText, &mut Visibility),
        Without<ReviveWaypoint>,
    >,
) {
    let Some(state) = vision else {
        return;
    };
    for (mut node, mut visible) in &mut marker {
        if state.active
            && let Some(pose) = state.body.and_then(|e| transforms.get(e).ok())
            && let Some((camera, view)) = cameras.iter().find(|(camera, _)| camera.is_active)
            && let Some(point) = super::widgets::project(
                camera,
                view,
                pose.translation + Vec3::Y * (30. * crate::assets::SOURCE_UNIT_METERS),
            )
        {
            *node = rect(point.x - 18., point.y - 18., 36., 36.);
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
    let seconds = (state.active && state.remaining > 0. && state.progress == 0.)
        .then(|| state.remaining.ceil() as u32);
    for (mut last, mut text, mut visible) in &mut clock {
        if last.0 == seconds {
            continue;
        }
        last.0 = seconds;
        if let Some(t) = seconds {
            text.value = format!("{}:{:02}", t / 60, t % 60);
            *visible = Visibility::Inherited;
        } else {
            *visible = Visibility::Hidden;
        }
    }
}

fn time_bomb(
    vision: Option<Res<BuriedVision>>,
    mut icon: Query<&mut Visibility, (With<TimeBombRound>, Without<NativeText>)>,
    mut label: Query<&mut NativeText, With<TimeBombRound>>,
) {
    let saved = vision.as_ref().and_then(|v| v.saved_round);
    for mut visible in &mut icon {
        if let Some(round) = saved {
            if *visible == Visibility::Hidden || vision.as_ref().is_some_and(|v| v.is_changed()) {
                for mut text in &mut label {
                    text.value = round.to_string();
                }
            }
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
}
