//! Resolve authored sound layers, apply source limits and start audible voices.
use super::*;

#[derive(Clone, Copy)]
struct Request<'a> {
    entity: Entity,
    alias: &'a str,
    source: SoundSource,
    looping: bool,
    control: Option<SoundControl>,
}

impl Request<'_> {
    /// Check both limits before retiring any voice. A rejected request must
    /// leave the previous mix intact.
    fn evictions(
        self,
        name: &str,
        native: &NativeSound,
        native_voices: &[NativeVoice],
        priority: f32,
        frame: u64,
    ) -> Result<BTreeSet<Entity>, ()> {
        let mut victims = BTreeSet::new();
        for (limit, per_entity) in [(native.limit, false), (native.entity_limit, true)] {
            let candidates = native_voices.iter().filter(|voice| {
                voice.alias == name
                    && (!per_entity || voice.source.same_emitter(self.source))
                    && !victims.contains(&voice.entity)
            });
            if let Some(victim) =
                native_limit(limit, candidates, priority, per_entity.then_some(frame))?
            {
                victims.insert(victim);
            }
        }
        if native.announcer
            && native_voices
                .iter()
                .any(|voice| voice.announcer && !victims.contains(&voice.entity))
        {
            return Err(());
        }
        if native.voice_limit {
            victims.extend(
                native_voices
                    .iter()
                    .filter(|voice| voice.voice_limit && voice.source.same_emitter(self.source))
                    .map(|voice| voice.entity),
            );
        }
        Ok(victims)
    }

    fn finish(
        self,
        commands: &mut Commands,
        events: &mut MessageWriter<PlaybackEvent>,
        status: PlaybackStatus,
    ) {
        commands.entity(self.entity).try_despawn();
        events.write(PlaybackEvent {
            entity: self.entity,
            status,
        });
    }
}

impl Subtitle {
    pub(super) fn show(
        &mut self,
        game: &GameDefinition,
        native: &NativeSound,
        owner: Option<Entity>,
    ) {
        if native.subtitle.is_empty() {
            return;
        }
        let text = game
            .content
            .localized_strings
            .iter()
            .find(|s| s.key == native.subtitle)
            .map_or(&native.subtitle, |s| &s.text);
        self.text.clone_from(text);
        self.owner = owner;
        self.remaining = owner.and(native.seconds).unwrap_or(5.);
        self.pauseable = native.pauseable;
    }
}

struct NativeVoice<'a> {
    entity: Entity,
    alias: &'a str,
    source: SoundSource,
    priority: f32,
    started: f32,
    frame: u64,
    voice_limit: bool,
    announcer: bool,
    round_music: bool,
}
impl<'a> NativeVoice<'a> {
    fn new(entity: Entity, alias: &'a str, sound: &PlayingSound, native: &NativeSound) -> Self {
        Self {
            entity,
            alias,
            source: sound.source,
            priority: sound.priority,
            started: sound.started,
            frame: sound.frame,
            voice_limit: native.voice_limit,
            announcer: native.announcer,
            round_music: native.channel == Channel::Music && alias.starts_with("mus_zombie_"),
        }
    }
}

fn dialogue_speaker(alias: &str) -> Option<&str> {
    alias
        .strip_prefix("vox_")?
        .split_once('_')
        .map(|(speaker, _)| speaker)
}

fn native_limit<'a>(
    limit: NativeLimit,
    voices: impl Iterator<Item = &'a NativeVoice<'a>>,
    priority: f32,
    frame: Option<u64>,
) -> Result<Option<Entity>, ()> {
    if limit.policy == 0 {
        return Ok(None);
    }
    let rank = |voice: &NativeVoice| {
        if limit.policy == 1 {
            voice.started
        } else {
            voice.priority
        }
    };
    let mut victim: Option<&NativeVoice> = None;
    let mut count = 0;
    for voice in voices {
        if frame == Some(voice.frame) {
            return Err(());
        }
        count += 1;
        if victim.is_none_or(|old| rank(voice).total_cmp(&rank(old)).is_lt()) {
            victim = Some(voice);
        }
    }
    if count < usize::from(limit.count) {
        return Ok(None);
    }
    match limit.policy {
        1 => Ok(victim.map(|voice| voice.entity)),
        3 => victim
            .filter(|voice| priority > voice.priority + 3.)
            .map(|voice| Some(voice.entity))
            .ok_or(()),
        _ => Err(()),
    }
}

#[test]
fn simultaneous_footsteps_at_different_points_do_not_share_an_entity_limit() {
    let left = SoundSource::World(Vec3::NEG_X);
    let right = SoundSource::World(Vec3::X);
    assert_eq!(left.key(), right.key());
    assert!(!left.same_emitter(right));
    assert!(left.same_emitter(left));

    let a = Entity::from_raw_u32(1).unwrap();
    let b = Entity::from_raw_u32(4097).unwrap();
    let source = SoundSource::attached(a);
    let other = SoundSource::attached(b);
    assert_eq!(source.key(), other.key());
    assert!(!source.same_emitter(other));
    assert!(source.same_emitter(SoundSource::Entity {
        entity: a,
        offset: Vec3::Y
    }));
    assert!(!source.same_emitter(right));
}

pub(super) fn play(
    mut commands: Commands,
    game: Option<Res<GameDefinition>>,
    server: Res<AssetServer>,
    state: Res<State<GameState>>,
    time: MixTime,
    requests: Query<(Entity, &SoundRequest, Option<&SoundControl>)>,
    playing: Query<(Entity, &PlayingSound, &SemanticPlayback)>,
    camera: Query<Entity, With<crate::rendering::GameCamera>>,
    transforms: TransformHelper,
    mut mixer: ResMut<Mixer>,
    mut subtitle: ResMut<Subtitle>,
    (music, generators, weather, players): (
        Res<MusicOverride>,
        Res<crate::generators::Generators>,
        Res<crate::environment::weather::Weather>,
        Query<&crate::player::Player>,
    ),
    mut events: MessageWriter<PlaybackEvent>,
    mut lifetimes: ResMut<Lifetimes>,
) {
    let Some(game) = game else { return };
    mixer.clock += time.delta_secs();
    if **state == GameState::Paused {
        return;
    }
    if !matches!(
        **state,
        GameState::Playing | GameState::GameOver | GameState::Ending | GameState::StartingSession
    ) {
        for (entity, ..) in &requests {
            commands.entity(entity).try_despawn();
        }
        return;
    }
    mixer.native_frame = mixer.native_frame.wrapping_add(1);
    if requests.is_empty() {
        return;
    }
    let context = game
        .audio
        .contexts_for(&weather.ambient_room, players.single().ok());
    let listener = camera
        .single()
        .ok()
        .and_then(|e| transforms.compute_global_transform(e).ok())
        .map_or(Vec3::ZERO, |t| t.translation());
    // A dormant loop can wait outside the audible range for many frames.
    // Collect existing voices only when a candidate actually needs them.
    let mut voices = None;
    let mut direct = requests.iter().map(|(entity, request, control)| Request {
        entity,
        alias: &request.alias,
        source: request.source,
        looping: request.looping,
        control: control.copied(),
    });
    let mut layers = VecDeque::new();
    let mut redirect: Option<Request> = None;
    // Loop indirections resolve immediately. One-shot layers wait for all
    // direct requests, which preserves the source voice and RNG order.
    while let Some(request) = redirect
        .take()
        .or_else(|| direct.next())
        .or_else(|| layers.pop_front())
    {
        let Request {
            entity, control, ..
        } = request;
        let name = game
            .audio
            .resolve_alias(request.alias)
            .unwrap_or(request.alias);
        if **state == GameState::GameOver && name != "mus_zombie_game_over" {
            commands.entity(entity).try_despawn();
            continue;
        }
        let Some((alias_name, alias)) = game.audio.aliases.get_key_value(name) else {
            let status = if game.audio.absent.contains(name) {
                PlaybackStatus::Completed
            } else {
                PlaybackStatus::Rejected
            };
            request.finish(&mut commands, &mut events, status);
            continue;
        };
        let position = request.source.position(&transforms);
        if request.looping
            && let Some(origin) = position
            && !alias.native.is_empty()
            && alias.native.iter().all(|entry| {
                entry.spatial
                    && !entry.ignore_max_distance
                    && entry.sound_index.is_some_and(|i| {
                        listener.distance_squared(origin)
                            > entry.range(game.content.sounds[i].distance).powi(2)
                    })
            })
        {
            continue;
        }
        let Some(native_index) = mixer.select(name, alias, request.source, context) else {
            request.finish(&mut commands, &mut events, PlaybackStatus::Completed);
            continue;
        };
        let native = &alias.native[native_index];
        let native_voices = voices.get_or_insert_with(|| {
            let mut voices = Vec::new();
            for (entity, sound, semantic) in &playing {
                if semantic.completed || semantic.finished() {
                    continue;
                }
                let native = &game.audio.aliases[&sound.alias].native[sound.native];
                voices.push(NativeVoice::new(entity, &sound.alias, sound, native));
            }
            voices
        });
        let speaking = native.channel == Channel::Dialogue
            && dialogue_speaker(name).is_some_and(|speaker| {
                native_voices.iter().any(|voice| {
                    voice.source.same_emitter(request.source)
                        && dialogue_speaker(voice.alias) == Some(speaker)
                })
            });
        if speaking
            || native.never_play_twice
                && mixer
                    .native_played
                    .contains(&(alias_name.clone(), native_index))
        {
            request.finish(&mut commands, &mut events, PlaybackStatus::Rejected);
            continue;
        }
        if request.looping
            && native.sound.is_none()
            && let Some(secondary) = &native.secondary
        {
            redirect = Some(Request {
                alias: secondary,
                ..request
            });
            continue;
        }
        if !request.looping
            && let Some(secondary) = &native.secondary
        {
            let child = commands.spawn(SessionEntity).id();
            if let Some(control) = control {
                commands.entity(child).insert(control);
            }
            layers.push_back(Request {
                entity: child,
                alias: secondary,
                ..request
            });
        }
        let Some(sound_index) = native.sound_index else {
            subtitle.show(&game, native, None);
            request.finish(&mut commands, &mut events, PlaybackStatus::Completed);
            continue;
        };
        let round_music = native.channel == Channel::Music && name.starts_with("mus_zombie_");
        if round_music
            && (music.0.is_some() || generators.raid_active && !allowed_during_raid(name))
        {
            request.finish(&mut commands, &mut events, PlaybackStatus::Rejected);
            continue;
        }
        let sound = &game.content.sounds[sound_index];
        let Some(position) = position else {
            request.finish(&mut commands, &mut events, PlaybackStatus::Rejected);
            continue;
        };
        let looping = request.looping || sound.looping;
        let distance = listener.distance(position);
        if native.spatial && !native.ignore_max_distance && distance > native.range(sound.distance)
        {
            if request.looping {
                continue;
            }
            request.finish(&mut commands, &mut events, PlaybackStatus::Rejected);
            continue;
        }
        let priority_range = native.priority_range(sound.distance_min, sound.distance);
        let priority = native.priority_distance(distance, priority_range);
        if sound.volume < 1.52879e-05 && native.volume_max < 1.52879e-05 {
            request.finish(&mut commands, &mut events, PlaybackStatus::Completed);
            continue;
        }
        if native.probability != 0
            && mixer.random.crt() as f32 * 3.0517578e-05 > native.probability as f32 * 0.003921569
        {
            request.finish(&mut commands, &mut events, PlaybackStatus::Rejected);
            continue;
        }
        let Ok(victims) =
            request.evictions(name, native, native_voices, priority, mixer.native_frame)
        else {
            request.finish(&mut commands, &mut events, PlaybackStatus::Rejected);
            continue;
        };
        if !victims.is_empty() {
            native_voices.retain(|voice| !victims.contains(&voice.entity));
            for victim in victims {
                commands.entity(victim).try_despawn();
            }
        }
        // Replace the active round cue only after this request has passed the
        // native limits. Include requests admitted earlier in this same frame.
        if round_music {
            for old in native_voices.iter().filter(|voice| voice.round_music) {
                commands.entity(old.entity).try_insert(RetiringSound);
            }
        }

        if request.looping
            && let Some(secondary) = &native.secondary
        {
            let layer = emit(&mut commands, secondary.clone(), request.source);
            commands.entity(layer).insert(ChildOf(entity));
            if let Some(control) = control {
                commands.entity(layer).insert(control);
            }
        }

        let key = native
            .id
            .wrapping_shl(16)
            .wrapping_add(request.source.key());
        let fraction = if native.randomize & 1 != 0 {
            mixer.entity_fraction(key | 0x80000000)
        } else {
            mixer.random.crt() as f32 * 3.0517578e-05
        };
        let volume = sound.volume + (native.volume_max - sound.volume) * fraction;
        let fraction = if native.randomize & 2 != 0 {
            mixer.entity_fraction(key & 0x7fffffff)
        } else {
            mixer.random.crt() as f32 * 3.0517578e-05
        };
        let speed = sound.pitch[0] + (sound.pitch[1] - sound.pitch[0]) * fraction;
        let playing = PlayingSound {
            alias: alias_name.clone(),
            channel: native.channel,
            source: request.source,
            looping,
            base: volume,
            distance_min: sound.distance_min,
            distance: sound.distance,
            priority,
            priority_range,
            started: mixer.clock,
            native: native_index,
            frame: mixer.native_frame,
            delay: native.delay,
            age: 0.,
            stop_remaining: None,
            speed,
            velocity: native.velocity(listener, position),
        };
        native_voices.push(NativeVoice::new(entity, alias_name, &playing, native));
        // Stealing a loop can despawn this child before queued commands run.
        // Lifecycle will report cancellation for its pending reservation.
        commands
            .entity(entity)
            .try_remove::<SoundRequest>()
            .try_insert((
                playing,
                Transform::from_translation(position),
                SemanticPlayback::default(),
                PendingRoom(server.load(sound.path.clone())),
            ));
        lifetimes.0.insert(entity, false);
        if native.never_play_twice {
            mixer
                .native_played
                .insert((alias_name.clone(), native_index));
        }
    }
}

#[test]
fn voice_limits_keep_ties_stable_and_enforce_the_same_frame_guard() {
    let voice = |id, started, priority| NativeVoice {
        entity: Entity::from_raw_u32(id).unwrap(),
        alias: "step",
        source: SoundSource::World(Vec3::ZERO),
        priority,
        started,
        frame: u64::from(id),
        voice_limit: false,
        announcer: false,
        round_music: false,
    };
    let voices = [voice(1, 1., 9.), voice(2, 1., 2.), voice(3, 3., 2.)];
    let select = |policy, score, frame| {
        native_limit(
            NativeLimit { policy, count: 3 },
            voices.iter(),
            score,
            frame,
        )
    };
    assert_eq!(select(0, 10., Some(3)), Ok(None));
    assert_eq!(select(1, 10., None), Ok(Some(voices[0].entity)));
    assert!(select(1, 10., Some(3)).is_err());
    assert!(select(2, 10., None).is_err());
    assert!(select(3, 5., None).is_err());
    assert_eq!(select(3, 5.1, None), Ok(Some(voices[1].entity)));
}

#[test]
fn room_overrides_stance_which_overrides_global_sound_context() {
    let audio = AudioDefinition {
        contexts: [(1, 11), (2, 20)].into(),
        stance: Some([1, 12, 13, 14]),
        room_contexts: [
            ("tomb_outdoor".into(), [(2, 21)].into()),
            ("indoor".into(), [(1, 15)].into()),
        ]
        .into(),
        ..default()
    };
    let mut player = crate::test_support::standing_player(1.8, 1.65);
    assert_eq!(audio.contexts_for("none", None)(1), 11);
    assert_eq!(audio.contexts_for("none", Some(&player))(1), 12);
    player.crouched = true;
    assert_eq!(audio.contexts_for("none", Some(&player))(1), 13);
    player.prone = true;
    assert_eq!(
        [1, 2, 3].map(audio.contexts_for("none", Some(&player))),
        [14, 21, 0]
    );
    assert_eq!(
        [1, 2, 3].map(audio.contexts_for("indoor", Some(&player))),
        [15, 20, 0]
    );
}

#[test]
fn only_an_unknown_room_inherits_the_map_default_context() {
    let audio = AudioDefinition {
        default_room: "open".into(),
        ambient: [("open".into(), default()), ("quiet".into(), default())].into(),
        contexts: [(1, 11)].into(),
        room_contexts: [("open".into(), [(1, 15)].into())].into(),
        ..default()
    };
    assert_eq!(audio.contexts_for("", None)(1), 15);
    assert_eq!(audio.contexts_for("quiet", None)(1), 11);
}

#[cfg(test)]
fn playback_app() -> App {
    use crate::test_support;
    let mut game = test_support::GAME.clone();
    let catalog = &*test_support::AUDIO;
    let mut layer = catalog
        .audio
        .aliases
        .values()
        .flat_map(|a| &a.native)
        .find(|s| s.sound_index.is_some())
        .unwrap()
        .clone();
    let mut sample = catalog.content.sounds[layer.sound_index.unwrap()].clone();
    sample.path = "fixture.wav".into();
    sample.volume = 1.;
    sample.looping = false;
    game.content.sounds = vec![sample];
    layer.sound_index = Some(0);
    layer.subtitle = "Test caption".into();
    layer.pauseable = true;
    layer.seconds = Some(0.01);
    layer.delay = 0.125;
    layer.duck = None;
    layer.spatial = false;
    layer.channel = Channel::Effects;
    layer.context = [0, 0];
    layer.probability = 0;
    layer.never_play_twice = false;
    layer.voice_limit = false;
    layer.announcer = false;
    layer.limit = NativeLimit {
        count: 1,
        policy: 1,
    };
    layer.entity_limit = NativeLimit {
        count: 0,
        policy: 0,
    };
    layer.secondary = None;
    game.audio.aliases.insert(
        "child".into(),
        Alias {
            native: vec![layer.clone()],
        },
    );
    layer.secondary = Some("child".into());
    game.audio.aliases.insert(
        "parent".into(),
        Alias {
            native: vec![layer],
        },
    );
    let mut app = test_support::physics_app();
    app.init_asset::<AudioSource>()
        .insert_resource(game)
        .insert_resource(State::new(GameState::Playing))
        .init_resource::<Mixer>()
        .init_resource::<Subtitle>()
        .init_resource::<ControlSettings>()
        .init_resource::<NativeDucks>()
        .init_resource::<ambient::Listener>()
        .init_resource::<MusicOverride>()
        .init_resource::<crate::generators::Generators>()
        .init_resource::<crate::environment::weather::Weather>()
        .init_resource::<Lifetimes>()
        .add_message::<PlaybackEvent>();
    app.finish();
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(std::time::Duration::from_millis(50));
    app
}

#[cfg(test)]
fn attach_test_voice(world: &mut World, sound: Entity) -> Arc<reverb::VoiceControl> {
    let native = &world.resource::<GameDefinition>().audio.aliases["child"].native[0];
    let voice = Arc::new(reverb::VoiceControl::new(native));
    world.get_mut::<SemanticPlayback>(sound).unwrap().voice = Some(voice.clone());
    voice
}

#[test]
fn only_admitted_round_music_replaces_the_previous_cue_even_in_one_frame() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = playback_app();
    let world = app.world_mut();
    let mut game = world.resource_mut::<GameDefinition>();
    for name in [
        "mus_zombie_old",
        "mus_zombie_new",
        "mus_zombie_last",
        "mus_zombie_fx",
    ] {
        let mut alias = game.audio.aliases["child"].clone();
        if name != "mus_zombie_fx" {
            alias.native[0].channel = Channel::Music;
        }
        game.audio.aliases.insert(name.to_owned(), alias);
    }
    let source = SoundSource::World(Vec3::ZERO);
    let old = emit(&mut world.commands(), "mus_zombie_old", source);
    let fx = emit(&mut world.commands(), "mus_zombie_fx", source);
    world.flush();
    world.run_system_once(play).unwrap();
    let rejected = emit(
        &mut world.commands(),
        "mus_zombie_new",
        SoundSource::attached(Entity::PLACEHOLDER),
    );
    world.flush();
    world.run_system_once(play).unwrap();
    assert!(world.get_entity(rejected).is_err());
    assert!(world.get::<PlayingSound>(old).is_some());
    assert!(world.get::<RetiringSound>(old).is_none());
    let pair =
        ["mus_zombie_new", "mus_zombie_last"].map(|name| emit(&mut world.commands(), name, source));
    world.flush();
    world.run_system_once(play).unwrap();
    assert!(world.get::<RetiringSound>(old).is_some());
    assert!(world.get::<RetiringSound>(fx).is_none());
    assert!(pair.iter().all(|e| world.get::<PlayingSound>(*e).is_some()));
    assert_eq!(
        pair.iter()
            .filter(|e| world.get::<RetiringSound>(**e).is_none())
            .count(),
        1
    );
}

#[test]
fn a_caption_waits_for_playback_and_tracks_the_voice_until_completion() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = playback_app();
    let world = app.world_mut();
    let sound = emit(
        &mut world.commands(),
        "child",
        SoundSource::World(Vec3::ZERO),
    );
    world.flush();
    world.run_system_once(play).unwrap();
    assert!(world.resource::<Subtitle>().text.is_empty());

    let voice = attach_test_voice(world, sound);
    // Only three unpaused intervals count toward the 125 ms delay.
    for (state, expected) in [
        (GameState::Playing, false),
        (GameState::Paused, false),
        (GameState::Playing, false),
        (GameState::Playing, true),
    ] {
        world.insert_resource(State::new(state));
        world.run_system_once(maintain).unwrap();
        assert_eq!(!voice.paused.load(Ordering::Acquire), expected);
        assert_eq!(
            world.resource::<Subtitle>().text == "Test caption",
            expected
        );
    }
    assert_eq!(world.resource::<Subtitle>().owner, Some(sound));
    world.run_system_once(subtitles).unwrap();
    assert_eq!(world.resource::<Subtitle>().text, "Test caption");
    voice.done.store(true, Ordering::Release);
    world.run_system_once(subtitles).unwrap();
    assert!(world.resource::<Subtitle>().text.is_empty());
}

#[test]
fn a_loop_keeps_its_fade_in_while_waiting_for_the_decoder_and_delay() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = playback_app();
    let world = app.world_mut();
    let sound = fade_in_loop(
        &mut world.commands(),
        "child",
        SoundSource::World(Vec3::ZERO),
        1.,
    );
    world.flush();
    world.run_system_once(play).unwrap();
    world.run_system_once(maintain).unwrap();
    assert_eq!(world.get::<SoundFade>(sound).unwrap().remaining, 1.);
    attach_test_voice(world, sound);
    for remaining in [1., 0.95] {
        world.run_system_once(maintain).unwrap();
        assert_eq!(world.get::<SoundFade>(sound).unwrap().remaining, remaining);
    }
}

#[test]
fn text_only_cues_still_use_their_own_timer() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = playback_app();
    let world = app.world_mut();
    let mut game = world.resource_mut::<GameDefinition>();
    let native = &mut game.audio.aliases.get_mut("child").unwrap().native[0];
    native.sound = None;
    native.sound_index = None;
    emit(
        &mut world.commands(),
        "child",
        SoundSource::World(Vec3::ZERO),
    );
    world.flush();
    world.run_system_once(play).unwrap();
    let subtitle = world.resource::<Subtitle>();
    assert_eq!(subtitle.text, "Test caption");
    assert_eq!(subtitle.owner, None);
    assert_eq!(subtitle.remaining, 5.);
}

#[test]
fn stealing_a_loop_cancels_its_pending_child_in_the_same_frame() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = playback_app();
    let world = app.world_mut();
    let replace = |world: &mut World| {
        let sound = emit_loop(
            &mut world.commands(),
            "parent",
            SoundSource::World(Vec3::ZERO),
        );
        world.flush();
        world.run_system_once(play).unwrap();
        sound
    };
    let first = replace(world);
    let child = world.get::<Children>(first).unwrap()[0];
    assert!(world.get::<SoundRequest>(child).is_some());
    let second = replace(world);
    world.run_system_once(lifecycle).unwrap();
    assert!(world.resource::<Subtitle>().text.is_empty());
    assert!(world.get::<PlayingSound>(second).is_some());
    assert_eq!(world.get::<Children>(second).unwrap().len(), 1);
    assert!(world.get_entity(first).is_err() && world.get_entity(child).is_err());
    let cancelled = world
        .resource_mut::<Messages<PlaybackEvent>>()
        .drain()
        .filter(|event| event.status == PlaybackStatus::Cancelled)
        .map(|event| event.entity)
        .collect::<BTreeSet<_>>();
    assert_eq!(cancelled, [first, child].into());
}
