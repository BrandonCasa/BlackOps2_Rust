mod counters;
mod loading;
mod radar;
mod scoreboard;

use super::{
    HudLayer, Menu, Page,
    lobby::clock,
    view::{DARK, ORANGE, PALE, canvas, frame, icon, label, short, sprite},
};
use crate::{
    hud::native::rect,
    input::{Action, ControlSettings, menu::MenuFont},
    life::Vitality,
    multiplayer::{
        LevelReady, MatchConfig,
        arsenal::catalog,
        combat::{KillFeed, LocalPlayer, Soldier, health},
        rules::{MatchRules, Phase},
    },
    weapons::{WeaponAction, WeaponInventory},
};
use bevy::{prelude::*, time::common_conditions::on_real_timer};
use std::time::Duration;

const FRIEND: Color = Color::srgb(0.31, 0.87, 1.);
const ENEMY: Color = Color::srgb(1., 0.32, 0.15);
const MUTED: Color = Color::srgb(0.87, 0.93, 0.98);

#[cfg(test)]
pub(in crate::multiplayer) fn assert_guest_scoreboard(world: &mut World) {
    use crate::multiplayer::Launch;

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("profile.json");
    world.insert_resource(Menu::new(
        folder.path().into(),
        true,
        false,
        Some(path.clone()),
    ));
    world.insert_resource(LevelReady);
    world.init_resource::<Time<Virtual>>();
    world.init_resource::<ButtonInput<KeyCode>>();
    world.init_resource::<Messages<Launch>>();
    world.spawn((Window::default(), bevy::window::PrimaryWindow));
    let mut pad = Gamepad::default();
    pad.digital_mut().press(GamepadButton::South);
    let pad = world.spawn(pad).id();
    let mut update = Schedule::default();
    update.add_systems((super::disconnect, scoreboard::finish));
    update.run(world);
    world
        .get_mut::<Gamepad>(pad)
        .unwrap()
        .digital_mut()
        .reset_all();
    update.run(world);
    assert!(world.resource::<Messages<Launch>>().is_empty());
    let profile = super::PlayerFile::read(&path).unwrap().profile;
    assert_eq!(profile.xp, 100);
    let stats = profile.career();
    assert_eq!((stats.matches, stats.wins, stats.kills), (1, 1, 1));

    for controller in [true, false] {
        if controller {
            world
                .get_mut::<Gamepad>(pad)
                .unwrap()
                .digital_mut()
                .press(GamepadButton::South);
        } else {
            world.despawn(pad);
            world
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
        }
        update.run(world);
        let mut launches = world.resource_mut::<Messages<Launch>>();
        assert_eq!(launches.len(), 1);
        assert!(matches!(launches.drain().next(), Some(Launch::Menu)));
    }
}

fn text_shadow() -> TextShadow {
    TextShadow {
        offset: Vec2::splat(1.),
        ..default()
    }
}

fn caption_shade() -> BackgroundGradient {
    let shade = Color::srgba(0., 0., 0., 0.44);
    BackgroundGradient::from(LinearGradient::to_right(vec![
        ColorStop::auto(Color::NONE),
        ColorStop::percent(shade, 18),
        ColorStop::percent(shade, 82),
        ColorStop::auto(Color::NONE),
    ]))
}

fn overlay_visibility(
    blocked: Res<super::InputBlocked>,
    board: Query<(), With<scoreboard::Scoreboard>>,
    mut layers: Query<&mut Visibility, With<HudLayer>>,
) {
    let visibility = if blocked.0 || !board.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut layer in &mut layers {
        layer.set_if_neq(visibility);
    }
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn inspect_match_ui(world: &mut World) -> serde_json::Value {
    // Read the actual spawned labels in presentation order. Reconstructing the
    // rows from MatchRules would miss stale boards and duplicated UI roots.
    fn labels(world: &World, entity: Entity, output: &mut Vec<String>) {
        if let Some(text) = world.get::<Text>(entity) {
            output.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(entity) {
            for child in children.iter() {
                labels(world, child, output);
            }
        }
    }
    let mut boards = Vec::new();
    for entity in world
        .query_filtered::<Entity, With<scoreboard::Scoreboard>>()
        .iter(world)
    {
        let mut board = Vec::new();
        labels(world, entity, &mut board);
        boards.push(board);
    }
    let mut layers = 0;
    let mut hidden = 0;
    for visibility in world
        .query_filtered::<&Visibility, With<HudLayer>>()
        .iter(world)
    {
        layers += 1;
        hidden += i32::from(*visibility == Visibility::Hidden);
    }
    serde_json::json!({
        "scoreboard": world.resource::<crate::input::GameInput>().scoreboard,
        "blocked": world.resource::<super::InputBlocked>().0,
        "selected": world.resource::<MatchConfig>().loadout,
        "layers": layers, "hidden": hidden, "boards": boards,
    })
}

#[derive(Component)]
enum Readout {
    Clock,
    Round,
    Hint,
    Weapon,
    Lethal,
    Tactical,
    Health,
    RewardKey(usize),
    Reward(usize),
    Feed(usize),
}

#[test]
#[cfg(feature = "dev-tools")]
fn match_ui_probe_reads_only_live_board_descendants_in_display_order() {
    let mut world = World::new();
    world.init_resource::<MatchConfig>();
    world.init_resource::<super::InputBlocked>();
    world.init_resource::<crate::input::GameInput>();
    world.spawn((HudLayer, Visibility::Hidden));
    world.spawn((HudLayer, Visibility::Inherited));
    world.spawn(Text::new("unrelated"));
    let root = world.spawn(scoreboard::Scoreboard).id();
    let row = world.spawn(ChildOf(root)).id();
    world.spawn((Text::new("Player"), ChildOf(row)));
    world.spawn((Text::new("100"), ChildOf(row)));
    let ui = inspect_match_ui(&mut world);
    assert_eq!(ui["layers"], 2);
    assert_eq!(ui["hidden"], 1);
    assert_eq!(ui["boards"], serde_json::json!([["Player", "100"]]));
    world.despawn(root);
    assert_eq!(
        inspect_match_ui(&mut world)["boards"],
        serde_json::json!([])
    );
}

#[test]
fn the_hud_returns_only_after_both_the_scoreboard_and_menu_close() {
    let mut app = App::new();
    app.init_resource::<super::InputBlocked>()
        .add_systems(Update, overlay_visibility);
    let layers = [0, 1].map(|_| {
        app.world_mut()
            .spawn((HudLayer, Visibility::Inherited))
            .id()
    });
    let check = |app: &mut App, expected| {
        app.update();
        for entity in layers {
            assert_eq!(app.world().get::<Visibility>(entity), Some(&expected));
        }
    };
    check(&mut app, Visibility::Inherited);
    let board = app.world_mut().spawn(scoreboard::Scoreboard).id();
    check(&mut app, Visibility::Hidden);
    app.world_mut().resource_mut::<super::InputBlocked>().0 = true;
    app.world_mut().despawn(board);
    check(&mut app, Visibility::Hidden);
    app.world_mut().resource_mut::<super::InputBlocked>().0 = false;
    check(&mut app, Visibility::Inherited);
}

#[test]
fn a_joining_player_builds_the_hud_once_with_the_hosts_rules() {
    use crate::multiplayer::{Level, rules::Mode};

    for (mode, hardcore) in [
        (Mode::TeamDeathmatch, true),
        (Mode::TeamDeathmatch, false),
        (Mode::GunGame, false),
    ] {
        let mut app = App::new();
        let level: Level = serde_json::from_value(serde_json::json!({
            "map": "test", "spawns": [], "objectives": []
        }))
        .unwrap();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(level)
            .insert_resource(MenuFont(default()))
            .insert_resource(super::InputBlocked(true))
            .insert_resource(MatchConfig::default())
            .insert_resource(MatchRules::new(Mode::TeamDeathmatch, &[]));
        install(&mut app);
        app.update();
        let mut layers = app
            .world_mut()
            .query_filtered::<&Visibility, With<HudLayer>>();
        assert_eq!(layers.iter(app.world()).count(), 0);

        let mut host = MatchRules::new(mode, &[]);
        host.settings.hardcore = hardcore;
        app.insert_resource(host);
        app.world_mut().spawn(LocalPlayer);
        app.update();
        assert_eq!(layers.iter(app.world()).count(), 2);
        assert!(layers.iter(app.world()).all(|v| *v == Visibility::Hidden));
        app.world_mut().resource_mut::<super::InputBlocked>().0 = false;
        app.update();
        let world = app.world_mut();
        assert_eq!(layers.iter(world).count(), 2);
        assert!(layers.iter(world).all(|v| *v == Visibility::Inherited));
        let mut feedback = world.query::<&Feedback>();
        assert_eq!(
            feedback
                .iter(world)
                .any(|f| matches!(f, Feedback::Crosshair)),
            !hardcore
        );
        assert_eq!(
            feedback.iter(world).any(|f| matches!(f, Feedback::Ammo)),
            !hardcore
        );
        let mut meters = world.query::<&ChargeMeter>();
        assert_eq!(
            meters.iter(world).count(),
            if hardcore || mode.party() { 0 } else { 3 }
        );
        let mut counters = world.query::<&counters::Counter>();
        assert_eq!(counters.iter(world).count(), if hardcore { 0 } else { 4 });
        let mut readouts = world.query::<&Readout>();
        assert_eq!(
            readouts.iter(world).any(|r| matches!(r, Readout::Health)),
            !hardcore
        );
    }
}

#[derive(Component)]
struct RewardIcon {
    index: usize,
    id: String,
}

#[derive(Component)]
struct ChargeMeter(usize);

fn reward_icon(server: &AssetServer, id: &str) -> ImageNode {
    sprite(
        server,
        format!("multiplayer/arsenal/icons/{id}.png"),
        Color::WHITE,
    )
}

fn charge(score: u32, cost: u32, cycle: u32, ready: bool) -> (f32, u32) {
    if ready {
        (1., 0)
    } else if cost == 0 {
        (0., 0)
    } else if score >= cost {
        let cycle = cycle.max(cost);
        let progress = (score - cost).min(cycle);
        (progress as f32 / cycle as f32, cycle - progress)
    } else {
        (score as f32 / cost as f32, cost - score)
    }
}

#[test]
fn scorestreak_charge_stays_full_for_an_unspent_reward_after_death() {
    assert_eq!(charge(100, 400, 800, false), (0.25, 300));
    assert_eq!(charge(0, 400, 800, true), (1., 0));
    assert_eq!(charge(0, 400, 800, false), (0., 400));
    assert_eq!(charge(600, 400, 800, false), (0.25, 600));
    assert_eq!(charge(0, 0, 0, false), (0., 0));
}

#[derive(Component)]
enum Feedback {
    Ammo,
    Damage,
    Crosshair,
    Hit,
}

pub(super) fn install(app: &mut App) {
    // The first client snapshot installs the host's rules before spawning
    // LocalPlayer. Until then the local mode defaults are only provisional.
    app.add_systems(Startup, loading::setup)
        .add_systems(Update, loading::update)
        .add_systems(
            Update,
            (
                (setup, radar::setup).run_if(any_with_component::<LocalPlayer>.and_then(run_once)),
                overlay_visibility.after(scoreboard::update),
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                feedback,
                // The numeral strip may finish loading after simulation time stops.
                readouts.run_if(on_real_timer(Duration::from_millis(50))),
                (scoreboard::finish, scoreboard::update).chain(),
            )
                .run_if(resource_exists::<LevelReady>),
        )
        .add_systems(
            PostUpdate,
            radar::update
                .after(TransformSystems::Propagate)
                .before(bevy::ui::UiSystems::Layout)
                .run_if(resource_exists::<LevelReady>),
        );
}

// Keep coordinates local to the SVG view boxes, including the two counters on
// each plate. The whole weapon plate inherits one visibility during play.
fn plates(parent: &mut ChildSpawnerCommands, server: &AssetServer, face: &MenuFont, mode: &str) {
    use counters::Kind;
    let strip = icon(server, "digits", Color::WHITE).image;
    let field = |p: &mut ChildSpawnerCommands, item, size, node| {
        let justify = if matches!(item, Readout::Weapon) {
            Justify::Right
        } else {
            Justify::Center
        };
        p.spawn((
            item,
            label(face, "", size, Color::WHITE),
            text_shadow(),
            node,
        ))
        .insert(TextLayout::justify(justify));
    };
    parent
        .spawn((
            icon(server, "score", Color::WHITE),
            rect(38., 586., 246., 106.),
        ))
        .with_children(|p| {
            p.spawn((
                label(face, mode.to_uppercase(), 16., MUTED),
                text_shadow(),
                rect(93., 4., 150., 20.),
            ));
            field(p, Readout::Clock, 21., rect(8., 1., 72., 23.));
            field(p, Readout::Round, 16., rect(59., 42., 48., 20.));
            field(p, Readout::Health, 18., rect(32., 75., 102., 23.));
            Kind::Ours.spawn(p, &strip, 136., 27., 86., 40.);
            Kind::Rival.spawn(p, &strip, 133., 70., 86., 29.);
        });
    parent
        .spawn((
            Feedback::Ammo,
            icon(server, "ammo", Color::WHITE),
            rect(1008., 586., 234., 106.),
        ))
        .with_children(|p| {
            field(p, Readout::Weapon, 18., rect(15., 3., 194., 22.));
            field(p, Readout::Lethal, 16., rect(12., 79., 87., 21.));
            field(p, Readout::Tactical, 16., rect(104., 79., 91., 21.));
            Kind::Magazine.spawn(p, &strip, 17., 27., 88., 47.);
            Kind::Reserve.spawn(p, &strip, 127., 40., 77., 33.);
        });
}

fn setup(
    mut commands: Commands,
    rules: Res<MatchRules>,
    config: Res<MatchConfig>,
    server: Res<AssetServer>,
    face: Res<MenuFont>,
) {
    commands
        .spawn((HudLayer, canvas(), GlobalZIndex(25), Pickable::IGNORE))
        .with_children(|root| {
            root.spawn((
                Feedback::Damage,
                icon(&server, "damage", Color::NONE),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ));
            root.spawn(frame()).with_children(|p| {
                p.spawn((
                    Feedback::Hit,
                    icon(&server, "hit", Color::NONE),
                    rect(616., 336., 48., 48.),
                ));
                if !rules.settings.hardcore {
                    p.spawn((
                        Feedback::Crosshair,
                        icon(&server, "reticle", Color::WHITE),
                        rect(616., 336., 48., 48.),
                    ));
                    plates(p, &server, &face, rules.mode.title());
                    if !rules.mode.party() {
                        for (index, id) in config.streaks.iter().enumerate() {
                            let x = 1122. - index as f32 * 4.;
                            let y = 430. + index as f32 * 50.;
                            p.spawn((icon(&server, "streak", Color::WHITE), rect(x, y, 118., 46.)));
                            p.spawn((
                                RewardIcon {
                                    index,
                                    id: id.clone(),
                                },
                                reward_icon(&server, id),
                                rect(x + 69., y + 3., 40., 40.),
                            ));
                            for (item, top, tint) in [
                                (Readout::RewardKey(index), 4., Color::WHITE),
                                (Readout::Reward(index), 24., MUTED),
                            ] {
                                p.spawn((
                                    item,
                                    label(&face, "", 15., tint),
                                    text_shadow(),
                                    rect(x - 9., y + top, 64., 18.),
                                ))
                                .insert(TextLayout::justify(Justify::Right));
                            }
                            // Rotate the entire channel so the bottom stays anchored.
                            p.spawn((
                                rect(x + 60., y + 2., 4., 42.),
                                UiTransform::from_rotation(Rot2::radians((6_f32 / 42.).atan())),
                                BackgroundColor(Color::srgba(0.65, 0.82, 0.91, 0.28)),
                            ))
                            .with_child((
                                ChargeMeter(index),
                                Node {
                                    position_type: PositionType::Absolute,
                                    bottom: px(0.),
                                    width: percent(100),
                                    height: percent(0),
                                    ..default()
                                },
                                BackgroundColor(FRIEND),
                            ));
                        }
                    }
                }
                p.spawn(Node {
                    justify_content: JustifyContent::Center,
                    ..rect(296., 51., 688., 30.)
                })
                .with_child((
                    Readout::Hint,
                    label(&face, "", 21., Color::WHITE),
                    text_shadow(),
                    caption_shade(),
                    Visibility::Hidden,
                    Node {
                        padding: UiRect::axes(px(56.), px(4.)),
                        ..default()
                    },
                ));
                for index in 0..5 {
                    p.spawn((
                        Readout::Feed(index),
                        label(&face, "", 16., PALE),
                        text_shadow(),
                        caption_shade(),
                        Visibility::Hidden,
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(13.),
                            top: px(450. + index as f32 * 22.),
                            padding: UiRect::axes(px(28.), px(2.)),
                            ..default()
                        },
                    ));
                }
            });
        });
}

fn feedback(
    actor: Query<(&Soldier, &WeaponInventory, &Vitality), With<LocalPlayer>>,
    mut images: Query<(&Feedback, &mut ImageNode, &mut Visibility)>,
) {
    let Ok((soldier, inventory, life)) = actor.single() else {
        return;
    };
    let first_person = health(life) > 0 && !soldier.remote_camera();
    for (effect, mut image, mut visibility) in &mut images {
        let alpha = match effect {
            Feedback::Ammo => {
                visibility.set_if_neq(if first_person {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
                continue;
            }
            Feedback::Damage => {
                soldier
                    .damage_flash
                    .max(if health(life) <= 25 { 0.48 } else { 0. })
            }
            Feedback::Hit => soldier.hit_marker,
            Feedback::Crosshair if first_person => 0.86 * (1. - inventory.ads),
            Feedback::Crosshair => 0.,
        }
        .clamp(0., 1.);
        if image.color.alpha() != alpha {
            image.color = Color::WHITE.with_alpha(alpha);
        }
    }
}

fn readouts(
    actor: Query<(&Soldier, &WeaponInventory, &Vitality), With<LocalPlayer>>,
    soldiers: Query<&Soldier>,
    controls: Res<ControlSettings>,
    feed: Res<KillFeed>,
    rules: Res<MatchRules>,
    menu: Res<Menu>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut commands: Commands,
    mut counters: Query<(Entity, &mut counters::Counter, Option<&Children>)>,
    mut icons: Query<(&mut RewardIcon, &mut ImageNode)>,
    mut meters: Query<(&ChargeMeter, &mut Node, &mut BackgroundColor)>,
    mut text: Query<(&Readout, &mut Text, &mut TextColor, &mut Visibility)>,
) {
    if menu.page != Page::Playing || rules.phase == Phase::Finished {
        return;
    }
    let Ok((soldier, inventory, life)) = actor.single() else {
        return;
    };
    let Some(standing) = rules.player(soldier.id) else {
        return;
    };
    let current = inventory.active();
    let definition = inventory.definition(&soldier.weapons);
    let alive = health(life) > 0;
    if !counters.is_empty() {
        let score = scores(&rules, soldier.id, standing.team);
        let magazine = current.map(|gun| gun.magazine + gun.left_magazine.unwrap_or(0));
        let reserve = definition.map(|w| inventory.reserve(w));
        for (entity, mut counter, children) in &mut counters {
            let value = counter.value(score, magazine, reserve);
            counter.draw(value, &images, &mut commands, entity, children);
        }
    }
    let costs = standing.streaks.each_ref().map(|id| {
        catalog()
            .scorestreaks
            .iter()
            .find(|r| r.id == *id)
            .map_or(0, |r| r.score)
    });
    let cycle = costs.into_iter().max().unwrap_or_default();
    let charges =
        [0usize, 1, 2].map(|i| charge(standing.streak, costs[i], cycle, standing.ready[i]));
    for (mut icon, mut image) in &mut icons {
        let id = &standing.streaks[icon.index];
        if icon.id != *id && costs[icon.index] != 0 {
            *image = reward_icon(&server, id);
            icon.id.clone_from(id);
        }
    }
    for (meter, mut node, mut background) in &mut meters {
        let ready = standing.ready[meter.0];
        let height = percent(100. * charges[meter.0].0);
        let color = if ready { ORANGE } else { FRIEND };
        if node.height != height {
            node.height = height;
        }
        if background.0 != color {
            background.0 = color;
        }
    }
    let name = |id| {
        soldiers
            .iter()
            .find(|p| p.id == id)
            .map_or("Player", |p| p.name.as_str())
    };
    for (item, mut text, mut tint, mut visibility) in &mut text {
        let mut color = tint.0;
        let value = match *item {
            Readout::Clock if rules.overtime => "OT".into(),
            Readout::Clock if rules.settings.time_limit == 0 => "—".into(),
            Readout::Clock => clock(rules.remaining.max(0.).ceil() as u32),
            Readout::Round => format!("R{}", rules.round),
            Readout::Hint
                if !alive
                    && rules.phase == Phase::Playing
                    && soldier.respawn > 0.
                    && rules.can_respawn(soldier.id) =>
            {
                format!("RESPAWN IN {:.1}s", soldier.respawn)
            }
            Readout::Hint if soldier.remote_camera() => format!(
                "[{}]   ATTACK         [{}]   EXIT",
                controls.label(Action::Fire),
                controls.label(Action::Interact)
            ),
            Readout::Hint => rules.hint(soldier.id).to_uppercase(),
            Readout::Weapon => {
                if matches!(
                    inventory.action,
                    WeaponAction::Reloading { .. } | WeaponAction::ShellReload { .. }
                ) {
                    color = ORANGE;
                    "RELOADING".into()
                } else {
                    color = Color::WHITE;
                    definition
                        .map(|w| short(&w.name.to_uppercase(), 22))
                        .unwrap_or_default()
                }
            }
            Readout::Lethal => format!("LETHAL  {}", soldier.grenades),
            Readout::Tactical => format!("TACTICAL  {}", soldier.tactical),
            Readout::Health if !alive => {
                color = ENEMY;
                "SPECTATING".into()
            }
            Readout::Health => {
                let hp = health(life);
                color = if hp <= 25 { ENEMY } else { FRIEND };
                format!("{hp} HP")
            }
            Readout::RewardKey(index) => {
                let button =
                    controls.label([Action::Mine, Action::Buildable, Action::Drone][index]);
                format!("[{}]", short(&button, 4))
            }
            Readout::Reward(index) => {
                color = if standing.ready[index] { ORANGE } else { MUTED };
                if standing.ready[index] {
                    "READY".into()
                } else {
                    charges[index].1.to_string()
                }
            }
            Readout::Feed(index) => feed
                .0
                .iter()
                .rev()
                .nth(index)
                .map(|event| {
                    color = if event.killer == Some(soldier.id) {
                        FRIEND
                    } else if event.victim == soldier.id {
                        ENEMY
                    } else {
                        PALE
                    };
                    let killer = event.killer.map_or("World", name);
                    format!(
                        "{}    [{}]    {}",
                        short(killer, 18),
                        event.cause.label(),
                        short(name(event.victim), 18)
                    )
                })
                .unwrap_or_default(),
        };
        if text.0 != value {
            visibility.set_if_neq(if value.is_empty() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
            text.0 = value;
        }
        if tint.0 != color {
            tint.0 = color;
        }
    }
}

fn scores(rules: &MatchRules, id: u32, team: u8) -> (u32, u32) {
    if !rules.mode.team_based() {
        let rival = rules
            .players
            .keys()
            .filter(|&&other| other != id)
            .map(|&other| rules.points(other))
            .max()
            .unwrap_or(0);
        return (rules.points(id), rival);
    }
    let teams = &rules.scores[..rules.settings.team_count as usize];
    let rival = teams
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != team as usize)
        .map(|(_, &score)| score)
        .max()
        .unwrap_or(0);
    (teams.get(team as usize).copied().unwrap_or_default(), rival)
}
