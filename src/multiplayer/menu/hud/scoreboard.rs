use super::{
    ControlSettings, DARK, ENEMY, FRIEND, LocalPlayer, MUTED, MatchRules, Menu, MenuFont, ORANGE,
    PALE, Page, Phase, Soldier, canvas, frame, label, rect, short,
};
use crate::{
    input::Action,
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

#[derive(Default)]
pub(super) struct State {
    board: Option<Board>,
    until: f32,
}

pub(super) fn update(
    mut commands: Commands,
    roots: Query<Entity, With<Scoreboard>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    controls: Res<ControlSettings>,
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
    let held = controls.bindings[&Action::Scoreboard]
        .iter()
        .any(|b| b.held(&keys, &mouse));
    if menu.page != Page::Playing || (!held && rules.phase == Phase::Playing) {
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
    commands
        .spawn((
            Scoreboard,
            GlobalZIndex(90),
            canvas(),
            BackgroundColor(Color::srgba(0., 0., 0., 0.48)),
        ))
        .with_children(|root| {
            root.spawn(frame()).with_children(|p| {
                p.spawn((rect(131., 41., 1018., 635.), BackgroundColor(DARK)));
                p.spawn((rect(132., 41., 1016., 3.), BackgroundColor(ORANGE)));
                p.spawn((label(&face, title, 40., ORANGE), rect(158., 59., 545., 47.)));
                p.spawn((label(&face, status, 17., PALE), rect(161., 108., 482., 22.)));
                for (index, value) in board.scores.iter().enumerate() {
                    let ink = if index == me.team as usize {
                        FRIEND
                    } else {
                        ENEMY
                    };
                    let x = 1122. - (board.scores.len() - index) as f32 * 80.;
                    p.spawn((
                        label(&face, format!("TEAM {}", index + 1), 14., MUTED),
                        rect(x, 70., 79., 19.),
                    ));
                    p.spawn((
                        label(&face, value.to_string(), 25., ink),
                        rect(x, 92., 79., 30.),
                    ));
                }
                p.spawn((
                    label(&face, "PLAYER", 15., MUTED),
                    rect(189., 143., 240., 21.),
                ));
                for (i, name) in ["SCORE", "KILLS", "DEATHS", "ASSISTS", "CAPTURES", "DEFENDS"]
                    .iter()
                    .enumerate()
                {
                    p.spawn((
                        label(&face, *name, 15., MUTED),
                        rect(505. + i as f32 * 103., 143., 96., 21.),
                    ));
                }
                for (i, line) in board.lines.iter().enumerate() {
                    let y = 168. + i as f32 * 25.;
                    let ink = if line.local {
                        Color::BLACK
                    } else {
                        Color::WHITE
                    };
                    let bg = if line.local {
                        ORANGE
                    } else {
                        Color::srgba(0.18, 0.23, 0.27, 0.5)
                    };
                    let ally = line.local || rules.mode.team_based() && me.team == line.team;
                    p.spawn((rect(158., y, 963., 23.), BackgroundColor(bg)));
                    p.spawn((
                        rect(158., y, 4., 23.),
                        BackgroundColor(if ally { FRIEND } else { ENEMY }),
                    ));
                    if rules.mode.team_based() {
                        p.spawn((
                            label(&face, (line.team + 1).to_string(), 15., ink),
                            rect(169., y + 3., 18., 20.),
                        ));
                    }
                    p.spawn((
                        label(&face, &line.name, 18., ink),
                        rect(189., y + 2., 300., 21.),
                    ));
                    for (j, stat) in line.stats.iter().enumerate() {
                        p.spawn((
                            label(&face, stat.to_string(), 18., ink),
                            rect(505. + j as f32 * 103., y + 2., 93., 21.),
                        ));
                    }
                }
                let note = if board.phase == Phase::Finished {
                    "ENTER    RETURN TO MAIN MENU"
                } else {
                    "ESC    MATCH MENU"
                };
                p.spawn((label(&face, note, 17., PALE), rect(158., 635., 420., 25.)));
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
                        label(&face, award, 17., ORANGE),
                        rect(561., 635., 458., 25.),
                    ));
                }
                if let Some(ms) = board.ping {
                    p.spawn((
                        label(&face, format!("{ms} MS"), 17., MUTED),
                        rect(1030., 635., 90., 25.),
                    ));
                }
            });
        });
    state.board = Some(board);
}

pub(super) fn finish(
    rules: Res<MatchRules>,
    local: Query<&Soldier, With<LocalPlayer>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut menu: ResMut<Menu>,
    mut last: Local<Option<u64>>,
    mut launch: MessageWriter<Launch>,
) {
    if rules.phase != Phase::Finished {
        return;
    }
    if *last != Some(rules.match_id)
        && let Ok(me) = local.single()
    {
        *last = Some(rules.match_id);
        if menu.player.profile.apply(&rules, me.id) {
            menu.save_player();
        }
    }
    if menu.page == Page::Playing && keys.just_pressed(KeyCode::Enter) {
        launch.write(Launch::Menu);
    }
}
