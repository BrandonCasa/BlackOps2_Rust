mod loading;
mod radar;
mod scoreboard;

use super::{
    Menu, Page,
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
use bevy::{prelude::*, time::common_conditions::on_timer};
use std::time::Duration;

const FRIEND: Color = Color::srgb(0.31, 0.87, 1.);
const ENEMY: Color = Color::srgb(1., 0.32, 0.15);
const MUTED: Color = Color::srgb(0.87, 0.93, 0.98);

fn text_shadow() -> TextShadow {
    TextShadow {
        offset: Vec2::splat(1.),
        ..default()
    }
}

#[derive(Component)]
struct HudLayer;

fn overlay_visibility(
    blocked: Res<super::InputBlocked>,
    mut layers: Query<(Ref<HudLayer>, &mut Visibility)>,
) {
    for (layer, mut visibility) in &mut layers {
        if blocked.is_changed() || layer.is_added() {
            *visibility = if blocked.0 {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
}

#[derive(Component)]
enum Readout {
    Clock,
    Score,
    Mode,
    Hint,
    Weapon,
    Magazine,
    Reserve,
    Gear,
    Health,
    RewardKey(usize),
    Reward(usize),
    Feed(usize),
}

#[test]
fn opening_the_match_menu_hides_both_hud_layers_until_resume() {
    let mut app = App::new();
    app.init_resource::<super::InputBlocked>()
        .add_systems(Update, overlay_visibility);
    let layers = [0, 1].map(|_| {
        app.world_mut()
            .spawn((HudLayer, Visibility::Inherited))
            .id()
    });
    for (blocked, expected) in [(true, Visibility::Hidden), (false, Visibility::Inherited)] {
        app.world_mut().resource_mut::<super::InputBlocked>().0 = blocked;
        app.update();
        for entity in layers {
            assert_eq!(app.world().get::<Visibility>(entity), Some(&expected));
        }
    }
}

#[test]
fn a_joining_player_builds_the_hud_once_with_the_hosts_rules() {
    use crate::multiplayer::{Level, rules::Mode};

    for hardcore in [true, false] {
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

        app.world_mut()
            .resource_mut::<MatchRules>()
            .settings
            .hardcore = hardcore;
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
                overlay_visibility,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                feedback,
                readouts.run_if(on_timer(Duration::from_millis(50))),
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
                    p.spawn((
                        icon(&server, "score", Color::WHITE),
                        rect(40., 565., 293., 118.),
                    ));
                    p.spawn((
                        Feedback::Ammo,
                        icon(&server, "ammo", Color::WHITE),
                        rect(947., 565., 293., 118.),
                    ));
                    for (readout, size, color, node) in [
                        (Readout::Clock, 24., Color::WHITE, rect(69., 588., 76., 30.)),
                        (
                            Readout::Score,
                            26.,
                            Color::WHITE,
                            rect(69., 617., 248., 34.),
                        ),
                        (Readout::Mode, 16., MUTED, rect(69., 651., 246., 21.)),
                        (
                            Readout::Weapon,
                            18.,
                            Color::WHITE,
                            rect(974., 586., 241., 21.),
                        ),
                        (
                            Readout::Magazine,
                            42.,
                            Color::WHITE,
                            rect(1040., 606., 82., 51.),
                        ),
                        (
                            Readout::Reserve,
                            25.,
                            Color::WHITE,
                            rect(1124., 620., 95., 33.),
                        ),
                        (
                            Readout::Gear,
                            16.,
                            Color::WHITE,
                            rect(977., 654., 239., 21.),
                        ),
                        (Readout::Health, 17., FRIEND, rect(151., 593., 140., 23.)),
                    ] {
                        let right =
                            matches!(readout, Readout::Weapon | Readout::Magazine | Readout::Gear);
                        let mut entity = p.spawn((readout, label(&face, "", size, color), node));
                        if right {
                            entity.insert(TextLayout::no_wrap().with_justify(Justify::Right));
                        }
                    }
                    if !rules.mode.party() {
                        for (index, id) in config.streaks.iter().enumerate() {
                            let y = 385. + index as f32 * 59.;
                            p.spawn((
                                rect(1128., y, 106., 54.),
                                BackgroundColor(Color::srgba(0.025, 0.055, 0.076, 0.73)),
                            ));
                            p.spawn((
                                RewardIcon {
                                    index,
                                    id: id.clone(),
                                },
                                reward_icon(&server, id),
                                rect(1182., y + 2., 48., 48.),
                            ));
                            p.spawn((
                                Readout::RewardKey(index),
                                label(&face, "", 16., Color::WHITE),
                                rect(1135., y + 6., 48., 20.),
                            ));
                            p.spawn((
                                Readout::Reward(index),
                                label(&face, "", 15., MUTED),
                                rect(1135., y + 28., 48., 20.),
                            ));
                            p.spawn((
                                rect(1128., y + 51., 106., 3.),
                                BackgroundColor(Color::srgba(0.65, 0.82, 0.91, 0.36)),
                            ));
                            p.spawn((
                                ChargeMeter(index),
                                rect(1128., y + 51., 0., 3.),
                                BackgroundColor(FRIEND),
                            ));
                        }
                    }
                }
                p.spawn((
                    Readout::Hint,
                    label(&face, "", 21., Color::WHITE),
                    text_shadow(),
                    rect(296., 55., 688., 36.),
                ))
                .insert(TextLayout::no_wrap().with_justify(Justify::Center));
                for index in 0..5 {
                    p.spawn((
                        Readout::Feed(index),
                        label(&face, "", 16., PALE),
                        text_shadow(),
                        rect(55., 422. + index as f32 * 22., 470., 23.),
                    ));
                }
            });
        });
}

fn feedback(
    actor: Query<(&Soldier, &WeaponInventory, &Vitality), With<LocalPlayer>>,
    mut images: Query<(&Feedback, &mut ImageNode)>,
) {
    let Ok((soldier, inventory, life)) = actor.single() else {
        return;
    };
    for (effect, mut image) in &mut images {
        let alpha = match effect {
            Feedback::Ammo if health(life) > 0 && !soldier.remote_camera() => 1.,
            Feedback::Ammo => 0.,
            Feedback::Damage => {
                soldier
                    .damage_flash
                    .max(if health(life) <= 25 { 0.48 } else { 0. })
            }
            Feedback::Hit => soldier.hit_marker,
            Feedback::Crosshair if health(life) > 0 && !soldier.remote_camera() => {
                0.86 * (1. - inventory.ads)
            }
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
    mut icons: Query<(&mut RewardIcon, &mut ImageNode)>,
    mut meters: Query<(&ChargeMeter, &mut Node, &mut BackgroundColor)>,
    mut text: Query<(&Readout, &mut Text, &mut TextColor)>,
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
        let width = px(106. * charges[meter.0].0);
        let color = if ready { ORANGE } else { FRIEND };
        if node.width != width {
            node.width = width;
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
    for (item, mut text, mut tint) in &mut text {
        let mut color = tint.0;
        let value = match *item {
            Readout::Clock if rules.overtime => "OT".into(),
            Readout::Clock if rules.settings.time_limit == 0 => "—".into(),
            Readout::Clock => clock(rules.remaining.max(0.).ceil() as u32),
            Readout::Score => {
                let (ours, theirs) = scores(&rules, soldier.id, standing.team);
                color = if ours > theirs {
                    FRIEND
                } else if ours < theirs {
                    ENEMY
                } else {
                    Color::WHITE
                };
                format!("{ours}   /   {theirs}")
            }
            Readout::Mode => format!("{}    R{}", rules.mode.title().to_uppercase(), rules.round),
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
            Readout::Weapon | Readout::Magazine | Readout::Reserve | Readout::Gear
                if !alive || soldier.remote_camera() =>
            {
                String::new()
            }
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
            Readout::Magazine => current
                .map(|gun| {
                    let magazine = gun.magazine + gun.left_magazine.unwrap_or(0);
                    color = if magazine == 0 { ENEMY } else { Color::WHITE };
                    magazine.to_string()
                })
                .unwrap_or_default(),
            Readout::Reserve => definition
                .map(|w| format!("/  {}", inventory.reserve(w)))
                .unwrap_or_default(),
            Readout::Gear => format!(
                "LETHAL   {}       TACTICAL   {}",
                soldier.grenades, soldier.tactical
            ),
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
