//! Dev-tools evidence for the actual sink controls. No audio samples are recorded.
use super::{Active, Pending, mix};
use bevy::prelude::*;
use std::collections::VecDeque;

#[derive(serde::Serialize)]
struct Event {
    seq: u64,
    alias: String,
    owner: Option<u32>,
    local: bool,
    looping: bool,
    range: [f32; 2],
    base_gain: f32,
    #[serde(flatten)]
    current: mix::Sample,
    first_sink_gain: Option<f32>,
    sink_gain: Option<f32>,
    samples: u32,
    ended: bool,
}

impl Event {
    fn observe(&mut self, sink: &AudioSink) {
        let gain = sink.volume().to_linear();
        self.first_sink_gain.get_or_insert(gain);
        self.sink_gain = Some(gain);
        self.samples = self.samples.saturating_add(1);
    }
}

#[derive(Default, Resource)]
pub(in crate::multiplayer::arsenal) struct Trace(VecDeque<Event>);

impl Trace {
    pub(super) fn record(&mut self, layer: &Pending, current: mix::Sample) -> u64 {
        let seq = self.0.back().map_or(1, |last| last.seq + 1);
        if self.0.len() == 64 {
            self.0.pop_front();
        }
        self.0.push_back(Event {
            seq,
            alias: layer.alias.clone(),
            owner: layer.owner,
            local: matches!(layer.voice.emitter, mix::Emitter::Local),
            looping: layer.driver.is_some(),
            range: layer.voice.range,
            base_gain: layer.voice.gain,
            current,
            first_sink_gain: None,
            sink_gain: None,
            samples: 0,
            ended: false,
        });
        seq
    }

    fn get(&mut self, seq: u64) -> Option<&mut Event> {
        let at = seq.checked_sub(self.0.front()?.seq)?;
        self.0.get_mut(at as usize)
    }

    pub(super) fn update(&mut self, seq: u64, current: mix::Sample, sink: Option<&AudioSink>) {
        if let Some(event) = self.get(seq) {
            event.current = current;
            if let Some(sink) = sink {
                event.observe(sink);
            }
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Trace>()
        .add_observer(
            |added: On<Add<AudioSink>>,
             voices: Query<(&Active, &AudioSink)>,
             mut trace: ResMut<Trace>| {
                if let Ok((active, sink)) = voices.get(added.entity)
                    && let Some(event) = trace.get(active.seq)
                {
                    event.observe(sink);
                }
            },
        )
        .add_observer(
            |removed: On<Remove<Active>>, voices: Query<&Active>, mut trace: ResMut<Trace>| {
                if let Ok(active) = voices.get(removed.entity)
                    && let Some(event) = trace.get(active.seq)
                {
                    event.ended = true;
                }
            },
        );
}

pub(in crate::multiplayer::arsenal) fn inspect(world: &World) -> serde_json::Value {
    serde_json::json!({"recent": world.resource::<Trace>().0})
}

#[test]
fn trace_distinguishes_unstarted_queued_sounds_from_sampled_and_ended_voices() {
    let mut app = App::new();
    install(&mut app);
    let world = app.world_mut();
    let variation = super::Variation {
        file: None,
        secondary: None,
        weight: 1,
        gain: 1.,
        rate: 1.,
        distance: [0., 10.],
        curves: None,
        delay: 0.,
        looping: false,
    };
    let pending = Pending {
        delay: 0.,
        source: Handle::default(),
        voice: mix::Voice::new("test", &variation, mix::Emitter::Local),
        threshold: 0.,
        rate: 1.,
        driver: None,
        alias: "test".into(),
        owner: Some(1),
        movement: None,
    };
    let sample = pending.voice.sample(None, |_| None, None);
    let mut seq = 0;
    for _ in 0..65 {
        seq = world.resource_mut::<Trace>().record(&pending, sample);
    }
    assert_eq!(world.resource::<Trace>().0.len(), 64);
    assert!(world.resource_mut::<Trace>().get(1).is_none());
    let entity = world
        .spawn(Active {
            queued: 0.,
            driver: None,
            voice: pending.voice,
            seq,
        })
        .id();
    let last = |world: &World| inspect(world)["recent"][63].clone();
    assert!(last(world)["sink_gain"].is_null());
    assert_eq!(last(world)["samples"], 0);
    let (player, _queue) = rodio::Player::new();
    player.set_volume(0.25);
    world.entity_mut(entity).insert(AudioSink::new(player));
    assert_eq!(last(world)["first_sink_gain"], 0.25);
    assert_eq!(last(world)["sink_gain"], 0.25);
    assert_eq!(last(world)["samples"], 1);
    assert_eq!(last(world)["ended"], false);
    world.despawn(entity);
    assert_eq!(last(world)["ended"], true);
}
