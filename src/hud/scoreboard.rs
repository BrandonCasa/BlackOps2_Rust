use super::{
    native::{self, Canvas, NativeText, rect},
    origins::{Field, ScoreboardRoot, text},
};
use crate::{
    GameState,
    assets::GameDefinition,
    crafting::{gem, staff_piece},
    environment::parts::PartState,
    player::Player,
    staff_upgrades::{CHAMBER_ORDER, RECIPES},
};
use bevy::{ecs::change_detection::Tick, prelude::*};

#[derive(Component)]
enum InventoryIcon {
    Item(&'static str),
    Gem([Handle<Image>; 4]),
    Piece {
        element: usize,
        piece: usize,
    },
    Quest {
        index: usize,
        blank: Handle<Image>,
        crystal: Handle<Image>,
        staff: Handle<Image>,
    },
    Element(usize),
    Generator(usize),
    Eyes,
}

const CRYSTALS: [&str; 4] = [
    "zom_hud_craftable_element_fire",
    "zom_hud_craftable_element_wind",
    "zom_hud_craftable_element_lightning",
    "zom_hud_craftable_element_water",
];

#[derive(Component)]
struct StaffGlow(usize);
#[derive(Component)]
struct InventoryPreview(usize);
#[derive(Resource, Default)]
struct PreviewState {
    items: std::collections::BTreeSet<String>,
    remaining: [f32; 4],
    owner: Option<Entity>,
    observed: Option<(Tick, Tick)>,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<PreviewState>().add_systems(
        Update,
        (setup, update, preview.run_if(crate::maps::origins_only)).chain(),
    );
}

fn label(parent: &mut ChildSpawnerCommands, value: &str, size: f32, node: Node, dim: bool) {
    parent.spawn((
        NativeText {
            style: "extraSmall",
            ..NativeText::new(value, size)
        }
        .color(if dim {
            Color::linear_rgba(1., 1., 1., 0.5)
        } else {
            Color::WHITE
        }),
        node,
        Pickable::IGNORE,
    ));
}

fn slot(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
    key: &'static str,
    name: &str,
    x: f32,
    y: f32,
) {
    parent
        .spawn((
            Node {
                border: UiRect::all(px(1.)),
                ..rect(x, y, 48., 48.)
            },
            BorderColor::all(Color::linear_rgba(1., 1., 1., 0.1)),
            BackgroundColor(Color::linear_rgba(0., 0., 0., 0.3)),
        ))
        .with_children(|parent| {
            parent.spawn((
                if key == "gem" {
                    InventoryIcon::Gem(
                        CRYSTALS.map(|asset| native::image(game, server, asset).image),
                    )
                } else {
                    InventoryIcon::Item(key)
                },
                native::image(game, server, name),
                rect(0., 0., 48., 48.),
            ));
        });
}

fn music_slots(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
    x: f32,
    y: f32,
) {
    for (index, (id, image)) in [
        ("gramophone", "zom_hud_craftable_gramophone"),
        ("master", "zom_hud_craftable_record"),
        ("gem", CRYSTALS[0]),
    ]
    .into_iter()
    .enumerate()
    {
        slot(parent, game, server, id, image, x + index as f32 * 53., y);
    }
}

fn equipment_slots(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
    x: f32,
    y: f32,
    drone: bool,
) {
    let (recipe, images) = if drone {
        (
            crate::crafting::DRONE,
            [
                "zom_hud_craftable_zquad_body",
                "zom_hud_craftable_zquad_brain",
                "zom_hud_craftable_zquad_engine",
            ],
        )
    } else {
        (
            crate::crafting::SHIELD,
            [
                "zom_hud_craftable_zshield_tomb_vizor",
                "zom_hud_craftable_zshield_tomb_body",
                "zom_hud_craftable_zshield_tomb_feet",
            ],
        )
    };
    for (index, (id, image)) in crate::crafting::requirements(recipe)
        .zip(images)
        .enumerate()
    {
        slot(parent, game, server, id, image, x + index as f32 * 53., y);
    }
}

fn staff_slots(
    parent: &mut ChildSpawnerCommands,
    game: &GameDefinition,
    server: &AssetServer,
    left: f32,
    y: f32,
    scoreboard: bool,
) {
    let blank = native::image(game, server, "zom_hud_craftable_record_blank");
    let staff = native::image(game, server, "zom_hud_craftable_staff").image;
    for (index, name) in CRYSTALS.into_iter().enumerate() {
        let x = left + index as f32 * 53.;
        if scoreboard {
            parent.spawn((
                rect(x, y, 48., 48.),
                BackgroundColor(Color::linear_rgba(0., 0., 0., 0.3)),
            ));
        }
        let crystal = native::image(game, server, name);
        parent.spawn((
            InventoryIcon::Quest {
                index,
                blank: blank.image.clone(),
                crystal: crystal.image.clone(),
                staff: staff.clone(),
            },
            blank.clone(),
            rect(x + 1., y + 7., 34., 34.),
        ));
        parent.spawn((
            InventoryIcon::Element(index),
            crystal,
            rect(x + 23., y + 2., 20., 20.),
        ));
        for piece in 0..3 {
            parent.spawn((
                InventoryIcon::Piece {
                    element: index,
                    piece,
                },
                rect(x + 34., y + 4. + piece as f32 * 14.1, 11., 12.1),
                native::image(game, server, "zm_hud_icon_staff_pieces"),
            ));
        }
        if scoreboard {
            parent.spawn((
                StaffGlow(index),
                native::image(game, server, "zom_hud_craftable_staff_glow"),
                rect(x + 4., y + 7., 34., 34.),
                Visibility::Hidden,
            ));
        }
    }
}

fn setup(
    mut commands: Commands,
    game: Option<Res<GameDefinition>>,
    server: Res<AssetServer>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    roots: Query<(), With<ScoreboardRoot>>,
) {
    let (Some(game), Ok(camera)) = (game, cameras.single()) else {
        return;
    };
    if !roots.is_empty() {
        return;
    }
    commands
        .spawn((
            ScoreboardRoot,
            Canvas,
            super::PlayerOverlay,
            UiTargetCamera(camera),
            GlobalZIndex(80),
            rect(0., 0., 1280., 720.),
            UiTransform::default(),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|canvas| {
            canvas.spawn((
                Field::GameOver,
                NativeText::new("", 44.).centered(),
                rect(320., 74., 640., 64.),
            ));
            canvas
                .spawn(rect(208., 163., 864., 310.))
                .with_children(|parent| {
                    if game.map == crate::maps::MapId::DeadAir {
                        crate::maps::dead_air::broadcast::scoreboard(parent);
                        crate::maps::dead_air::pulse::scoreboard(parent);
                    } else if game.map != crate::maps::MapId::Origins {
                        super::victis::scoreboard(parent, &game, &server);
                    } else {
                        for (x, width, category, title) in [
                            (0., 162.25, "Equipment", "Musical Parts"),
                            (177.25, 215.25, "Quest Items", "Staff Parts"),
                            (407.5, 334.25, "Recipes", ""),
                            (752., 103., "Captures", ""),
                        ] {
                            parent.spawn((
                                rect(x, 0., width, 32.),
                                BackgroundColor(Color::linear_rgba(0., 0., 0., 0.7)),
                            ));
                            parent.spawn((
                                rect(x, 38., width, 103.),
                                BackgroundColor(Color::linear_rgba(0., 0., 0., 0.7)),
                            ));
                            label(
                                parent,
                                category,
                                20.,
                                rect(x + 4., 6., width - 4., 20.),
                                true,
                            );
                            label(
                                parent,
                                title,
                                20.,
                                rect(x + 4., 42., width - 4., 20.),
                                false,
                            );
                        }
                        label(
                            parent,
                            "Maxis Drone",
                            20.,
                            rect(411.5, 42., 154., 20.),
                            false,
                        );
                        label(
                            parent,
                            "Zombie Shield",
                            20.,
                            rect(583.75, 42., 154., 20.),
                            false,
                        );
                        music_slots(parent, &game, &server, 4., 89.);
                        staff_slots(parent, &game, &server, 181.25, 89., true);
                        equipment_slots(parent, &game, &server, 411., 89., true);
                        equipment_slots(parent, &game, &server, 583., 89., false);
                        parent
                            .spawn(rect(756., 42., 95., 95.))
                            .with_children(|meter| {
                                meter.spawn((
                                    native::image(&game, &server, "zm_capture_meter_back"),
                                    rect(0., 0., 94., 94.),
                                ));
                                for index in 0..6 {
                                    meter.spawn((
                                        InventoryIcon::Generator(index),
                                        native::image(&game, &server, "zm_capture_meter_wedge"),
                                        rect(0., 0., 94., 94.),
                                        UiTransform::from_rotation(Rot2::degrees(
                                            index as f32 * 60. - 120.,
                                        )),
                                    ));
                                }
                                meter.spawn((
                                    native::image(&game, &server, "zm_capture_meter_dial"),
                                    rect(0., 0., 94., 94.),
                                ));
                                meter.spawn((
                                    InventoryIcon::Eyes,
                                    native::image(&game, &server, "zm_capture_meter_eyes"),
                                    rect(35.625, 35.625, 23.75, 23.75),
                                ));
                            });
                    }
                    parent.spawn((
                        rect(0., 150., 864., 32.),
                        BackgroundColor(Color::linear_rgba(0., 0., 0., 0.75)),
                    ));
                    label(
                        parent,
                        game.map.full_title(),
                        25.,
                        rect(80., 153.5, 420., 25.),
                        false,
                    );
                    for (x, header) in [
                        (500., "Score"),
                        (566., "Kills"),
                        (632., "Downs"),
                        (698., "Revives"),
                        (764., "Headshots"),
                    ] {
                        label(parent, header, 20., rect(x, 156., 66., 20.), true);
                    }
                    for row in 0..4 {
                        parent.spawn((
                            rect(0., 188. + row as f32 * 29., 864., 27.),
                            BackgroundColor(Color::linear_rgba(
                                0.,
                                0.,
                                0.,
                                if row == 0 { 0.8 } else { 0.55 },
                            )),
                        ));
                    }
                    for x in [500., 632., 764.] {
                        parent.spawn((
                            rect(x, 188., 66., 114.),
                            BackgroundColor(Color::linear_rgba(0., 0.5, 1., 0.2)),
                        ));
                    }
                    parent.spawn((
                        Node {
                            border: UiRect::all(px(2.)),
                            ..rect(188., 188., 643., 27.)
                        },
                        BorderColor::all(Color::linear_rgb(0.96, 0.58, 0.11)),
                    ));
                    text(
                        parent,
                        Field::Character,
                        "",
                        20.,
                        rect(221., 191.5, 232., 20.),
                    );
                    for (x, field) in [
                        (500., Field::Score),
                        (566., Field::Kills),
                        (632., Field::Downs),
                        (764., Field::Headshots),
                    ] {
                        parent.spawn((
                            field,
                            NativeText {
                                style: "extraSmall",
                                ..NativeText::new("0", 20.).centered()
                            },
                            rect(x, 191.5, 66., 20.),
                        ));
                    }
                    label(parent, "0", 20., rect(698., 191.5, 66., 20.), false);
                    if game.map == crate::maps::MapId::Origins {
                        parent.spawn((
                            native::image(&game, &server, "zm_hud_icon_evil_crusade"),
                            rect(31., 180., 128., 128.),
                        ));
                    }
                });
        });
}

fn update(
    state: Res<State<GameState>>,
    preview: Res<PreviewState>,
    input: Res<crate::input::GameInput>,
    session: Res<crate::gameplay::Session>,
    (crafting, parts): (
        Res<crate::crafting::Crafting>,
        Res<crate::environment::parts::Parts>,
    ),
    (upgrades, generators): (
        Res<crate::staff_upgrades::StaffUpgrades>,
        Res<crate::generators::Generators>,
    ),
    game: Option<Res<GameDefinition>>,
    mut roots: Query<&mut Visibility, (With<ScoreboardRoot>, Without<StaffGlow>)>,
    mut labels: Query<(&Field, &mut NativeText)>,
    mut images: Query<(&mut ImageNode, &InventoryIcon)>,
    mut glows: Query<(&StaffGlow, &mut Visibility), Without<ScoreboardRoot>>,
) {
    let show = **state == GameState::GameOver || **state == GameState::Playing && input.scoreboard;
    for mut visible in &mut roots {
        visible.set_if_neq(if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    // Pickup previews share the scoreboard's inventory icons.
    let preview_visible =
        **state == GameState::Playing && preview.remaining.iter().any(|&t| t > 0.);
    if !show && !preview_visible {
        return;
    }
    for (field, mut text) in &mut labels {
        let value = match field {
            Field::Score => if **state == GameState::GameOver {
                session.score
            } else {
                session.points
            }
            .to_string(),
            Field::Kills => session.kills.to_string(),
            Field::Downs => session.downs.to_string(),
            Field::Headshots => session.headshots.to_string(),
            Field::GameOver => {
                if **state == GameState::GameOver {
                    let unit = if session.round == 1 {
                        "Round"
                    } else {
                        "Rounds"
                    };
                    format!("GAME OVER\nYou Survived {} {unit}", session.round)
                } else {
                    String::new()
                }
            }
            _ => continue,
        };
        if text.value != value {
            text.value = value;
        }
    }
    let Some(game) = game.filter(|game| game.map == crate::maps::MapId::Origins) else {
        return;
    };
    let colors = [
        [1., 0.24, 0.],
        [1., 0.94, 0.],
        [0.4, 0.18, 0.57],
        [0., 0.71, 1.],
    ];

    let built = CHAMBER_ORDER.map(|index| crafting.crafted.contains(RECIPES[index]));
    for (mut image, icon) in &mut images {
        let alpha = |owned| if owned { 1. } else { 0.2 };
        let tint = |[r, g, b]: [f32; 3], a| Color::linear_rgba(r, g, b, a);
        let color = match *icon {
            InventoryIcon::Item(key) => {
                let acquired = match key {
                    "gramophone" => crafting.gramophone,
                    "master" => crafting.records.contains("master"),
                    _ => parts.collected(key),
                };
                tint([1.; 3], alpha(acquired))
            }
            InventoryIcon::Gem(ref crystals) => {
                if let Some(index) = CHAMBER_ORDER
                    .into_iter()
                    .position(|i| matches!(parts.pieces.get(gem(i)), Some(PartState::Owned { .. })))
                {
                    if image.image != crystals[index] {
                        image.image = crystals[index].clone();
                    }
                    Color::WHITE
                } else {
                    tint([1.; 3], 0.)
                }
            }
            InventoryIcon::Piece { element, piece } => {
                let key = staff_piece(CHAMBER_ORDER[element], piece);
                tint(
                    colors[element],
                    if built[element] {
                        0.
                    } else {
                        alpha(parts.collected(key))
                    },
                )
            }
            InventoryIcon::Quest {
                index,
                ref blank,
                ref crystal,
                ref staff,
            } => {
                let owned = parts.collected(gem(CHAMBER_ORDER[index]));
                let record = crafting
                    .records
                    .contains(["fire", "air", "elec", "ice"][index]);
                let icon = if built[index] {
                    staff
                } else if owned {
                    crystal
                } else {
                    blank
                };
                if image.image != *icon {
                    image.image = icon.clone();
                }
                if built[index] || owned {
                    Color::WHITE
                } else {
                    tint(colors[index], alpha(record))
                }
            }
            InventoryIcon::Element(index) => {
                image.color.with_alpha(if built[index] { 1. } else { 0. })
            }
            InventoryIcon::Generator(index) => {
                if game
                    .content
                    .generators
                    .iter()
                    .find(|g| g.number as usize == index + 1)
                    .is_some_and(|g| generators.powered(&g.id))
                {
                    Color::linear_rgba(0., 0.5, 1., 0.3)
                } else {
                    Color::linear_rgba(0., 0., 0., 0.25)
                }
            }
            InventoryIcon::Eyes => image.color.with_alpha(if generators.active_count() == 6 {
                1.
            } else {
                0.
            }),
        };
        if image.color != color {
            image.color = color;
        }
    }
    for (glow, mut visible) in &mut glows {
        visible.set_if_neq(if upgrades.charged[CHAMBER_ORDER[glow.0]] {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn preview(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<GameState>>,
    input: Res<crate::input::GameInput>,
    crafting: Res<crate::crafting::Crafting>,
    parts: Res<crate::environment::parts::Parts>,
    game: Option<Res<GameDefinition>>,
    server: Res<AssetServer>,
    players: Query<Entity, With<Player>>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    mut roots: Query<(
        Entity,
        &InventoryPreview,
        &mut Visibility,
        &mut native::Opacity,
    )>,
    mut cache: ResMut<PreviewState>,
) {
    let (Some(game), Ok(owner), Ok(camera)) = (game, players.single(), cameras.single()) else {
        return;
    };
    let mut groups = [false; 4];
    // A missing player or UI camera can skip a frame. Compare with the
    // inventory last shown to this owner so a pickup during that gap survives.
    let revisions = (crafting.last_changed(), parts.last_changed());
    if cache.owner != Some(owner) || cache.observed != Some(revisions) {
        cache.observed = Some(revisions);
        let mut items = crafting.records.clone();
        if crafting.gramophone {
            items.insert("gramophone".into());
        }
        items.extend(
            parts
                .pieces
                .iter()
                .filter(|(id, part)| {
                    !id.starts_with("part.gramophone_vinyl.")
                        && matches!(part, PartState::Owned { .. })
                })
                .map(|(id, _)| id.clone()),
        );
        items.extend(crafting.crafted.iter().cloned());
        if cache.owner != Some(owner) {
            cache.owner = Some(owner);
            cache.remaining.fill(0.);
        } else {
            for id in items.difference(&cache.items) {
                let group = if id == "gramophone" || id == "master" {
                    0
                } else if id.contains("dieseldrone") {
                    2
                } else if id.contains("shield") {
                    3
                } else {
                    1
                };
                groups[group] = true;
            }
        }
        cache.items = items;
    }
    for left in &mut cache.remaining {
        *left = (*left - time.delta_secs()).max(0.);
    }
    for (group, added) in groups.into_iter().enumerate() {
        if !added {
            continue;
        }
        for (root, preview, _, _) in &roots {
            if preview.0 == group {
                commands.entity(root).despawn();
            }
        }
        cache.remaining[group] = 6.;
        let musical = group == 0;
        let drone = group == 2;
        let shield = group == 3;
        commands
            .spawn((
                InventoryPreview(group),
                native::Opacity(0.),
                Canvas,
                super::PlayerOverlay,
                UiTargetCamera(camera),
                GlobalZIndex(45),
                rect(0., 0., 1280., 720.),
                UiTransform::default(),
                Pickable::IGNORE,
            ))
            .with_children(|canvas| {
                canvas
                    .spawn((
                        native::SafeAnchor::left(0.),
                        rect(
                            0.,
                            if musical {
                                0.
                            } else if group == 1 {
                                90.
                            } else {
                                190.
                            },
                            320.,
                            78.,
                        ),
                    ))
                    .with_children(|parent| {
                        label(
                            parent,
                            if musical {
                                "Musical Parts"
                            } else if drone {
                                "Maxis Drone"
                            } else if shield {
                                "Zombie Shield"
                            } else {
                                "Staff Parts"
                            },
                            20.,
                            rect(0., 0., 300., 20.),
                            false,
                        );
                        if musical {
                            music_slots(parent, &game, &server, 0., 25.);
                        } else if drone || shield {
                            equipment_slots(parent, &game, &server, 0., 25., drone);
                        } else {
                            staff_slots(parent, &game, &server, 0., 25., false);
                        }
                    });
            });
    }
    for (_, group, mut visible, mut opacity) in &mut roots {
        let left = cache.remaining[group.0];
        opacity.0 = (left / 0.5)
            .clamp(0., 1.)
            .min(((6. - left) / 0.5).clamp(0., 1.));
        *visible = if left > 0. && **state == GameState::Playing && !input.scoreboard {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[test]
fn hidden_scoreboard_defers_updates_until_a_preview_or_scoreboard_is_visible() {
    let game = crate::test_support::GAME.clone();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .insert_resource(game)
        .insert_resource(State::new(GameState::Playing))
        .init_resource::<crate::input::GameInput>()
        .init_resource::<crate::gameplay::Session>()
        .init_resource::<crate::crafting::Crafting>()
        .init_resource::<crate::environment::parts::Parts>()
        .init_resource::<crate::staff_upgrades::StaffUpgrades>()
        .init_resource::<crate::generators::Generators>()
        .init_resource::<PreviewState>()
        .add_systems(Update, update);
    let icon = app
        .world_mut()
        .spawn((InventoryIcon::Element(0), ImageNode::default()))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<ImageNode>(icon).unwrap().color.alpha(),
        1.
    );
    app.world_mut().resource_mut::<PreviewState>().remaining[1] = 6.;
    app.update();
    assert_eq!(
        app.world().get::<ImageNode>(icon).unwrap().color.alpha(),
        0.
    );
    app.world_mut().resource_mut::<PreviewState>().remaining[1] = 0.;
    app.world_mut()
        .resource_mut::<crate::crafting::Crafting>()
        .crafted
        .insert("elemental_staff_fire".into());
    app.world_mut()
        .resource_mut::<crate::input::GameInput>()
        .scoreboard = true;
    app.update();
    assert_eq!(
        app.world().get::<ImageNode>(icon).unwrap().color.alpha(),
        1.
    );
}

#[test]
fn pickup_preview_survives_a_frame_without_a_ui_camera() {
    let game = crate::test_support::GAME.clone();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .insert_resource(State::new(GameState::Playing))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(1. / 60.),
        ))
        .init_resource::<crate::input::GameInput>()
        .init_resource::<crate::crafting::Crafting>()
        .init_resource::<crate::environment::parts::Parts>()
        .init_resource::<PreviewState>()
        .add_systems(Update, preview);
    app.world_mut().spawn(Player::standing(&game.tuning, 0.));
    app.insert_resource(game);
    let camera = app
        .world_mut()
        .spawn(crate::rendering::display::GameUiCamera)
        .id();
    app.update();
    app.world_mut().despawn(camera);
    app.world_mut()
        .resource_mut::<crate::crafting::Crafting>()
        .gramophone = true;
    app.update();
    app.world_mut()
        .spawn(crate::rendering::display::GameUiCamera);
    app.update();
    assert_eq!(
        app.world().resource::<PreviewState>().remaining,
        [6., 0., 0., 0.]
    );
    app.update();
    assert!(app.world().resource::<PreviewState>().remaining[0] < 6.);
}
