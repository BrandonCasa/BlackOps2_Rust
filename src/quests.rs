use crate::{
    GameState,
    audio::{SoundSource, emit},
    frontend::Difficulty,
    gameplay::{GameStep, SessionEntity},
    native_fx, rituals, session,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
pub enum QuestStage {
    #[default]
    UpgradeStaffs,
    PlaceStaffs,
    BreakSeal,
    PanzerEncounter,
    RecoverDrone,
    UpgradeFists,
    Finale,
    Complete,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
pub enum Element {
    Fire,
    Ice,
    Wind,
    Lightning,
}

#[derive(Default, Resource)]
pub struct MainQuest {
    pub enabled: bool,
    pub stage: QuestStage,
    pub upgraded: BTreeSet<Element>,
    pub placed: BTreeSet<Element>,
    ready: bool,
    window: f32,
}

impl MainQuest {
    pub fn reset(difficulty: Difficulty) -> Self {
        Self {
            enabled: difficulty.quests_enabled(),
            ..Self::default()
        }
    }
    pub(crate) fn update_prerequisites(&mut self, staffs_crafted: bool, generators_powered: bool) {
        if self.enabled && generators_powered && staffs_crafted {
            self.ready = true
        }
    }
    pub fn transition(&mut self, expected: QuestStage, next: QuestStage) -> bool {
        // Stages are declared in their only legal progression order.
        if self.stage != expected
            || !self.enabled
            || next as usize != expected as usize + 1
            || (!self.ready && expected == QuestStage::UpgradeStaffs)
        {
            return false;
        }
        self.window = 0.;
        self.stage = next;
        true
    }
    pub fn authorize_strike(&mut self) -> bool {
        let allowed = self.enabled && matches!(self.stage, QuestStage::BreakSeal);
        if allowed {
            self.window = 25.
        }
        allowed
    }
    pub fn strike_authorized(&self) -> bool {
        self.window > 0. && self.enabled && matches!(self.stage, QuestStage::BreakSeal)
    }
}

#[derive(Component)]
pub struct SoulCollector {
    pub radius: f32,
    pub collected: u32,
    pub required: u32,
    pub active: bool,
    pub ordinary_only: bool,
}

#[derive(Clone, Copy, Message)]
pub struct SoulCollected {
    pub collector: Entity,
    pub enemy: Entity,
    pub player: Entity,
    pub completed: bool,
}

#[derive(Component)]
struct Flight {
    start: Vec3,
    end: Vec3,
    wait: f32,
    time: f32,
    length: f32,
    trail: Option<Entity>,
    done: bool,
}
pub(crate) fn soul_effect(
    commands: &mut Commands,
    from: Vec3,
    to: Vec3,
    delay: f32,
    duration: f32,
) {
    commands.spawn((
        Flight {
            start: from,
            end: to,
            wait: delay,
            time: 0.,
            length: duration,
            trail: None,
            done: false,
        },
        SessionEntity,
        Transform::from_translation(from),
    ));
}

fn animate(
    mut c: Commands,
    clock: Res<Time<Fixed>>,
    mut q: Query<(Entity, &mut Flight, &mut Transform)>,
) {
    let dt = clock.delta_secs();
    for (id, mut f, mut pose) in &mut q {
        f.wait -= dt;
        if f.wait > 0. {
            continue;
        }
        if !f.done && f.trail.is_none() {
            f.trail = Some(native_fx::attach(
                &mut c,
                "weapon/zmb_staff/fx_zmb_staff_charge_souls",
                id,
                Transform::IDENTITY,
            ));
            emit(
                &mut c,
                "zmb_squest_charge_soul_leave",
                SoundSource::attached(id),
            );
        }
        f.time += dt;
        pose.translation = f.start.lerp(f.end, (f.time / f.length).clamp(0., 1.));
        if f.time >= f.length && !f.done {
            f.done = true;
            if let Some(id) = f.trail.take() {
                c.entity(id).try_despawn();
            }
            native_fx::emit(
                &mut c,
                "weapon/zmb_staff/fx_zmb_staff_charge",
                Transform::from_translation(f.end),
            );
            emit(
                &mut c,
                "zmb_squest_charge_soul_impact",
                SoundSource::World(f.end),
            );
        }
        if f.time >= f.length + 0.3 {
            c.entity(id).despawn();
        }
    }
}
pub struct QuestPlugin;
impl Plugin for QuestPlugin {
    fn build(&self, a: &mut App) {
        a.init_resource::<MainQuest>()
            .add_message::<SoulCollected>()
            .add_systems(session::SessionTeardown, session::clear::<SoulCollected>)
            .add_systems(
                OnEnter(GameState::StartingSession),
                reset.in_set(session::SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                (
                    animate.in_set(GameStep::Rewards),
                    countdown.before(crate::rounds::advance),
                    souls
                        .after(rituals::track)
                        .after(crate::damage::reward_deaths)
                        .in_set(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn reset(mut q: ResMut<MainQuest>, d: Res<Difficulty>) {
    *q = MainQuest::reset(*d)
}

fn countdown(mut q: ResMut<MainQuest>, t: Res<Time<Fixed>>) {
    q.window = (q.window - t.delta_secs()).max(0.)
}

use crate::{
    environment::triggers::{MapTrigger, TRIGGER_LAYER, TriggerState},
    rounds::PopulationKind,
};
pub(crate) fn souls(
    mut c: Commands,
    mut events: MessageReader<crate::damage::EnemyDeath>,
    targets: Query<(&Transform, &Collider, &PopulationKind)>,
    mut sinks: Query<(Entity, &Transform, &mut SoulCollector)>,
    mut out: MessageWriter<SoulCollected>,
    q: Res<MainQuest>,
    staff: Res<crate::staff_upgrades::StaffUpgrades>,
    mut ending: ResMut<crate::finale::Finale>,
    mut state: ResMut<rituals::Rituals>,
    space: SpatialQuery,
    data: Res<crate::assets::GameDefinition>,
    zones: Query<(&MapTrigger, &TriggerState)>,
    mut chests: Query<(Entity, &rituals::SoulChest, &mut rituals::SoulBoxGlow)>,
) {
    for event in events.read() {
        let hit = &event.0.impact;
        if !event.0.can_supply_soul() {
            continue;
        }
        let Ok((t, hull, pop)) = targets.get(hit.target) else {
            continue;
        };
        if ending.collect_soul(&mut c, &q, &staff, t.translation) {
            continue;
        }
        if state.chests < 4 {
            let overlaps = space.shape_intersections(
                hull,
                t.translation,
                t.rotation,
                &SpatialQueryFilter::from_mask(TRIGGER_LAYER),
            );
            if rituals::collect_soul(&mut c, &mut state, t, &overlaps, &zones, &data, &mut chests) {
                continue;
            }
        }
        let mut best = None;
        let mut limit = f32::INFINITY;
        for (id, at, s) in &sinks {
            if !s.active
                || s.required <= s.collected
                || (s.ordinary_only && *pop != PopulationKind::Ordinary)
            {
                continue;
            }
            let d = t.translation.xz().distance_squared(at.translation.xz());
            if d <= s.radius * s.radius && (best.is_none() || d < limit) {
                best = Some(id);
                limit = d
            }
        }
        let Some(collector) = best else { continue };
        let (_, _, mut s) = sinks.get_mut(collector).unwrap();
        s.collected += 1;
        let completed = s.collected == s.required;
        s.active = !completed;
        out.write(SoulCollected {
            collector,
            enemy: hit.target,
            player: hit.attacker,
            completed,
        });
    }
}
