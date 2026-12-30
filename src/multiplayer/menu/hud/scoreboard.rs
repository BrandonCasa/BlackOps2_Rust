use super::{
    DARK, ENEMY, FRIEND, LocalPlayer, MUTED, MatchRules, Menu, MenuFont, ORANGE, PALE, Page, Phase,
    Soldier, canvas, frame, icon, label, rect, short,
};
use crate::{
    input::{GameInput, gamepad::Gamepads},
    multiplayer::{Launch, MatchConfig, maps, network::Client, rules::Mode},
};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Scoreboard;

#[derive(PartialEq)]
struct Line {
    local: bool,
    team: u8,
    name: String,
    stats: [u32; 6],
}

#[derive(PartialEq)]
struct Board {
    phase: Phase,
    round: u32,
    scores: Vec<u32>,
    lines: Vec<Line>,
    ping: Option<u32>,
}

pub(super) struct State {
    board: Option<Board>,
    until: f32,
    header: ImageNode,
    row: ImageNode,
    footer: ImageNode,
}

// Keep the vector plates loaded between presses of the scoreboard key.
impl FromWorld for State {
    fn from_world(world: &mut World) -> Self {
        let server = world.resource::<AssetServer>();
        Self {
            board: None,
            until: 0.,
            header: icon(server, "board_header", Color::WHITE),
            row: icon(server, "board_row", Color::WHITE),
            footer: icon(server, "board_footer", Color::WHITE),
        }
    }
}

const HEADER: f32 = 120.;
const ROW: f32 = 25.;
const FOOTER: f32 = 52.;

fn column(index: usize, top: f32) -> Node {
    rect(530. + index as f32 * 100., top, 100., 21.)
}

pub(super) fn update(
    mut commands: Commands,
    roots: Query<Entity, With<Scoreboard>>,
    input: Res<GameInput>,
    local: Query<&Soldier, With<LocalPlayer>>,
    players: Query<&Soldier>,
    rules: Res<MatchRules>,
    config: Res<MatchConfig>,
    face: Res<MenuFont>,
    client: Option<Res<Client>>,
    menu: Res<Menu>,
    time: Res<Time<Real>>,
    mut state: Local<State>,
) {
    if menu.page != Page::Playing || (!input.scoreboard && rules.phase == Phase::Playing) {
        if state.board.take().is_some() {
            for root in &roots {
                commands.entity(root).despawn();
            }
        }
        return;
    }
    let Ok(me) = local.single() else { return };
    let now = time.elapsed_secs();
    if state.board.as_ref().is_some_and(|b| b.phase == rules.phase) && now < state.until {
        return;
    }
    state.until = now + 0.15;
    let lines = rules
        .leaderboard()
        .into_iter()
        .map(|id| {
            let p = &rules.players[&id];
            let name = players
                .iter()
                .find(|s| s.id == id)
                .map_or("Player", |s| s.name.as_str());
            Line {
                local: id == me.id,
                team: p.team,
                name: short(name, 24),
                stats: [p.score, p.kills, p.deaths, p.assists, p.captures, p.defends],
            }
        })
        .collect();
    let scores = if !rules.mode.team_based() {
        Vec::new()
    } else if matches!(rules.mode, Mode::CaptureTheFlag | Mode::OneFlag)
        && rules.phase == Phase::Finished
        && rules.settings.round_limit > 0
    {
        rules.round_wins.map(u32::from).to_vec()
    } else {
        rules.scores[..rules.settings.team_count as usize].to_vec()
    };
    let board = Board {
        phase: rules.phase,
        round: rules.round,
        lines,
        scores,
        ping: client.as_ref().map(|c| c.ping_ms()),
    };
    if state.board.as_ref() == Some(&board) {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    let title = if board.phase == Phase::Playing {
        rules.mode.title().to_uppercase()
    } else {
        rules.hint(me.id).to_uppercase()
    };
    let level = maps()
        .iter()
        .find(|m| m.id == config.map)
        .map_or("", |m| m.name);
    let status = format!(
        "{}   /   {}   /   ROUND {}",
        level.to_uppercase(),
        rules.mode.title().to_uppercase(),
        rules.round
    );
    let height = board.lines.len() as f32 * ROW;
    let top = ((720. - HEADER - height - FOOTER) * 0.5).floor();
    let rows = top + HEADER;
    let bottom = rows + height;
    let center = TextLayout::justify(Justify::Center);
    commands
        .spawn((
            Scoreboard,
            GlobalZIndex(90),
            canvas(),
            BackgroundColor(Color::srgba(0., 0., 0., 0.48)),
        ))
        .with_children(|root| {
            root.spawn(frame()).with_children(|p| {
                p.spawn((state.header.clone(), rect(128., top, 1024., HEADER)));
                p.spawn((rect(128., rows, 1024., height), BackgroundColor(DARK)));
                p.spawn((state.footer.clone(), rect(128., bottom, 1024., FOOTER)));
                p.spawn((
                    label(&face, title, 40., ORANGE),
                    rect(150., top + 12., 450., 47.),
                ));
                p.spawn((
                    label(&face, status, 17., PALE),
                    rect(152., top + 57., 450., 22.),
                ));
                for (index, value) in board.scores.iter().enumerate() {
                    let ink = if index == me.team as usize {
                        FRIEND
                    } else {
                        ENEMY
                    };
                    let x = 1136. - (board.scores.len() - index) as f32 * 88.;
                    p.spawn((
                        label(&face, format!("TEAM {}", index + 1), 15., MUTED),
                        rect(x, top + 16., 88., 19.),
                    ))
                    .insert(center);
                    let size = if *value < 10000 { 32. } else { 26. };
                    p.spawn((
                        label(&face, value.to_string(), size, ink),
                        rect(x, top + 50. - size * 0.5, 88., 36.),
                    ))
                    .insert(center);
                    p.spawn((rect(x + 12., top + 71., 64., 2.), BackgroundColor(ink)));
                }
                let name_x = if rules.mode.team_based() { 174. } else { 150. };
                p.spawn((
                    label(&face, "PLAYER", 15., MUTED),
                    rect(name_x, rows - 23., 240., 21.),
                ));
                for (i, name) in ["SCORE", "KILLS", "DEATHS", "ASSISTS", "CAPTURES", "DEFENDS"]
                    .iter()
                    .enumerate()
                {
                    p.spawn((label(&face, *name, 15., MUTED), column(i, rows - 23.)))
                        .insert(center);
                }
                for (i, line) in board.lines.iter().enumerate() {
                    let y = rows + i as f32 * ROW;
                    let (ink, tint) = if line.local {
                        (Color::BLACK, ORANGE)
                    } else {
                        (Color::WHITE, Color::srgba(0.22, 0.27, 0.31, 0.68))
                    };
                    let ally = line.local || rules.mode.team_based() && me.team == line.team;
                    p.spawn((
                        ImageNode {
                            color: tint,
                            ..state.row.clone()
                        },
                        rect(128., y, 1024., ROW - 1.),
                    ));
                    p.spawn((
                        rect(128., y, 5., ROW - 1.),
                        BackgroundColor(if ally { FRIEND } else { ENEMY }),
                    ));
                    if rules.mode.team_based() {
                        p.spawn((
                            label(&face, (line.team + 1).to_string(), 16., ink),
                            rect(138., y + 3., 28., 20.),
                        ))
                        .insert(center);
                    }
                    p.spawn((
                        label(&face, &line.name, 18., ink),
                        rect(name_x, y + 2., 530. - name_x, 21.),
                    ));
                    for (j, stat) in line.stats.iter().enumerate() {
                        p.spawn((label(&face, stat.to_string(), 18., ink), column(j, y + 2.)))
                            .insert(center);
                    }
                }
                let note = if board.phase == Phase::Finished {
                    "ENTER / A    RETURN TO MENU"
                } else {
                    "ESC / START    MATCH MENU"
                };
                p.spawn((
                    label(&face, note, 17., PALE),
                    rect(150., bottom + 14., 232., 25.),
                ));
                if board.phase == Phase::Finished
                    && let Some(standing) = rules.player(me.id)
                {
                    let profile = &menu.player.profile;
                    let award = if let Some(error) = &menu.error {
                        short(error, 46)
                    } else {
                        format!(
                            "+{} XP     /     LV {}     /     {}",
                            standing.xp,
                            profile.level(),
                            profile.rank().to_uppercase()
                        )
                    };
                    p.spawn((
                        label(&face, award, 16., ORANGE),
                        rect(386., bottom + 15., 620., 25.),
                    ))
                    .insert(center);
                }
                if let Some(ms) = board.ping {
                    p.spawn((
                        label(&face, format!("{ms} MS"), 17., MUTED),
                        rect(1010., bottom + 14., 120., 25.),
                    ))
                    .insert(TextLayout::justify(Justify::Right));
                }
            });
        });
    state.board = Some(board);
}

pub(super) fn finish(
    rules: Res<MatchRules>,
    local: Query<&Soldier, With<LocalPlayer>>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Gamepads,
    mut menu: ResMut<Menu>,
    mut last: Local<Option<u64>>,
    mut launch: MessageWriter<Launch>,
) {
    if rules.phase != Phase::Finished {
        return;
    }
    let shown = *last == Some(rules.match_id);
    if !shown && let Ok(me) = local.single() {
        *last = Some(rules.match_id);
        if menu.player.profile.apply(&rules, me.id) {
            menu.save_player();
        }
    }
    // A jump on the winning tick or a menu selection must not dismiss the results.
    if menu.page == Page::Playing
        && shown
        && !menu.is_changed()
        && (keys.just_pressed(KeyCode::Enter) || pads.just_pressed(GamepadButton::South))
    {
        launch.write(Launch::Menu);
    }
}
