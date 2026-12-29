//! State shared by the player and a Panzer during a claw attack.
use super::{CapturedByPanzer, GameDefinition, Panzer, PanzerPhase, Player, Vitality};
use crate::{
    crafting::BuildableInventory,
    environment::SceneSensors,
    movement::{Mobility, Stance, platforms::PlatformSupport},
    perks::PerkInventory,
};
use avian3d::prelude::*;
use bevy::{ecs::query::QueryData, prelude::*};

#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct Target {
    pub entity: Entity,
    pub body: &'static mut Player,
    pub pose: &'static mut Transform,
    collider: &'static Collider,
    pub health: &'static Vitality,
    pub captured: &'static mut CapturedByPanzer,
    pub shield: &'static mut BuildableInventory,
    pub perks: &'static PerkInventory,
    pub mobility: &'static mut Mobility,
    pub support: &'static PlatformSupport,
}

impl CapturedByPanzer {
    pub(super) fn detach(&mut self, actor: Entity) -> bool {
        self.0.take_if(|owner| *owner == actor).is_some()
    }
}

impl TargetItem<'_, '_> {
    pub fn feet(&self) -> Vec3 {
        self.pose.translation - Vec3::Y * self.body.height * 0.5
    }

    pub fn damage_shield(&mut self, commands: &mut Commands, amount: u32) {
        if self.shield.shield_health > 0 {
            let broken = self.shield.damage_shield(amount);
            crate::actions::Rumble::shield(commands, self.feet(), broken);
        }
    }
    pub fn release(&mut self, actor: Entity, panzer: &mut Panzer) {
        self.captured.detach(actor);
        panzer.captured = None;
        panzer.firing = false;
        panzer.phase = PanzerPhase::Pursuit;
    }

    pub fn catch(
        &mut self,
        commands: &mut Commands,
        actor: Entity,
        delta: Vec3,
        game: &GameDefinition,
        slide: &MoveAndSlide,
        sensors: &SceneSensors,
    ) {
        let tuning = &game.tuning;
        if let Some(shape) = self.body.resize(
            &mut self.pose,
            tuning.radius,
            tuning.standing_height,
            slide,
            &crate::environment::player_solids(std::iter::once(self.entity).chain(sensors)),
        ) {
            commands.entity(self.entity).insert(shape);
        }
        // A low ceiling can prevent the player from standing up.
        if self.body.height == tuning.standing_height {
            self.body.prone = false;
            self.body.crouched = false;
            self.body.eye_height = tuning.eye_height;
            self.mobility.stance = Stance::Standing;
            self.mobility.stance_eye = default();
        }
        self.body.yaw = delta.x.atan2(delta.z);
        self.body.velocity = Vec3::ZERO;
        self.mobility.dive = None;
        self.captured.0 = Some(actor);
    }

    pub fn pull(
        &mut self,
        actor: Entity,
        delta: Vec3,
        duration: std::time::Duration,
        slide: &MoveAndSlide,
        sensors: &SceneSensors,
    ) {
        let result = slide.move_and_slide(
            self.collider,
            self.pose.translation,
            Quat::IDENTITY,
            (-delta).normalize_or_zero() * super::PULL_SPEED,
            duration,
            &MoveAndSlideConfig::default(),
            &crate::environment::player_solids([self.entity, actor].into_iter().chain(sensors)),
            |_| MoveAndSlideHitResponse::Accept,
        );
        self.pose.translation = result.position;
        self.body.velocity = Vec3::ZERO;
    }
}

#[test]
fn another_panzer_cannot_steal_or_clear_a_capture() {
    let mut world = World::new();
    let one = world.spawn_empty().id();
    let two = world.spawn_empty().id();
    let mut capture = CapturedByPanzer(Some(one));
    assert!(!capture.detach(two));
    assert_eq!(capture.0, Some(one));
    assert!(capture.detach(one));
    assert_eq!(capture.0, None);
    assert!(!capture.detach(one));
}
