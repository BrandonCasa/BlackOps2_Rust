//! Window slots, board removal and animation-driven entry and reach attacks.

use super::{EnemyAnimation, EnemyDefinition, GameDefinition, ScriptMotion, Zombie};
use crate::{
    barriers::{BarrierActorClip, BarrierDefinition, Barriers},
    damage::DamageQueue,
    gameplay::Session,
    origins::{AnimationRootMotion, ContentId},
};
use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Waiting,
    Taunt,
    Reach(Entity),
    Enter,
}

pub(super) struct BarrierAnimation {
    barrier: ContentId,
    action: Action,
    pub(super) clip: Arc<BarrierActorClip>,
    origin: Vec3,
    rotation: Quat,
}

pub(super) struct BoardTear {
    pub(super) barrier: ContentId,
    board: usize,
    slot: usize,
    phase: TearPhase,
}

#[derive(PartialEq)]
enum TearPhase {
    Grab,
    Pull,
    Destroyed,
}
impl BoardTear {
    fn new(barrier: ContentId, board: usize, slot: usize) -> Self {
        Self {
            barrier,
            board,
            slot,
            phase: TearPhase::Grab,
        }
    }
    pub(super) fn clip_name<'a>(&self, game: &'a GameDefinition, crawler: bool) -> Option<&'a str> {
        let window = game.content.barrier(&self.barrier)?;
        let attack = window.boards[self.board].attack(self.slot, crawler);
        Some(if self.phase == TearPhase::Grab {
            &attack.grab_clip
        } else {
            &attack.tear_clip
        })
    }
}

impl Zombie {
    pub(crate) fn barrier_vocal(&self) -> Option<&'static str> {
        let ScriptMotion::Window(motion) = &self.motion else {
            return None;
        };
        match motion.action {
            Action::Enter => None,
            Action::Reach(_) => Some("attack"),
            Action::Waiting | Action::Taunt => Some("taunt"),
        }
    }

    fn barrier_behavior(
        &mut self,
        window: &BarrierDefinition,
        slot: Option<usize>,
        target: Option<Entity>,
        pose: &Transform,
        session: &mut Session,
    ) -> bool {
        if self.crawler {
            return false;
        }
        let reach = slot
            .zip(target)
            .zip(window.reach_through.as_ref())
            .filter(|(_, action)| action.frequency >= session.random() % 100)
            .and_then(|((slot, player), action)| {
                action
                    .reach_clip(slot, session.random())
                    .map(|clip| (Action::Reach(player), clip))
            });
        let selected = reach.or_else(|| {
            let taunt = window.taunt.as_ref()?;
            if taunt.frequency < session.random() % 100 {
                return None;
            }
            let clip = session.draw(&taunt.clips)?;
            Some((
                if slot.is_none() {
                    Action::Waiting
                } else {
                    Action::Taunt
                },
                clip,
            ))
        });
        let Some((action, clip)) = selected else {
            return false;
        };
        self.transition(EnemyAnimation::Tear);
        self.elapsed = 0.;
        self.next_hit = 0;
        self.animation_sequence = self.animation_sequence.wrapping_add(1);
        self.motion = ScriptMotion::Window(BarrierAnimation {
            barrier: window.id.clone(),
            action,
            clip: clip.clone(),
            origin: pose.translation,
            rotation: pose.rotation,
        });
        true
    }

    fn finish_window(&mut self, next: ScriptMotion) {
        self.motion = next;
        self.transition(EnemyAnimation::Idle);
        self.navigation = 0.;
    }
}

// Player feet and slot positions are in world space. Clips are authored
// relative to the barrier for boards and entry, and the actor for a taunt.
pub(super) struct WindowStep<'a> {
    pub actor: Entity,
    pub half_height: f32,
    pub player: Option<(Entity, Vec3)>,
    pub game: &'a GameDefinition,
    pub enemy: &'a EnemyDefinition,
    pub barriers: &'a mut Barriers,
    pub session: &'a mut Session,
}

pub(super) enum Approach {
    Busy,
    WalkTo(Vec3),
    Clear,
}

fn sample_motion(
    pose: &mut Transform,
    motion: &AnimationRootMotion,
    elapsed: f32,
    origin: Vec3,
    rotation: Quat,
    relative: bool,
) {
    let initial = if relative {
        Vec3::from_array(motion.translation_at(0.))
    } else {
        Vec3::ZERO
    };
    pose.translation =
        origin + rotation * (Vec3::from_array(motion.translation_at(elapsed)) - initial);
    pose.rotation = rotation
        * Quat::from_array(motion.rotation_at(elapsed))
        * Quat::from_array(motion.rotation_at(0.)).inverse();
}

impl WindowStep<'_> {
    fn target(&self, window: &BarrierDefinition, pose: &Transform) -> Option<Entity> {
        let (target, player) = self.player?;
        let attack = window.reach_through.as_ref()?;
        ((player - pose.translation).xz().length_squared() <= attack.range.powi(2))
            .then_some(target)
    }

    /// True if an existing window action consumed this simulation tick.
    pub fn advance(
        &mut self,
        zombie: &mut Zombie,
        pose: &mut Transform,
        melee_disabled: bool,
        commands: &mut Commands,
        impacts: &mut DamageQueue,
    ) -> bool {
        if let ScriptMotion::AfterBoard(ref id, slot) = zombie.motion {
            let window = self.game.content.barrier(id);
            zombie.motion = ScriptMotion::Free;
            return window.is_some_and(|window| {
                zombie.barrier_behavior(
                    window,
                    Some(slot),
                    self.target(window, pose),
                    pose,
                    self.session,
                )
            });
        }
        if let ScriptMotion::Window(action) = &mut zombie.motion
            && action.action == Action::Waiting
            && zombie.barrier_wait <= 0.
            && let Some(window) = self.game.content.barrier(&action.barrier)
        {
            zombie.barrier_wait = 0.5;
            if self
                .barriers
                .slot(&action.barrier, self.actor, self.session.random())
                .is_some()
            {
                action.action = Action::Taunt;
                zombie.barrier_wait = 0.;
            } else if zombie.barrier_behavior(window, None, None, pose, self.session) {
                return true;
            }
        }
        if matches!(
            zombie.motion,
            ScriptMotion::Window(_) | ScriptMotion::Board(_)
        ) {
            zombie.motion_clip = zombie
                .motion
                .clip_name(self.enemy, self.game, zombie.crawler)
                .and_then(|name| zombie.named_clip_index(self.enemy, self.game, name));
        }
        if let ScriptMotion::Window(action) = &zombie.motion {
            let Some(window) = self.game.content.barrier(&action.barrier) else {
                return true;
            };
            let enter = action.action == Action::Enter;
            let elapsed = zombie.elapsed.min(action.clip.seconds);
            if let Some(motion) = &action.clip.motion {
                sample_motion(
                    pose,
                    motion,
                    elapsed,
                    action.origin,
                    action.rotation,
                    !enter,
                );
            }
            let hits = &action.clip.hits;
            while zombie.next_hit < hits.len() && elapsed >= hits[zombie.next_hit] {
                zombie.next_hit += 1;
                if let Action::Reach(target) = action.action
                    && let Some((player, feet)) = self.player
                    && target == player
                    && !melee_disabled
                    && let Some(attack) = &window.reach_through
                    && attack.hits_through(
                        feet,
                        pose.translation - Vec3::Y * self.half_height,
                        Vec3::from_array(window.repair_origin),
                    )
                {
                    impacts
                        .0
                        .push(zombie.melee_hit(self.actor, target, self.enemy.damage));
                }
            }
            if elapsed >= action.clip.seconds {
                if enter {
                    zombie.source_entrance = None;
                    commands.entity(self.actor).remove::<ColliderDisabled>();
                } else {
                    pose.translation = action.origin;
                }
                zombie.finish_window(ScriptMotion::Free);
            }
            zombie.velocity = Vec3::ZERO;
            return true;
        }
        let ScriptMotion::Board(tear) = &mut zombie.motion else {
            return false;
        };
        let Some(window) = self.game.content.barrier(&tear.barrier) else {
            return true;
        };
        let board = window.boards[tear.board].attack(tear.slot, zombie.crawler);
        let grabbing = tear.phase == TearPhase::Grab;
        if let Some(placement) = self.game.content.placement(&window.placement) {
            let motion = if grabbing {
                &board.grab_motion
            } else {
                &board.tear_motion
            };
            sample_motion(
                pose,
                motion,
                zombie.elapsed,
                Vec3::from_array(placement.position) + Vec3::Y * self.half_height,
                Quat::from_rotation_y(placement.yaw),
                false,
            );
        }
        if grabbing {
            if zombie.elapsed >= board.grab_seconds {
                self.barriers
                    .begin_pull(&tear.barrier, tear.board, self.actor);
                tear.phase = TearPhase::Pull;
                zombie.elapsed = 0.;
            }
        } else {
            if tear.phase == TearPhase::Pull && zombie.elapsed >= board.destroy_seconds {
                self.barriers.destroy(&tear.barrier, tear.board, self.actor);
                tear.phase = TearPhase::Destroyed;
            }
            if zombie.elapsed >= board.tear_seconds {
                let next = ScriptMotion::AfterBoard(tear.barrier.clone(), tear.slot);
                zombie.finish_window(next);
            }
        }
        zombie.velocity = Vec3::ZERO;
        true
    }

    pub fn approach(
        &mut self,
        zombie: &mut Zombie,
        pose: &mut Transform,
        window: &BarrierDefinition,
        direction: Vec3,
        commands: &mut Commands,
    ) -> Approach {
        if zombie.barrier_wait > 0. {
            return Approach::Busy;
        }
        let slot = self.barriers.held_slot(&window.id, self.actor).or_else(|| {
            self.barriers
                .slot(&window.id, self.actor, self.session.random())
        });
        let Some(slot) = slot else {
            zombie.velocity = Vec3::ZERO;
            zombie.barrier_wait = 0.5;
            if !zombie.barrier_behavior(window, None, None, pose, self.session) {
                zombie.transition(EnemyAnimation::Idle);
            }
            return Approach::Busy;
        };
        let Some(spot) = self.barriers.attack_spot(&window.id, slot) else {
            return Approach::Busy;
        };
        let height = Vec3::Y * self.half_height;
        // Feet can be above the slot, so the goal radius is planar.
        let delta = spot - (pose.translation - height);
        if delta.xz().length_squared() > (2. * 0.0254_f32).powi(2)
            || delta.y.abs() > self.game.tuning.step_height
        {
            return Approach::WalkTo(spot + height);
        }
        if self.barriers.obstructed(&window.id) {
            zombie.velocity = Vec3::ZERO;
            if let Some((board, slot)) =
                self.barriers
                    .claim(&window.id, self.actor, self.session.random())
            {
                zombie.motion = ScriptMotion::Board(BoardTear::new(window.id.clone(), board, slot));
                zombie.transition(EnemyAnimation::Tear);
                if let Some(placement) = self.game.content.placement(&window.placement) {
                    let grab = &window.boards[board]
                        .attack(slot, zombie.crawler)
                        .grab_motion;
                    pose.rotation = Quat::from_rotation_y(placement.yaw);
                    pose.translation = Vec3::from_array(placement.position)
                        + height
                        + pose.rotation * Vec3::from_array(grab.translation_at(0.));
                } else {
                    pose.rotation = Quat::from_rotation_y((-direction.z).atan2(direction.x));
                }
            } else {
                zombie.barrier_wait = 0.1;
                if !zombie.barrier_behavior(
                    window,
                    Some(slot),
                    self.target(window, pose),
                    pose,
                    self.session,
                ) {
                    zombie.transition(EnemyAnimation::Idle);
                }
            }
            return Approach::Busy;
        }
        // An open window no longer owns the attack slot. Missing gait/slot
        // variants use the same navigation link as a window without entry clips.
        self.barriers.release(self.actor);
        let Some(placement) = self.game.content.placement(&window.placement) else {
            return Approach::Clear;
        };
        let Some(clip) = window.enter.as_ref().and_then(|_| {
            window.entry_clip(zombie.gait, slot, zombie.crawler, self.session.random())
        }) else {
            return Approach::Clear;
        };
        zombie.transition(EnemyAnimation::Traverse);
        zombie.elapsed = 0.;
        zombie.motion = ScriptMotion::Window(BarrierAnimation {
            barrier: window.id.clone(),
            action: Action::Enter,
            clip: clip.clone(),
            origin: Vec3::from_array(placement.position) + height,
            rotation: Quat::from_rotation_y(placement.yaw),
        });
        zombie.velocity = Vec3::ZERO;
        commands.entity(self.actor).insert(ColliderDisabled);
        Approach::Busy
    }
}

#[cfg(test)]
mod tests;
