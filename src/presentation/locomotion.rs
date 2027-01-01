use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::GameStep,
    input::GameInput,
    life::{LifeState, Vitality},
    movement::Mobility,
    origins::content::{WeaponAnimation, WeaponDefinition, WeaponId},
    player::{Player, TickActions},
    weapons::{WeaponAction, WeaponInventory, WeaponSignal},
};
use bevy::prelude::*;

#[derive(Component, Default)]
pub(crate) struct WeaponLocomotion {
    weapon: Option<WeaponId>,
    motion: MovementClock,
    diving: bool,
    landed: bool,
    queued_fire: [bool; 2],
}

/// The same weapon timings drive solo, co-op and multiplayer, even when
/// the source animation is much longer than the configured action.
#[derive(Default)]
pub(crate) struct MovementClock {
    pub(crate) phase: Option<WeaponAnimation>,
    pub(crate) elapsed: f32,
    pub(crate) duration: f32,
}

impl MovementClock {
    fn start(&mut self, phase: WeaponAnimation, duration: f32) {
        self.phase = Some(phase);
        self.elapsed = 0.;
        self.duration = duration;
    }

    fn finished(&self) -> bool {
        // Summing 60 Hz ticks can put a 200 ms transition just short of its end.
        self.elapsed + 1e-6 >= self.duration
    }

    fn cycle(&mut self, phase: WeaponAnimation, duration: f32) {
        self.elapsed = (self.elapsed - self.duration).max(0.);
        self.phase = Some(phase);
        self.duration = duration;
    }

    pub(crate) fn advance_ground(
        &mut self,
        sprinting: bool,
        crawl: Vec2,
        firing: bool,
        sprint_seconds: [f32; 3],
        crawl_seconds: [f32; 7],
    ) {
        use WeaponAnimation::*;
        if sprinting {
            if !matches!(self.phase, Some(SprintEnter | SprintLoop)) {
                self.start(SprintEnter, sprint_seconds[0]);
            }
            if self.phase == Some(SprintEnter) && self.finished() {
                self.cycle(SprintLoop, sprint_seconds[1]);
            }
            return;
        }
        if matches!(self.phase, Some(SprintEnter | SprintLoop)) {
            self.start(SprintLeave, sprint_seconds[2]);
        }
        if matches!(self.phase, Some(SprintLeave | ProneLeave)) {
            if !self.finished() {
                return;
            }
            self.phase = None;
        }
        if crawl != Vec2::ZERO {
            let (phase, index) = direction(crawl);
            if self.phase.is_none() {
                self.start(ProneEnter, crawl_seconds[0]);
            }
            if self.phase == Some(ProneEnter) {
                if self.finished() {
                    self.cycle(phase, crawl_seconds[index]);
                }
            } else if self.phase != Some(phase) {
                self.start(phase, crawl_seconds[index]);
            }
        } else if self.phase.is_some() {
            self.start(ProneLeave, crawl_seconds[if firing { 6 } else { 5 }]);
        }
    }
}

impl WeaponLocomotion {
    pub(crate) fn sample(
        &self,
        weapon: &WeaponDefinition,
        empty: bool,
    ) -> Option<(WeaponAnimation, f32, f32, bool)> {
        let phase = self.motion.phase?;
        let action = if empty {
            match phase {
                WeaponAnimation::ProneEnter => WeaponAnimation::ProneEnterEmpty,
                WeaponAnimation::ProneLoop => WeaponAnimation::ProneLoopEmpty,
                WeaponAnimation::ProneBack => WeaponAnimation::ProneBackEmpty,
                WeaponAnimation::ProneRight => WeaponAnimation::ProneRightEmpty,
                WeaponAnimation::ProneLeft => WeaponAnimation::ProneLeftEmpty,
                WeaponAnimation::ProneLeave => WeaponAnimation::ProneLeaveEmpty,
                WeaponAnimation::DiveEnter => WeaponAnimation::DiveEnterEmpty,
                WeaponAnimation::DiveLoop => WeaponAnimation::DiveLoopEmpty,
                WeaponAnimation::DiveLeave => WeaponAnimation::DiveLeaveEmpty,
                WeaponAnimation::SprintEnter => WeaponAnimation::SprintEnterEmpty,
                WeaponAnimation::SprintLoop => WeaponAnimation::SprintLoopEmpty,
                WeaponAnimation::SprintLeave => WeaponAnimation::SprintLeaveEmpty,
                _ => phase,
            }
        } else {
            phase
        };
        let action = if weapon.animation_actions.contains_key(&action) {
            action
        } else if weapon.animation_actions.contains_key(&phase) {
            phase
        } else {
            return None;
        };
        let looping = matches!(
            phase,
            WeaponAnimation::ProneLoop
                | WeaponAnimation::ProneBack
                | WeaponAnimation::ProneRight
                | WeaponAnimation::ProneLeft
                | WeaponAnimation::DiveLoop
                | WeaponAnimation::SprintLoop
        );
        Some((action, self.motion.elapsed, self.motion.duration, looping))
    }
}

pub(crate) fn install(app: &mut App) {
    app.register_required_components::<Player, WeaponLocomotion>()
        .add_systems(
            FixedUpdate,
            update
                .after(GameStep::Movement)
                .before(GameStep::Interactions)
                .run_if(in_state(GameState::Playing)),
        );
}

fn direction(input: Vec2) -> (WeaponAnimation, usize) {
    if input.y * input.y * 4. > input.x * input.x {
        if input.y > 0. {
            (WeaponAnimation::ProneLoop, 1)
        } else {
            (WeaponAnimation::ProneBack, 2)
        }
    } else if input.x > 0. {
        (WeaponAnimation::ProneRight, 3)
    } else {
        (WeaponAnimation::ProneLeft, 4)
    }
}

fn interrupts_movement(
    actions: &TickActions,
    sprinting: bool,
    inventory: &WeaponInventory,
    weapon: &WeaponDefinition,
) -> bool {
    let switching = (actions.cycle_weapon || actions.weapon_slot.is_some())
        && inventory.owned().any(|(slot, _)| {
            slot != inventory.active_slot()
                && actions.weapon_slot.is_none_or(|selected| selected == slot)
        });
    // A full pistol stays free to fire while its partner reloads, so it
    // still needs to finish raising out of sprint or crawl.
    let reloading = actions.reload
        && !sprinting
        && inventory.reserve(weapon) > 0
        && inventory.active().is_some_and(|gun| {
            gun.magazine < weapon.magazine
                && gun.left_magazine.is_none_or(|left| left < weapon.magazine)
        });
    actions.melee || switching || reloading
}

#[test]
fn ignored_weapon_inputs_keep_the_sprint_and_crawl_exit_delay() {
    let weapons = crate::test_support::weapons();
    let dual = crate::test_support::weapon("weapon.fivesevendw_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(dual).unwrap();
    let interrupts = |actions: &TickActions, inventory: &WeaponInventory| {
        interrupts_movement(actions, false, inventory, dual)
    };
    let mut input = TickActions {
        fire: true,
        cycle_weapon: true,
        ..default()
    };
    assert!(!interrupts(&input, &inventory));
    for slot in 0..3 {
        input.weapon_slot = Some(slot);
        assert!(!interrupts(&input, &inventory));
    }
    inventory
        .grant(crate::test_support::weapon("weapon.ak74u_zm"))
        .unwrap();
    assert!(!interrupts(&input, &inventory));
    input.weapon_slot = None;
    assert!(interrupts(&input, &inventory));
    input.cycle_weapon = false;
    input.reload = true;
    assert!(!interrupts(&input, &inventory));
    for left in [false, true] {
        let mut guns = inventory.clone();
        let shot = |left: bool| crate::weapons::WeaponIntent {
            pressed: !left,
            secondary_pressed: left,
            ..default()
        };
        guns.tick(0., shot(left), weapons);
        guns.tick(dual.fire_interval, default(), weapons);
        input.fire = left;
        input.secondary_fire = !left;
        assert!(!interrupts(&input, &guns));
        guns.tick(0., shot(!left), weapons);
        assert!(interrupts(&input, &guns));
    }
}

fn update(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    input: Res<GameInput>,
    mut actions: ResMut<TickActions>,
    mut players: Query<(
        &Player,
        &Vitality,
        &Mobility,
        &crate::movement::SprintState,
        &WeaponInventory,
        &crate::equipment::GrenadeInventory,
        &crate::equipment::TacticalInventory,
        &crate::mines::MineInventory,
        Option<&crate::perks::PerkDrinking>,
        Has<crate::actions::HandReservation>,
        &mut WeaponLocomotion,
    )>,
) {
    let Ok((
        player,
        life,
        mobility,
        sprint,
        inventory,
        lethal,
        tactical,
        mines,
        drinking,
        reserved,
        mut state,
    )) = players.single_mut()
    else {
        return;
    };
    let Some(weapon) = inventory.definition(&game.content.weapons) else {
        *state = default();
        return;
    };
    if life.state() != LifeState::Standing
        || inventory.action != WeaponAction::Ready && !actions.sprint
        || matches!(
            inventory.signal,
            WeaponSignal::Fire | WeaponSignal::Rechamber
        )
        || lethal.busy()
        || tactical.busy()
        || mines.busy()
        || drinking.is_some()
        || reserved
        || interrupts_movement(&actions, sprint.sprinting, inventory, weapon)
    {
        *state = default();
        return;
    }
    if state.weapon.as_ref() != Some(&weapon.id) {
        *state = WeaponLocomotion {
            weapon: Some(weapon.id.clone()),
            ..default()
        };
    }
    let state = &mut *state;
    let motion = &mut state.motion;
    motion.elapsed += time.delta_secs();
    let diving = mobility.dive.is_some();
    let landed = mobility.dive.is_some_and(|d| d.slide_remaining.is_some());
    if diving && !state.diving {
        motion.start(WeaponAnimation::DiveEnter, weapon.mechanics.dive_seconds[0]);
    }
    if landed && !state.landed {
        motion.start(WeaponAnimation::DiveLeave, weapon.mechanics.dive_seconds[2]);
    } else if motion.phase == Some(WeaponAnimation::DiveEnter) && motion.finished() {
        motion.cycle(WeaponAnimation::DiveLoop, weapon.mechanics.dive_seconds[1]);
    } else if motion.phase == Some(WeaponAnimation::DiveLoop) && !diving {
        motion.start(WeaponAnimation::DiveLeave, weapon.mechanics.dive_seconds[2]);
    }
    state.diving = diving;
    state.landed = landed;
    if motion.phase == Some(WeaponAnimation::DiveLeave) && motion.finished() {
        motion.phase = None;
    }
    if matches!(
        motion.phase,
        Some(WeaponAnimation::DiveEnter | WeaponAnimation::DiveLoop | WeaponAnimation::DiveLeave)
    ) {
        actions.fire = false;
        actions.fire_held = false;
        actions.secondary_fire = false;
        actions.secondary_fire_held = false;
        actions.ads = false;
        return;
    }
    if mobility.busy() {
        motion.phase = None;
        return;
    }
    let firing = (actions.fire
        || actions.fire_held
        || actions.secondary_fire
        || actions.secondary_fire_held)
        && inventory
            .active()
            .is_some_and(|w| w.magazine > 0 || w.left_magazine.is_some_and(|n| n > 0));
    let crawl = if player.prone && !actions.ads && !firing {
        input.movement
    } else {
        Vec2::ZERO
    };
    motion.advance_ground(
        sprint.sprinting,
        crawl,
        firing,
        weapon.mechanics.sprint_seconds,
        weapon.mechanics.crawl_seconds,
    );
    match motion.phase {
        Some(WeaponAnimation::SprintEnter | WeaponAnimation::SprintLoop) => {
            state.queued_fire = [false; 2];
            return;
        }
        None => {
            actions.fire |= state.queued_fire[0] && input.fire_held;
            actions.secondary_fire |= state.queued_fire[1] && actions.secondary_fire_held;
            state.queued_fire = [false; 2];
            return;
        }
        Some(WeaponAnimation::SprintLeave | WeaponAnimation::ProneLeave) => {
            state.queued_fire[0] |= actions.fire;
            state.queued_fire[1] |= actions.secondary_fire;
        }
        _ => {}
    }
    actions.fire = false;
    actions.fire_held = false;
    actions.secondary_fire = false;
    actions.secondary_fire_held = false;
    if motion.phase != Some(WeaponAnimation::SprintLeave) {
        actions.ads = false;
    }
}
