use crate::{GameState, gameplay::GameStep, player::Player};
use bevy::prelude::*;
use std::collections::BTreeSet;
#[derive(Resource, Default)]
pub struct Achievements {
    pub earned: BTreeSet<String>,
    pub notification: String,
    pub persistence_error: Option<String>,
    notification_seconds: f32,
    retry_seconds: f32,
    progress: MatchProgress,
    pending: std::collections::VecDeque<String>,
    pub(crate) path: Option<std::path::PathBuf>,
}
#[derive(Default)]
struct MatchProgress {
    staffs: [bool; 4],
    claw_releases: [bool; 2],
    revives: [bool; 4],
    blood_revives: u32,
    blood_capture: bool,
    first_trip: Option<u32>,
    tank_moving: bool,
}
impl MatchProgress {
    fn rode_round_trip(&mut self, tank: &crate::tank::Tank, aboard: bool) -> bool {
        use crate::tank::TankPhase;
        let moving = matches!(tank.phase, TankPhase::Moving | TankPhase::Departing);
        // Interactions start the engine after platform tracking. On the departure
        // tick a newly grounded rider has boarded before the tank travels.
        let at_station = !moving || !self.tank_moving;
        self.tank_moving = moving;
        if !aboard {
            self.first_trip = None;
        } else if at_station {
            let first = self.first_trip.get_or_insert(tank.trips);
            if tank.trips.saturating_sub(*first) == 2 {
                *first = tank.trips;
                return true;
            }
        }
        false
    }

    fn release_claw(&mut self, player: Entity, captive: Entity) -> bool {
        self.claw_releases[usize::from(player != captive)] = true;
        self.claw_releases.iter().all(|released| *released)
    }

    fn revive(&mut self, event: &crate::solo_revive::PlayerRevived) {
        if event.player == event.reviver {
            return;
        }
        let index = match event.method {
            crate::solo_revive::ReviveMethod::Normal => 0,
            crate::solo_revive::ReviveMethod::QuickRevive => 1,
            crate::solo_revive::ReviveMethod::Drone => 2,
            crate::solo_revive::ReviveMethod::Staff => 3,
        };
        self.revives[index] = true;
        self.blood_revives = self
            .blood_revives
            .saturating_add(u32::from(event.zombie_blood));
    }

    fn master_of_disguise(&self) -> bool {
        self.blood_capture && self.blood_revives >= 3
    }
}
pub struct AchievementPlugin;
impl Plugin for AchievementPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Achievements>()
            .add_systems(Startup, load)
            .add_systems(OnEnter(GameState::StartingSession), reset)
            .add_systems(
                FixedUpdate,
                advance_notification
                    .in_set(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, notification);
        if crate::maps::is_origins(app) {
            app.add_systems(
                FixedUpdate,
                observe
                    .after(advance_notification)
                    .in_set(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            );
        }
    }
}
fn load(mut state: ResMut<Achievements>) {
    state.path = std::env::var_os("ORIGINS_VALIDATOR_REPORT")
        .map(|p| std::path::PathBuf::from(p).join("achievements.json"))
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(|p| std::path::PathBuf::from(p).join("Origins/achievements.json"))
        });
    if let Some(path) = &state.path {
        match std::fs::read(path).and_then(|b| serde_json::from_slice(&b).map_err(Into::into)) {
            Ok(earned) => state.earned = earned,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                // A failed read must never overwrite saved progress.
                warn!(
                    "Cannot load {}: {e}. Achievement saves disabled.",
                    path.display()
                );
                state.persistence_error = Some(e.to_string());
                state.path = None;
            }
        }
    }
}
fn reset(mut state: ResMut<Achievements>) {
    state.progress = default();
    state.pending.clear();
    state.notification.clear();
    state.notification_seconds = 0.;
}
pub(crate) fn earn(state: &mut Achievements, id: &str, name: &str) {
    if state.earned.contains(id) {
        return;
    }
    state.earned.insert(id.into());
    state
        .pending
        .push_back(format!("Achievement earned: {name}"));
    save(state);
}

fn save(state: &mut Achievements) {
    let Some(path) = &state.path else {
        return;
    };
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&temp, serde_json::to_vec_pretty(&state.earned)?)?;
        std::fs::rename(&temp, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(temp);
        if state.persistence_error.is_none() {
            warn!("Achievements: {error}");
        }
        state.persistence_error = Some(error.to_string());
        state.retry_seconds = 5.;
    } else {
        state.persistence_error = None;
        state.retry_seconds = 0.;
    }
}

fn retry_save(state: &mut Achievements, dt: f32) {
    if state.retry_seconds > 0. {
        state.retry_seconds = (state.retry_seconds - dt).max(0.);
        if state.retry_seconds == 0. {
            save(state);
        }
    }
}

#[test]
fn transient_save_errors_retry_without_repeating_achievement_toasts() {
    let root = std::env::temp_dir().join(format!("origins-achievements-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("earned.json");
    std::fs::create_dir(&path).unwrap(); // Block the initial rename.
    let mut state = Achievements {
        path: Some(path.clone()),
        ..default()
    };
    earn(&mut state, "test", "Test");
    assert!(state.persistence_error.is_some());
    std::fs::remove_dir(&path).unwrap();
    earn(&mut state, "test", "Test");
    retry_save(&mut state, 4.);
    assert!(!path.exists());
    retry_save(&mut state, 1.);
    let persisted: BTreeSet<String> = crate::origins::read(&path);
    assert_eq!(persisted, state.earned);
    assert!(state.persistence_error.is_none());
    assert_eq!(state.pending.len(), 1);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
}

fn advance_notification(time: Res<Time<Fixed>>, mut state: ResMut<Achievements>) {
    retry_save(&mut state, time.delta_secs());
    state.notification_seconds = (state.notification_seconds - time.delta_secs()).max(0.);
    if state.notification_seconds == 0. {
        state.notification = state.pending.pop_front().unwrap_or_default();
        if !state.notification.is_empty() {
            state.notification_seconds = 6.;
        }
    }
}
fn observe(
    mut state: ResMut<Achievements>,
    quest: Res<crate::quests::MainQuest>,
    crafting: Res<crate::crafting::Crafting>,
    generators: Res<crate::generators::Generators>,
    raids: Res<crate::generators::GeneratorRaids>,
    rituals: Res<crate::rituals::Rituals>,
    session: Res<crate::gameplay::Session>,
    tank: Res<crate::tank::Tank>,
    mut releases: MessageReader<crate::panzer::PanzerClawReleased>,
    mut shared: MessageReader<crate::environment::digging::DigWeaponShared>,
    mut revives: MessageReader<crate::solo_revive::PlayerRevived>,
    mut captures: MessageReader<crate::generators::GeneratorCaptured>,
    players: Query<
        (
            Entity,
            &crate::weapons::WeaponInventory,
            &crate::movement::platforms::PlatformSupport,
            &crate::life::Vitality,
        ),
        With<Player>,
    >,
) {
    let player = players.single().ok();
    let aboard = player.is_some_and(|(_, _, support, health)| {
        tank.entity.is_some()
            && support.entity == tank.entity
            && health.state() == crate::life::LifeState::Standing
    });
    if state.progress.rode_round_trip(&tank, aboard) {
        earn(&mut state, "ZM_DLC4_IM_ON_A_TANK", "I'm on a Tank!");
    }
    let Some((player, weapons, _, health)) = player else {
        return;
    };
    for release in releases.read() {
        if release.releaser == player && state.progress.release_claw(player, release.captive) {
            earn(&mut state, "ZM_DLC4_KUNG_FU_GRIP", "Kung Fu Grip");
        }
    }
    for pickup in shared.read() {
        if pickup.digger == player && pickup.collector != player {
            earn(&mut state, "ZM_DLC4_NOT_A_GOLD_DIGGER", "Not a Gold Digger");
        }
    }
    for revive in revives.read() {
        if revive.reviver == player {
            state.progress.revive(revive);
        }
    }
    for capture in captures.read() {
        if capture.player == player && capture.zombie_blood {
            state.progress.blood_capture = true;
        }
    }
    if state.progress.revives.iter().all(|revived| *revived) {
        earn(
            &mut state,
            "ZM_DLC4_SAVING_THE_DAY_ALL_DAY",
            "Saving the Day... All Day",
        );
    }
    if state.progress.master_of_disguise() {
        earn(
            &mut state,
            "ZM_DLC4_MASTER_OF_DISGUISE",
            "Master of Disguise",
        );
    }
    if let Some(weapon) = weapons.active()
        && health.state() == crate::life::LifeState::Standing
        && let Some(index) = [
            "weapon.staff_water_upgraded_zm",
            "weapon.staff_lightning_upgraded_zm",
            "weapon.staff_fire_upgraded_zm",
            "weapon.staff_air_upgraded_zm",
        ]
        .iter()
        .position(|id| *id == weapon.definition.0)
    {
        state.progress.staffs[index] = true;
    }
    if quest.stage == crate::quests::QuestStage::Complete {
        earn(&mut state, "ZM_DLC4_TOMB_SIDEQUEST", "Little Lost Girl");
    }
    if generators.active_count() == 6 && raids.shutdowns == 0 {
        earn(&mut state, "ZM_DLC4_ALL_YOUR_BASE", "All Your Base");
    }
    if [
        "elemental_staff_fire",
        "elemental_staff_water",
        "elemental_staff_air",
        "elemental_staff_lightning",
    ]
    .iter()
    .all(|id| crafting.crafted.contains(*id))
    {
        earn(
            &mut state,
            "ZM_DLC4_PLAYING_WITH_POWER",
            "Playing with Power",
        );
    }
    if session.challenge_headshots >= 115
        && rituals.generators >= 6
        && session.spent >= 30000
        && rituals.chests >= 4
    {
        earn(&mut state, "ZM_DLC4_OVERACHIEVER", "Overachiever");
    }
    if state.progress.staffs.iter().all(|staff| *staff) {
        earn(&mut state, "ZM_DLC4_MASTER_WIZARD", "Master Wizard");
    }
}

#[test]
fn tank_ride_includes_boarding_on_departure_but_not_partway_through_a_trip() {
    use crate::tank::{Tank, TankPhase};
    let mut tank = Tank::default();
    let mut at_departure = MatchProgress::default();
    let mut late = MatchProgress::default();
    let mut interrupted = MatchProgress::default();
    tank.phase = TankPhase::Moving;
    assert!(!at_departure.rode_round_trip(&tank, true));
    assert!(!late.rode_round_trip(&tank, false));
    assert!(!interrupted.rode_round_trip(&tank, true));
    assert!(!late.rode_round_trip(&tank, true));
    assert!(!interrupted.rode_round_trip(&tank, false));

    tank.trips = 1;
    tank.phase = TankPhase::Cooling;
    for rider in [&mut at_departure, &mut late, &mut interrupted] {
        assert!(!rider.rode_round_trip(&tank, true));
    }
    tank.phase = TankPhase::Moving;
    for rider in [&mut at_departure, &mut late, &mut interrupted] {
        assert!(!rider.rode_round_trip(&tank, true));
    }
    tank.trips = 2;
    tank.phase = TankPhase::Cooling;
    assert!(at_departure.rode_round_trip(&tank, true));
    assert!(!at_departure.rode_round_trip(&tank, true));
    assert!(!late.rode_round_trip(&tank, true));
    assert!(!interrupted.rode_round_trip(&tank, true));
}

#[derive(Component)]
struct Toast;
fn notification(
    mut commands: Commands,
    game_state: Res<State<GameState>>,
    state: Res<Achievements>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    mut text: Query<(&mut crate::hud::native::NativeText, &mut Visibility), With<Toast>>,
) {
    if let Ok((mut text, mut visibility)) = text.single_mut() {
        *visibility = if **game_state == GameState::Playing {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if text.value != state.notification {
            text.value = state.notification.clone();
        }
        return;
    }
    if let Ok(camera) = cameras.single() {
        commands.spawn((
            Toast,
            Visibility::Hidden,
            crate::hud::PlayerOverlay,
            UiTargetCamera(camera),
            crate::hud::native::NativeText::new(&state.notification, 22.)
                .color(Color::srgb(1., 0.8, 0.25)),
            Node {
                position_type: PositionType::Absolute,
                left: percent(30.),
                top: percent(8.),
                width: px(700.),
                height: px(60.),
                ..default()
            },
        ));
    }
}

#[test]
fn notification_uses_the_film_and_ui_camera() {
    let mut app = App::new();
    app.init_resource::<Achievements>()
        .insert_resource(State::new(GameState::Playing))
        .add_systems(Update, notification);
    app.world_mut().spawn(crate::rendering::GameCamera);
    let ui = app
        .world_mut()
        .spawn(crate::rendering::display::GameUiCamera)
        .id();
    app.update();
    let world = app.world_mut();
    let target = world
        .query_filtered::<&UiTargetCamera, With<Toast>>()
        .single(world)
        .unwrap();
    assert_eq!(target.0, ui);
}
