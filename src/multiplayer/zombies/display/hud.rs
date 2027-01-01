use super::*;
use crate::{
    hud::native::{self, Canvas, NativeText, Opacity, SafeAnchor, rect},
    input::Action,
    maps::MapId,
    multiplayer::{
        network::MAX_ZOMBIES_PLAYERS,
        zombies::{DOWNED_SECONDS, REVIVE_SECONDS},
    },
    rendering::display::GameUiCamera,
};
use std::fmt::Write;

const SEATS: usize = MAX_ZOMBIES_PLAYERS as usize;
const COLORS: [Color; SEATS] = [
    Color::WHITE,
    Color::srgb(0.48, 0.82, 1.),
    Color::srgb(1., 0.78, 0.27),
    Color::srgb(0.52, 0.95, 0.62),
];
const EMBER: Color = Color::srgb(0.97, 0.45, 0.23);
const MUTED: Color = Color::srgb(0.76, 0.78, 0.8);

pub(super) fn install(app: &mut App) {
    native::install(app);
    app.add_systems(PostStartup, setup)
        .add_systems(Update, refresh);
}

#[derive(Component, Clone, Copy)]
enum Panel {
    Damage,
    Hit,
    Crosshair,
    Progress,
    Score(usize),
    Board,
    BoardRow(usize),
    Mark { index: u32, count: u32 },
}

#[derive(Component, Clone, Copy)]
enum Field {
    Round,
    Weapon,
    Ammo,
    Name(usize),
    Points(usize),
    Kills(usize),
    Condition(usize),
    Details,
    Prompt,
    Status,
    Title,
    Footer,
}

fn right(size: f32) -> NativeText {
    NativeText {
        align: Justify::Right,
        ..NativeText::new("", size)
    }
}

fn setup(
    mut commands: Commands,
    cameras: Query<Entity, With<GameUiCamera>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    let Ok(camera) = cameras.single() else { return };
    commands.spawn((
        Panel::Damage,
        native::image(&game, &server, "overlay_low_health"),
        Opacity(0.),
        native::NativeUiRoot,
        UiTargetCamera(camera),
        GlobalZIndex(29),
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        Pickable::IGNORE,
    ));

    commands
        .spawn((
            Canvas,
            UiTargetCamera(camera),
            GlobalZIndex(30),
            rect(0., 0., 1280., 720.),
            UiTransform::default(),
            Pickable::IGNORE,
        ))
        .with_children(|canvas| {
            if game.map == MapId::DeadAir {
                crate::maps::dead_air::salvage::hud(canvas);
            }
            let marks = if game.map == MapId::Origins {
                "chalkmarks_hellcatraz"
            } else {
                "chalkmarks"
            };
            for index in 0..2 {
                for count in 1..=5 {
                    let left = index as f32 * 96.;
                    canvas.spawn((
                        Panel::Mark { index, count },
                        native::image(&game, &server, &format!("{marks}_{count}")),
                        rect(left, 624., 96., 96.),
                        SafeAnchor::left(left),
                        Visibility::Hidden,
                    ));
                }
            }
            canvas.spawn((
                Field::Round,
                NativeText::new("", 84.).color(EMBER),
                rect(26., 616., 230., 94.),
                SafeAnchor::left(26.),
            ));
            for (slot, color) in COLORS.iter().copied().enumerate() {
                let y = 550. - slot as f32 * 38.;
                canvas
                    .spawn((
                        Panel::Score(slot),
                        SafeAnchor::right(886.),
                        rect(886., y, 364., 38.),
                        Visibility::Hidden,
                    ))
                    .with_children(|row| {
                        row.spawn((
                            ImageNode {
                                color: Color::linear_rgb(0.21, 0., 0.),
                                ..native::image(&game, &server, "scorebar_zom_1")
                            },
                            rect(206., 0., 158., 38.),
                        ));
                        row.spawn((
                            Field::Name(slot),
                            right(22.).color(color),
                            rect(0., 7., 201., 24.),
                        ));
                        row.spawn((
                            Field::Points(slot),
                            NativeText::new("", 34.).color(color),
                            rect(217., 2., 142., 36.),
                        ));
                    });
            }
            canvas.spawn((
                Field::Weapon,
                right(24.),
                rect(779., 602., 452., 28.),
                SafeAnchor::right(779.),
            ));
            canvas.spawn((
                Field::Ammo,
                right(43.),
                rect(935., 628., 296., 48.),
                SafeAnchor::right(935.),
            ));
            canvas
                .spawn((Panel::Crosshair, rect(640., 360., 0., 0.)))
                .with_children(|center| {
                    for bounds in [
                        (-15., -1., 8., 2.),
                        (7., -1., 8., 2.),
                        (-1., -15., 2., 8.),
                        (-1., 7., 2., 8.),
                    ] {
                        center.spawn((
                            rect(bounds.0, bounds.1, bounds.2, bounds.3),
                            BackgroundColor(Color::srgba(1., 1., 1., 0.86)),
                        ));
                    }
                });
            canvas.spawn((
                Panel::Hit,
                native::image(&game, &server, "damage_feedback"),
                rect(625., 345., 30., 60.),
                Visibility::Hidden,
                ZIndex(1),
            ));
            canvas.spawn((
                Field::Prompt,
                NativeText::new("", 24.).centered(),
                rect(268., 417., 744., 32.),
            ));
            canvas.spawn((
                Field::Status,
                NativeText::new("", 28.).color(EMBER).centered(),
                rect(265., 137., 750., 36.),
            ));
            canvas.spawn((
                Panel::Progress,
                BackgroundColor(Color::WHITE),
                rect(525., 455., 0., 3.),
            ));
            canvas
                .spawn((
                    Panel::Board,
                    rect(290., 157., 700., 370.),
                    ZIndex(5),
                    Visibility::Hidden,
                    BackgroundColor(Color::srgba(0.008, 0.011, 0.014, 0.92)),
                ))
                .with_children(|board| {
                    board.spawn((rect(0., 0., 700., 3.), BackgroundColor(EMBER)));
                    board.spawn((
                        Field::Title,
                        NativeText::new("", 34.),
                        rect(26., 17., 645., 39.),
                    ));
                    board.spawn((
                        Field::Details,
                        NativeText::new("", 20.).color(MUTED),
                        rect(27., 59., 645., 28.),
                    ));
                    for (text, x) in [
                        ("SURVIVOR", 29.),
                        ("STATE", 305.),
                        ("KILLS", 463.),
                        ("POINTS", 568.),
                    ] {
                        board.spawn((
                            NativeText::new(text, 17.).color(EMBER),
                            rect(x, 105., 127., 20.),
                        ));
                    }
                    for (slot, color) in COLORS.iter().copied().enumerate() {
                        board
                            .spawn((
                                Panel::BoardRow(slot),
                                rect(17., 132. + slot as f32 * 46., 666., 44.),
                                BackgroundColor(Color::srgba(1., 1., 1., 0.055)),
                            ))
                            .with_children(|row| {
                                row.spawn((rect(0., 0., 3., 44.), BackgroundColor(color)));
                                row.spawn((
                                    Field::Name(slot),
                                    NativeText::new("", 23.).color(color),
                                    rect(12., 9., 267., 26.),
                                ));
                                row.spawn((
                                    Field::Condition(slot),
                                    NativeText::new("", 20.),
                                    rect(288., 11., 140., 24.),
                                ));
                                row.spawn((
                                    Field::Kills(slot),
                                    NativeText::new("", 23.),
                                    rect(446., 9., 95., 26.),
                                ));
                                row.spawn((
                                    Field::Points(slot),
                                    NativeText::new("", 23.),
                                    rect(551., 9., 110., 26.),
                                ));
                            });
                    }
                    board.spawn((
                        Field::Footer,
                        NativeText::new("", 19.).color(MUTED),
                        rect(29., 329., 642., 24.),
                    ));
                });
        });
}

fn mark(round: u32, index: u32) -> u32 {
    if round > 10 {
        0
    } else {
        round.saturating_sub(5 * index).min(5)
    }
}

#[derive(Default)]
struct Scratch {
    text: String,
    interact: String,
    reload: String,
    score: String,
    last_points: Option<(u8, u32)>,
    hit_time: f32,
}

fn refresh(
    game: Res<GameDefinition>,
    time: Res<Time>,
    input: Res<GameInput>,
    settings: Res<ControlSettings>,
    survival: Res<Survival>,
    client: Option<Res<Client>>,
    players: Query<(&Survivor, &Vitality, &Transform)>,
    mut panels: Query<(&Panel, &mut Visibility, &mut Node, Option<&mut Opacity>)>,
    mut labels: Query<(&Field, &mut NativeText)>,
    mut cache: Local<Scratch>,
) {
    if settings.is_changed() || cache.interact.is_empty() {
        cache.interact = settings.label(Action::Interact);
        cache.reload = settings.label(Action::Reload);
        cache.score = settings.label(Action::Scoreboard);
    }
    let mut seats = [None; SEATS];
    let mut positions = [Vec3::ZERO; SEATS];
    for (player, life, pose) in &players {
        seats[player.id as usize] = Some((player, life));
        positions[player.id as usize] = pose.translation;
    }
    let local = local_slot(client.as_deref()).and_then(|id| seats[id as usize]);
    let error = client.as_deref().and_then(Client::error);
    let board = survival.over || input.scoreboard || error.is_some();
    let standing = local.is_some_and(|(_, life)| life.state() == LifeState::Standing);
    let inventory = local.map(|(s, _)| &s.inventory);
    let weapon = inventory.and_then(|inv| inv.definition(&game.content.weapons));
    cache.hit_time -= time.delta_secs();
    let points = local.map(|(s, _)| (s.id, s.points));
    if let (Some((before, old)), Some((after, new))) = (cache.last_points, points)
        && before == after
        && new > old
    {
        cache.hit_time = 0.14;
    }
    cache.last_points = points;
    let progress = local.map_or(0., |(s, _)| {
        if !standing || !input.use_held {
            return s.revive;
        }
        let at = positions[s.id as usize];
        seats
            .iter()
            .flatten()
            .filter_map(|(other, life)| {
                (life.state() == LifeState::Downed
                    && at.distance(positions[other.id as usize]) <= game.tuning.use_radius)
                    .then_some(other.revive)
            })
            .fold(0., f32::max)
    });
    let progress = (progress / REVIVE_SECONDS).clamp(0., 1.);
    for (panel, mut visibility, mut node, opacity) in &mut panels {
        let shown = match *panel {
            Panel::Crosshair => !board && standing && inventory.is_some_and(|inv| inv.ads < 0.5),
            Panel::Hit => !board && cache.hit_time > 0.,
            Panel::Score(slot) => !board && seats[slot].is_some(),
            Panel::Board => board,
            Panel::BoardRow(slot) => seats[slot].is_some(),
            Panel::Mark { index, count } => mark(survival.round, index) == count,
            Panel::Progress => {
                let width = px(230. * progress);
                if node.width != width {
                    node.width = width;
                }
                !board && progress > 0.
            }
            Panel::Damage => {
                let damage = local.map_or(0., |(_, life)| {
                    1. - life.current().unwrap_or(0) as f32 / life.maximum() as f32
                });
                if let Some(mut opacity) = opacity {
                    opacity.0 = damage.clamp(0., 0.85);
                }
                !board && damage > 0.
            }
        };
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let Scratch {
        text,
        interact,
        reload,
        score,
        ..
    } = &mut *cache;
    for (field, mut label) in &mut labels {
        text.clear();
        match *field {
            Field::Round if survival.round > 10 => {
                let _ = write!(text, "{}", survival.round);
            }
            Field::Name(slot) => {
                if let Some((s, _)) = seats[slot] {
                    if game.map == crate::maps::MapId::DeadAir {
                        let role = crate::maps::dead_air::cast::name(slot);
                        let first = role.trim_start_matches("Dr. ").split_once(' ').unwrap().0;
                        let _ = write!(text, "{first} / ");
                    }
                    text.extend(s.name.chars().take(19_usize.saturating_sub(text.len())));
                }
            }
            Field::Points(slot) => {
                if let Some((s, _)) = seats[slot] {
                    let _ = write!(text, "{}", s.points);
                }
            }
            Field::Kills(slot) if board => {
                if let Some((s, _)) = seats[slot] {
                    let _ = write!(text, "{}", s.kills);
                }
            }
            Field::Condition(slot) if board => {
                if let Some((_, life)) = seats[slot] {
                    text.push_str(match life.state() {
                        LifeState::Standing => "Alive",
                        LifeState::Downed => "Down",
                        _ => "Eliminated",
                    });
                }
            }
            Field::Weapon if !board => {
                if let Some(w) = weapon {
                    text.push_str(&w.name);
                }
            }
            Field::Ammo if !board => {
                if let (Some(inv), Some(w)) = (inventory, weapon)
                    && let Some(gun) = inv.active()
                {
                    if let Some(left) = gun.left_magazine {
                        let _ = write!(text, "{left} + ");
                    }
                    let _ = write!(text, "{} / {}", gun.magazine, inv.reserve(w));
                }
            }
            Field::Prompt if !board => {
                if let Some((s, life)) = local {
                    match life.state() {
                        LifeState::Downed => {
                            let remaining = (DOWNED_SECONDS - s.downed).max(0.).ceil();
                            let _ = write!(text, "Waiting for a revive   {remaining:.0}s");
                        }
                        LifeState::Standing if !s.prompt.is_empty() => {
                            let _ = write!(text, "[{interact}]  {}", s.prompt);
                        }
                        LifeState::Standing
                            if s.inventory.active().is_some_and(|gun| gun.magazine == 0) =>
                        {
                            if weapon.is_some_and(|w| s.inventory.reserve(w) == 0) {
                                text.push_str("Out of ammo");
                            } else {
                                let _ = write!(text, "[{reload}]  Reload");
                            }
                        }
                        LifeState::HumanTerminal => text.push_str("Eliminated"),
                        _ => {}
                    }
                }
            }
            Field::Status if !board && local.is_none() => text.push_str("Connecting"),
            Field::Status if !board && survival.intermission > 0. => {
                let _ = write!(text, "Next round in {:.0}", survival.intermission.ceil());
            }
            Field::Title if board => text.push_str(if error.is_some() {
                "CONNECTION LOST"
            } else if survival.over {
                "GAME OVER"
            } else {
                "SURVIVAL"
            }),
            Field::Details if board => {
                if let Some(reason) = error {
                    text.push_str(reason);
                } else {
                    let _ = write!(
                        text,
                        "{}    /    ROUND {}    /    {} REMAINING",
                        game.map.title(),
                        survival.round,
                        survival.remaining
                    );
                    if let Some(client) = client.as_deref() {
                        let _ = write!(text, "    /    {} ms", client.ping_ms());
                    }
                }
            }
            Field::Footer if board => {
                text.push_str("[Esc]");
                if survival.over && error.is_none() {
                    text.push_str(" / [Enter] / [A]");
                }
                text.push_str("  Return to menu");
                if !survival.over && error.is_none() {
                    let _ = write!(text, "        [{score}]  Scoreboard");
                }
            }
            _ => {}
        }
        if label.value != *text {
            label.value.clone_from(text);
        }
    }
}

#[test]
fn chalk_tallies_switch_to_digits_after_ten() {
    for round in 0..=10 {
        assert_eq!(mark(round, 0) + mark(round, 1), round);
    }
    assert_eq!([mark(11, 0), mark(11, 1)], [0, 0]);
}
