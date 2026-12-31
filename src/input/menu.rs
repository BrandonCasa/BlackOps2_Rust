use super::{
    Action, Binding, ControlSettings, DlssMode, GraphicsSettings, Setting, SettingsMenu::Pause,
    gamepad::Gamepads, settings::SettingsStore,
};
mod neural_rendering;
use crate::{
    GameState,
    rendering::{GraphicsSupport, hybrid::Mode},
};
use bevy::{
    input::{
        InputSystems,
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseWheel},
    },
    picking::{events::PointerPress, hover::Hovered, pointer::PointerButton},
    prelude::*,
    text::LineHeight,
    ui_widgets::Button as UiButton,
};

const PAGE_SIZE: usize = 8;
#[derive(Resource)]
pub(crate) struct MenuFont(pub(crate) Handle<Font>);

fn units(value: f32) -> Val {
    vh(value / 7.2)
}

fn menu_text(value: impl Into<String>, size: f32, font: &MenuFont) -> impl Bundle {
    (
        Text::new(value),
        TextFont::from_font_size(FontSize::Vh(size / 7.2)).with_font(font.0.clone()),
        TextLayout::new(Justify::Left, LineBreak::WordBoundary),
        LineHeight::RelativeToFont(1.),
        Pickable::IGNORE,
    )
}

#[derive(Resource, Default)]
pub(crate) struct ControlMenu {
    pub capturing: Option<Action>,
    tab: Option<Tab>,
    page: usize,
    pub selected: usize,
    pub notice: String,
    pub revision: u64,
    pub handled_input: bool,
    support: GraphicsSupport,
    pointer_choice: Option<Choice>,
    pending_action: Option<crate::frontend::FrontendAction>,
}
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Graphics,
    Audio,
    Controls,
}

impl Tab {
    const ALL: [Self; 3] = [Self::Graphics, Self::Audio, Self::Controls];

    fn name(self) -> &'static str {
        match self {
            Self::Graphics => "GRAPHICS",
            Self::Audio => "AUDIO",
            Self::Controls => "CONTROLS",
        }
    }
}

impl ControlMenu {
    fn show(&mut self, tab: Option<Tab>) {
        self.tab = tab;
        self.page = 0;
        self.selected = usize::from(tab.is_none());
        self.notice.clear();
        self.revision += 1;
    }
}

#[derive(Component)]
struct MenuRoot;
#[derive(Component)]
struct MenuItems;
#[derive(Component)]
struct MenuNotice;
#[derive(Component)]
pub(crate) struct MenuRow {
    pub index: usize,
    choice: Choice,
}
#[derive(Component)]
struct RowText(Choice);
#[derive(Clone, Copy)]
enum Choice {
    Resume,
    Settings,
    Tab(Tab),
    Renderer,
    Dlss,
    Reconstruction,
    ContactShadows,
    EmissiveLights,
    BloomStrength,
    LightingStability,
    Adjust(Setting),
    Restart,
    MainMenu,
    Exit,
    Bind(Action),
    Previous,
    Next,
    Defaults,
    Back,
}

impl Choice {
    fn graphics_setting(self) -> bool {
        matches!(
            self,
            Self::Renderer
                | Self::Dlss
                | Self::Reconstruction
                | Self::ContactShadows
                | Self::EmissiveLights
                | Self::BloomStrength
                | Self::LightingStability
        )
    }
}

fn choices(menu: &ControlMenu) -> Vec<Choice> {
    use Choice::*;
    use Setting::*;
    match menu.tab {
        None => return vec![Resume, Settings, Restart, MainMenu, Exit],
        Some(self::Tab::Graphics) => {
            return vec![
                Renderer,
                Dlss,
                Reconstruction,
                ContactShadows,
                EmissiveLights,
                BloomStrength,
                LightingStability,
                Back,
            ];
        }
        Some(self::Tab::Audio) => {
            return vec![
                Adjust(Master),
                Adjust(Music),
                Adjust(Effects),
                Adjust(Dialogue),
                Adjust(Subtitles),
                Back,
            ];
        }
        Some(self::Tab::Controls) => {}
    }
    let page = menu.page;
    let mut rows = vec![
        Adjust(Sensitivity),
        Adjust(AimSensitivity),
        Adjust(Invert),
        Adjust(Aim),
        Adjust(Crouch),
        Adjust(Sprint),
    ];
    rows.extend(
        Action::ALL
            .into_iter()
            .skip(page * PAGE_SIZE)
            .take(PAGE_SIZE)
            .map(Choice::Bind),
    );
    if page > 0 {
        rows.push(Choice::Previous);
    }
    if (page + 1) * PAGE_SIZE < Action::ALL.len() {
        rows.push(Choice::Next);
    }
    rows.extend([Choice::Defaults, Choice::Back]);
    rows
}
fn label(choice: Choice) -> &'static str {
    match choice {
        Choice::Resume => "Resume game",
        Choice::Settings => "Settings",
        Choice::Tab(tab) => tab.name(),
        Choice::Renderer => "Ray tracing quality",
        Choice::Dlss => "DLSS mode",
        Choice::Reconstruction => "Ray Reconstruction",
        Choice::ContactShadows => "Contact shadows",
        Choice::EmissiveLights => "Emissive lighting (RT)",
        Choice::BloomStrength => "Bloom strength",
        Choice::LightingStability => "Lighting stability (RT)",
        Choice::Adjust(Setting::Master) => "Master volume",
        Choice::Adjust(Setting::Music) => "Music volume",
        Choice::Adjust(Setting::Effects) => "SFX volume",
        Choice::Adjust(Setting::Dialogue) => "Voice volume",
        Choice::Adjust(Setting::Subtitles) => "Subtitles",
        Choice::Restart => "Restart game",
        Choice::MainMenu => "Quit to menu",
        Choice::Exit => "Exit application",
        Choice::Adjust(Setting::Sensitivity) => "Mouse sensitivity",
        Choice::Adjust(Setting::AimSensitivity) => "ADS mouse sensitivity",
        Choice::Adjust(Setting::Invert) => "Invert vertical mouse",
        Choice::Adjust(Setting::Aim) => "Aim down sights",
        Choice::Adjust(Setting::Crouch) => "Crouch",
        Choice::Adjust(Setting::Sprint) => "Sprint",
        Choice::Bind(action) => action.label(),
        Choice::Previous => "Previous bindings",
        Choice::Next => "Next bindings",
        Choice::Defaults => "Restore default controls",
        Choice::Back => "Back",
    }
}

fn value(choice: Choice, settings: &ControlSettings, support: GraphicsSupport) -> Option<String> {
    let graphics = settings.graphics;
    let toggle = |enabled| if enabled { "On" } else { "Off" };
    Some(match choice {
        Choice::Renderer => match graphics.renderer {
            Mode::Original => "Off",
            Mode::Balanced => "Balanced",
            Mode::Quality => "Quality",
            Mode::Ultra => "Ultra",
        }
        .into(),
        Choice::Dlss if !support.dlss => "Unavailable".into(),
        Choice::Dlss => match graphics.dlss {
            DlssMode::Default => "Renderer default",
            DlssMode::Off => "Off",
            DlssMode::Dlaa => "DLAA",
            DlssMode::Quality => "Quality",
            DlssMode::Balanced => "Balanced",
            DlssMode::Performance => "Performance",
            DlssMode::UltraPerformance => "Ultra Performance",
        }
        .into(),
        Choice::Reconstruction => {
            if !support.reconstruction {
                "Unavailable"
            } else if graphics.renderer == Mode::Original {
                "Requires RT"
            } else if graphics.dlss == DlssMode::Off {
                "Requires DLSS"
            } else {
                toggle(graphics.ray_reconstruction)
            }
        }
        .into(),
        Choice::ContactShadows => toggle(graphics.contact_shadows).into(),
        Choice::EmissiveLights => toggle(graphics.emissive_lights).into(),
        Choice::BloomStrength if graphics.bloom_strength == 0 => "Off".into(),
        Choice::BloomStrength => format!("{}%", graphics.bloom_strength),
        Choice::LightingStability => format!("{}%", graphics.lighting_stability),
        Choice::Adjust(setting) => Pause.value(setting, settings),
        Choice::Bind(action) => settings.label(action),
        _ => return None,
    })
}

pub(super) fn install(app: &mut App) {
    neural_rendering::install(app);
    let font = app
        .world_mut()
        .resource_mut::<Assets<Font>>()
        .add(Font::from_bytes(
            include_bytes!("fonts/Rajdhani-SemiBold.ttf").to_vec(),
        ));
    app.insert_resource(MenuFont(font))
        .init_resource::<ControlMenu>();
    app.add_observer(pointer_activate)
        .add_systems(OnEnter(GameState::Paused), open)
        .add_systems(OnExit(GameState::Paused), close)
        .add_systems(
            PreUpdate,
            capture.after(InputSystems).before(super::collect),
        )
        .add_systems(
            Update,
            (rebuild, labels)
                .chain()
                .before(super::pause_and_restart)
                .run_if(in_state(GameState::Paused)),
        );

    app.add_systems(
        Update,
        navigate
            .before(rebuild)
            .before(crate::frontend::ApplyFrontendActions)
            .run_if(in_state(GameState::Paused)),
    );
}
fn open(mut menu: ResMut<ControlMenu>, support: Option<Res<GraphicsSupport>>) {
    *menu = ControlMenu {
        support: support.as_deref().copied().unwrap_or_default(),
        revision: menu.revision.wrapping_add(1),
        // PreUpdate sampled these buttons during gameplay. Let the next
        // capture clear this flag before accepting menu actions.
        handled_input: true,
        ..default()
    };
}
pub(super) fn reset(world: &mut World) {
    let mut menu = world.resource_mut::<ControlMenu>();
    *menu = ControlMenu {
        support: menu.support,
        revision: menu.revision.wrapping_add(1),
        ..default()
    };
}
fn close(
    mut commands: Commands,
    roots: Query<Entity, With<MenuRoot>>,
    mut menu: ResMut<ControlMenu>,
) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    menu.capturing = None;
}
fn rebuild(
    mut commands: Commands,
    #[cfg(feature = "dev-tools")] validator: Option<Res<crate::validation::Controller>>,
    menu: Res<ControlMenu>,
    font: Res<MenuFont>,
    map: Res<crate::maps::MapId>,
    settings: Res<ControlSettings>,
    store: Res<SettingsStore>,
    roots: Query<Entity, With<MenuRoot>>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    mut built: Local<Option<u64>>,
    cheats: Option<Res<crate::cheats::Cheats>>,
    nr: Query<
        &crate::upscale::neural_rendering::DlssNeuralRendering,
        With<crate::rendering::GameCamera>,
    >,
) {
    #[cfg(feature = "dev-tools")]
    let inspecting = validator.is_some_and(|v| v.inspecting_frame());
    #[cfg(not(feature = "dev-tools"))]
    let inspecting = false;
    if inspecting || cheats.is_some_and(|c| c.menu_open) {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    if *built == Some(menu.revision) && !roots.is_empty() {
        return;
    }
    let Ok(camera) = cameras.single() else {
        return;
    };
    for root in &roots {
        commands.entity(root).despawn();
    }
    *built = Some(menu.revision);
    commands
        .spawn((
            MenuRoot,
            UiTargetCamera(camera),
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.),
                height: percent(100.),
                ..default()
            },
            BackgroundColor(Color::linear_rgba(0., 0., 0., 0.62)),
        ))
        .with_children(|parent| {
            let controls = menu.tab == Some(Tab::Controls);
            let title = if menu.tab.is_some() { "SETTINGS" } else { "PAUSED" };
            parent.spawn((
                MenuItems,
                menu_text(title, 48., &font),
                Node {position_type: PositionType::Absolute, left:percent(7.), top:units(28.), ..default()},
            ));
            if let Some(active) = menu.tab {
                parent.spawn((
                    MenuItems,
                    Node {
                        position_type: PositionType::Absolute,
                        left: percent(7.), top: units(90.), width: percent(86.), height: units(44.),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04,0.045,0.05,0.9)),
                )).with_children(|bar| {
                    for tab in Tab::ALL {
                        bar.spawn((
                            tab, UiButton, Hovered::default(),
                            Node {
                                width:percent(100./3.),height:percent(100.),
                                align_items:AlignItems::Center,justify_content:JustifyContent::Center,
                                border: UiRect::bottom(units(3.)), ..default()
                            },
                            BorderColor::all(if active == tab {Color::srgb(1.,0.49,0.08)} else {Color::NONE}),
                            BackgroundColor(Color::NONE),
                        )).with_child((menu_text(tab.name(), 26., &font), TextColor(if active == tab {Color::srgb(1.,0.69,0.32)} else {Color::WHITE})));
                    }
                });
            } else {
                parent.spawn((MenuItems,menu_text(map.full_title(),28.,&font),
                    Node {position_type:PositionType::Absolute,left:percent(7.),top:units(86.),..default()}));
            }
            let height = if controls {23.} else {45.};
            let size = if controls {21.} else {27.};
            parent.spawn((
                MenuItems,
                Node {
                    position_type:PositionType::Absolute, left:percent(7.), top:units(155.),
                    width:percent(if controls { 70. } else { 52. }),
                    flex_direction: FlexDirection::Column, row_gap:units(2.), ..default()
                }
            )).with_children(|list| {
                for (index, choice) in choices(&menu).into_iter().enumerate() {
                    list.spawn((
                        UiButton, Hovered::default(), MenuRow { index, choice },
                        Node {
                            height:units(height), align_items:AlignItems::Center,
                            justify_content:JustifyContent::SpaceBetween,
                            padding:UiRect::axes(units(12.),px(0.)), ..default()
                        },
                        BackgroundColor(Color::NONE)
                    )).with_children(|row| {
                        row.spawn(menu_text(label(choice),size,&font));
                        if let Some(text)=value(choice,&settings,menu.support) {
                            row.spawn((RowText(choice),menu_text(text,size,&font)));
                        }
                    });
                }
                if menu.tab==Some(Tab::Graphics) {
                    let hint = if store.path.is_none() && store.error.is_none() {
                        "Set ray tracing in Origins Preview and DLSS in Play Game."
                    } else if std::env::var_os("ORIGINS_RENDERER").is_some() {
                        "ORIGINS_RENDERER overrides the saved ray tracing preset."
                    } else {
                        "Restart the application to apply ray tracing and DLSS changes."
                    };
                    let hint = format!("{hint}\nShadows, lighting and bloom adjust immediately.");
                    list.spawn((menu_text(hint,21.,&font),TextColor(Color::srgb(0.8,0.81,0.83)),
                        Node{margin:UiRect::top(units(16.)),..default()}));
                }
                list.spawn((menu_text("",20.,&font),TextColor(Color::srgb(1.,0.69,0.32)),MenuNotice));
            });
            let footer = match menu.tab {
                None => "Arrows / D-pad   Navigate        ENTER / A   Select        ESC / B   Resume".to_owned(),
                Some(Tab::Controls) => format!("TAB / LB / RB   Switch tab        ENTER / A   Select        ESC / B   Back          Bindings   {} / {}",menu.page+1,Action::ALL.len().div_ceil(PAGE_SIZE)),
                _ => "TAB / LB / RB   Switch tab        Left / Right   Adjust        ENTER / A   Select        ESC / B   Back".to_owned(),
            };
            parent.spawn((MenuItems,menu_text(footer,21.,&font),
                Node{position_type:PositionType::Absolute,left:percent(7.),top:units(675.),..default()}));
            if menu.tab==Some(Tab::Graphics) && let Ok(nr)=nr.single() {
                parent.spawn(neural_rendering::panel(&font,nr));
            }
        });
}

fn cycle<T: Copy + PartialEq>(current: T, options: &[T], direction: f32) -> T {
    let index = options.iter().position(|v| *v == current).unwrap();
    let step = if direction < 0. { options.len() - 1 } else { 1 };
    options[(index + step) % options.len()]
}

fn activate(
    choice: Choice,
    direction: f32,
    menu: &mut ControlMenu,
    settings: &mut ControlSettings,
    next: &mut NextState<GameState>,
    store: &mut SettingsStore,
) {
    match choice {
        Choice::Resume => next.set(GameState::Playing),
        Choice::Restart => menu.pending_action = Some(crate::frontend::FrontendAction::Restart),
        Choice::MainMenu => menu.pending_action = Some(crate::frontend::FrontendAction::MainMenu),
        Choice::Exit => menu.pending_action = Some(crate::frontend::FrontendAction::Exit),
        Choice::Settings => menu.show(Some(Tab::Graphics)),
        Choice::Tab(tab) => menu.show(Some(tab)),
        Choice::Renderer => {
            use Mode::*;
            settings.graphics.renderer = cycle(
                settings.graphics.renderer,
                &[Original, Balanced, Quality, Ultra],
                direction,
            );
            menu.notice.clear();
        }
        Choice::Dlss => {
            use DlssMode::*;
            if menu.support.dlss {
                settings.graphics.dlss = cycle(
                    settings.graphics.dlss,
                    &[
                        Default,
                        Off,
                        Dlaa,
                        Quality,
                        Balanced,
                        Performance,
                        UltraPerformance,
                    ],
                    direction,
                );
            }
        }
        Choice::Reconstruction => {
            if menu.support.reconstruction
                && settings.graphics.renderer != Mode::Original
                && settings.graphics.dlss != DlssMode::Off
            {
                settings.graphics.ray_reconstruction = !settings.graphics.ray_reconstruction;
            }
        }
        Choice::ContactShadows => {
            settings.graphics.contact_shadows = !settings.graphics.contact_shadows;
        }
        Choice::EmissiveLights => {
            settings.graphics.emissive_lights = !settings.graphics.emissive_lights;
        }
        Choice::BloomStrength => {
            settings.graphics.bloom_strength = cycle(
                settings.graphics.bloom_strength,
                &GraphicsSettings::BLOOM_STRENGTHS,
                direction,
            );
        }
        Choice::LightingStability => {
            settings.graphics.lighting_stability = cycle(
                settings.graphics.lighting_stability,
                &GraphicsSettings::LIGHTING_STABILITIES,
                direction,
            );
        }
        Choice::Adjust(setting) => Pause.adjust(setting, settings, direction),
        Choice::Bind(action) => {
            menu.capturing = Some(action);
            menu.notice.clear();
        }
        Choice::Previous => {
            menu.page = menu.page.saturating_sub(1);
            menu.selected = 0;
            menu.revision += 1;
        }
        Choice::Next => {
            menu.page += 1;
            menu.selected = 0;
            menu.revision += 1;
        }
        Choice::Defaults => {
            *settings = ControlSettings {
                audio: settings.audio.clone(),
                graphics: settings.graphics,
                ..default()
            };
            store.force_save = true;
            menu.notice = "Default controls restored.".into();
        }
        Choice::Back => menu.show(None),
    }
}
pub(crate) fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    pads: Gamepads,
    mut menu: ResMut<ControlMenu>,
    mut settings: ResMut<ControlSettings>,
    mut next: ResMut<NextState<GameState>>,
    mut store: ResMut<SettingsStore>,
    rows: Query<(&MenuRow, Ref<Hovered>)>,
    mut frontend: MessageWriter<crate::frontend::FrontendAction>,
    cheats: Option<Res<crate::cheats::Cheats>>,
    nr_panel: Query<&Hovered, With<neural_rendering::Panel>>,
    #[cfg(feature = "dev-tools")] validator: Option<Res<crate::validation::Controller>>,
) {
    if cheats.is_some_and(|c| c.menu_open) {
        return;
    }
    let pointer_choice = menu.pointer_choice.take();
    #[cfg(feature = "dev-tools")]
    if validator.is_some_and(|controller| controller.owns_input()) {
        return;
    }
    if menu.capturing.is_some() || menu.handled_input {
        return;
    }
    if pads.just_pressed(GamepadButton::East)
        || (menu.tab.is_some() && keys.just_pressed(KeyCode::Escape))
    {
        if menu.tab.is_some() {
            menu.show(None);
        } else {
            next.set(GameState::Playing);
        }
        menu.handled_input = true;
        return;
    }
    if let Some(tab) = menu.tab {
        let previous = pads.just_pressed(GamepadButton::LeftTrigger);
        let tab_key = keys.just_pressed(KeyCode::Tab);
        if tab_key || previous || pads.just_pressed(GamepadButton::RightTrigger) {
            let reverse = previous
                || (tab_key
                    && (keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight)));
            menu.show(Some(cycle(tab, &Tab::ALL, if reverse { -1. } else { 1. })));
            menu.handled_input = true;
            return;
        }
    }
    if nr_panel.iter().any(Hovered::get) {
        return;
    }
    let up = keys.just_pressed(KeyCode::ArrowUp) || pads.just_pressed(GamepadButton::DPadUp);
    let down = keys.just_pressed(KeyCode::ArrowDown) || pads.just_pressed(GamepadButton::DPadDown);
    let left = keys.just_pressed(KeyCode::ArrowLeft) || pads.just_pressed(GamepadButton::DPadLeft);
    let right =
        keys.just_pressed(KeyCode::ArrowRight) || pads.just_pressed(GamepadButton::DPadRight);
    let confirm = keys.just_pressed(KeyCode::Enter) || pads.just_pressed(GamepadButton::South);
    if up || down || left || right || confirm {
        let choices = choices(&menu);
        if up {
            menu.selected = (menu.selected + choices.len() - 1) % choices.len();
        }
        if down {
            menu.selected = (menu.selected + 1) % choices.len();
        }
        let choice = choices[menu.selected.min(choices.len() - 1)];
        let adjustable = choice.graphics_setting() || matches!(choice, Choice::Adjust(_));
        if confirm || adjustable && (left || right) {
            activate(
                choice,
                if left { -1. } else { 1. },
                &mut menu,
                &mut settings,
                &mut next,
                &mut store,
            );
        }
    }
    if mouse.just_pressed(MouseButton::Right)
        && let Some((row, _)) = rows.iter().find(|(_, hovered)| hovered.0)
        && (row.choice.graphics_setting()
            || matches!(
                row.choice,
                Choice::Adjust(
                    Setting::Sensitivity
                        | Setting::AimSensitivity
                        | Setting::Master
                        | Setting::Music
                        | Setting::Effects
                        | Setting::Dialogue
                )
            ))
    {
        activate(
            row.choice,
            -1.,
            &mut menu,
            &mut settings,
            &mut next,
            &mut store,
        );
    }
    for (row, hovered) in &rows {
        if hovered.is_changed() && hovered.0 {
            menu.selected = row.index;
        }
    }
    if let Some(choice) = pointer_choice {
        activate(choice, 1., &mut menu, &mut settings, &mut next, &mut store);
    }
    if let Some(action) = menu.pending_action.take() {
        frontend.write(action);
    }
}
fn pointer_activate(
    event: On<PointerPress>,
    rows: Query<&MenuRow>,
    tabs: Query<&Tab>,
    mut menu: ResMut<ControlMenu>,
) {
    if event.button != PointerButton::Primary || menu.capturing.is_some() {
        return;
    }
    if let Ok(tab) = tabs.get(event.entity) {
        menu.pointer_choice = Some(Choice::Tab(*tab));
    } else if let Ok(row) = rows.get(event.entity) {
        menu.selected = row.index;
        menu.pointer_choice = Some(row.choice);
    }
}

fn capture(
    state: Res<State<GameState>>,
    mut held: ResMut<ButtonInput<KeyCode>>,
    pads: Gamepads,
    mut menu: ResMut<ControlMenu>,
    mut settings: ResMut<ControlSettings>,
    mut keys: MessageReader<KeyboardInput>,
    mut mouse: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
) {
    menu.handled_input = false;
    let Some(action) = menu.capturing.filter(|_| **state == GameState::Paused) else {
        keys.clear();
        mouse.clear();
        wheel.clear();
        return;
    };
    let key = keys
        .read()
        .find(|e| {
            e.state.is_pressed()
                && !e.repeat
                && !(e.key_code == KeyCode::Enter
                    && (held.pressed(KeyCode::AltLeft) || held.pressed(KeyCode::AltRight)))
        })
        .map(|e| e.key_code);
    let button = mouse
        .read()
        .find(|e| e.state.is_pressed())
        .map(|e| e.button);
    let scroll = wheel.read().find(|e| e.y != 0.).map(|e| {
        if e.y > 0. {
            Binding::WheelUp
        } else {
            Binding::WheelDown
        }
    });
    keys.clear();
    mouse.clear();
    wheel.clear();
    let cancel = key == Some(KeyCode::Escape) || pads.just_pressed(GamepadButton::East);
    menu.handled_input = cancel || key.is_some() || button.is_some() || scroll.is_some();
    if let Some(key) = key {
        // A rejected binding must not trigger its shortcut in Update.
        held.clear_just_pressed(key);
    }
    if cancel {
        menu.capturing = None;
        menu.notice = "Binding unchanged.".into();
        return;
    }
    let unbind = key == Some(KeyCode::Backspace);
    let binding = key
        .map(Binding::Key)
        .or(button.map(Binding::Mouse))
        .or(scroll);
    if binding.is_none() {
        return;
    }
    match settings.rebind(action, if unbind { None } else { binding }) {
        Ok(()) => {
            menu.capturing = None;
            menu.notice = format!("{}: {}", action.label(), settings.label(action));
        }
        Err(error) => menu.notice = error,
    }
}
#[test]
fn reserved_shortcuts_do_not_fire_during_binding_capture() {
    use bevy::input::{ButtonState, keyboard::Key};

    let mut app = App::new();
    app.insert_resource(State::new(GameState::Paused))
        .insert_resource(ControlMenu {
            capturing: Some(Action::Jump),
            ..default()
        })
        .init_resource::<ControlSettings>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<KeyboardInput>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseWheel>()
        .add_systems(PreUpdate, capture);
    for key in [
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F10,
        KeyCode::F11,
    ] {
        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        world.write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::F1,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(key)
        );
        assert_eq!(
            app.world().resource::<ControlMenu>().capturing,
            Some(Action::Jump)
        );
    }
    assert_eq!(
        app.world().resource::<ControlSettings>().bindings[&Action::Jump],
        [Binding::Key(KeyCode::Space)]
    );
}

fn labels(
    menu: Res<ControlMenu>,
    settings: Res<ControlSettings>,
    store: Res<SettingsStore>,
    mut rows: Query<(&MenuRow, &mut BackgroundColor)>,
    mut tabs: Query<(&Tab, &Hovered, &mut BackgroundColor), Without<MenuRow>>,
    mut texts: Query<(&RowText, &mut Text), Without<MenuNotice>>,
    mut notices: Query<&mut Text, With<MenuNotice>>,
) {
    for (tab, hovered, mut background) in &mut tabs {
        let color = if Some(*tab) == menu.tab {
            Color::srgba(0.58, 0.24, 0.025, 0.52)
        } else if hovered.0 {
            Color::srgba(1., 1., 1., 0.12)
        } else {
            Color::NONE
        };
        if background.0 != color {
            background.0 = color;
        }
    }
    for (row, mut background) in &mut rows {
        let color = if row.index == menu.selected {
            Color::linear_rgba(0.85, 0.3, 0.02, 0.8)
        } else {
            Color::srgba(0.04, 0.045, 0.05, 0.74)
        };
        if background.0 != color {
            background.0 = color;
        }
    }
    if settings.is_changed() {
        for (row, mut text) in &mut texts {
            text.0 = value(row.0, &settings, menu.support).unwrap_or_default();
        }
    }
    for mut text in &mut notices {
        let value = if let Some(action) = menu.capturing {
            format!(
                "{}: press a key, mouse button or wheel.\nBackspace clears. Esc or gamepad B cancels.\n{}",
                action.label(),
                menu.notice
            )
        } else if store.path.is_none() && store.error.is_none() && menu.notice.is_empty() {
            "Settings and achievements last only for this play session.".into()
        } else {
            store.error.clone().unwrap_or_else(|| menu.notice.clone())
        };
        if text.0 != value {
            text.0 = value;
        }
    }
}

#[test]
fn gamepad_adjusts_settings_and_backs_out_one_level_at_a_time() {
    use GamepadButton::*;
    use bevy::ecs::system::RunSystemOnce;

    let mut app = App::new();
    let (settings, store) = SettingsStore::load(None);
    app.insert_resource(settings)
        .insert_resource(store)
        .insert_resource(State::new(GameState::Paused))
        .init_resource::<NextState<GameState>>()
        .init_resource::<ControlMenu>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .add_message::<KeyboardInput>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseWheel>()
        .add_message::<crate::frontend::FrontendAction>()
        .add_systems(PreUpdate, capture)
        .add_systems(Update, navigate);
    app.world_mut().spawn((
        bevy::window::PrimaryWindow,
        Window {
            focused: true,
            ..default()
        },
    ));
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    // A jump on the frame where the pause menu opens must not select Resume.
    app.world_mut()
        .get_mut::<Gamepad>(pad)
        .unwrap()
        .digital_mut()
        .press(South);
    app.world_mut().run_system_once(open).unwrap();
    app.world_mut().run_schedule(Update);
    assert!(matches!(
        app.world().resource::<NextState<GameState>>(),
        NextState::Unchanged
    ));
    let press = |app: &mut App, button| {
        let mut gamepad = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
        gamepad.digital_mut().reset_all();
        gamepad.digital_mut().press(button);
        app.update();
    };
    press(&mut app, DPadDown);
    press(&mut app, South);
    assert!(app.world().resource::<ControlMenu>().tab == Some(Tab::Graphics));
    for _ in 0..3 {
        press(&mut app, DPadDown);
    }
    press(&mut app, DPadRight);
    press(&mut app, DPadDown);
    press(&mut app, South);
    press(&mut app, DPadDown);
    press(&mut app, DPadLeft);
    press(&mut app, DPadDown);
    press(&mut app, DPadRight);
    let graphics = app.world().resource::<ControlSettings>().graphics;
    assert!(!graphics.contact_shadows && !graphics.emissive_lights);
    assert_eq!(graphics.bloom_strength, 50);
    assert_eq!(graphics.lighting_stability, 150);
    press(&mut app, RightTrigger);
    press(&mut app, DPadLeft);
    assert_eq!(app.world().resource::<ControlSettings>().audio.master, 0.95);
    press(&mut app, RightTrigger);
    app.world_mut().resource_mut::<ControlMenu>().capturing = Some(Action::Jump);
    press(&mut app, East);
    let menu = app.world().resource::<ControlMenu>();
    assert!(menu.tab == Some(Tab::Controls) && menu.capturing.is_none());
    press(&mut app, East);
    assert!(app.world().resource::<ControlMenu>().tab.is_none());
    assert!(matches!(
        app.world().resource::<NextState<GameState>>(),
        NextState::Unchanged
    ));
    press(&mut app, East);
    assert!(matches!(
        app.world().resource::<NextState<GameState>>(),
        NextState::Pending(GameState::Playing)
    ));
}

#[test]
fn graphics_click_and_keyboard_cycle_bloom_and_keep_lighting_enabled() {
    use bevy::picking::{
        backend::HitData,
        events::Pointer,
        pointer::{Location, PointerId},
    };

    let mut app = App::new();
    let (settings, store) = SettingsStore::load(None);
    app.insert_resource(settings)
        .insert_resource(store)
        .init_resource::<NextState<GameState>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .insert_resource(ControlMenu {
            tab: Some(Tab::Graphics),
            ..default()
        })
        .add_message::<crate::frontend::FrontendAction>()
        .add_observer(pointer_activate)
        .add_systems(Update, navigate);
    let rows = choices(app.world().resource::<ControlMenu>());
    let index = rows
        .iter()
        .position(|c| matches!(c, Choice::BloomStrength))
        .unwrap();
    let choice = rows[index];
    let entity = app
        .world_mut()
        .spawn((MenuRow { index, choice }, Hovered(true)))
        .id();
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::None {
                    width: 1,
                    height: 1,
                },
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0., None, None),
        count: 1,
    });
    app.update();
    let text = |app: &App, choice| {
        value(choice, app.world().resource::<ControlSettings>(), default()).unwrap()
    };
    assert_eq!(text(&app, choice), "150%");
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    assert_eq!(text(&app, choice), "100%");
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    let key = |app: &mut App, code| {
        let mut keyboard = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keyboard.reset_all();
        keyboard.press(code);
        app.update();
    };
    key(&mut app, KeyCode::ArrowLeft);
    key(&mut app, KeyCode::ArrowLeft);
    assert_eq!(text(&app, choice), "Off");
    key(&mut app, KeyCode::ArrowDown);
    for expected in ["50%", "150%", "100%"] {
        key(&mut app, KeyCode::ArrowLeft);
        assert_eq!(text(&app, Choice::LightingStability), expected);
    }
}

#[test]
fn right_click_turns_down_only_the_hovered_volume() {
    let mut app = App::new();
    let (settings, store) = SettingsStore::load(None);
    app.insert_resource(settings)
        .insert_resource(store)
        .init_resource::<NextState<GameState>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .insert_resource(ControlMenu {
            tab: Some(Tab::Audio),
            ..default()
        })
        .add_message::<crate::frontend::FrontendAction>()
        .add_systems(Update, navigate);
    app.world_mut().spawn((
        MenuRow {
            index: 2,
            choice: Choice::Adjust(Setting::Effects),
        },
        Hovered(true),
    ));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    let audio = &app.world().resource::<ControlSettings>().audio;
    assert_eq!(audio.effects, 0.95);
    assert_eq!(audio.master, 1.);
}
