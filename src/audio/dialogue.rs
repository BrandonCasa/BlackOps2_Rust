use super::*;
use crate::{
    gameplay::Session,
    life::{LifeState, Vitality},
    player::Player,
};

#[derive(Message)]
struct VoiceRequest {
    speaker: Entity,
    event: String,
}

#[derive(Default)]
struct Speaker {
    active: Option<Entity>,
    last_finished: Option<f64>,
    until: f64,
    exert_until: f64,
    wall_buy: bool,
    box_uses: u32,
    pools: BTreeMap<String, Vec<String>>,
}

#[derive(Resource, Default)]
struct Dialogue(BTreeMap<Entity, Speaker>);

pub(super) fn install(app: &mut App) {
    app.init_resource::<Dialogue>()
        .add_message::<VoiceRequest>()
        .add_systems(OnEnter(GameState::StartingSession), reset)
        .add_systems(PostUpdate, speak.before(AudioPlayback));
}

fn reset(mut dialogue: ResMut<Dialogue>, mut requests: ResMut<Messages<VoiceRequest>>) {
    *dialogue = default();
    requests.clear();
}

pub(crate) fn voice(commands: &mut Commands, event: &str, speaker: Entity) {
    commands.write_message(VoiceRequest {
        speaker,
        event: event.into(),
    });
}

// _zm_audio::zmbvoxgetlinevariant: shuffle exact numeric variants without repeats.
pub(super) fn choose(
    pools: &mut BTreeMap<String, Vec<String>>,
    game: &GameDefinition,
    session: &mut Session,
    prefix: &str,
) -> Option<String> {
    let pool = pools.entry(prefix.into()).or_default();
    if pool.is_empty() {
        pool.extend(
            game.audio
                .aliases
                .range(prefix.to_owned()..)
                .map(|(name, _)| name)
                .take_while(|name| name.starts_with(prefix))
                .filter(|name| {
                    !(prefix == "vox_sam_generic_encourage" && name.ends_with("_6"))
                        && name.strip_prefix(prefix).is_some_and(|tail| {
                            tail.strip_prefix('_').is_some_and(|variant| {
                                !variant.is_empty() && variant.bytes().all(|c| c.is_ascii_digit())
                            })
                        })
                })
                .cloned(),
        );
    }
    if pool.is_empty() {
        return None;
    }
    Some(pool.remove(session.random() as usize % pool.len()))
}

fn speak(
    mut commands: Commands,
    game: Option<Res<GameDefinition>>,
    state: Res<State<GameState>>,
    time: Res<Time>,
    mut session: ResMut<Session>,
    mut dialogue: ResMut<Dialogue>,
    mut requests: MessageReader<VoiceRequest>,
    mut playback: MessageReader<PlaybackEvent>,
    reservation: Res<StoryReservation>,
    players: Query<(&Vitality, &Transform), With<Player>>,
    sounds: Query<&PlayingSound>,
    transforms: TransformHelper,
) {
    let now = time.elapsed_secs_f64();
    for event in playback.read() {
        for speaker in dialogue.0.values_mut() {
            if speaker.active != Some(event.entity) {
                continue;
            }
            match event.status {
                PlaybackStatus::Completed | PlaybackStatus::Cancelled => {
                    speaker.active = None;
                    // _zm_audio::do_player_or_npc_playvox holds the speaker for
                    // 15 seconds after two lines finish less than five seconds apart.
                    speaker.until = now
                        + if speaker.last_finished.is_some_and(|last| now < last + 5.) {
                            15.
                        } else {
                            0.25
                        };
                    speaker.last_finished = Some(speaker.until);
                }
                PlaybackStatus::Rejected => speaker.active = None,
                PlaybackStatus::Accepted => {}
            }
        }
    }
    if **state != GameState::Playing {
        requests.clear();
        return;
    }
    let Some(game) = game else { return };
    dialogue.0.retain(|entity, _| players.contains(*entity));
    for request in requests.read() {
        let Ok((health, pose)) = players.get(request.speaker) else {
            continue;
        };
        let speaker = dialogue.0.entry(request.speaker).or_default();
        let event = match request.event.as_str() {
            "wall_buy" => {
                let first = !std::mem::replace(&mut speaker.wall_buy, true);
                if first {
                    "discover_wall_buy"
                } else {
                    "generic_wall_buy"
                }
            }
            "use_box" => {
                speaker.box_uses += 1;
                match speaker.box_uses {
                    1 => "use_box_intro",
                    2 => "use_box_2nd_time",
                    _ => continue,
                }
            }
            "take_box_weapon" => match speaker.box_uses {
                1 => "take_weapon_intro",
                2 => "take_weapon_2nd_time",
                _ => continue,
            },
            other => other,
        };
        let exert = event.starts_with("exert_");
        if matches!(
            event,
            "dig_gun" | "dig_grenade" | "dig_zombie" | "dig_powerup" | "dig_cash"
        ) && session.random() % 100 >= 15
        {
            continue;
        }
        if health.state() != LifeState::Standing
            || reservation.0.is_some()
            || speaker.active.is_some()
            || now < speaker.until
            || exert && now < speaker.exert_until
            || sounds.iter().any(|sound| {
                sound.channel == Channel::Dialogue
                    && (matches!(sound.source, SoundSource::Entity { entity, .. } if entity == request.speaker)
                        || sound.alias.starts_with("vox_plr_")
                            && sound.source.position(&transforms).is_some_and(|position| {
                                position.distance_squared(pose.translation) < (1000.0_f32 * 0.0254).powi(2)
                            }))
            })
        {
            continue;
        }
        let prefix = format!("vox_plr_{}_{}", session.character, event);
        if let Some(alias) = choose(&mut speaker.pools, &game, &mut session, &prefix) {
            let sound = emit(&mut commands, alias, SoundSource::attached(request.speaker));
            if exert {
                // _zm_audio::playerexert uses a separate 1.5-3 second throttle.
                speaker.exert_until =
                    now + 1.5 + session.random() as f64 / (u32::MAX as f64 + 1.) * 1.5;
            } else {
                speaker.active = Some(sound);
            }
        }
    }
}
