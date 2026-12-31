//! Bounded BRP evidence for cues that can come and go between two polls.
use super::*;
use serde_json::{Value, json};

const LIMIT: usize = 96;

#[derive(PartialEq)]
enum Stage {
    Pending,
    Fading(Entity),
    Settled(Entity, f32),
}

fn stage(track: &Track) -> Stage {
    match track.entity {
        Some(id) if track.started && track.level == 1. => Stage::Settled(id, track.gain),
        Some(id) if track.started => Stage::Fading(id),
        _ => Stage::Pending,
    }
}

#[derive(PartialEq)]
struct Transition {
    scene: Option<Scene>,
    ready: bool,
    scores: Option<[u32; 6]>,
    started: u32,
    failures: u32,
    active: Option<Stage>,
    outgoing: Option<Stage>,
}

#[derive(Resource, Default)]
pub(super) struct History {
    previous: Option<Transition>,
    count: u64,
    pub(super) entries: VecDeque<Value>,
}

pub(super) fn record(
    mut history: ResMut<History>,
    music: Res<Music>,
    ready: Option<Res<LevelReady>>,
    rules: Option<Res<MatchRules>>,
    real: Res<Time<Real>>,
    fixed: Res<Time<Fixed>>,
    sinks: Query<&AudioSink>,
) {
    let event = Transition {
        scene: music.scene,
        ready: ready.is_some(),
        scores: rules.as_ref().map(|r| r.scores),
        started: music.started,
        failures: music.failures,
        active: music.active.as_ref().map(stage),
        outgoing: music.outgoing.as_ref().map(stage),
    };
    if history.previous.as_ref() == Some(&event) {
        return;
    }
    let sink = music
        .active
        .as_ref()
        .and_then(|t| sinks.get(t.entity?).ok());
    let entry = json!({
        "index": history.count,
        "real": real.elapsed_secs_f64(),
        "simulation": fixed.elapsed_secs_f64(),
        "ready": event.ready,
        "game": event.scene.map(|s| s.game),
        "round": event.scene.map(|s| s.round),
        "cue": event.scene.map(|s| format!("{:?}", s.cue)),
        "scores": event.scores,
        "phase": rules.as_ref().map(|r| r.phase),
        "remaining": rules.as_ref().map(|r| r.remaining),
        "music": snapshot(&music, sink),
    });
    if history.entries.len() == LIMIT {
        history.entries.pop_front();
    }
    history.previous = Some(event);
    history.entries.push_back(entry);
    history.count += 1;
}
