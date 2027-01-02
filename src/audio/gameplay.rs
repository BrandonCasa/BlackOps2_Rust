use super::*;
use crate::{
    assets::SOURCE_UNIT_METERS,
    environment::triggers::{ListenerContacts, SoundSensor, scan_listener},
    gameplay::{GameStep, Session},
    life::{LifeState, Vitality},
    maps::MapId,
    origins::EnemyAnimation,
    player::Player,
};
use avian3d::prelude::*;

mod score;

#[derive(Default)]
struct ActionClock {
    key: String,
    sequence: u64,
    sampled: f32,
}
struct WeaponNotes {
    animation: usize,
    sequence: u64,
    sampled: f32,
}
#[derive(Default)]
struct EquipClock {
    weapon: Option<crate::origins::WeaponId>,
    sequence: u64,
    clip: Option<usize>,
    sampled: f32,
}
impl EquipClock {
    fn update(
        &mut self,
        commands: &mut Commands,
        game: &GameDefinition,
        player: Entity,
        inventory: &crate::weapons::WeaponInventory,
    ) {
        use crate::weapons::WeaponAction;
        let Some(held) = inventory.active() else {
            *self = Self::default();
            return;
        };
        if crate::maps::dead_air::foley::owns(game, &held.definition) {
            *self = Self::default();
            return;
        }
        let switched = self.weapon.as_ref() != Some(&held.definition);
        let source = SoundSource::attached(player);
        if switched || self.sequence != inventory.sequence {
            self.sequence = inventory.sequence;
            self.clip = None;
            self.sampled = -0.001;
            if switched {
                self.weapon = Some(held.definition.clone());
            }
            if !switched
                && !matches!(
                    inventory.action,
                    WeaponAction::Equipping { .. } | WeaponAction::Unequipping { .. }
                )
            {
                return;
            }
            let Some(weapon) = inventory.definition(&game.content.weapons) else {
                return;
            };
            let action = weapon.equip_animation(inventory.signal, held.magazine == 0);
            let event = action
                .and_then(|action| action.equip_event())
                .unwrap_or("equip");
            binding(
                commands,
                game,
                &format!("{}.{event}", held.definition.0),
                source,
            );
            self.clip = action
                .and_then(|action| weapon.animation_actions.get(&action))
                .and_then(|id| {
                    game.content
                        .animations
                        .iter()
                        .position(|clip| clip.id == *id)
                });
        }
        let Some(index) = self.clip else { return };
        let (WeaponAction::Equipping {
            remaining,
            duration,
        }
        | WeaponAction::Unequipping {
            remaining,
            duration,
            ..
        }) = inventory.action
        else {
            return;
        };
        let clip = &game.content.animations[index];
        let sample = if duration > 0. {
            (1. - remaining / duration).clamp(0., 1.) * clip.seconds
        } else {
            clip.seconds
        };
        if let Some(notes) = game.audio.timelines.get(&clip.id.0) {
            for note in notes {
                if note.seconds > self.sampled && note.seconds <= sample {
                    emit(commands, note.alias.clone(), source);
                }
            }
        }
        self.sampled = sample;
    }
}
#[derive(Default)]
struct ActorClock {
    position: Option<Vec3>,
    vocal: f32,
    action: Option<EnemyAnimation>,
    elapsed: f32,
    talking: Option<Entity>,
    animation: ActionClock,
}
#[derive(Component)]
struct AudioJoints([Option<Entity>; 3]);
#[derive(Resource, Default)]
struct AudioState {
    player: Option<Entity>,
    equip: EquipClock,
    actions: BTreeMap<Entity, WeaponNotes>,
    actors: BTreeMap<Entity, ActorClock>,
    loops: BTreeMap<String, Entity>,
    staff_charge: Option<(u32, Entity)>,
    perks: BTreeSet<crate::origins::PerkId>,
    round: u32,
    intermission: bool,
    downed: bool,
    downed_origin: Vec3,
    heartbeat: f32,
    heartbeat_interval: f32,
    heartbeat_volume: f32,
    revive_gasp: Option<f32>,
    ammo_wait: f32,
    ammo_low: bool,
    ammo_out: bool,
    position: Option<Vec3>,
    crawl_distance: f32,
    raid: bool,
    raid_clock: f32,
    behind_poll: f32,
}
#[derive(Resource, Default)]
struct VocalChoke {
    remaining: f32,
    calls: u8,
}
impl VocalChoke {
    fn allow(&mut self) -> bool {
        if self.calls >= 5 {
            return false;
        }
        self.calls += 1;
        true
    }
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<VocalChoke>()
        .add_observer(bind_actor_joints);
    app.init_resource::<TriggerAudio>()
        .init_resource::<score::MapScore>()
        .add_observer(trigger_sound)
        .add_systems(OnEnter(GameState::StartingSession), reset_trigger_audio)
        .add_systems(
            FixedUpdate,
            (score::update, trigger_audio)
                .chain()
                .after(scan_listener)
                .before(world)
                .run_if(in_state(GameState::Playing)),
        );
    app.init_resource::<AudioState>().add_systems(
        FixedUpdate,
        (actors, world, movement, feedback, behind_warning)
            .chain()
            .after(GameStep::Rounds)
            .run_if(in_state(GameState::Playing)),
    );
    install_weapon_notes(app);
    app.add_systems(OnEnter(GameState::StartingSession), reset_gameplay_audio);
}

fn install_weapon_notes(app: &mut App) {
    // CameraPose runs after animation on both hosts.
    app.add_systems(
        PostUpdate,
        actions
            .after(crate::presentation::CameraPose)
            .before(AudioPlayback)
            .run_if(in_state(GameState::Playing)),
    );
}

#[cfg(not(feature = "renzora"))]
pub(super) fn install_survival_weapons(app: &mut App) {
    // Only the local survivor has a first-person Player and animated rigs.
    // Sample these after the authoritative inventory has been applied.
    fn equip(
        mut commands: Commands,
        game: Res<GameDefinition>,
        mut clock: Local<EquipClock>,
        player: Query<(Entity, &crate::weapons::WeaponInventory), With<Player>>,
    ) {
        if let Ok((entity, inventory)) = player.single() {
            clock.update(&mut commands, &game, entity, inventory);
        } else {
            *clock = EquipClock::default();
        }
    }
    app.init_resource::<AudioState>().add_systems(
        PostUpdate,
        equip
            .after(crate::presentation::CameraPose)
            .before(AudioPlayback)
            .run_if(in_state(GameState::Playing)),
    );
    install_weapon_notes(app);
}
fn reset_gameplay_audio(mut state: ResMut<AudioState>, mut choke: ResMut<VocalChoke>) {
    *state = AudioState::default();
    state.behind_poll = 1.;
    *choke = VocalChoke::default();
}

fn bind_actor_joints(
    event: On<Add<crate::hit_regions::SkeletalReady>>,
    mut commands: Commands,
    actors: Query<(), With<crate::enemies::Zombie>>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    if !actors.contains(event.entity) {
        return;
    }
    let mut joints = [None; 3];
    for entity in children.iter_descendants(event.entity) {
        if let Ok(name) = names.get(entity)
            && let Some(index) = ["j_ball_le", "j_ball_ri", "j_mainroot"]
                .iter()
                .position(|joint| *joint == name.as_str())
        {
            joints[index] = Some(entity);
        }
    }
    commands.entity(event.entity).insert(AudioJoints(joints));
}

#[derive(Resource, Default)]
struct TriggerAudio {
    clock: f32,
    capture_poll: f32,
    capture_enter_poll: BTreeMap<Entity, f32>,
    capture: Option<(Entity, Entity)>,
    capture_sound: Option<Entity>,
    background: String,
    background_until: f32,
    background_poll: BTreeMap<Entity, f32>,
    score: ScoreLoop,
    maelstrom_until: f32,
    maelstrom_poll: f32,
    maelstrom_sound: Option<Entity>,
    doors: BTreeSet<String>,
    door_poll: BTreeMap<String, f32>,
    stinger: Option<(Entity, f32)>,
}

fn reset_trigger_audio(mut state: ResMut<TriggerAudio>, mut score: ResMut<score::MapScore>) {
    *state = TriggerAudio::default();
    *score = score::MapScore::default();
}

fn map_underscore(map: MapId, room: &str) -> &'static str {
    match map {
        MapId::Origins | MapId::DeadAir => "mus_underscore_default",
        MapId::TranZit => "mus_transit_underscore",
        MapId::DieRise => "mus_highrise_underscore",
        MapId::Buried if room.starts_with("buried_mansion_") => "mus_underscore_hauntedhouse",
        MapId::Buried => "mus_underscore_underground",
    }
}

const FIRE_SALE: &str = "mus_fire_sale";

fn playable(audio: &AudioDefinition, alias: &str) -> bool {
    audio.aliases.get(alias).is_some_and(|entry| {
        entry
            .native
            .iter()
            .any(|n| n.channel == Channel::Music && n.sound_index.is_some())
    })
}

fn score_alias<'a>(
    audio: &AudioDefinition,
    background: &'a str,
    fire_sale: bool,
    exclusive: bool,
) -> Option<&'a str> {
    if exclusive {
        return None;
    }
    if fire_sale && playable(audio, FIRE_SALE) {
        return Some(FIRE_SALE);
    }
    (background != "null" && playable(audio, background)).then_some(background)
}

#[derive(Default)]
struct ScoreLoop {
    alias: String,
    sample: f32,
    pending: Option<f32>,
    sound: Option<Entity>,
}

impl ScoreLoop {
    fn update(
        &mut self,
        commands: &mut Commands,
        now: f32,
        wanted: Option<&str>,
        exists: impl Fn(Entity) -> bool,
    ) {
        let alias = wanted.unwrap_or_default();
        let sale = alias == FIRE_SALE || self.alias == FIRE_SALE;
        // Keep the existing two-second location polling and handoff. An
        // exclusive song or pickup must also cancel a pending start.
        if alias != self.alias && (now >= self.sample || sale || alias.is_empty()) {
            if let Some(old) = self.sound.take() {
                if self.alias == FIRE_SALE {
                    commands.entity(old).try_despawn();
                } else {
                    fade_out(commands, old, 2.);
                }
            }
            alias.clone_into(&mut self.alias);
            self.pending = wanted.map(|_| if alias == FIRE_SALE { now } else { now + 2. });
            self.sample = now + 2.;
        } else if now >= self.sample {
            self.sample = now + 2.;
            if self.sound.is_some_and(|id| !exists(id)) {
                // A denied or stolen voice may be retried on the next poll,
                // without continuously re-requesting a missing decoder.
                self.sound = None;
                self.pending = Some(now);
            }
        }
        if self.pending.is_some_and(|at| now >= at) {
            self.pending = None;
            self.sound = Some(fade_in_loop(
                commands,
                &self.alias,
                SoundSource::World(Vec3::ZERO),
                if self.alias == FIRE_SALE { 0. } else { 2. },
            ));
        }
    }
}

#[cfg(test)]
mod score_tests {
    use super::*;

    fn step(
        world: &mut World,
        score: &mut ScoreLoop,
        now: f32,
        alias: Option<&str>,
    ) -> Option<Entity> {
        let alive = score
            .sound
            .is_some_and(|entity| world.get_entity(entity).is_ok());
        score.update(&mut world.commands(), now, alias, |_| alive);
        world.flush();
        score.sound
    }

    #[test]
    fn map_scores_follow_mansion_rooms_and_skip_missing_bindings() {
        assert_eq!(map_underscore(MapId::Origins, ""), "mus_underscore_default");
        assert_eq!(map_underscore(MapId::TranZit, ""), "mus_transit_underscore");
        assert_eq!(
            map_underscore(MapId::DieRise, ""),
            "mus_highrise_underscore"
        );
        assert_eq!(
            map_underscore(MapId::Buried, "buried_mansion_main"),
            "mus_underscore_hauntedhouse"
        );
        let base = map_underscore(MapId::Buried, "buried_streets");
        assert_eq!(base, "mus_underscore_underground");
        let mut audio = AudioDefinition::default();
        assert_eq!(score_alias(&audio, base, true, false), None);
        let catalog = &crate::test_support::AUDIO.audio.aliases;
        audio
            .aliases
            .insert(base.into(), catalog["mus_underscore_default"].clone());
        assert_eq!(score_alias(&audio, base, true, false), Some(base));
        audio
            .aliases
            .insert(FIRE_SALE.into(), catalog["mus_underscore_null"].clone());
        assert_eq!(score_alias(&audio, base, true, false), Some(base));
        audio
            .aliases
            .insert(FIRE_SALE.into(), catalog[FIRE_SALE].clone());
        assert_eq!(score_alias(&audio, base, true, false), Some(FIRE_SALE));
        assert_eq!(score_alias(&audio, base, false, false), Some(base));
        assert_eq!(score_alias(&audio, base, true, true), None);
        assert_eq!(score_alias(&audio, "null", false, false), None);
    }

    #[test]
    fn exclusive_cue_cancels_pending_music_and_stolen_loop_retries_on_poll() {
        let mut world = World::new();
        let mut score = ScoreLoop::default();
        let base = Some("mus_highrise_underscore");
        assert!(step(&mut world, &mut score, 0., base).is_none());
        assert!(step(&mut world, &mut score, 1., None).is_none());
        assert!(step(&mut world, &mut score, 3., None).is_none());
        assert!(step(&mut world, &mut score, 5., base).is_none());
        let voice = step(&mut world, &mut score, 7., base).unwrap();
        assert!(world.get::<SoundRequest>(voice).unwrap().looping);
        assert_eq!(step(&mut world, &mut score, 8., base), Some(voice));
        world.despawn(voice);
        let replacement = step(&mut world, &mut score, 9., base).unwrap();
        assert_ne!(voice, replacement);
        step(&mut world, &mut score, 9.1, None);
        assert!(world.get_entity(replacement).is_err());
    }

    #[test]
    fn sale_interrupts_background_and_stops_on_expiry_before_return() {
        let mut world = World::new();
        let mut score = ScoreLoop::default();
        let base = Some("mus_transit_underscore");
        step(&mut world, &mut score, 0., base);
        let sale = step(&mut world, &mut score, 0.5, Some(FIRE_SALE)).unwrap();
        assert_eq!(world.get::<SoundRequest>(sale).unwrap().alias, FIRE_SALE);
        assert!(world.get::<SoundFade>(sale).is_none());
        assert_eq!(
            step(&mut world, &mut score, 20., Some(FIRE_SALE)),
            Some(sale)
        );
        assert!(step(&mut world, &mut score, 29., base).is_none());
        assert!(world.get_entity(sale).is_err());
        let resumed = step(&mut world, &mut score, 31., base).unwrap();
        assert_eq!(
            world.get::<SoundRequest>(resumed).unwrap().alias,
            base.unwrap()
        );
    }
}

fn trigger_sound(
    event: On<crate::environment::triggers::TriggerActivated>,
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut state: ResMut<TriggerAudio>,
    mut music: ResMut<MusicOverride>,
    players: Query<(), With<Player>>,
    triggers: Query<&crate::environment::triggers::MapTrigger>,
) {
    let Ok(trigger) = triggers.get(event.trigger) else {
        return;
    };
    let Some(source) = game.environment.trigger(&trigger.0) else {
        return;
    };
    if source
        .source
        .get("targetname")
        .is_some_and(|name| name == "sndMaelstrom")
        && players.contains(event.activator)
        && state.clock >= state.maelstrom_poll
    {
        state.maelstrom_poll = state.clock + 0.1;
        state.maelstrom_until = state.clock + 2.;
        if state.maelstrom_sound.is_none() {
            let entity = fade_in_loop(
                &mut commands,
                "amb_maelstrom",
                SoundSource::World(Vec3::ZERO),
                3.,
            );
            state.maelstrom_sound = Some(entity);
        }
    }
    if source
        .source
        .get("script_noteworthy")
        .is_none_or(|name| name != "sndMusicDoor")
        || state.doors.contains(&source.id)
        || state
            .door_poll
            .get(&source.id)
            .is_some_and(|next| state.clock < *next)
    {
        return;
    }
    if music.0.is_some() {
        let next = state.clock + 0.1;
        state.door_poll.insert(source.id.clone(), next);
        return;
    }
    let Some(alias) = source.source.get("script_sound") else {
        return;
    };
    let Some(length) = source
        .source
        .get("script_int")
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|length| length.is_finite() && *length >= 0.)
    else {
        return;
    };
    state.doors.insert(source.id.clone());
    if let Some(target) = source.source.get("target") {
        for paired in game
            .environment
            .triggers
            .iter()
            .filter(|paired| paired.source.get("targetname") == Some(target))
        {
            state.doors.insert(paired.id.clone());
        }
    }
    let sound = emit(&mut commands, alias.clone(), SoundSource::World(Vec3::ZERO));
    music.0 = Some(sound);
    state.stinger = Some((sound, state.clock + length));
}

fn trigger_audio(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<TriggerAudio>,
    mut music: ResMut<MusicOverride>,
    game: Res<GameDefinition>,
    map_score: Res<score::MapScore>,
    generators: Res<crate::generators::Generators>,
    weather: Res<crate::environment::weather::Weather>,
    exists: Query<()>,
    quest: Res<crate::quests::MainQuest>,
    contacts: Res<ListenerContacts>,
    players: Query<Entity, With<Player>>,
    triggers: Query<(
        &SoundSensor,
        &Transform,
        &crate::environment::triggers::TriggerState,
    )>,
) {
    state.clock += time.delta_secs();
    let now = state.clock;
    if let Some((entity, until)) = state.stinger
        && (now >= until || !exists.contains(entity))
    {
        if music.0 == Some(entity) {
            music.0 = None;
        }
        if now >= until + 0.05 || !exists.contains(entity) {
            commands.entity(entity).try_despawn();
            state.stinger = None;
        }
    }
    if now >= state.maelstrom_until
        && let Some(entity) = state.maelstrom_sound.take()
    {
        fade_out(&mut commands, entity, 3.);
    }
    let Ok(player) = players.single() else {
        return;
    };
    let touching = &contacts.0;
    if now >= state.capture_poll {
        state.capture_poll = now + 0.1;
        if state
            .capture
            .is_some_and(|(trigger, owner)| owner != player || !touching.contains(&trigger))
        {
            if let Some((trigger, _)) = state.capture.take()
                && let Ok((_, location, _)) = triggers.get(trigger)
            {
                emit(
                    &mut commands,
                    "zmb_zone_plate_up",
                    SoundSource::World(location.translation),
                );
            }
            if let Some(entity) = state.capture_sound.take() {
                fade_out(&mut commands, entity, 1.);
            }
        }
    }
    for entity in touching {
        let Ok((sensor, transform, trigger)) = triggers.get(*entity) else {
            continue;
        };
        if !trigger.enabled {
            continue;
        }
        match sensor {
            SoundSensor::Room(_) => continue,
            SoundSensor::Capture => {
                let location = transform.translation;
                if state
                    .capture_enter_poll
                    .get(entity)
                    .is_some_and(|next| now < *next)
                {
                    continue;
                }
                state.capture_enter_poll.insert(*entity, now + 0.05);
                if state.capture.is_none() {
                    emit(
                        &mut commands,
                        "zmb_zone_plate_down",
                        SoundSource::World(location),
                    );
                    let sound = fade_in_loop(
                        &mut commands,
                        "zmb_zone_plate_loop",
                        SoundSource::World(location),
                        2.,
                    );
                    state.capture = Some((*entity, player));
                    state.capture_poll = now + 0.1;
                    state.capture_sound = Some(sound);
                }
            }
            SoundSensor::Background(alias) => {
                if state
                    .background_poll
                    .get(entity)
                    .is_some_and(|next| now < *next)
                {
                    continue;
                }
                state.background_poll.insert(*entity, now + 0.5);
                let music = if alias == "mus_underscore_chamber" && quest.enabled {
                    match quest.stage {
                        crate::quests::QuestStage::UpgradeFists => "mus_underscore_chamber_fight_1",
                        crate::quests::QuestStage::Finale => "mus_underscore_chamber_fight_2",
                        crate::quests::QuestStage::Complete => "null",
                        _ => alias.as_str(),
                    }
                } else {
                    alias.as_str()
                };
                music.clone_into(&mut state.background);
                state.background_until = now + 4.;
            }
        }
    }
    let state = &mut *state;
    let background = if now >= state.background_until {
        map_underscore(game.map, &weather.ambient_room)
    } else {
        &state.background
    };
    let wanted = score_alias(
        &game.audio,
        background,
        map_score.sale_active(),
        music.0.is_some() || generators.raid_active,
    );
    state
        .score
        .update(&mut commands, now, wanted, |id| exists.contains(id));
}
fn actions(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut state: ResMut<AudioState>,
    rigs: Query<(Entity, &crate::presentation::Rig, &AnimationPlayer)>,
) {
    state.actions.retain(|entity, _| {
        rigs.get(*entity)
            .is_ok_and(|(_, rig, player)| rig.action_sample(player).is_some())
    });
    for (entity, rig, player) in &rigs {
        let Some((owner, left, clip, sequence, sampled, looping)) = rig.action_sample(player)
        else {
            continue;
        };
        if crate::maps::dead_air::foley::owns_notes(&game, &rig.weapon, clip) {
            continue;
        }
        let animation_index = || {
            game.content
                .animations
                .iter()
                .position(|animation| animation.id == *clip)
                .unwrap_or_else(|| {
                    panic!(
                        "selected weapon animation {} is missing from the catalog",
                        clip.0
                    )
                })
        };
        let cursor = state.actions.entry(entity).or_insert_with(|| WeaponNotes {
            animation: animation_index(),
            sequence,
            sampled: -0.001,
        });
        if game.content.animations[cursor.animation].id != *clip {
            cursor.animation = animation_index();
            cursor.sampled = -0.001;
        }
        if cursor.sequence != sequence || sampled < cursor.sampled {
            cursor.sampled = -0.001;
        }
        let animation = &game.content.animations[cursor.animation];
        if let Some(notes) = game.audio.timelines.get(&clip.0) {
            // Matching reload notes can arrive in the same frame. Keep the
            // left arm as a separate emitter for the per-source voice limit.
            let source = SoundSource::attached(if left { entity } else { owner });
            for note in notes {
                let count = note_crossings(
                    note.seconds,
                    cursor.sampled,
                    sampled,
                    animation.seconds,
                    looping,
                );
                for _ in 0..count {
                    emit(&mut commands, note.alias.clone(), source);
                }
            }
        }
        cursor.sampled = sampled;
        cursor.sequence = sequence;
    }
}
fn actors(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut state: ResMut<AudioState>,
    mut session: ResMut<Session>,
    mut playback: MessageReader<PlaybackEvent>,
    mut choke: ResMut<VocalChoke>,
    mixer: Res<Mixer>,
    mut footstep_frame: Local<(u64, usize)>,
    zombies: Query<(
        Entity,
        &crate::enemies::Zombie,
        &Transform,
        &Vitality,
        Option<&crate::generators::GeneratorDefender>,
        Option<&crate::rounds::PopulationKind>,
        Option<&AudioJoints>,
        Option<&crate::panzer::Panzer>,
    )>,
    joints: Query<&GlobalTransform>,
    spatial: SpatialQuery,
    surfaces: Query<(
        &crate::movement::physics::SurfaceFlags,
        Option<&SurfaceSound>,
    )>,
) {
    let finished = playback
        .read()
        .filter(|event| event.status != PlaybackStatus::Accepted)
        .map(|event| event.entity)
        .collect::<BTreeSet<_>>();
    let alive = zombies
        .iter()
        .filter(|(_, _, _, health, defender, population, _, panzer)| {
            health.state() == LifeState::ActorAlive
                && panzer.is_none()
                && defender.is_none()
                && population
                    .is_none_or(|kind| *kind != crate::rounds::PopulationKind::GeneratorDefender)
        })
        .count();
    choke.remaining -= time.delta_secs();
    if choke.remaining <= 0. {
        choke.remaining = 0.1;
        choke.calls = 0;
    }
    state.actors.retain(|e, _| zombies.contains(*e));
    if footstep_frame.0 != mixer.native_frame {
        *footstep_frame = (mixer.native_frame, 0);
    }
    for (owner, zombie, pose, health, defender, population, bound_joints, panzer) in &zombies {
        let capture_actor = defender.is_some()
            || population
                .is_some_and(|kind| *kind == crate::rounds::PopulationKind::GeneratorDefender);
        let clock = state.actors.entry(owner).or_default();
        let speed_squared = clock.position.map_or(0., |position| {
            position.xz().distance_squared(pose.translation.xz()) / time.delta_secs().powi(2)
        });
        clock.position = Some(pose.translation);
        if clock
            .talking
            .is_some_and(|entity| finished.contains(&entity))
        {
            clock.talking = None;
        }
        let animation = if let Some(panzer) = panzer {
            game.content.animations.iter().find(|clip| {
                clip.skeleton.0 == "actor.c_zom_mech_body"
                    && clip.id.0.rsplit('.').next() == Some(panzer.animation().0)
            })
        } else {
            game.content
                .enemy(&zombie.definition)
                .and_then(|enemy| zombie.animation_clip(enemy, &game))
        };
        if let Some(animation) = animation {
            let elapsed = panzer.map_or(zombie.elapsed, |p| p.animation_elapsed);
            let looping = panzer.map_or(animation.looping, |p| p.animation().1);
            let clock = &mut clock.animation;
            if clock.key != animation.id.0
                || clock.sequence != zombie.animation_sequence()
                || elapsed < clock.sampled
            {
                clock.key = animation.id.0.clone();
                clock.sequence = zombie.animation_sequence();
                clock.sampled = -0.001;
            }
            if panzer.is_none()
                && let Some(notes) = game.audio.timelines.get(&animation.id.0)
            {
                for note in notes {
                    let count = note_crossings(
                        note.seconds,
                        clock.sampled,
                        elapsed,
                        animation.seconds,
                        looping,
                    );
                    for _ in 0..count {
                        emit(
                            &mut commands,
                            note.alias.clone(),
                            SoundSource::attached(owner),
                        );
                    }
                }
            }
            for note in animation.notifications.iter().filter(|note| {
                note.event.starts_with("footstep_left_")
                    || note.event.starts_with("footstep_right_")
            }) {
                let count = note_crossings(
                    note.seconds,
                    clock.sampled,
                    elapsed,
                    animation.seconds,
                    looping,
                );
                if count == 0 || footstep_frame.1 >= 16 {
                    continue;
                }
                let joint_position = |index| {
                    bound_joints
                        .and_then(|bound| bound.0[index])
                        .and_then(|entity| joints.get(entity).ok())
                        .map(GlobalTransform::translation)
                };
                let foot = joint_position(usize::from(note.event.starts_with("footstep_right_")))
                    .unwrap_or(pose.translation);
                let mainroot = joint_position(2);
                let (mut surface, mut material) = spatial
                    .cast_ray_predicate(
                        foot + Vec3::Y * 15. * 0.0254,
                        Dir3::NEG_Y,
                        30. * 0.0254,
                        true,
                        &crate::environment::actor_solids([owner]),
                        &|entity| surfaces.contains(entity),
                    )
                    .and_then(|hit| surfaces.get(hit.entity).ok())
                    .map_or((0, "default"), |(flags, sound)| {
                        (
                            (flags.0 >> 20 & 63) as usize,
                            sound.map_or("default", |sound| sound.0.as_str()),
                        )
                    });
                if game.audio.water.touches(foot) {
                    surface = 20;
                    material = "water";
                }
                let movement =
                    footstep_movement(speed_squared, mainroot.map(|root| root.y - foot.y));
                let count = count.min(16 - footstep_frame.1);
                footstep_frame.1 += count;
                for _ in 0..count {
                    let alias = if game.audio.footsteps.is_empty() {
                        let (family, gait) = if panzer.is_some() {
                            ("mechz_", movement.min(2))
                        } else if capture_actor {
                            ("crusader_", movement.min(2))
                        } else {
                            ("", movement)
                        };
                        game.audio.surface_alias(
                            format_args!("fly_step_{family}{}", GAITS[gait]),
                            material,
                        )
                    } else if let Some(alias) = game
                        .audio
                        .footsteps
                        .get(surface)
                        .and_then(|aliases| aliases[movement].as_ref())
                    {
                        alias.clone()
                    } else {
                        continue;
                    };
                    emit(&mut commands, alias, SoundSource::World(foot));
                }
            }
            clock.sampled = elapsed;
        }
        if panzer.is_some() {
            continue;
        }
        if health.state() != LifeState::ActorAlive {
            continue;
        }
        if clock.action != Some(zombie.action) || zombie.elapsed < clock.elapsed {
            let alias = match zombie.action {
                EnemyAnimation::Attack => Some(if capture_actor {
                    "zmb_vocals_capzomb_attack"
                } else {
                    "zmb_vocals_zombie_attack"
                }),
                EnemyAnimation::Tear => Some(match zombie.barrier_vocal() {
                    Some("attack") if capture_actor => "zmb_vocals_capzomb_attack",
                    Some("attack") => "zmb_vocals_zombie_attack",
                    Some("taunt") => "zmb_vocals_zombie_taunt",
                    _ => "zmb_vocals_zombie_teardown",
                }),
                _ => None,
            };
            if let Some(alias) = alias
                && choke.allow()
            {
                if let Some(voice) = clock.talking.take() {
                    fade_out(&mut commands, voice, 0.035);
                }
                clock.talking = Some(emit(&mut commands, alias, SoundSource::attached(owner)));
            }
        }
        clock.action = Some(zombie.action);
        clock.elapsed = zombie.elapsed;
        clock.vocal -= time.delta_secs();
        if clock.vocal <= 0. {
            let alias = match (
                capture_actor,
                matches!(
                    zombie.gait,
                    crate::rounds::Gait::Run | crate::rounds::Gait::Sprint
                ),
            ) {
                (true, true) => "zmb_vocals_capzomb_sprint",
                (true, false) => "zmb_vocals_capzomb_ambience",
                (false, true) => "zmb_vocals_zombie_sprint",
                (false, false) => "zmb_vocals_zombie_ambience",
            };
            let alias = if zombie.crawler() && !capture_actor {
                "zmb_vocals_zombie_crawler"
            } else {
                alias
            };
            if clock.talking.is_none()
                && !matches!(zombie.action, EnemyAnimation::Attack | EnemyAnimation::Tear)
                && choke.allow()
            {
                let alias = if alive <= 1 {
                    format!("{alias}_loud")
                } else {
                    alias.into()
                };
                let voice = emit(&mut commands, alias, SoundSource::attached(owner));
                if alive <= 1 {
                    // The last zombie still calls louder without masking a nearby shot.
                    commands.entity(voice).insert(SoundControl {
                        volume: 0.5,
                        ..default()
                    });
                }
                clock.talking = Some(voice);
            }
            clock.vocal = 1. + session.fraction() * 3.;
        }
    }
}
fn behind_warning(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut state: ResMut<AudioState>,
    mut choke: ResMut<VocalChoke>,
    players: Query<(&Player, &Transform, &Vitality)>,
    zombies: Query<
        (
            Entity,
            &crate::enemies::Zombie,
            &Transform,
            &Vitality,
            Option<&crate::rounds::PopulationKind>,
        ),
        (
            Without<crate::panzer::Panzer>,
            Without<crate::quest_recovery::Pilot>,
        ),
    >,
) {
    state.behind_poll -= time.delta_secs();
    if state.behind_poll > 0. {
        return;
    }
    state.behind_poll = 1.;
    let Ok((player, body, health)) = players.single() else {
        return;
    };
    if !matches!(health.state(), LifeState::Standing | LifeState::Downed) {
        return;
    }
    let feet = body.translation - Vec3::Y * player.height * 0.5;
    for (entity, zombie, pose, health, population) in &zombies {
        if health.state() != LifeState::ActorAlive {
            continue;
        }
        let origin = game
            .content
            .enemy(&zombie.definition)
            .map_or(pose.translation, |enemy| {
                pose.translation - crate::enemies::body_center(enemy, zombie.crawler())
            });
        if behind_range(feet, player.yaw, origin, zombie.gait) && choke.allow() {
            emit(
                &mut commands,
                if population
                    .is_some_and(|kind| *kind == crate::rounds::PopulationKind::GeneratorDefender)
                {
                    "zmb_vocals_capzomb_behind"
                } else {
                    "zmb_vocals_zombie_behind"
                },
                SoundSource::attached(entity),
            );
            state.behind_poll = 6.;
            break;
        }
    }
}

fn behind_range(player: Vec3, yaw: f32, zombie: Vec3, gait: crate::rounds::Gait) -> bool {
    let distance = match gait {
        crate::rounds::Gait::Walk => 200.,
        crate::rounds::Gait::Run => 250.,
        crate::rounds::Gait::Sprint => 275.,
    } * crate::assets::SOURCE_UNIT_METERS;
    let delta = zombie - player;
    let forward = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    delta.length_squared() < distance * distance
        && delta.y.abs() < 50. * crate::assets::SOURCE_UNIT_METERS
        && forward.dot(delta.with_y(0.).normalize_or_zero()) < 95_f32.to_radians().cos()
}

fn note_crossings(
    seconds: f32,
    previous: f32,
    current: f32,
    duration: f32,
    looping: bool,
) -> usize {
    if looping {
        let first = ((previous - seconds) / duration).floor() as i64 + 1;
        let last = ((current - seconds) / duration).floor() as i64;
        (last - first.max(0) + 1).max(0) as usize
    } else {
        usize::from(seconds > previous && seconds <= current)
    }
}
const GAITS: [&str; 6] = [
    "sprint",
    "run",
    "walk",
    "crouch_run",
    "crouch_walk",
    "prone_npc",
];

fn gait(speed_squared: f32, sprint: bool, crouch: bool) -> usize {
    let running = speed_squared >= (100. * SOURCE_UNIT_METERS).powi(2);
    match (sprint, crouch, running) {
        (true, _, _) => 0,
        (_, false, true) => 1,
        (_, false, false) => 2,
        (_, true, true) => 3,
        (_, true, false) => 4,
    }
}

pub(crate) fn step_gait(body: &Player, sprinting: bool) -> &'static str {
    GAITS[gait(
        body.velocity.xz().length_squared(),
        sprinting,
        body.crouched,
    )]
}

fn footstep_movement(speed_squared: f32, root_height: Option<f32>) -> usize {
    if root_height.is_some_and(|height| height < 6. * SOURCE_UNIT_METERS) {
        return 5;
    }
    let crouch = root_height.is_some_and(|height| height < 22. * SOURCE_UNIT_METERS);
    let sprint = !crouch && speed_squared >= (170. * SOURCE_UNIT_METERS).powi(2);
    gait(speed_squared, sprint, crouch)
}
#[derive(Component)]
enum GrenadeCue {
    Semtex {
        delay: f32,
        interval: f32,
        light: Option<Entity>,
    },
    Monkey {
        song: Option<Entity>,
        voice: f32,
    },
    Dud,
}

fn world(
    mut commands: Commands,
    game: Res<GameDefinition>,
    session: Res<Session>,
    mut state: ResMut<AudioState>,
    players: Query<
        (
            Entity,
            &Transform,
            &Vitality,
            &crate::perks::PerkInventory,
            &crate::weapons::WeaponInventory,
        ),
        With<Player>,
    >,
    mut bombs: Query<(Entity, &crate::equipment::Grenade, Option<&mut GrenadeCue>)>,
    effects: Res<crate::native_fx::Catalog>,
    children: Query<&Children>,
    names: Query<&Name>,
    portals: Res<crate::portals::Portals>,
    targets: Query<(Entity, &crate::portals::Target)>,
    exists: Query<Entity>,
    (time, generators, music, score): (
        Res<Time<Fixed>>,
        Res<crate::generators::Generators>,
        Res<MusicOverride>,
        Res<score::MapScore>,
    ),
    session_id: Res<crate::session::SessionId>,
    mut started: MessageReader<crate::rounds::RoundStarted>,
) {
    let Ok((player, pose, health, perks, inventory)) = players.single() else {
        return;
    };
    let new_player = state.player != Some(player);
    if new_player {
        for entity in state.loops.values() {
            if exists.contains(*entity) {
                commands.entity(*entity).try_despawn();
            }
        }
        *state = AudioState {
            player: Some(player),
            ammo_wait: 0.5,
            ..default()
        };
    }
    state.equip.update(&mut commands, &game, player, inventory);
    let position = pose.translation;
    state.ammo_wait -= time.delta_secs();
    if state.ammo_wait <= 0. {
        state.ammo_wait = 0.5;
        if let Some(owned) = inventory.active()
            && let Some(weapon) = game.content.weapon(&owned.definition)
            && weapon.magazine > 0
            && !owned.definition.0.contains("knife_ballistic_")
            && owned.definition.0 != "weapon.staff_revive_zm"
        {
            let ammo =
                owned.magazine + owned.left_magazine.unwrap_or(0) + inventory.reserve(weapon);
            if ammo > 5 || health.state() == LifeState::Downed {
                state.ammo_low = false;
                state.ammo_out = false;
            } else {
                if ammo > 0 && !state.ammo_low {
                    voice(&mut commands, "ammo_low", player);
                    state.ammo_low = true;
                } else if ammo == 0 && !state.ammo_out {
                    voice(&mut commands, "ammo_out", player);
                    state.ammo_out = true;
                }
                state.ammo_wait = 20.5;
            }
        }
    }
    let mut wanted = BTreeMap::<String, (String, SoundSource)>::new();
    let level = inventory.charge_level;
    if let Some((previous, cue)) = state.staff_charge
        && previous != level
    {
        commands.entity(cue).try_despawn();
        state.staff_charge = None;
    }
    if level > 0
        && let Some((element, _)) = inventory
            .active()
            .and_then(|weapon| weapon.definition.0.strip_prefix("weapon.staff_"))
            .and_then(|name| name.split_once('_'))
    {
        let source = SoundSource::attached(player);
        state.staff_charge.get_or_insert_with(|| {
            let cue = emit(
                &mut commands,
                format!("wpn_{element}staff_charge_{level}"),
                source,
            );
            (level, cue)
        });
        if level == 3 {
            let alias = format!("wpn_{element}staff_charge_loop");
            wanted.insert(alias.clone(), (alias, source));
        }
    }
    let downed = health.state() == LifeState::Downed;
    if downed
        || health
            .current()
            .is_some_and(|hp| hp > 0 && (hp as f32) < health.maximum() as f32 * 0.35)
    {
        wanted.insert(
            "player.heartbeat".into(),
            ("wpn_sniper_heartbeat".into(), SoundSource::attached(player)),
        );
    }
    if downed && !state.downed {
        state.downed_origin = position;
        state.heartbeat = 0.;
        state.heartbeat_interval = 0.5;
        state.heartbeat_volume = 0.5;
        state.revive_gasp = None;
    }
    if downed {
        wanted.insert(
            "player.laststand".into(),
            (
                "evt_laststand_loop".into(),
                SoundSource::World(state.downed_origin),
            ),
        );
        state.heartbeat -= time.delta_secs();
        if state.heartbeat <= 0. {
            state.heartbeat += state.heartbeat_interval;
            state.heartbeat_interval = (state.heartbeat_interval * 1.05).min(2.);
            state.heartbeat_volume = (state.heartbeat_volume * 1.05).min(1.);
        }
    }
    let last_stand_ended = state.downed && !downed;
    if last_stand_ended {
        if let Some(looping) = state.loops.remove("player.laststand") {
            fade_out(&mut commands, looping, 0.7);
        }
        emit(
            &mut commands,
            "evt_laststand_in",
            SoundSource::World(Vec3::ZERO),
        );
        state.revive_gasp = Some(0.7);
    }
    state.downed = downed;
    if !last_stand_ended && let Some(remaining) = state.revive_gasp.as_mut() {
        *remaining -= time.delta_secs();
        if *remaining <= 0. {
            emit(
                &mut commands,
                "chr_revive_gasp",
                SoundSource::attached(player),
            );
            state.revive_gasp = None;
        }
    }
    if generators.raid_active != state.raid {
        emit(
            &mut commands,
            if generators.raid_active {
                "mus_zombie_dog_start"
            } else {
                "mus_zombie_dog_end"
            },
            SoundSource::World(position),
        );
        state.raid = generators.raid_active;
        state.raid_clock = 0.;
        if !state.raid
            && let Some(looping) = state.loops.remove("raid.music")
        {
            fade_out(&mut commands, looping, 2.);
        }
    }
    if state.raid {
        state.raid_clock += time.delta_secs();
    }
    if state.raid && state.raid_clock >= 5. && music.0.is_none() {
        wanted.insert(
            "raid.music".into(),
            (
                "mus_recapture_round_loop".into(),
                SoundSource::World(position),
            ),
        );
    }
    let mut round_started = state.round == 0;
    for event in started.read() {
        round_started |= event.session == *session_id
            && event.round == session.round
            && event.round > 1
            && state.round != event.round;
    }
    if round_started {
        if !state.raid && !score.ghost_round() {
            let cue = (session.round == 1)
                .then(|| game.audio.bindings.get("round.opening"))
                .flatten()
                .map_or("mus_zombie_round_start", String::as_str);
            emit(&mut commands, cue, SoundSource::World(position));
        }
        state.round = session.round;
    }
    if session.intermission.is_some() && !state.intermission && !state.raid && !score.ghost_round()
    {
        emit(
            &mut commands,
            "mus_zombie_round_over",
            SoundSource::World(position),
        );
    }
    state.intermission = session.intermission.is_some();
    for perk in perks
        .effects(&game)
        .filter(|p| !state.perks.contains(&p.id))
    {
        if let Some(native) = crate::perks::music(&perk.id) {
            emit(&mut commands, "evt_belch", SoundSource::attached(player));
            emit(
                &mut commands,
                format!("mus_perks_{native}_sting"),
                SoundSource::World(position),
            );
            let event = match native {
                "jugganog" => Some("perk_jugga"),
                "mulekick" => Some("perk_mule"),
                "revive" => Some("perk_revive"),
                "speed" => Some("perk_speed"),
                "stamin" => Some("perk_stamine"),
                _ => None,
            };
            if let Some(event) = event {
                voice(&mut commands, event, player);
            }
        }
    }
    if state.perks != perks.owned {
        state.perks.clone_from(&perks.owned);
    }
    if let Some(index) = portals.gramophone
        && let Some((entity, _)) = targets.iter().find(
            |(_, target)| matches!(target, crate::portals::Target::Gramophone(i) if *i == index),
        )
    {
        let alias = [
            "zmb_gramophone_main",
            "mus_gramophone_fire",
            "mus_gramophone_air",
            "mus_gramophone_electric",
            "mus_gramophone_ice",
        ][index];
        wanted.insert(alias.into(), (alias.into(), SoundSource::attached(entity)));
    }
    let refresh_ambient =
        new_player || game.is_changed() || state.loops.values().any(|&e| !exists.contains(e));
    if refresh_ambient {
        for (i, emitter) in game.audio.emitters.iter().enumerate() {
            let p = Vec3::from_array(emitter.position);
            wanted.insert(
                format!("ambient.{i}"),
                (emitter.alias.clone(), SoundSource::World(p)),
            );
        }
    }
    for (entity, bomb, mut cue) in &mut bombs {
        let source = SoundSource::attached(entity);
        match bomb.definition.0.as_str() {
            "weapon.sticky_grenade_zm" => {
                let pulse = |commands: &mut Commands| {
                    emit(commands, "wpn_semtex_alert", source);
                    const LIGHT: &str = "weapon/crossbow/fx_trail_crossbow_blink_grn_os";
                    if !effects.contains(LIGHT) {
                        return None;
                    }
                    let tag = children
                        .iter_descendants(entity)
                        .find(|&e| names.get(e).is_ok_and(|name| name.as_str() == "tag_fx"))?;
                    let offset =
                        Transform::from_matrix(crate::rendering::world::source_frame().inverse());
                    Some(crate::native_fx::attach(commands, LIGHT, tag, offset))
                };
                if let Some(GrenadeCue::Semtex {
                    delay,
                    interval,
                    light,
                }) = cue.as_deref_mut()
                {
                    *delay -= time.delta_secs();
                    if *delay > 0. && bomb.is_live() {
                        continue;
                    }
                    if let Some(previous) = light.take() {
                        crate::native_fx::stop(&mut commands, previous);
                    }
                    if bomb.is_live() {
                        *interval = (*interval / 1.2).max(0.08);
                        *delay += *interval;
                        *light = pulse(&mut commands);
                    }
                } else if bomb.is_live() {
                    let light = pulse(&mut commands);
                    commands.entity(entity).insert(GrenadeCue::Semtex {
                        delay: 0.3,
                        interval: 0.3,
                        light,
                    });
                }
            }
            "weapon.cymbal_monkey_zm" => {
                if !bomb.is_live() && bomb.remaining > 0. {
                    if matches!(cue.as_deref(), Some(GrenadeCue::Dud)) {
                        continue;
                    }
                    if let Some(GrenadeCue::Monkey {
                        song: Some(song), ..
                    }) = cue.as_deref()
                    {
                        commands.entity(*song).try_despawn();
                    }
                    emit(&mut commands, "zmb_vox_monkey_scream", source);
                    commands.entity(entity).insert(GrenadeCue::Dud);
                } else if bomb.lure_active {
                    if let Some(GrenadeCue::Monkey { voice, .. }) = cue.as_deref_mut() {
                        if *voice > 0. {
                            *voice -= time.delta_secs();
                            if *voice <= 0. {
                                emit(&mut commands, "zmb_vox_monkey_explode", source);
                            }
                        }
                    } else {
                        let song = music
                            .0
                            .is_none()
                            .then(|| emit(&mut commands, "zmb_monkey_song", source));
                        commands
                            .entity(entity)
                            .insert(GrenadeCue::Monkey { song, voice: 6.5 });
                    }
                }
            }
            _ => {}
        }
    }
    wanted.retain(|_, (alias, _)| game.audio.aliases.contains_key(alias));
    state.loops.retain(|key, e| {
        if !refresh_ambient && key.starts_with("ambient.") {
            return true;
        }
        let keep = wanted.contains_key(key) && exists.contains(*e);
        if !keep && exists.contains(*e) {
            if key == "raid.music" {
                fade_out(&mut commands, *e, 2.);
            } else {
                commands.entity(*e).try_despawn();
            }
        }
        keep
    });
    for (key, (alias, source)) in wanted {
        state.loops.entry(key).or_insert_with_key(|key| {
            let fade = if key == "raid.music" { 5. } else { 0. };
            let entity = fade_in_loop(&mut commands, alias, source, fade);
            let volume = match key.as_str() {
                "player.laststand" => 0.3,
                key if key.starts_with("mus_gramophone_") => 4.,
                _ => return entity,
            };
            commands.entity(entity).insert(SoundControl {
                volume,
                ..default()
            });
            entity
        });
    }
    if let Some(&heartbeat) = state.loops.get("player.heartbeat") {
        let control = if downed {
            SoundControl {
                volume: state.heartbeat_volume,
                pitch: 0.77 / state.heartbeat_interval,
            }
        } else {
            SoundControl::default()
        };
        commands.entity(heartbeat).insert(control);
    }
}
fn movement(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut state: ResMut<AudioState>,
    mut steps: MessageReader<crate::environment::Footstep>,
    mut landings: MessageReader<crate::movement::Landing>,
    players: Query<(
        Entity,
        &Transform,
        &Player,
        &Vitality,
        &crate::movement::SprintState,
        &crate::environment::TerrainMotion,
    )>,
    query: SpatialQuery,
    surfaces: Query<&SurfaceSound>,
) {
    let Ok((player, pose, body, health, sprint, terrain)) = players.single() else {
        return;
    };
    let source = SoundSource::Entity {
        entity: player,
        offset: Vec3::NEG_Y * body.height * 0.5,
    };
    let surface_at = |feet| {
        if terrain.muddy {
            "mud"
        } else if game.audio.water.touches(feet) {
            "water"
        } else {
            ground_surface(&query, &surfaces, feet + Vec3::Y * 0.25)
        }
    };
    for step in steps.read().filter(|step| step.owner == player) {
        let movement = step_gait(body, sprint.sprinting);
        let alias = game.audio.surface_alias(
            format_args!("fly_step_{movement}_plr"),
            surface_at(step.position),
        );
        emit(&mut commands, alias, source);
    }
    for landing in landings.read().filter(|landing| landing.owner == player) {
        if !landing.diving && landing.impact_height < 12. * SOURCE_UNIT_METERS {
            continue;
        }
        let prefix = if landing.diving {
            "fly_dtp_land_plr"
        } else {
            "fly_land_plr"
        };
        let alias = game
            .audio
            .surface_alias(prefix, surface_at(landing.position));
        emit(&mut commands, alias, source);
    }
    let position = pose.translation;
    let distance = state
        .position
        .replace(position)
        .map_or(0., |p| p.xz().distance(position.xz()));
    if (body.prone || health.state() == LifeState::Downed) && body.grounded && distance < 0.5 {
        state.crawl_distance += distance;
        if state.crawl_distance >= 0.6 {
            state.crawl_distance %= 0.6;
            let surface = surface_at(position - Vec3::Y * body.height * 0.5);
            let alias = match surface {
                "water" => "fly_prone_water".to_owned(),
                "mud" => "fly_prone_mud_plr".to_owned(),
                _ => game.audio.surface_alias("fly_step_prone_plr", surface),
            };
            emit(&mut commands, alias, source);
        }
    } else {
        state.crawl_distance = 0.;
    }
}
impl AudioDefinition {
    pub(crate) fn surface_alias(&self, prefix: impl std::fmt::Display, surface: &str) -> String {
        let alias = format!("{prefix}_{surface}");
        if self.aliases.contains_key(&alias) {
            alias
        } else {
            format!("{prefix}_default")
        }
    }
}
fn feedback(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    mut choke: ResMut<VocalChoke>,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    mut damages: MessageReader<crate::player_health::PlayerDamage>,
    mut applied: MessageReader<crate::damage::DamageApplied>,
    poses: Query<&Transform>,
    populations: Query<&crate::rounds::PopulationKind, Without<crate::panzer::Panzer>>,
    nuked: Query<(), With<crate::powerups::NukeTarget>>,
    players: Query<Entity, With<Player>>,
    wounds: Query<&crate::combat_effects::Wounds>,
    (time, mut kill_after): (Res<Time<Fixed>>, Local<f64>),
) {
    let Ok(player) = players.single() else {
        return;
    };
    for damage in applied.read() {
        if matches!(
            damage.impact.category,
            crate::origins::DamageCategory::Melee
        ) && let Ok(pose) = poses.get(damage.impact.target)
        {
            binding(
                &mut commands,
                &game,
                &format!("{}.hit", damage.impact.source.id()),
                SoundSource::World(pose.translation),
            );
        }
    }
    for crate::damage::EnemyDeath(receipt) in deaths.read() {
        if populations.contains(receipt.impact.target) && choke.allow() {
            emit(
                &mut commands,
                if populations
                    .get(receipt.impact.target)
                    .is_ok_and(|kind| *kind == crate::rounds::PopulationKind::GeneratorDefender)
                {
                    "zmb_vocals_capzomb_death"
                } else {
                    "zmb_vocals_zombie_death"
                },
                SoundSource::attached(receipt.impact.target),
            );
        }
        if wounds
            .get(receipt.impact.target)
            .is_ok_and(|w| w.electrical > 0.)
            && choke.allow()
        {
            emit(
                &mut commands,
                "zmb_vocals_zombie_electrocute",
                SoundSource::attached(receipt.impact.target),
            );
        }
        if nuked.contains(receipt.impact.target)
            || receipt.impact.attacker != player
            || !matches!(
                receipt.impact.source,
                crate::damage::ImpactSource::Weapon(_)
                    | crate::damage::ImpactSource::Projectile(_)
                    | crate::damage::ImpactSource::Status(_)
            )
            || time.elapsed_secs_f64() < *kill_after
        {
            continue;
        }
        let (Ok(origin), Ok(target)) = (poses.get(player), poses.get(receipt.impact.target)) else {
            continue;
        };
        let wound = wounds.get(receipt.impact.target).ok();
        let (event, chance) = kill_line(
            receipt,
            origin.translation.distance_squared(target.translation) / 0.0254_f32.powi(2),
            wound.is_some_and(|w| w.crawler),
            wound.is_some_and(|w| w.burning > 0.),
            session.random(),
        );
        if chance > 1 + session.random() % 99 {
            voice(&mut commands, event, player);
            *kill_after = time.elapsed_secs_f64() + 2.;
        }
    }
    for damage in damages.read() {
        if damage.impact.target == player {
            voice(&mut commands, "exert_pain_medium", player);
        }
    }
}

// Kill attribution follows the damage weapon even after a switch.
fn kill_line(
    receipt: &crate::damage::DamageReceipt,
    distance_squared: f32,
    crawler: bool,
    burning: bool,
    random: u32,
) -> (&'static str, u32) {
    use crate::origins::DamageCategory;
    let weapon = receipt.impact.source.id();
    let mut choices = [("kill_streak", 1); 8];
    let mut count = 0;
    let mut add = |condition, line, chance| {
        if condition {
            choices[count] = (line, chance);
            count += 1;
        }
    };
    let charged = weapon.contains("_upgraded2_") || weapon.contains("_upgraded3_");
    for (family, normal, upgrade) in [
        ("staff_water_", "kill_ice", "kill_ice_upgrade"),
        ("staff_fire_", "kill_fire", "kill_fire_upgrade"),
        ("staff_lightning_", "kill_light", "kill_light_upgrade"),
        ("staff_air_", "kill_wind", "kill_wind_upgrade"),
    ] {
        add(
            weapon.contains(family),
            if charged { upgrade } else { normal },
            15,
        );
    }
    add(
        receipt.impact.region.head()
            && matches!(receipt.impact.category, DamageCategory::Bullet)
            && distance_squared >= 75625.,
        "kill_headshot",
        25,
    );
    let ray = weapon.contains("ray_gun_") || weapon.contains("raygun_mark2_");
    add(
        ray && distance_squared > 75625.,
        if receipt.insta_kill {
            "kill_insta"
        } else if weapon.contains("raygun_mark2_") {
            "kill_raymk2"
        } else {
            "kill_ray"
        },
        if receipt.insta_kill { 10 } else { 15 },
    );
    add(
        matches!(receipt.impact.category, DamageCategory::Explosive)
            && !ray
            && !weapon.contains("staff_")
            && !burning,
        if receipt.insta_kill {
            "kill_insta"
        } else {
            "kill_explo"
        },
        if receipt.insta_kill { 10 } else { 60 },
    );
    add(
        receipt.insta_kill,
        "kill_insta",
        if matches!(receipt.impact.category, DamageCategory::Melee) {
            99
        } else {
            10
        },
    );
    add(
        crawler && !matches!(receipt.impact.category, DamageCategory::Melee),
        "crawler_kill",
        30,
    );
    add(
        !matches!(receipt.impact.category, DamageCategory::Fire) && distance_squared < 4096.,
        "kill_close",
        15,
    );
    if count == 0 {
        ("kill_streak", 1)
    } else {
        choices[random as usize % count]
    }
}

fn ground_surface<'a>(
    query: &SpatialQuery,
    surfaces: &'a Query<&SurfaceSound>,
    position: Vec3,
) -> &'a str {
    query
        .cast_ray_predicate(
            position,
            Dir3::NEG_Y,
            2.,
            true,
            &crate::environment::player_solids([]),
            &|e| surfaces.contains(e),
        )
        .and_then(|hit| surfaces.get(hit.entity).ok())
        .map_or("default", |s| s.0.as_str())
}
