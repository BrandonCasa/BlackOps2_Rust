use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{Session, SessionEntity},
    origins::ContentId,
    presentation::cues::CueParameters,
};
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub struct CrystalProfile {
    initial_state: [f32; 4],
    #[serde(deserialize_with = "crate::gameplay::clock::interval")]
    sample_seconds: f32,
    zombie_controlled: FlickerProfile,
    player_controlled: FlickerProfile,
    crystals: Vec<CrystalDefinition>,
}

#[derive(Clone, Deserialize)]
struct FlickerProfile {
    range: [f32; 2],
    #[serde(deserialize_with = "durations")]
    transition_seconds: [f32; 2],
    #[serde(deserialize_with = "durations")]
    hold_seconds: [f32; 2],
}

fn durations<'de, D: serde::Deserializer<'de>>(de: D) -> Result<[f32; 2], D::Error> {
    let times = <[f32; 2]>::deserialize(de)?;
    if times.iter().any(|&time| !time.is_finite() || time < 0.) {
        return Err(serde::de::Error::custom(
            "crystal times must be finite and nonnegative",
        ));
    }
    Ok(times)
}

#[derive(Clone, Deserialize)]
struct CrystalDefinition {
    generator: ContentId,
    target: String,
    presentation: ContentId,
    source_model: String,
    position: [f32; 3],
    yaw: f32,
}

#[derive(Component)]
struct CrystalGlow {
    index: usize,
    controlled: bool,
    value: f32,
    seed: u64,
    sample: u64,
    remaining_steps: u32,
    increment: f32,
    holding: bool,
    wait: f64,
    previous: Vec4,
}

impl CrystalProfile {
    fn phase(&self, controlled: bool) -> &FlickerProfile {
        if controlled {
            &self.player_controlled
        } else {
            &self.zombie_controlled
        }
    }
}

impl CrystalGlow {
    fn new(index: usize, seed: u64, profile: &CrystalProfile, previous: Vec4) -> Self {
        let mut glow = Self {
            index,
            controlled: false,
            value: profile.initial_state[0],
            seed,
            sample: 0,
            remaining_steps: 0,
            increment: 0.,
            holding: false,
            wait: 0.,
            previous,
        };
        glow.transition(profile);
        glow
    }

    fn random(&mut self, range: [f32; 2]) -> f32 {
        let value = crate::weapons::sample(self.seed.wrapping_add(self.sample));
        self.sample = self.sample.wrapping_add(1);
        range[0] + (range[1] - range[0]) * value
    }

    fn transition(&mut self, profile: &CrystalProfile) {
        let phase = profile.phase(self.controlled);
        let target = self.random(phase.range);
        let seconds = self.random(phase.transition_seconds);
        // Sub-sample transitions should reach the target on the next sample,
        // including when the following hold is zero.
        self.remaining_steps = ((seconds / profile.sample_seconds) as u32).max(1);
        self.increment = (target - self.value) / self.remaining_steps as f32;
        self.holding = false;
        self.wait = 0.;
    }

    fn advance(&mut self, delta: f64, controlled: bool, profile: &CrystalProfile) {
        if self.controlled != controlled {
            self.controlled = controlled;
            self.transition(profile);
        }
        let mut remaining = delta;
        while remaining >= self.wait {
            remaining -= self.wait;
            if self.remaining_steps > 0 {
                self.value += self.increment;
                self.remaining_steps -= 1;
                self.wait = f64::from(profile.sample_seconds);
            } else if self.holding {
                self.transition(profile);
            } else {
                let phase = profile.phase(self.controlled);
                self.wait = f64::from(self.random(phase.hold_seconds));
                self.holding = true;
            }
        }
        self.wait -= remaining;
    }
}

pub(super) fn reset(world: &mut World) {
    let existing = world
        .query::<(Entity, &CrystalGlow)>()
        .iter(world)
        .map(|(entity, glow)| (entity, glow.previous))
        .collect::<Vec<_>>();
    for (entity, vector) in existing {
        if let Some(mut inputs) = world.get_mut::<CueParameters>(entity) {
            inputs.vectors[0] = vector;
        }
        world.entity_mut(entity).remove::<CrystalGlow>();
    }
}

pub(super) struct CrystalPlugin;
impl Plugin for CrystalPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            assemble.in_set(crate::session::SessionSetup::World),
        )
        .add_systems(Update, animate.run_if(in_state(GameState::Playing)));
    }
}

fn assemble(
    mut commands: Commands,
    game: Res<GameDefinition>,
    session: Res<Session>,
    server: Res<AssetServer>,
    existing: Query<(Entity, &Name, &GlobalTransform), With<crate::assets::StaticPropRoot>>,
    mut inputs: Query<&mut CueParameters>,
) {
    let Some(profile) = &game.generator_crystals else {
        return;
    };
    for (index, crystal) in profile.crystals.iter().enumerate() {
        let mut candidates = existing.iter().filter_map(|(entity, name, pose)| {
            (name.as_str().eq_ignore_ascii_case(&crystal.source_model)
                && pose
                    .translation()
                    .distance_squared(Vec3::from_array(crystal.position))
                    < 0.0001)
                .then_some(entity)
        });
        let found = candidates.next();
        if candidates.next().is_some() {
            panic!(
                "Source crystal {} resolves multiple existing scene owners",
                crystal.target
            );
        }
        let entity = if let Some(entity) = found {
            entity
        } else {
            let Some(scene) = game
                .content
                .presentation(&crystal.presentation)
                .and_then(|presentation| presentation.scene.as_ref())
            else {
                panic!(
                    "Source crystal {} presentation is unavailable",
                    crystal.target
                );
            };
            commands
                .spawn((
                    SessionEntity,
                    WorldAssetRoot(server.load(scene.clone())),
                    Transform::from_translation(Vec3::from_array(crystal.position))
                        .with_rotation(Quat::from_rotation_y(crystal.yaw)),
                    Visibility::Inherited,
                    Name::new(crystal.target.clone()),
                ))
                .id()
        };
        let initial = Vec4::from_array(profile.initial_state);
        let previous = if let Ok(mut inputs) = inputs.get_mut(entity) {
            std::mem::replace(&mut inputs.vectors[0], initial)
        } else {
            commands
                .entity(entity)
                .insert(CueParameters::single(0, initial));
            Vec4::ZERO
        };
        commands.entity(entity).insert(CrystalGlow::new(
            index,
            session.seed ^ entity.to_bits(),
            profile,
            previous,
        ));
    }
}

fn animate(
    time: Res<Time>,
    game: Res<GameDefinition>,
    generators: Res<super::Generators>,
    mut crystals: Query<(&mut CrystalGlow, &mut CueParameters)>,
) {
    let Some(profile) = &game.generator_crystals else {
        return;
    };
    for (mut glow, inputs) in &mut crystals {
        let Some(crystal) = profile.crystals.get(glow.index) else {
            continue;
        };
        glow.advance(
            time.delta_secs_f64(),
            generators.powered(&crystal.generator),
            profile,
        );
        let mut vector = Vec4::from_array(profile.initial_state);
        vector.x = glow.value;
        inputs
            .map_unchanged(|cue| &mut cue.vectors[0])
            .set_if_neq(vector);
    }
}

#[test]
fn crystal_samples_advance_even_when_transition_and_hold_are_shorter_than_a_tick() {
    let profile = |sample: f32, hold: f32| {
        let flicker = |value| {
            serde_json::json!({
                "range": [value, value], "transition_seconds": [0., 0.01], "hold_seconds": [hold, hold]
            })
        };
        serde_json::from_value::<CrystalProfile>(serde_json::json!({
            "initial_state": [0.,0.,0.,0.],
            "sample_seconds": sample,
            "player_controlled": flicker(2.),
            "zombie_controlled": flicker(0.5),
            "crystals": []
        }))
    };
    assert!(profile(0., 0.).is_err());
    assert!(profile(0.05, -0.1).is_err());
    let profile = profile(0.05, 0.).unwrap();
    let mut glow = CrystalGlow::new(0, 1, &profile, Vec4::ZERO);
    glow.advance(0.5, false, &profile);
    assert_eq!(glow.value, 0.5);
    glow.advance(0.5, true, &profile);
    assert_eq!(glow.value, 2.);
    assert!(glow.wait > 0.);
}
