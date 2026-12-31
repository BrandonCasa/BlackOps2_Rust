//! Optional local MP cues. The effects catalog never supplies music by default.
//! Use mus_<cue>.ogg, .mp3, .flac or .wav, or map cue names to relative files
//! in cues.json inside ORIGINS_MP_MUSIC_DIR (default multiplayer/music).
use super::{ControlSettings, LocalPlayer, MatchConfig, Soldier};
use crate::multiplayer::{
    arsenal::Models,
    level::LevelReady,
    rules::{MatchRules, Phase, Winner},
};
use bevy::{
    asset::{LoadState, io::AssetSourceBuilder},
    audio::Volume,
    prelude::*,
};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::Cursor,
    path::{Component, Path, PathBuf},
};

type Library = BTreeMap<String, String>;

#[cfg(feature = "dev-tools")]
mod history;

#[cfg(test)]
mod tests;

fn local_file(root: &Path, file: &str) -> bool {
    let path = Path::new(file);
    !file.contains(['#', ':', '\\'])
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "ogg" | "flac" | "mp3" | "wav"
                )
            })
        && root
            .join(path)
            .canonicalize()
            .is_ok_and(|p| p.starts_with(root) && p.is_file())
}

fn library(directory: &Path) -> Library {
    let Ok(root) = directory.canonicalize() else {
        return Library::new();
    };
    let mut files = Library::new();
    for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
        let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Some((cue, _)) = file.rsplit_once('.')
            && cue.starts_with("mus_")
            && local_file(&root, &file)
        {
            files
                .entry(cue.to_owned())
                .and_modify(|old| {
                    if file < *old {
                        old.clone_from(&file);
                    }
                })
                .or_insert(file);
        }
    }
    if let Ok(path) = root.join("cues.json").canonicalize()
        && path.starts_with(&root)
        && let Ok(data) = fs::read(path)
        && let Ok(bindings) = serde_json::from_slice::<Library>(&data)
    {
        for (cue, file) in bindings {
            if cue.starts_with("mus_") && local_file(&root, &file) {
                files.insert(cue, file);
            }
        }
    }
    files
}

pub(in crate::multiplayer) fn install(app: &mut App, root: &Path) {
    let directory = std::env::var_os("ORIGINS_MP_MUSIC_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("multiplayer/music"));
    let directory = directory.canonicalize().unwrap_or(directory);
    let files = library(&directory);
    if !files.is_empty() {
        app.register_asset_source(
            "mp_music",
            AssetSourceBuilder::platform_default(&directory.to_string_lossy(), None),
        );
    }
    app.insert_resource(Music { files, ..default() })
        .add_systems(Update, (select, play).chain().after(super::volume));
    #[cfg(feature = "dev-tools")]
    if std::env::var_os("ORIGINS_MP_BRP_PORT").is_some()
        && std::env::var("ORIGINS_MP_MUSIC_TRACE").as_deref() == Ok("1")
    {
        app.init_resource::<history::History>()
            .add_systems(Update, history::record.after(play));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    Menu,
    Loading,
    Play,
    Pressure,
    Countdown,
    Overtime,
    Halftime,
    Victory,
    Loss,
    Draw,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scene {
    game: u64,
    round: u32,
    cue: Cue,
}

fn match_cue(rules: &MatchRules, player: u32, team: u8) -> Cue {
    match rules.phase {
        Phase::Finished => {
            return match rules.winner {
                None => Cue::Draw,
                Some(Winner::Team(winner)) if team == winner => Cue::Victory,
                Some(Winner::Player(winner)) if player == winner => Cue::Victory,
                _ => Cue::Loss,
            };
        }
        Phase::Intermission => return Cue::Halftime,
        Phase::Playing => {}
    }
    if rules.overtime {
        return Cue::Overtime;
    }
    // Bound urgency to the final quarter in short custom games.
    let limit = rules.settings.time_limit;
    if limit > 0 && rules.remaining <= (limit as f32 * 0.25).min(30.) {
        return Cue::Countdown;
    }
    let score_limit = rules.settings.score_limit;
    if score_limit > 0 {
        let lead = if rules.mode.team_based() {
            rules.scores.iter().copied().max()
        } else {
            rules.players.keys().map(|&id| rules.points(id)).max()
        };
        if lead.is_some_and(|points| u64::from(points) * 10 >= u64::from(score_limit) * 9) {
            return Cue::Pressure;
        }
    }
    Cue::Play
}

fn offers(cue: Cue, map: &str, faction: &str, opening: bool, short: bool) -> VecDeque<String> {
    let faction = match faction.split('_').next().unwrap_or_default() {
        "seal6" | "seals" => "st6",
        other => other,
    };
    let mut names = VecDeque::new();
    let mut add = |name: &str| names.push_back(format!("mus_{name}"));
    match cue {
        Cue::Menu => add("menu"),
        Cue::Loading => {
            add(&format!("load_{map}"));
            add("load");
        }
        Cue::Play => {
            if opening {
                if short {
                    if !faction.is_empty() {
                        add(&format!("spawn_short_{faction}"));
                    }
                    add("spawn_short");
                }
                if !faction.is_empty() {
                    add(&format!("spawn_{faction}"));
                }
                add("spawn");
            }
            add("underscore");
        }
        Cue::Pressure | Cue::Countdown | Cue::Overtime => {
            if cue == Cue::Countdown {
                add("time_running_out");
            }
            if cue == Cue::Overtime {
                add("overtime");
            }
            add("suspense");
            add("underscore");
        }
        Cue::Halftime => add("halftime"),
        Cue::Victory => {
            if !faction.is_empty() {
                add(&format!("victory_{faction}"));
            }
            add("victory");
        }
        Cue::Loss => add("loss"),
        Cue::Draw => add("draw"),
        Cue::Exit => {}
    }
    names
}

#[derive(Resource, Default)]
pub(in crate::multiplayer) struct Music {
    files: Library,
    scene: Option<Scene>,
    listener: Option<(u64, u32, u8)>,
    requested: Option<String>,
    candidates: VecDeque<String>,
    active: Option<Track>,
    outgoing: Option<Track>,
    leaving: bool,
    failures: u32,
    started: u32,
}

impl Music {
    pub(in crate::multiplayer) fn fade_for_exit(&mut self) -> bool {
        self.leaving = true;
        self.active
            .iter()
            .chain(&self.outgoing)
            .any(|t| t.gain > 0.)
    }

    fn request(&mut self, scene: Scene, map: &str, faction: &str, commands: &mut Commands) {
        if self.scene == Some(scene) {
            return;
        }
        let opening = self.scene.is_none_or(|old| {
            old.game != scene.game
                || old.round != scene.round
                || matches!(old.cue, Cue::Loading | Cue::Halftime)
        });
        self.scene = Some(scene);
        self.candidates = offers(scene.cue, map, faction, opening, scene.round > 1);
        self.requested = self.candidates.front().cloned();
        self.candidates.retain(|name| self.files.contains_key(name));
        if self
            .active
            .as_ref()
            .is_some_and(|t| t.looping() && self.candidates.front() == Some(&t.alias))
        {
            self.candidates.pop_front();
            return;
        }
        if let Some(track) = self.active.take() {
            if track.gain > 0. {
                if let Some(old) = self.outgoing.replace(track) {
                    old.stop(commands);
                }
            } else {
                track.stop(commands);
            }
        }
    }
}

fn select(
    mut music: ResMut<Music>,
    config: Option<Res<MatchConfig>>,
    ready: Option<Res<LevelReady>>,
    rules: Option<Res<MatchRules>>,
    models: Option<Res<Models>>,
    local: Query<&Soldier, With<LocalPlayer>>,
    mut commands: Commands,
) {
    let mut scene = Scene {
        game: 0,
        round: 0,
        cue: Cue::Menu,
    };
    let mut faction = "";
    let map = config.as_ref().map_or("", |c| c.map.as_str());
    if music.leaving {
        scene.cue = Cue::Exit;
    } else if config.is_some() {
        scene.cue = Cue::Loading;
        if ready.is_some()
            && let Some(rules) = rules
        {
            // A respawn can temporarily remove the local soldier. Do not
            // replay the loading cue or swap teams while rebuilding that rig.
            if let Ok(me) = local.single() {
                music.listener = Some((rules.match_id, me.id, me.team));
            }
            if let Some((game, id, team)) = music.listener
                && game == rules.match_id
            {
                scene.game = game;
                scene.round = rules.round;
                scene.cue = match_cue(&rules, id, team);
                if let Some(models) = &models {
                    faction = models.factions(map)[team as usize % 2];
                }
            }
        }
    }
    music.request(scene, map, faction, &mut commands);
}

struct Track {
    alias: String,
    source: Handle<AudioSource>,
    entity: Option<Entity>,
    queued_at: f64,
    level: f32,
    gain: f32,
    started: bool,
}

impl Track {
    fn looping(&self) -> bool {
        self.alias.starts_with("mus_load")
            || matches!(
                self.alias.as_str(),
                "mus_menu"
                    | "mus_underscore"
                    | "mus_suspense"
                    | "mus_time_running_out"
                    | "mus_overtime"
            )
    }

    fn stop(self, commands: &mut Commands) {
        if let Some(entity) = self.entity {
            commands.entity(entity).try_despawn();
        }
    }

    fn adjust(&mut self, sink: &mut AudioSink, volume: f32, change: f32) {
        self.level = (self.level + change).clamp(0., 1.);
        self.gain = volume * self.level;
        if sink.volume().to_linear() != self.gain {
            sink.set_volume(Volume::Linear(self.gain));
        }
    }
}

fn decodable(source: &AudioSource) -> bool {
    // Bevy's AudioSource uses the same builder, but unwraps its result.
    rodio::Decoder::builder()
        .with_byte_len(source.bytes.len() as u64)
        .with_data(Cursor::new(source.clone()))
        .build()
        .is_ok()
}

fn play(
    mut music: ResMut<Music>,
    clock: Res<Time<Real>>,
    controls: Res<ControlSettings>,
    server: Res<AssetServer>,
    sources: Res<Assets<AudioSource>>,
    mut sinks: Query<&mut AudioSink>,
    mut commands: Commands,
) {
    let dt = clock.delta_secs();
    let volume = controls.audio.master * controls.audio.music;
    if let Some(mut old) = music.outgoing.take() {
        if let Some(id) = old.entity
            && let Ok(mut sink) = sinks.get_mut(id)
            && !sink.empty()
        {
            old.adjust(&mut sink, volume, -dt / 0.25);
        } else {
            old.gain = 0.;
        }
        if old.gain > 0. {
            music.outgoing = Some(old);
        } else {
            old.stop(&mut commands);
        }
    }
    if music.active.is_none()
        && let Some(alias) = music.candidates.pop_front()
    {
        let source = server.load(format!("mp_music://{}", music.files[&alias]));
        music.active = Some(Track {
            alias,
            source,
            entity: None,
            queued_at: clock.elapsed_secs_f64(),
            level: 0.,
            gain: 0.,
            started: false,
        });
    }
    let Some(mut track) = music.active.take() else {
        return;
    };
    if let Some(entity) = track.entity
        && let Ok(mut sink) = sinks.get_mut(entity)
    {
        if sink.empty() {
            if track.alias.starts_with("mus_spawn") {
                music.requested = Some("mus_underscore".into());
                music.candidates.retain(|name| name == "mus_underscore");
            } else {
                music.candidates.clear();
            }
            track.stop(&mut commands);
            return;
        }
        if !track.started {
            track.started = true;
            music.started += 1;
        }
        track.adjust(&mut sink, volume, dt / 0.25);
    } else if track.entity.is_none()
        && let Some(source) = sources.get(&track.source)
    {
        if !decodable(source) {
            music.failures += 1;
            return;
        }
        let settings = if track.looping() {
            PlaybackSettings::LOOP
        } else {
            PlaybackSettings::ONCE
        };
        // Slow loading frames before this request must not consume the
        // audio device's opportunity to create its own playback sink.
        track.queued_at = clock.elapsed_secs_f64();
        track.entity = Some(
            commands
                .spawn((
                    AudioPlayer::new(track.source.clone()),
                    settings.with_volume(Volume::Linear(0.)),
                ))
                .id(),
        );
    } else if clock.elapsed_secs_f64() - track.queued_at > 8.
        || matches!(
            server.get_load_state(track.source.id()),
            Some(LoadState::Failed(_))
        )
    {
        music.failures += 1;
        track.stop(&mut commands);
        return;
    }
    music.active = Some(track);
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn inspect(world: &World) -> serde_json::Value {
    let Some(music) = world.get_resource::<Music>() else {
        return serde_json::Value::Null;
    };
    let sink = music
        .active
        .as_ref()
        .and_then(|t| world.get::<AudioSink>(t.entity?));
    let mut result = snapshot(music, sink);
    if let Some(history) = world.get_resource::<history::History>() {
        result["receipts"] = serde_json::json!(history.entries);
    }
    result
}

#[cfg(feature = "dev-tools")]
fn snapshot(music: &Music, sink: Option<&AudioSink>) -> serde_json::Value {
    let track = music.active.as_ref();
    serde_json::json!({
        "available": music.files.len(), "requested": music.requested,
        "selected": track.map(|v| &v.alias), "started": music.started,
        "playing": sink.is_some_and(|s| !s.empty()),
        "gain": sink.map(|s| s.volume().to_linear()),
        "outgoing": music.outgoing.as_ref().map(|v| (&v.alias, v.gain)),
        "failures": music.failures,
    })
}
