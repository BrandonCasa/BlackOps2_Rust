use super::*;
use crate::{
    audio::{self, SoundSource},
    barriers::{Barriers, BoardState},
};

#[derive(Component)]
pub(super) struct Carpenter {
    origin: Vec3,
    audio: Option<Entity>,
    windows: VecDeque<usize>,
    started: bool,
    remaining: f32,
    finishing: bool,
    checks: u8,
}

pub(super) fn available(barriers: &Barriers) -> bool {
    barriers
        .windows
        .values()
        .filter(|boards| {
            !boards.is_empty() && boards.iter().all(|s| matches!(s, BoardState::Missing))
        })
        .take(5)
        .count()
        == 5
}

pub(super) fn start(commands: &mut Commands, game: &GameDefinition, origin: Vec3) {
    let audio = game
        .audio
        .aliases
        .contains_key("evt_carpenter")
        .then(|| audio::emit_loop(commands, "evt_carpenter", SoundSource::World(origin)));
    commands.spawn((
        SessionEntity,
        Carpenter {
            origin,
            audio,
            windows: default(),
            started: false,
            remaining: 0.,
            finishing: false,
            checks: 0,
        },
    ));
}

pub(super) fn repair(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    effects: Res<PowerupEffects>,
    mut barriers: ResMut<Barriers>,
    mut jobs: Query<(Entity, &mut Carpenter)>,
) {
    for (entity, mut job) in &mut jobs {
        job.remaining -= time.delta_secs();
        if job.remaining > 0. {
            continue;
        }
        if job.finishing {
            session.award(200 * effects.multiplier());
            commands.entity(entity).despawn();
            continue;
        }
        if !job.started {
            for (index, window) in game.content.barriers.iter().enumerate() {
                if Vec3::from(window.repair_origin).distance_squared(job.origin)
                    <= (750. * 0.0254f32).powi(2)
                {
                    job.windows.push_back(index);
                } else if let Some(boards) = barriers.windows.get_mut(&window.id) {
                    let count = boards
                        .iter()
                        .filter(|b| matches!(b, BoardState::Missing))
                        .count();
                    for board in boards {
                        if matches!(board, BoardState::Missing) {
                            *board = BoardState::Closed;
                        }
                    }
                    barriers.repaired += count as u32;
                }
            }
            job.started = true;
        }
        while let Some(&index) = job.windows.front() {
            let id = &game.content.barriers[index].id;
            if let Some(boards) = barriers.windows.get_mut(id) {
                let missing = boards
                    .iter()
                    .filter(|b| matches!(b, BoardState::Missing))
                    .count();
                if job.checks < 20 && missing > 0 {
                    let mut open = boards
                        .iter_mut()
                        .filter(|b| matches!(b, BoardState::Missing));
                    *open.nth(session.random() as usize % missing).unwrap() =
                        BoardState::Closing(0.);
                    job.checks += 1;
                    break;
                }
                if boards.iter().any(|b| matches!(b, BoardState::Closing(_))) {
                    break;
                }
            }
            job.windows.pop_front();
            job.checks = 0;
        }
        if !job.windows.is_empty() {
            job.remaining += 0.05;
            continue;
        }
        if let Some(sound) = job.audio.take() {
            audio::fade_out(&mut commands, sound, 1.);
        }
        sound(&mut commands, &game, "evt_carpenter_end", job.origin);
        job.finishing = true;
        job.remaining = game
            .audio
            .aliases
            .get("evt_carpenter_end")
            .and_then(|alias| alias.native.iter().find_map(|file| file.seconds))
            .unwrap_or_default();
    }
}

#[test]
fn requires_five_fully_open_windows() {
    use crate::origins::ContentId;
    let mut state = Barriers::default();
    for i in 0..5 {
        assert!(!available(&state));
        state
            .windows
            .insert(ContentId(i.to_string()), vec![BoardState::Missing; 6]);
    }
    assert!(available(&state));
    state.windows.values_mut().next().unwrap()[0] = BoardState::Closing(0.);
    assert!(!available(&state));
}
