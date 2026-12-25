use super::Zombie;
use crate::{
    life::{LifeState, Vitality},
    presentation::cues::CueParameters,
};
use bevy::prelude::*;

#[derive(Clone, Copy)]
pub(super) enum EyeSpawn {
    Ordinary,
    Ground,
    Dug,
}

#[derive(Component, Default)]
#[require(CueParameters)]
pub(super) struct ActorEyes {
    born: Option<i32>,
    rise_started: Option<i32>,
    enabled: bool,
    started: bool,
}

impl ActorEyes {
    fn set(&mut self, enabled: bool, inputs: &mut CueParameters) {
        if enabled == self.enabled {
            return;
        }
        self.enabled = enabled;
        inputs.luminous_channel = Some((2, 1));
        inputs.script_vectors[2] = [0., if enabled { 3. } else { 0.25 }, 0., 0.];
        inputs.script_available |= 1 << 2;
    }

    fn tick(
        &mut self,
        milliseconds: i32,
        spawn: EyeSpawn,
        rising: bool,
        rise_elapsed: f32,
        alive: bool,
        headless: bool,
        panzer: bool,
        inputs: &mut CueParameters,
    ) {
        let born = *self.born.get_or_insert(milliseconds);
        if !alive || headless {
            self.set(false, inputs);
            return;
        }
        if self.started {
            return;
        }
        let ready = if panzer {
            true
        } else {
            match spawn {
                EyeSpawn::Ordinary => milliseconds - born >= 500,
                EyeSpawn::Ground => {
                    if rising && rise_elapsed > 0. {
                        self.rise_started.get_or_insert(milliseconds);
                    }
                    self.rise_started.is_some_and(|start| {
                        let created = i64::from(start) + 600;
                        let poll = i64::from(born)
                            + (created - i64::from(born) + 99).div_euclid(100) * 100;
                        i64::from(milliseconds) >= poll
                    })
                }
                EyeSpawn::Dug => !rising,
            }
        };
        if ready {
            self.started = true;
            self.set(true, inputs);
        }
    }
}

pub(super) fn update(
    clock: Res<crate::session::SessionClock>,
    time: Res<Time<Virtual>>,
    mut commands: Commands,
    mut removed: RemovedComponents<Zombie>,
    mut former: Query<&mut CueParameters, Without<Zombie>>,
    mut actors: Query<(
        Ref<Zombie>,
        &Vitality,
        &crate::combat_effects::Wounds,
        Has<crate::panzer::Panzer>,
        &mut ActorEyes,
        &mut CueParameters,
    )>,
) {
    for entity in removed.read() {
        if let Ok(mut inputs) = former.get_mut(entity) {
            inputs.script_available &= !(1 << 2);
            inputs.luminous_channel = Some((2, 1));
            inputs.script_vectors[2] = [0.; 4];
            commands.entity(entity).remove::<ActorEyes>();
        }
    }
    for (zombie, vitality, wounds, panzer, mut eyes, mut inputs) in &mut actors {
        if zombie.is_added() {
            *eyes = ActorEyes::default();
            inputs.script_available &= !(1 << 2);
            inputs.luminous_channel = Some((2, 1));
            inputs.script_vectors[2] = [0.; 4];
        }
        let milliseconds = clock.source_milliseconds(&time);
        let rising = zombie
            .traversal
            .as_ref()
            .is_some_and(|motion| motion.alias == "rise");
        eyes.tick(
            milliseconds,
            zombie.eye_spawn,
            rising,
            zombie.elapsed,
            vitality.state() == LifeState::ActorAlive,
            wounds.headless,
            panzer,
            &mut inputs,
        );
    }
}
