use super::{BOX_GENERATORS, BoxPose, BoxVisual, Stations};
use crate::{
    assets::GameDefinition, audio, generators::Generators, native_fx, powerups::PowerupEffects,
};
use bevy::prelude::*;
use std::time::Duration;

// Presentation and the purchase prompt must use the same local generator.
// Sandbox boxes have no linked generator and are immediately usable.
pub(super) fn powered(index: usize, game: &GameDefinition, generators: &Generators) -> bool {
    game.stations.is_some()
        || BOX_GENERATORS.get(index).is_none_or(|number| {
            game.content
                .generators
                .iter()
                .find(|g| g.number as u32 == *number)
                .is_some_and(|g| generators.powered(&g.id))
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Empty,
    Unpowered,
    UnpoweredOpen,
    Available,
    PoweredBase,
}

impl State {
    fn at(visual: &BoxVisual, normal: usize, sale: bool, power: bool) -> Self {
        let here = visual.index == normal || visual.index >= BOX_GENERATORS.len() || sale;
        match (here, power) {
            (true, true) => Self::Available,
            (false, true) => Self::PoweredBase,
            (true, false) if visual.pose == BoxPose::Closed => Self::Unpowered,
            (true, false) => Self::UnpoweredOpen,
            (false, false) => Self::Empty,
        }
    }

    fn effects(self) -> Option<[&'static str; 2]> {
        const OFF: &str = "maps/zombie_tomb/fx_tomb_magicbox_off";
        const ON: &str = "maps/zombie_tomb/fx_tomb_magicbox_on";
        const SLAB: &str = "maps/zombie_tomb/fx_tomb_magicbox_amb_slab";
        const BASE: &str = "maps/zombie_tomb/fx_tomb_magicbox_amb_base";
        match self {
            Self::Empty | Self::UnpoweredOpen => None,
            Self::Unpowered => Some([OFF, SLAB]),
            Self::Available => Some([ON, SLAB]),
            Self::PoweredBase => Some([OFF, BASE]),
        }
    }
}

#[derive(Component, Default)]
pub(super) struct Ambience {
    state: State,
    effects: Option<[Entity; 2]>,
    sound: Option<Entity>,
    initial_slab: Option<Duration>,
}

impl Ambience {
    fn update(&mut self, commands: &mut Commands, site: Entity, state: State, now: Duration) {
        let source = audio::SoundSource::attached(site);
        if self.sound.is_none() && state == State::Unpowered {
            self.initial_slab = Some(now + Duration::from_secs(1));
        }
        let state = if state == State::Unpowered && self.initial_slab.is_some_and(|at| now < at) {
            State::Empty
        } else {
            self.initial_slab = None;
            state
        };
        if self.state == state && self.sound.is_some() {
            return;
        }
        if let Some(pair) = self.effects.take() {
            for old in pair {
                native_fx::stop(commands, old);
            }
        }
        self.effects = state.effects().map(|pair| {
            pair.map(|name| native_fx::attach(commands, name, site, Transform::IDENTITY))
        });
        let occupied = |s| !matches!(s, State::Empty | State::PoweredBase);
        if occupied(self.state) != occupied(state) {
            let cue = if occupied(state) {
                "zmb_hellbox_arrive"
            } else {
                "zmb_hellbox_leave"
            };
            audio::emit(commands, cue, source);
        }
        let high = |s| matches!(s, State::Available | State::PoweredBase);
        if self.sound.is_none() || high(self.state) != high(state) {
            if let Some(sound) = self.sound.take() {
                commands.entity(sound).try_despawn();
            }
            let alias = if high(state) {
                "zmb_hellbox_amb_high"
            } else {
                "zmb_hellbox_amb_low"
            };
            self.sound = Some(audio::emit_loop(commands, alias, source));
        }
        self.state = state;
    }
}

pub(super) fn present(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<GameDefinition>,
    generators: Res<Generators>,
    stations: Res<Stations>,
    effects: Res<PowerupEffects>,
    mut boxes: Query<(&ChildOf, &BoxVisual, &mut Ambience)>,
) {
    for (parent, visual, mut ambient) in &mut boxes {
        let power = powered(visual.index, &game, &generators);
        let state = State::at(visual, stations.normal_box, effects.fire_sale > 0., power);
        // The base can glow while the model is hidden, so use its station root.
        ambient.update(&mut commands, parent.parent(), state, time.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mystery_box_power_tracks_local_generator_presence_and_fire_sale() {
        let mut visual = BoxVisual::new(2);
        assert_eq!(State::at(&visual, 2, false, false), State::Unpowered);
        assert_eq!(State::at(&visual, 2, false, true), State::Available);
        assert_eq!(State::at(&visual, 0, false, true), State::PoweredBase);
        assert_eq!(State::at(&visual, 0, false, false), State::Empty);
        assert_eq!(State::at(&visual, 0, true, true), State::Available);
        visual.pose = BoxPose::Open;
        // Fire Sale stops lighting a temporary site even while its prize remains.
        assert_eq!(State::at(&visual, 0, false, true), State::PoweredBase);
        assert_eq!(State::at(&visual, 0, true, true), State::Available);
        assert_eq!(State::at(&visual, 2, false, false), State::UnpoweredOpen);
        let base = State::PoweredBase.effects().unwrap();
        let slab = State::Unpowered.effects().unwrap();
        assert!(base[0].ends_with("_off") && base[1].ends_with("_amb_base"));
        assert_eq!(base[0], slab[0]);
        assert!(slab[1].ends_with("_amb_slab"));
        assert!(State::Available.effects().unwrap()[0].ends_with("_on"));
    }

    #[test]
    fn mystery_box_initial_slab_waits_a_second_and_stable_lights_do_not_restart() {
        let mut ambient = Ambience::default();
        let mut world = World::new();
        let site = world.spawn_empty().id();
        let mut tick = |state, ms| {
            ambient.update(
                &mut world.commands(),
                site,
                state,
                Duration::from_millis(ms),
            );
            world.flush();
            (ambient.effects, ambient.sound)
        };
        let low = tick(State::Unpowered, 0);
        assert_eq!(low.0, None);
        assert_eq!(tick(State::Unpowered, 999), low);
        let off = tick(State::Unpowered, 1000);
        assert!(off.0.is_some());
        assert_eq!(off.1, low.1);
        assert_eq!(tick(State::Unpowered, 2000), off);
        let on = tick(State::Available, 2500);
        assert_ne!(on.0, off.0);
        assert_ne!(on.1, off.1);
        assert_eq!(tick(State::Available, 3500), on);
        let base = tick(State::PoweredBase, 3600);
        assert_ne!(base.0, on.0);
        assert_eq!(base.1, on.1);
        assert_eq!(tick(State::Empty, 4000).0, None);
        // One current loop, one arrival and one departure. Power alone
        // must not announce a relocation at occupied or empty sites.
        assert_eq!(
            world.query::<&audio::SoundRequest>().iter(&world).count(),
            3
        );
    }
}
