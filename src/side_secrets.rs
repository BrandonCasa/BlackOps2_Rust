use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    maps::MapId,
    player::Player,
};
use avian3d::prelude::*;
use bevy::{
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
#[derive(Component, Clone, Copy)]
struct Secret(Target);
#[derive(Clone, Copy)]
enum Target {
    Rock(usize),
    Radio(usize),
    Log(usize),
    Floor(usize),
}
#[derive(Component)]
struct Scare;
#[derive(Resource, Default)]
pub struct Secrets {
    pub rocks: [bool; 3],
    pub radios: [bool; 3],
    pub logs: [bool; 6],
    pub floors: [bool; 4],
    pub poster_removed: bool,
    pub scared: bool,
    poster_damage: u32,
    aiming: f32,
    scare_seconds: f32,
    latched: bool,
    playing: [bool; 6],
    song: Option<Song>,
    song_activated: bool,
    map: MapId,
}
impl Secrets {
    pub(crate) fn logs_playing(&self, robot: usize) -> bool {
        self.playing.get(3 + robot).copied().unwrap_or(false)
    }

    fn available(&self, target: Target, prone: bool, music_busy: bool) -> bool {
        match target {
            Target::Rock(i) => !self.rocks[i] && !music_busy,
            Target::Radio(i) => !self.radios[i] && !music_busy,
            Target::Log(i) => !self.playing[i],
            Target::Floor(i) => {
                !self.floors[i]
                    && !music_busy
                    && prone
                    && self.floors.iter().filter(|used| **used).count() < 3
                    && (i < 2 || self.floors[..2].iter().all(|used| *used))
            }
        }
    }

    fn activate(&mut self, target: Target) -> Option<&'static str> {
        match target {
            Target::Rock(i) => {
                self.rocks[i] = true;
                self.rocks
                    .iter()
                    .all(|used| *used)
                    .then_some("mus_zmb_secret_song")
            }
            Target::Radio(i) => {
                self.radios[i] = true;
                self.radios
                    .iter()
                    .all(|used| *used)
                    .then_some("mus_zmb_secret_song_a7x")
            }
            Target::Floor(i) => {
                self.floors[i] = true;
                (self.floors.iter().filter(|used| **used).count() == 3)
                    .then_some("mus_zmb_secret_song_aether")
            }
            Target::Log(i) => {
                self.logs[i] = true;
                self.playing[i] = true;
                None
            }
        }
    }
}
#[cfg(feature = "dev-tools")]
pub(crate) fn inspect_collectibles(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let mut objects = world.query::<(Entity, &Secret, &Transform)>();
    let Some(state) = world.get_resource::<Secrets>() else {
        return;
    };
    let count = state.rocks.iter().filter(|&&used| used).count();
    let activated = state.song_activated;
    let name = if state.map == MapId::Buried {
        "activate bottle"
    } else {
        "activate teddy bear"
    };
    let song = state.song.as_ref().map(|s| {
        json!({
            "alias":s.alias, "started":s.started, "attempts":s.attempts,
            "request":s.request.map(Entity::to_bits),
        })
    });
    result["collectibles"] = json!({"found":count,"activated":activated,"song":song});
    if state.map == MapId::TranZit {
        result["tranzit"]["world"]["teddies"] = json!(count);
        result["tranzit"]["world"]["activated"] = json!(activated);
    }
    for (entity, secret, pose) in objects.iter(world) {
        if let Target::Rock(index) = secret.0
            && !state.rocks[index]
            && let Some(sites) = result["map_interactions"].as_array_mut()
        {
            sites.push(json!({"entity":entity.to_bits(),"part":null,"bench":null,"position":pose.translation.to_array(),
                "reach":null,"seconds":0.,"prompt":name,"hint":false,"enabled":true}));
        }
    }
}
struct Song {
    alias: &'static str,
    owner: Entity,
    origin: Vec3,
    delay: f32,
    request: Option<Entity>,
    started: bool,
    attempts: u8,
}
#[derive(Component)]
struct RockLoop(Entity);
#[derive(Component)]
struct Poster;
#[derive(Component)]
struct LogSequence {
    index: usize,
    lines: std::collections::VecDeque<String>,
    request: Option<Entity>,
    retry: f32,
}
pub struct SecretPlugin;
impl Plugin for SecretPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Secrets>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (
                    rock_loops,
                    song_playback,
                    tick,
                    (bind_poster, poster)
                        .chain()
                        .run_if(crate::maps::origins_only),
                )
                    .in_set(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                select_interaction.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                FixedUpdate,
                interact
                    .in_set(GameStep::Interactions)
                    .after(crate::side_rewards::collect)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn setup(
    mut commands: Commands,
    map: Option<Res<MapId>>,
    mut state: ResMut<Secrets>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    *state = Secrets {
        map: map.as_deref().copied().unwrap_or_default(),
        ..default()
    };
    if state.map != MapId::Origins {
        let origins = match state.map {
            MapId::DieRise => [
                (2724., 300., 1347.),
                (2639., 1831., 1359.),
                (1230., 1846., 3249.),
            ],
            MapId::Buried => [
                (-1215.63, -499.975, 291.89),
                (552.009, -342.824, 27.3921),
                (2827.28, 306.468, 92.783),
            ],
            MapId::TranZit => [
                (-7562., 4570., -19.),
                (7914., -6557., 269.),
                (1864., -7., -19.),
            ],
            MapId::Origins | MapId::DeadAir => unreachable!(),
        };
        for (i, (x, y, z)) in origins.into_iter().enumerate() {
            commands.spawn((
                SessionEntity,
                Secret(Target::Rock(i)),
                Transform::from_translation(Vec3::new(x, z, -y) * 0.0254),
            ));
        }
        return;
    }
    for (target, position) in [
        (Target::Log(4), [-162.840162, 4.0132, 167.189658]),
        (Target::Log(3), [-166.955724, 4.0005, 166.742872]),
        (Target::Log(5), [-149.065234, 4.0132, 163.519612]),
        (Target::Log(1), [62.516766, -8.636, -131.839716]),
        (Target::Log(0), [55.78475, -6.81355, -115.539266]),
        (Target::Log(2), [-17.872202, -6.2992, -59.365388]),
        (Target::Radio(0), [-140.779246, 3.8227, 163.552632]),
        (Target::Radio(1), [243.573808, -11.7729, 206.118968]),
        (Target::Radio(2), [3.340608, -12.7127, -4.72313]),
        (Target::Rock(0), [68.128642, -7.679741, -113.18621]),
        (Target::Rock(1), [18.314492, 7.264044, 2.227753]),
        (Target::Rock(2), [-17.120819, -2.857068, -64.431418]),
        (Target::Floor(0), [55.0672, -7.3406, -117.2718]),
        (Target::Floor(1), [55.118, -7.3406, -125.8062]),
        (Target::Floor(2), [-62.4586, 6.1722, -4.4704]),
        (Target::Floor(3), [-70.9168, 6.1722, -4.445]),
    ] {
        let mut site = commands.spawn((
            SessionEntity,
            Secret(target),
            Transform::from_translation(Vec3::from_array(position)),
        ));
        if let Target::Radio(i) = target {
            let yaw: f32 = [215., 9.99998, 272.6][i];
            site.insert(
                Transform::from_translation(Vec3::from_array(position))
                    .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
            );
            if let Some(scene) = crate::assets::native_scene(&game, "p6_zm_tm_radio_01") {
                site.insert(WorldAssetRoot(server.load(scene.clone())))
                    .observe(radio_ready);
            } else {
                warn!("Hidden radio is missing its original p6_zm_tm_radio_01 model");
            }
        }
    }
    if scare_image(&game).is_none() {
        warn!("Church jumpscare is missing the original zm_tm_wth_dog UI image");
    }
}

fn radio_ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Some(cover) = children.iter_descendants(event.entity).find(|entity| {
        names
            .get(*entity)
            .is_ok_and(|name| name.as_str() == "tag_j_cover")
    }) else {
        warn!("Hidden radio model is missing its original tag_j_cover attachment");
        return;
    };
    if let Some(scene) = crate::assets::native_scene(&game, "p6_zm_tm_radio_01_panel2_blood") {
        commands.spawn((
            ChildOf(cover),
            WorldAssetRoot(server.load(scene.clone())),
            Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        ));
    } else {
        warn!("Hidden radio is missing its original blood-covered panel model");
    }
}

fn scare_image(game: &GameDefinition) -> Option<&str> {
    game.content
        .ui_assets
        .iter()
        .find(|image| image.id.0 == "ui.zm_tm_wth_dog" || image.path.contains("zm_tm_wth_dog"))
        .map(|image| image.path.as_str())
}

fn rock_loops(
    mut commands: Commands,
    game: Res<GameDefinition>,
    sites: Query<(Entity, &Secret), Without<RockLoop>>,
) {
    for (entity, secret) in &sites {
        if matches!(secret.0, Target::Rock(_))
            && game.audio.resolve_alias("zmb_meteor_loop").is_some()
        {
            let sound = crate::audio::emit_loop(
                &mut commands,
                "zmb_meteor_loop",
                crate::audio::SoundSource::attached(entity),
            );
            commands.entity(entity).insert(RockLoop(sound));
        }
    }
}
fn select_interaction(
    search: Res<crate::interactions::InteractionSearch>,
    spatial: SpatialQuery,
    state: Res<Secrets>,
    music: Res<crate::audio::MusicOverride>,
    sites: Query<(Entity, &Secret, &Transform), Without<LogSequence>>,
    players: Query<(&Player, &Transform)>,
) {
    let Ok((player, pose)) = players.get(search.owner) else {
        return;
    };
    let feet = pose.translation - Vec3::Y * player.height * 0.5;
    for (entity, secret, location) in &sites {
        if !state.available(secret.0, player.prone, music.0.is_some()) {
            continue;
        }
        let point = location.translation;
        let offset = feet - point;
        let score = match secret.0 {
            Target::Rock(_) | Target::Floor(_) => {
                if offset.length_squared() >= 1.6256_f32.powi(2)
                    || search
                        .forward
                        .xz()
                        .normalize_or_zero()
                        .dot((-offset).xz().normalize_or_zero())
                        <= 0.9
                {
                    continue;
                }
                search.score(point)
            }
            Target::Radio(_) | Target::Log(_) => {
                let radius: f32 = if matches!(secret.0, Target::Radio(_)) {
                    50.
                } else {
                    36.
                };
                if offset.xz().length_squared() >= (radius * 0.0254).powi(2)
                    || offset.y >= 1.6256
                    || offset.y + player.height <= 0.
                {
                    continue;
                }
                let Some(score) = search.visible(&spatial, point, f32::INFINITY, 0.8, 0.1) else {
                    continue;
                };
                score
            }
        };
        search.offer(entity, score, !matches!(secret.0, Target::Log(_)));
    }
}

fn interact(
    mut commands: Commands,
    input: Res<crate::input::GameInput>,
    settings: Res<crate::input::ControlSettings>,
    mut state: ResMut<Secrets>,
    mut focus: ResMut<crate::interactions::InteractionFocus>,
    mut music: ResMut<crate::audio::MusicOverride>,
    game: Res<GameDefinition>,
    sites: Query<
        (
            Entity,
            &Secret,
            &Transform,
            Option<&LogSequence>,
            Option<&RockLoop>,
        ),
        Without<Player>,
    >,
    players: Query<(Entity, &Player, &Transform, &crate::life::Vitality)>,
) {
    if !input.continuing_use() {
        state.latched = false;
    }
    let Ok((owner, _, _, health)) = players.single() else {
        return;
    };
    if health.state() != crate::life::LifeState::Standing {
        return;
    }
    let Some((entity, secret, location, _, looping)) = focus.target.and_then(|e| sites.get(e).ok())
    else {
        return;
    };
    let target = secret.0;
    let position = location.translation;
    focus.prompt = if matches!(target, Target::Log(_)) {
        format!(
            "Press {} to play Maxis audio log",
            settings.label(crate::input::Action::Interact)
        )
    } else {
        String::new()
    };
    if !input.use_held || state.latched {
        return;
    }
    state.latched = true;
    if let Target::Log(i) = target {
        let lines: std::collections::VecDeque<_> = (1..=if i == 1 || i == 5 { 2 } else { 3 })
            .map(|part| format!("vox_maxi_audio_log_{}_{}_0", i + 1, part))
            .collect();
        if lines
            .iter()
            .any(|alias| game.audio.resolve_alias(alias).is_none())
        {
            warn!(
                "Maxis audio log {} is missing a required original voice line",
                i + 1
            );
            return;
        }
        commands.entity(entity).insert(LogSequence {
            index: i,
            lines,
            request: None,
            retry: 0.,
        });
    } else {
        crate::audio::emit(
            &mut commands,
            "zmb_meteor_activate",
            crate::audio::SoundSource::attached(owner),
        );
    }
    if let Some(looping) = looping {
        crate::audio::fade_out(&mut commands, looping.0, 1.);
    }
    focus.accepted += 1;
    if let Some(alias) = state.activate(target) {
        state.song = Some(Song {
            alias,
            owner: entity,
            origin: if matches!(target, Target::Radio(_)) {
                Vec3::ZERO
            } else {
                position
            },
            delay: 1.,
            request: None,
            started: false,
            attempts: 0,
        });
        music.0 = Some(entity);
    }
}

fn aiming_with_dsr_scope(
    input: &crate::input::GameInput,
    inventory: &crate::weapons::WeaponInventory,
) -> bool {
    input.ads
        && inventory
            .active()
            .is_some_and(|w| w.definition.0.contains("dsr50"))
        && inventory.attachment() != "is"
}

#[test]
fn church_scare_uses_the_aim_toggle_and_requires_a_scope() {
    let dsr = crate::test_support::weapon("weapon.dsr50_upgraded_zm");
    let mut inventory = crate::weapons::WeaponInventory::default();
    inventory.grant(dsr).unwrap();
    let mut input = crate::input::GameInput::default();
    assert!(!aiming_with_dsr_scope(&input, &inventory));
    input.ads = true;
    assert!(aiming_with_dsr_scope(&input, &inventory));
    inventory.set_attachment(&dsr.id, Some("is".into()));
    assert!(!aiming_with_dsr_scope(&input, &inventory));
}

// These are non-looping voices. Their decoder can start late or finish while
// the game is paused, so a simulation timer cannot own the reservation.
fn song_playback(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<Secrets>,
    mut music: ResMut<crate::audio::MusicOverride>,
    mut events: MessageReader<crate::audio::PlaybackEvent>,
    pending: Query<(), With<crate::audio::SoundRequest>>,
    voices: Query<&crate::audio::SemanticPlayback>,
    sounds: Query<(Entity, &crate::audio::PlayingSound)>,
) {
    use crate::audio::PlaybackStatus;
    let Some(song) = state.song.as_mut() else {
        return;
    };
    if music.0 != Some(song.owner) {
        if let Some(request) = song.request {
            commands.entity(request).try_despawn();
        }
        state.song = None;
        return;
    }
    let Some(request) = song.request else {
        song.delay = (song.delay - time.delta_secs()).max(0.);
        if song.delay == 0. {
            song.attempts += 1;
            song.request = Some(crate::audio::emit(
                &mut commands,
                song.alias,
                crate::audio::SoundSource::World(song.origin),
            ));
        }
        return;
    };
    let status = events
        .read()
        .filter(|event| event.entity == request)
        .map(|event| event.status)
        .last()
        // FixedUpdate can miss messages across a pause. A queued request or
        // pending decoder is still alive but has not started its voice.
        .or_else(|| match voices.get(request) {
            Ok(voice) => voice.accepted.then_some(PlaybackStatus::Accepted),
            Err(_) if pending.contains(request) => None,
            Err(_) => Some(PlaybackStatus::Cancelled),
        });
    match status {
        Some(PlaybackStatus::Accepted) if !song.started => {
            song.started = true;
            if song.alias == "mus_zmb_secret_song" {
                state.song_activated = true;
            }
            for (entity, sound) in &sounds {
                if sound.channel == crate::audio::Channel::Music
                    && sound.alias.starts_with("mus_zombie_")
                {
                    commands.entity(entity).insert(crate::audio::RetiringSound);
                }
            }
        }
        Some(PlaybackStatus::Rejected) if !song.started && song.attempts < 4 => {
            song.request = None;
            song.delay = 0.25;
        }
        Some(PlaybackStatus::Completed | PlaybackStatus::Cancelled | PlaybackStatus::Rejected) => {
            state.song = None;
            music.0 = None;
        }
        _ => {}
    }
}

#[cfg(test)]
mod song_tests {
    use super::*;
    use crate::audio::{
        MusicOverride, PlaybackEvent, PlaybackStatus, SemanticPlayback, SoundRequest,
    };

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .init_resource::<Secrets>()
            .init_resource::<MusicOverride>()
            .add_message::<PlaybackEvent>()
            .add_systems(Update, song_playback);
        let world = app.world_mut();
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_millis(250));
        let owner = world.spawn_empty().id();
        world.resource_mut::<MusicOverride>().0 = Some(owner);
        {
            let mut state = world.resource_mut::<Secrets>();
            state.map = MapId::TranZit;
            state.rocks = [true, true, false];
            let alias = state.activate(Target::Rock(2)).unwrap();
            state.song = Some(Song {
                alias,
                owner,
                origin: Vec3::ZERO,
                delay: 0.,
                request: None,
                started: false,
                attempts: 0,
            });
        }
        app.update();
        app
    }

    fn request(app: &App) -> Entity {
        app.world()
            .resource::<Secrets>()
            .song
            .as_ref()
            .unwrap()
            .request
            .unwrap()
    }

    fn finish(app: &mut App, status: PlaybackStatus) {
        let entity = request(app);
        app.world_mut().despawn(entity);
        app.world_mut()
            .write_message(PlaybackEvent { entity, status });
        app.update();
    }

    #[test]
    fn secret_waits_for_decoder_and_tranzit_releases_music_on_completion() {
        let mut app = app();
        let entity = request(&app);
        app.world_mut()
            .entity_mut(entity)
            .remove::<SoundRequest>()
            .insert(SemanticPlayback::default());
        app.update();
        assert!(!app.world().resource::<Secrets>().song_activated);
        app.world_mut().write_message(PlaybackEvent {
            entity,
            status: PlaybackStatus::Accepted,
        });
        app.update();
        assert!(app.world().resource::<Secrets>().song_activated);
        assert!(app.world().resource::<MusicOverride>().0.is_some());
        finish(&mut app, PlaybackStatus::Completed);
        assert!(app.world().resource::<MusicOverride>().0.is_none());
        assert!(app.world().resource::<Secrets>().song.is_none());
        assert!(app.world().resource::<Secrets>().song_activated);
    }

    #[test]
    fn rejected_song_retries_but_does_not_lock_out_music_forever() {
        let mut app = app();
        for attempt in 1..=4 {
            let previous = request(&app);
            finish(&mut app, PlaybackStatus::Rejected);
            assert!(!app.world().resource::<Secrets>().song_activated);
            if attempt < 4 {
                assert!(app.world().resource::<MusicOverride>().0.is_some());
                app.update();
                assert_ne!(previous, request(&app));
            }
        }
        assert!(app.world().resource::<MusicOverride>().0.is_none());
        assert!(app.world().resource::<Secrets>().song.is_none());
    }

    #[test]
    fn missed_cancellation_and_owner_replacement_do_not_leave_stale_reservations() {
        let mut lost = app();
        let request_id = request(&lost);
        lost.world_mut().despawn(request_id);
        lost.update();
        assert!(lost.world().resource::<MusicOverride>().0.is_none());

        let mut replaced = app();
        let old = request(&replaced);
        let new = replaced.world_mut().spawn_empty().id();
        replaced.world_mut().resource_mut::<MusicOverride>().0 = Some(new);
        replaced.update();
        assert!(replaced.world().get_entity(old).is_err());
        assert_eq!(replaced.world().resource::<MusicOverride>().0, Some(new));
    }
}

fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    zone: Res<crate::access::CurrentZone>,
    input: Res<crate::input::GameInput>,
    mut state: ResMut<Secrets>,
    mut events: MessageReader<crate::audio::PlaybackEvent>,
    mut logs: Query<(Entity, &Transform, &mut LogSequence)>,
    players: Query<(
        Entity,
        &Player,
        &Transform,
        &crate::weapons::WeaponInventory,
    )>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    scares: Query<Entity, With<Scare>>,
) {
    use crate::audio::PlaybackStatus;
    let dt = time.delta_secs();
    for event in events.read() {
        for (entity, _, mut log) in &mut logs {
            if log.request == Some(event.entity) {
                match event.status {
                    PlaybackStatus::Completed => {
                        log.lines.pop_front();
                        log.request = None;
                        if log.lines.is_empty() {
                            state.playing[log.index] = false;
                            commands.entity(entity).remove::<LogSequence>();
                        }
                    }
                    PlaybackStatus::Rejected => {
                        log.request = None;
                        log.retry = 0.25;
                    }
                    PlaybackStatus::Cancelled => {
                        state.playing[log.index] = false;
                        commands.entity(entity).remove::<LogSequence>();
                    }
                    PlaybackStatus::Accepted => {}
                }
            }
        }
    }
    for (_, pose, mut log) in &mut logs {
        log.retry = (log.retry - dt).max(0.);
        if log.request.is_none()
            && log.retry == 0.
            && let Some(alias) = log.lines.front()
        {
            log.request = Some(crate::audio::emit(
                &mut commands,
                alias.clone(),
                crate::audio::SoundSource::World(pose.translation),
            ));
        }
    }
    if state.map != MapId::Origins {
        return;
    }
    let Ok((owner, player, pose, inventory)) = players.single() else {
        return;
    };
    let aiming = aiming_with_dsr_scope(&input, inventory);
    if state.scare_seconds > 0. {
        state.scare_seconds -= dt;
        if state.scare_seconds <= 0. || !aiming {
            state.scare_seconds = 0.;
            for entity in &scares {
                commands.entity(entity).despawn();
            }
        }
    }
    if state.scared {
        return;
    }
    let eye = player.eye(pose);
    let forward = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z;
    state.aiming = if aiming { state.aiming + dt } else { 0. };
    let valid = state.aiming >= 1.25
        && inventory.ads == 1.
        && zone.0.as_ref().is_some_and(|z| z.0.ends_with("nml_18"))
        && forward.dot((Vec3::new(30.0228, 25.4, 59.5884) - eye).normalize_or_zero()) > 0.998;
    if !valid || game.audio.resolve_alias("zmb_easteregg_scarydog").is_none() {
        return;
    }
    state.scared = true;
    state.scare_seconds = 0.25;
    crate::audio::emit(
        &mut commands,
        "zmb_easteregg_scarydog",
        crate::audio::SoundSource::attached(owner),
    );
    if let Ok(camera) = cameras.single()
        && let Some(image) = scare_image(&game)
    {
        commands.spawn((
            SessionEntity,
            Scare,
            UiTargetCamera(camera),
            GlobalZIndex(1000),
            ImageNode::new(server.load(image.to_owned())),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.),
                height: percent(100.),
                ..default()
            },
        ));
    }
}
fn bind_poster(
    mut commands: Commands,
    brushes: Query<
        (Entity, &crate::environment::brushes::MapBrush),
        Added<crate::environment::brushes::MapBrush>,
    >,
) {
    for (entity, brush) in &brushes {
        if brush.id == "brush.4423f73c.58b0fe1348ff1365bedbfb88.0" {
            commands.entity(entity).insert((
                Poster,
                crate::environment::support::ShootableEnvironment,
                crate::environment::support::EnvironmentOwner::Quest,
            ));
        }
    }
}

fn poster(
    mut commands: Commands,
    mut state: ResMut<Secrets>,
    mut hits: MessageReader<crate::environment::support::EnvironmentalHit>,
    posters: Query<(), With<Poster>>,
) {
    if state.poster_removed {
        return;
    }
    for hit in hits.read() {
        if posters.contains(hit.target) {
            state.poster_damage = state.poster_damage.saturating_add(hit.amount);
            if state.poster_damage >= 1000 {
                state.poster_removed = true;
                commands
                    .entity(hit.target)
                    .remove::<(Sensor, crate::environment::support::ShootableEnvironment)>()
                    .insert((RigidBody::Dynamic, CollisionLayers::new(1, LayerMask::ALL)));
                break;
            }
        }
    }
}
