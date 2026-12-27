use crate::{
    GameState,
    hud::native::{self, NativeText, rect},
    rounds::{Gait, RoundProfile},
};
use bevy::{
    picking::{events::PointerPress, hover::Hovered, pointer::PointerButton},
    prelude::*,
    ui_widgets::Button,
};
#[derive(
    Resource, Default, Debug, Clone, Copy, Eq, PartialEq, serde::Deserialize, serde::Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    #[default]
    Original,
    Easy,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        if self.quests_enabled() {
            "Original"
        } else {
            "Easy"
        }
    }
    pub fn quests_enabled(self) -> bool {
        matches!(self, Self::Original)
    }
    fn heading(self) -> String {
        format!("ZOMBIES\nORIGINS - {}", self.label().to_uppercase())
    }
    pub fn gait(self, p: &RoundProfile, round: u32, random: u32) -> Gait {
        if self.quests_enabled() {
            return p.gait(round, random);
        }
        let base = match round {
            0 | 1 => 1,
            _ => 2 * (round - 1).min(255),
        };
        let speed = base.saturating_add(random % p.speed_random_band);
        match speed {
            x if x <= p.gait_thresholds[0] => Gait::Walk,
            x if x <= p.gait_thresholds[1] => Gait::Run,
            _ => Gait::Sprint,
        }
    }
}

#[derive(Copy, Clone, Message)]
pub enum FrontendAction {
    StartSolo,
    SelectDifficulty(Difficulty),
    Restart,
    MainMenu,
    Exit,
}
use FrontendAction::*;
#[derive(Component)]
struct Screen;
#[derive(Component)]
struct Heading;
#[derive(Component)]
struct Entry(usize, FrontendAction);
#[derive(Default, Resource)]
struct Focus(usize);
#[derive(Clone, Copy, Debug, SystemSet, Hash, Eq, PartialEq)]
pub(crate) struct ApplyFrontendActions;
pub struct FrontendPlugin;
impl Plugin for FrontendPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<FrontendAction>()
            .init_resource::<Focus>()
            .init_resource::<Difficulty>()
            .add_observer(click)
            .add_systems(
                crate::session::SessionTeardown,
                crate::session::clear::<FrontendAction>,
            )
            .add_systems(
                Update,
                (keyboard, dispatch.in_set(ApplyFrontendActions), highlight).chain(),
            );
        for s in [GameState::MainMenu, GameState::GameOver, GameState::Ending] {
            app.add_systems(OnEnter(s.clone()), draw)
                .add_systems(OnExit(s), hide);
        }
    }
}

fn hide(mut cmd: Commands, q: Query<Entity, With<Screen>>) {
    for id in &q {
        cmd.entity(id).despawn();
    }
}

fn draw(
    mut cmd: Commands,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    s: Res<State<GameState>>,
    d: Res<Difficulty>,
    mut focus: ResMut<Focus>,
    server: Res<AssetServer>,
    game: Option<Res<crate::assets::GameDefinition>>,
) {
    let Ok(cam) = cameras.single() else { return };
    focus.0 = 0;
    let main = **s == GameState::MainMenu;
    let rows: &[(&str, FrontendAction)] = match **s {
        GameState::MainMenu => &[
            ("START SOLO", StartSolo),
            (
                "ORIGINAL DIFFICULTY",
                SelectDifficulty(Difficulty::Original),
            ),
            ("EASY DIFFICULTY", SelectDifficulty(Difficulty::Easy)),
            ("EXIT APPLICATION", Exit),
        ],
        GameState::GameOver => &[
            ("RESTART", Restart),
            ("QUIT TO MENU", MainMenu),
            ("EXIT APPLICATION", Exit),
        ],
        _ => return,
    };
    let bg = if main {
        Color::linear_rgb(0.015, 0.015, 0.015)
    } else {
        Color::NONE
    };
    let root = cmd
        .spawn((
            Screen,
            native::Canvas,
            UiTargetCamera(cam),
            UiTransform::default(),
            GlobalZIndex(110),
            BackgroundColor(bg),
            rect(0., 0., 1280., 720.),
        ))
        .id();
    if main {
        if let Some(g) = game
            && g.content
                .ui_assets
                .iter()
                .any(|x| x.id.0 == "ui.menu_zm_map_tomb")
        {
            cmd.spawn((
                ChildOf(root),
                native::image(&g, &server, "menu_zm_map_tomb"),
                rect(665., 86., 430., 530.),
            ));
        }
        cmd.spawn((
            ChildOf(root),
            Heading,
            rect(110., 92., 560., 120.),
            NativeText::new(d.heading(), 42.),
        ));
    }
    let y = if main { 264. } else { 558. };
    for (i, &(name, a)) in rows.iter().enumerate() {
        let row = cmd
            .spawn((
                ChildOf(root),
                Button,
                Entry(i, a),
                Hovered::default(),
                BackgroundColor(Color::NONE),
                rect(110., y + 38. * i as f32, 480., 34.),
            ))
            .id();
        cmd.spawn((
            ChildOf(row),
            rect(10., 0., 460., 34.),
            NativeText::new(name, 27.),
        ));
    }
    cmd.spawn((
        ChildOf(root),
        rect(110., 690., 900., 26.),
        NativeText::new(
            "ENTER  Select       ESC  Back       Arrow Keys  Navigate",
            18.,
        ),
    ));
}

fn click(
    e: On<PointerPress>,
    q: Query<&Entry>,
    mut f: ResMut<Focus>,
    mut send: MessageWriter<FrontendAction>,
) {
    if e.button != PointerButton::Primary {
        return;
    }
    if let Ok(row) = q.get(e.entity) {
        f.0 = row.0;
        send.write(row.1);
    }
}

fn highlight(mut f: ResMut<Focus>, mut q: Query<(&Entry, Ref<Hovered>, &mut BackgroundColor)>) {
    for (row, h, _) in &q {
        if h.0 && h.is_changed() {
            f.0 = row.0
        }
    }
    for (row, _, mut bg) in &mut q {
        bg.0 = if f.0 != row.0 {
            Color::NONE
        } else {
            Color::linear_rgba(0.85, 0.3, 0.02, 0.8)
        }
    }
}

fn keyboard(
    k: Res<ButtonInput<KeyCode>>,
    mut f: ResMut<Focus>,
    q: Query<&Entry>,
    s: Res<State<GameState>>,
    mut send: MessageWriter<FrontendAction>,
) {
    use KeyCode::*;
    let n = q.iter().count();
    if n > 0 {
        f.0 = (f.0 + n + k.just_pressed(ArrowDown) as usize - k.just_pressed(ArrowUp) as usize) % n
    }
    let chosen = q.iter().find(|r| r.0 == f.0).map(|r| r.1);
    let mut press = |key, a| {
        if k.just_pressed(key) {
            send.write(a);
        }
    };
    match **s {
        GameState::MainMenu => {
            press(Enter, chosen.unwrap_or(StartSolo));
            press(Digit1, SelectDifficulty(Difficulty::Original));
            press(Digit2, SelectDifficulty(Difficulty::Easy));
            press(Escape, Exit);
        }
        GameState::GameOver => {
            if let Some(a) = chosen {
                press(Enter, a)
            }
            press(Escape, MainMenu)
        }
        _ => (),
    }
}

fn dispatch(
    mut cmd: Commands,
    mut events: MessageReader<FrontendAction>,
    s: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    mut d: ResMut<Difficulty>,
    mut q: Query<&mut NativeText, With<Heading>>,
    mut exit: MessageWriter<AppExit>,
) {
    for &a in events.read() {
        match (s.get(), a) {
            (GameState::MainMenu, SelectDifficulty(v)) => {
                *d = v;
                for mut t in &mut q {
                    t.value = v.heading()
                }
            }
            (GameState::MainMenu, StartSolo)
            | (GameState::Paused | GameState::GameOver, Restart) => {
                next.set(GameState::StartingSession)
            }
            (GameState::Paused | GameState::GameOver, MainMenu) => {
                cmd.queue(crate::session::teardown);
                next.set(GameState::MainMenu)
            }
            (_, Exit) => {
                exit.write(AppExit::Success);
            }
            _ => (),
        }
    }
}
