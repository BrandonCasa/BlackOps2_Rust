use crate::animation::BlendGraphHandle;
use crate::assets::ModelLoad::RetainMaterials;
use crate::gameplay::random::NativeRandom;
use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Session, SessionEntity},
    origins::{ContentId, PlacementId},
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

pub type BarrierClips = Vec<Arc<BarrierActorClip>>;

#[derive(Clone, Deserialize)]
pub struct BarrierDefinition {
    pub id: ContentId,
    pub placement: PlacementId,
    pub entry: ContentId,
    pub exit: ContentId,
    pub initially_open: bool,
    pub attack_spacing: f32,
    pub attack_yaw: f32,
    pub boards: Vec<BoardDefinition>,
    pub audio: BarrierAudioDefinition,
    pub repair_quake: Option<RepairQuakeDefinition>,
    pub repair_origin: [f32; 3],
    pub repair_yaw: f32,
    pub repair_radius: f32,
    pub repair_height: f32,
    pub repair_interval: f32,
    pub repair_points: u32,
    pub taunt: Option<Arc<BarrierActorAction>>,
    pub reach_through: Option<Arc<BarrierActorAction>>,
    pub enter: Option<Arc<BarrierEntryDefinition>>,
}
#[derive(Clone, Deserialize)]
pub struct BarrierEntryDefinition {
    pub standing: BTreeMap<String, BarrierClips>,
    pub crawler: BTreeMap<String, BarrierClips>,
}
#[derive(Clone, Deserialize)]
pub struct BarrierActorAction {
    pub frequency: u32,
    pub range: f32,
    pub clips: BarrierClips,
}
impl BarrierActorAction {
    pub(crate) fn reach_clip(&self, slot: usize, random: u32) -> Option<&Arc<BarrierActorClip>> {
        if slot == 0 {
            self.clips.get(random as usize % self.clips.len().max(1))
        } else {
            self.clips.get(slot - 1)
        }
    }
    pub(crate) fn hits_through(&self, player: Vec3, actor: Vec3, trigger: Vec3) -> bool {
        let actor_delta = player - actor;
        let trigger_delta = player - trigger;
        actor_delta.xz().length_squared() < self.range.powi(2)
            && actor_delta.y.abs() < self.range
            && trigger_delta.xz().length_squared() < (51. * 0.0254_f32).powi(2)
            && trigger_delta.y.abs() < 51. * 0.0254
    }
}
#[derive(Clone, Deserialize)]
pub struct BarrierActorClip {
    pub name: String,
    pub seconds: f32,
    pub hits: Vec<f32>,
    pub motion: Option<crate::origins::content::AnimationRootMotion>,
}
impl BarrierDefinition {
    pub(crate) fn entry_clip(
        &self,
        gait: crate::rounds::Gait,
        slot: usize,
        crawler: bool,
        random: u32,
    ) -> Option<&Arc<BarrierActorClip>> {
        let entry = self.enter.as_ref()?;
        let gait = match gait {
            crate::rounds::Gait::Walk => "walk",
            crate::rounds::Gait::Run => "run",
            crate::rounds::Gait::Sprint => "sprint",
        };
        let slot = ["m", "r", "l"].get(slot)?;
        let clips = if crawler {
            &entry.crawler
        } else {
            &entry.standing
        };
        let clips = clips.get(&format!("barrier_{gait}_{slot}"))?;
        clips.get(random as usize % clips.len().max(1))
    }
}
#[derive(Clone, Deserialize)]
pub struct BoardDefinition {
    pub presentation: ContentId,
    pub repair: ContentId,
    pub pull: ContentId,
    pub repair_seconds: f32,
    pub pull_seconds: f32,
    pub collision: Vec<crate::environment::brushes::TriangleShape>,
    pub attacks: [BoardAttackDefinition; 3],
    pub audio: BoardAudioDefinition,
    pub repair_effects: [Option<BoardRepairEffect>; 2],
}

#[derive(Clone, Deserialize)]
pub struct BoardRepairEffect {
    pub name: String,
    pub offset: [f32; 3],
}

#[derive(Clone, Deserialize)]
pub struct RepairQuakeDefinition {
    pub scale: [f32; 2],
    pub duration: [f32; 2],
    pub radius: f32,
}

#[derive(Clone, Deserialize)]
pub struct BarrierAudioDefinition {
    pub repair: [Option<String>; 2],
    pub repair_delay: Option<f32>,
}

#[derive(Clone, Deserialize)]
pub struct BoardAudioDefinition {
    pub opening: Option<String>,
    pub hover: Option<String>,
    pub repeat_pause: Option<[f32; 2]>,
    pub effect_delay: [f32; 2],
}
impl BoardDefinition {
    pub(crate) fn attack(&self, slot: usize, crawler: bool) -> &BoardAttackDefinition {
        let attack = &self.attacks[slot];
        if crawler {
            attack.crawler.as_deref().unwrap_or(attack)
        } else {
            attack
        }
    }
    pub fn collider(&self) -> Option<Collider> {
        crate::environment::brushes::compound(&[], &self.collision)
    }
}
#[derive(Clone, Deserialize)]
pub struct BoardAttackDefinition {
    pub grab_seconds: f32,
    pub tear_seconds: f32,
    pub destroy_seconds: f32,
    pub grab_clip: String,
    pub tear_clip: String,
    pub grab_motion: crate::origins::content::AnimationRootMotion,
    pub tear_motion: crate::origins::content::AnimationRootMotion,
    pub crawler: Option<Box<BoardAttackDefinition>>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoardState {
    Closed,
    Reserved(Entity),
    Pulling(Entity, f32),
    Opening(f32),
    Missing,
    Closing(f32),
}
pub(crate) struct BarrierWindow {
    pub boards: Vec<BoardState>,
    // Reserve each approach until the actor enters or leaves, even while
    // walking back to a window after pulling the last board.
    owners: [Option<Entity>; 3],
    attack_spots: [Vec3; 3],
    repair: Option<(Entity, f32)>,
}

impl BarrierWindow {
    pub(crate) fn new(boards: Vec<BoardState>, attack_spots: [Vec3; 3]) -> Self {
        Self {
            boards,
            attack_spots,
            owners: [None; 3],
            repair: None,
        }
    }

    pub(crate) fn close_one(&mut self, session: &mut Session) -> Option<usize> {
        let missing = self
            .boards
            .iter()
            .enumerate()
            .filter_map(|(i, state)| (*state == BoardState::Missing).then_some(i));
        let index = session.choose(missing)?;
        self.boards[index] = BoardState::Closing(0.);
        Some(index)
    }

    fn advance(
        &mut self,
        definition: &BarrierDefinition,
        dt: f32,
        alive: impl Fn(Entity) -> bool,
    ) -> Option<Entity> {
        for slot in &mut self.owners {
            if slot.is_some_and(|owner| !alive(owner)) {
                *slot = None;
            }
        }
        for (state, board) in self.boards.iter_mut().zip(&definition.boards) {
            *state = match *state {
                BoardState::Reserved(owner) | BoardState::Pulling(owner, _) if !alive(owner) => {
                    BoardState::Closed
                }
                BoardState::Pulling(owner, age) => BoardState::Pulling(owner, age + dt),
                BoardState::Opening(age) if age + dt >= board.pull_seconds => BoardState::Missing,
                BoardState::Opening(age) => BoardState::Opening(age + dt),
                BoardState::Closing(age) if age + dt >= board.repair_seconds => BoardState::Closed,
                BoardState::Closing(age) => BoardState::Closing(age + dt),
                other => other,
            };
        }
        let (repairer, elapsed) = self.repair.as_mut()?;
        *elapsed += dt;
        if *elapsed < definition.repair_interval {
            return None;
        }
        let repairer = *repairer;
        self.repair = None;
        Some(repairer)
    }
}

#[derive(Resource, Default)]
pub struct Barriers {
    pub(crate) windows: BTreeMap<ContentId, BarrierWindow>,
    reward_counter: u32,
    // Audio and camera shake share a source RNG. Keep authored window order
    // independent of the order in which Bevy stores the trigger entities.
    feedback_order: Vec<(usize, Entity)>,
    audio_random: NativeRandom,
    quakes: RepairQuakes,
    round: u32,
    use_poll: f32,
    use_ticks: u32,
}
impl Barriers {
    pub(crate) fn attack_spot(&self, id: &ContentId, slot: usize) -> Option<Vec3> {
        self.windows.get(id)?.attack_spots.get(slot).copied()
    }
    pub fn update_use(&mut self, held: bool, continuing: bool, delta: f32) -> bool {
        if !held || !continuing {
            self.use_ticks = 0;
        }
        let polls = crate::gameplay::clock::advance(&mut self.use_poll, delta, 0.05);
        if held {
            self.use_ticks = self.use_ticks.saturating_add(polls);
        }
        // The first poll starts the hold. Require more than five full intervals.
        self.use_ticks > 6
    }
    pub fn use_progress(&self) -> f32 {
        self.use_ticks.saturating_sub(1) as f32 * 0.05
    }
    pub fn repairable(&self, id: &ContentId) -> bool {
        self.windows
            .get(id)
            .is_some_and(|window| window.boards.contains(&BoardState::Missing))
    }
    pub fn repair(
        &mut self,
        id: &ContentId,
        repairer: Entity,
        session: &mut Session,
    ) -> Option<usize> {
        let window = self.windows.get_mut(id)?;
        if window.repair.is_some() {
            return None;
        }
        let index = window.close_one(session)?;
        window.repair = Some((repairer, 0.));
        Some(index)
    }

    /// The bus and map share a round budget. Only the base points count
    /// towards the cap, and the repair reaching it earns nothing.
    pub(crate) fn award_repair(
        &mut self,
        session: &mut Session,
        base: u32,
        multiplier: u32,
    ) -> bool {
        if self.round != session.round {
            self.round = session.round;
            self.reward_counter = 0;
        }
        self.reward_counter = self.reward_counter.saturating_add(base);
        if self.reward_counter >= self.round.saturating_mul(50).min(500) {
            return false;
        }
        session.award(base.saturating_mul(multiplier));
        true
    }
    pub fn obstructed(&self, id: &ContentId) -> bool {
        self.windows.get(id).is_some_and(|window| {
            window
                .boards
                .iter()
                .any(|state| !matches!(state, BoardState::Missing | BoardState::Opening(_)))
        })
    }
    pub(crate) fn held_slot(&self, id: &ContentId, owner: Entity) -> Option<usize> {
        self.windows
            .get(id)?
            .owners
            .iter()
            .position(|slot| *slot == Some(owner))
    }
    pub fn slot(&mut self, id: &ContentId, owner: Entity, random: u32) -> Option<usize> {
        if let Some(slot) = self.held_slot(id, owner) {
            return Some(slot);
        }
        let slots = &mut self.windows.get_mut(id)?.owners;
        let mut available = slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| slot.is_none().then_some(index));
        let count = available.clone().count();
        let slot = available.nth(random as usize % count.max(1))?;
        slots[slot] = Some(owner);
        Some(slot)
    }
    pub fn claim(&mut self, id: &ContentId, owner: Entity, random: u32) -> Option<(usize, usize)> {
        let slot = self.slot(id, owner, random)?;
        let boards = &mut self.windows.get_mut(id)?.boards;
        let mut closed = boards
            .iter()
            .enumerate()
            .filter_map(|(index, state)| (*state == BoardState::Closed).then_some(index));
        let count = closed.clone().count();
        let i = closed.nth((random as usize / 3) % count.max(1))?;
        boards[i] = BoardState::Reserved(owner);
        Some((i, slot))
    }
    pub fn destroy(&mut self, id: &ContentId, index: usize, owner: Entity) -> bool {
        let Some(b) = self
            .windows
            .get_mut(id)
            .and_then(|w| w.boards.get_mut(index))
        else {
            return false;
        };
        if !matches!(*b,BoardState::Reserved(e)|BoardState::Pulling(e,_) if e == owner) {
            return false;
        }
        *b = BoardState::Opening(0.);
        true
    }
    pub fn begin_pull(&mut self, id: &ContentId, index: usize, owner: Entity) {
        if let Some(b) = self
            .windows
            .get_mut(id)
            .and_then(|w| w.boards.get_mut(index))
            && *b == BoardState::Reserved(owner)
        {
            *b = BoardState::Pulling(owner, 0.);
        }
    }
    pub fn release(&mut self, owner: Entity) {
        for window in self.windows.values_mut() {
            let Some(slot) = window.owners.iter_mut().find(|slot| **slot == Some(owner)) else {
                continue;
            };
            *slot = None;
            for b in &mut window.boards {
                if matches!(*b, BoardState::Reserved(e) | BoardState::Pulling(e, _) if e == owner) {
                    *b = BoardState::Closed;
                }
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum AudioBoardState {
    #[default]
    Closed,
    Opening,
    Open,
    Closing,
}

#[derive(Clone, Copy)]
enum BoardSoundSequence {
    Opening,
    Pause,
    WaitingRepeat(u64),
    Repeat,
    Repair,
    WaitingRepair(u64),
    RepairSecond,
    RepairEffectPause,
    WaitingRepairEffect(u64),
    RepairEffectSecond,
}

// Audio follows the logical window even when a board has no visual scene.
// The repair sensor has exactly that lifetime, including session teardown.
#[derive(Component)]
struct WindowFeedback {
    pose: Transform,
    boards: Box<[BoardAudioPlayback]>,
}

#[derive(Default)]
struct BoardAudioPlayback {
    previous: AudioBoardState,
    sequence: Option<BoardSoundSequence>,
}

#[derive(Default)]
struct BoardCues<'a> {
    hover: Option<&'a str>,
    sequence: Option<&'a str>,
    effect_phase: Option<usize>,
}

impl BoardAudioPlayback {
    fn advance<'a>(
        &mut self,
        state: BoardState,
        general: &'a BarrierAudioDefinition,
        board: &'a BoardAudioDefinition,
        now: u64,
        random: impl FnOnce() -> u32,
    ) -> BoardCues<'a> {
        let state = match state {
            BoardState::Opening(_) => AudioBoardState::Opening,
            BoardState::Missing => AudioBoardState::Open,
            BoardState::Closing(_) => AudioBoardState::Closing,
            _ => AudioBoardState::Closed,
        };
        let mut cues = BoardCues::default();
        if state != self.previous {
            match (state, self.previous) {
                (AudioBoardState::Opening, _) => self.sequence = Some(BoardSoundSequence::Opening),
                (AudioBoardState::Closing, AudioBoardState::Open) => {
                    cues.hover = board.hover.as_deref();
                }
                (AudioBoardState::Closed, AudioBoardState::Closing) => {
                    self.sequence = Some(BoardSoundSequence::Repair);
                }
                _ => {}
            }
            self.previous = state;
        }
        self.sequence = match self.sequence {
            Some(BoardSoundSequence::Opening) => {
                cues.sequence = board.opening.as_deref();
                board.repeat_pause.map(|_| BoardSoundSequence::Pause)
            }
            Some(BoardSoundSequence::Pause) => board.repeat_pause.map(|[min, max]| {
                let seconds = min as f64
                    + (random() & 32767) as f64
                        * (max as f64 - min as f64)
                        * 3.051851e-05_f32 as f64;
                BoardSoundSequence::WaitingRepeat(now + (seconds * 1000.) as u64)
            }),
            Some(BoardSoundSequence::WaitingRepeat(deadline)) if now > deadline => {
                Some(BoardSoundSequence::Repeat)
            }
            Some(BoardSoundSequence::Repeat) => {
                cues.sequence = board.opening.as_deref();
                None
            }
            Some(BoardSoundSequence::Repair) => {
                cues.sequence = general.repair[0].as_deref();
                Some(
                    general
                        .repair_delay
                        .map_or(BoardSoundSequence::RepairSecond, |seconds| {
                            BoardSoundSequence::WaitingRepair(now + (seconds as f64 * 1000.) as u64)
                        }),
                )
            }
            Some(BoardSoundSequence::WaitingRepair(deadline)) if now > deadline => {
                Some(BoardSoundSequence::RepairSecond)
            }
            Some(BoardSoundSequence::RepairSecond) => {
                cues.sequence = general.repair[1].as_deref();
                cues.effect_phase = Some(0);
                Some(BoardSoundSequence::RepairEffectPause)
            }
            Some(BoardSoundSequence::RepairEffectPause) => {
                let [min, max] = board.effect_delay;
                let seconds = min as f64
                    + (random() & 32767) as f64
                        * (max as f64 - min as f64)
                        * 3.051851e-05_f32 as f64;
                Some(BoardSoundSequence::WaitingRepairEffect(
                    now + (seconds * 1000.) as u64,
                ))
            }
            Some(BoardSoundSequence::WaitingRepairEffect(deadline)) if now > deadline => {
                Some(BoardSoundSequence::RepairEffectSecond)
            }
            Some(BoardSoundSequence::RepairEffectSecond) => {
                cues.effect_phase = Some(1);
                None
            }
            waiting => waiting,
        };
        cues
    }
}

#[derive(Clone, Copy)]
struct RepairQuake {
    start: i32,
    duration: i32,
    scale: f32,
    radius: f32,
    origin: Vec3,
}

impl RepairQuake {
    fn gains(self, now: i32, eye: Vec3) -> Option<(f32, f32)> {
        let elapsed = now.checked_sub(self.start)?;
        if elapsed < 0 || elapsed >= self.duration {
            return None;
        }
        let life = (1. - elapsed as f32 / self.duration as f32) * self.scale;
        if life <= 0. {
            return None;
        }
        let distance = if self.radius > 0. {
            1. - self.origin.distance(eye) / self.radius
        } else {
            1.
        };
        Some((
            if distance < 0. {
                distance / life
            } else {
                life * distance
            },
            life,
        ))
    }
}

#[derive(Default)]
struct RepairQuakes {
    slots: [Option<RepairQuake>; 4],
    pending: Vec<RepairQuake>,
    phase: f32,
    idle_time: Option<i32>,
}

impl RepairQuakes {
    fn insert(&mut self, quake: RepairQuake, now: i32, eye: Vec3) {
        let free = self.slots.iter().position(|slot| {
            slot.is_none_or(|slot| {
                now < slot.start || now as f32 >= slot.start as f32 + slot.duration as f32
            })
        });
        let replace = free.or_else(|| {
            let mut lowest = 0.;
            let mut replace = None;
            for (index, slot) in self.slots.iter().enumerate() {
                if let Some((gain, _)) = slot.and_then(|slot| slot.gains(now, eye))
                    && gain < lowest
                {
                    lowest = gain;
                    replace = Some(index);
                }
            }
            replace
        });
        if let Some(index) = replace {
            self.slots[index] = Some(quake);
        }
    }

    fn angles(&self, now: i32, eye: Vec3) -> Option<Vec3> {
        let mut strongest = (0., 0.);
        for slot in self.slots.iter().flatten() {
            if let Some((gain, life)) = slot.gains(now, eye)
                && gain > strongest.0
            {
                strongest = (gain, life);
            }
        }
        let (gain, life) = strongest;
        if gain <= 0. {
            return None;
        }
        let time = now as f32 * 0.0016666667;
        let amplitude = gain.min(1.) * life;
        Some(
            Vec3::new(
                (time * 25.132742 + self.phase).sin() * 18. * amplitude,
                (time * 47.12389 + self.phase).sin() * 16. * amplitude,
                (time * 37.699112 + self.phase).sin() * 10. * amplitude,
            ) * (std::f32::consts::PI / 180.),
        )
    }
}

fn repair_quake_camera(
    state: Res<State<GameState>>,
    clock: Res<crate::session::SessionClock>,
    time: Res<Time<Virtual>>,
    mut barriers: ResMut<Barriers>,
    mut cameras: Query<&mut Transform, With<crate::rendering::GameCamera>>,
) {
    if !matches!(
        **state,
        GameState::Playing | GameState::Paused | GameState::GameOver
    ) {
        return;
    }
    let now = clock.milliseconds(&time);
    let Ok(mut camera) = cameras.single_mut() else {
        return;
    };
    let barriers = &mut *barriers;
    let pending = std::mem::take(&mut barriers.quakes.pending);
    for quake in pending {
        barriers.quakes.insert(quake, now, camera.translation);
    }
    if let Some(angles) = barriers.quakes.angles(now, camera.translation) {
        let (yaw, pitch, roll) = camera.rotation.to_euler(EulerRot::YXZ);
        camera.rotation = Quat::from_euler(
            EulerRot::YXZ,
            yaw + angles.y,
            pitch - angles.x,
            roll - angles.z,
        );
    } else if barriers.quakes.idle_time != Some(now) {
        barriers.quakes.phase =
            (barriers.audio_random.crt() as f32 * 0.000030517578 * 2. - 1.) * std::f32::consts::PI;
        barriers.quakes.idle_time = Some(now);
    }
}

#[derive(Component)]
pub struct BarrierBlocker(pub ContentId, pub usize);
#[derive(Component)]
pub struct BarrierRepairTrigger(pub ContentId);
pub const REPAIR_TRIGGER_LAYER: u32 = 32;
#[derive(Component)]
#[require(crate::animation::SceneClips)]
pub struct BoardVisual {
    window: usize,
    index: usize,
    base: Transform,
    clips: [usize; 2],
    _handles: [Handle<AnimationClip>; 2],
}
pub struct BarrierPlugin;
impl Plugin for BarrierPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Barriers>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                assemble.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (tick, sync_blockers)
                    .chain()
                    .in_set(GameStep::Interactions)
                    .after(crate::interactions::interact)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, animate)
            .add_systems(
                Update,
                audio.after(animate).run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                PostUpdate,
                repair_quake_camera
                    .after(crate::animation::AnimationPoseModifiers)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}
fn assemble(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    players: Query<(), With<Player>>,
    server: Res<AssetServer>,
    mut barriers: ResMut<Barriers>,
    query: SpatialQuery,
    sensors: crate::environment::SceneSensors,
) {
    if !players.is_empty() {
        return;
    }
    *barriers = Barriers::default();
    let actor_floor = crate::environment::actor_solids(sensors);
    let player_floor = crate::environment::player_solids(sensors);
    for (window, d) in definition.content.barriers.iter().enumerate() {
        let Some(p) = definition.content.placement(&d.placement) else {
            continue;
        };
        let origin = Vec3::from_array(p.position);
        let rotation = Quat::from_rotation_y(p.yaw);
        let right = Quat::from_rotation_y(d.attack_yaw) * Vec3::Z;
        let mut spots = [Vec3::ZERO; 3];
        for slot in 0..3 {
            let source = if slot == 0 {
                origin
            } else {
                spots[0] + right * d.attack_spacing * if slot == 1 { 1. } else { -1. }
            } + Vec3::Y * (60. * 0.0254);
            let Some(floor) =
                query.cast_ray(source, Dir3::NEG_Y, 100000. * 0.0254, false, &actor_floor)
            else {
                panic!(
                    "Source barrier {} attack slot {slot} has no loaded ground collision",
                    d.id.0
                );
            };
            spots[slot] = source - Vec3::Y * floor.distance;
        }
        let initial = if d.initially_open {
            BoardState::Missing
        } else {
            BoardState::Closed
        };
        barriers.windows.insert(
            d.id.clone(),
            BarrierWindow::new(vec![initial; d.boards.len()], spots),
        );
        let repair_origin = Vec3::from_array(d.repair_origin);
        let Some(floor) = query.cast_ray(
            repair_origin,
            Dir3::NEG_Y,
            100000. * 0.0254,
            false,
            &player_floor,
        ) else {
            panic!(
                "Source barrier {} repair origin has no loaded ground collision",
                d.id.0
            );
        };
        let repair_origin = repair_origin - Vec3::Y * floor.distance + Vec3::Y * (4. * 0.0254)
            - Quat::from_rotation_y(d.repair_yaw) * Vec3::NEG_Z * (11. * 0.0254);
        let trigger = commands
            .spawn((
                SessionEntity,
                BarrierRepairTrigger(d.id.clone()),
                WindowFeedback {
                    pose: Transform::from_translation(origin).with_rotation(rotation),
                    boards: (0..d.boards.len())
                        .map(|_| BoardAudioPlayback::default())
                        .collect(),
                },
                RigidBody::Static,
                Sensor,
                CollisionLayers::new(REPAIR_TRIGGER_LAYER, LayerMask::NONE),
                Collider::cylinder(d.repair_radius, d.repair_height),
                Transform::from_translation(repair_origin + Vec3::Y * (d.repair_height * 0.5)),
            ))
            .id();
        barriers.feedback_order.push((window, trigger));
        for (index, b) in d.boards.iter().enumerate() {
            for collision in &b.collision {
                let Some(shape) =
                    crate::environment::brushes::compound(&[], std::slice::from_ref(collision))
                else {
                    panic!(
                        "Source barrier {} board {index} collision is unusable",
                        d.id.0
                    );
                };
                let mut blocker = commands.spawn((
                    SessionEntity,
                    BarrierBlocker(d.id.clone(), index),
                    RigidBody::Static,
                    crate::assets::WorldCollider,
                    crate::assets::WorldContents(collision.contents),
                    crate::movement::physics::SurfaceFlags(collision.surface_flags),
                    shape,
                    Transform::from_translation(origin).with_rotation(rotation),
                ));
                if d.initially_open {
                    blocker.insert(ColliderDisabled);
                }
            }
            let Some(scene) = definition
                .content
                .presentation(&b.presentation)
                .and_then(|p| p.scene.as_ref())
            else {
                continue;
            };
            let clips = [&b.repair, &b.pull].map(|id| {
                definition
                    .content
                    .animations
                    .iter()
                    .position(|a| a.id == *id)
                    .expect("Required source board animation")
            });
            commands.spawn((
                SessionEntity,
                BoardVisual {
                    window,
                    index,
                    base: Transform::from_translation(origin).with_rotation(rotation),
                    clips,
                    _handles: clips
                        .map(|clip| server.load(definition.content.animations[clip].path.clone())),
                },
                RetainMaterials.root(&server, scene),
                Transform::from_translation(origin).with_rotation(rotation),
                if d.initially_open {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                },
            ));
        }
    }
}
fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut barriers: ResMut<Barriers>,
    mut session: ResMut<Session>,
    effects: Res<crate::powerups::PowerupEffects>,
    enemies: Query<&crate::life::Vitality, With<crate::enemies::Zombie>>,
    players: Query<&crate::life::Vitality, With<Player>>,
) {
    let alive = |owner| {
        enemies
            .get(owner)
            .is_ok_and(|v| v.state() == crate::life::LifeState::ActorAlive)
    };
    for definition in &definition.content.barriers {
        let Some(window) = barriers.windows.get_mut(&definition.id) else {
            continue;
        };
        if let Some(repairer) = window.advance(definition, time.delta_secs(), alive)
            && players
                .get(repairer)
                .is_ok_and(|v| v.state() == crate::life::LifeState::Standing)
            && barriers.award_repair(&mut session, definition.repair_points, effects.multiplier())
        {
            crate::audio::emit(
                &mut commands,
                "zmb_cha_ching",
                crate::audio::SoundSource::attached(repairer),
            );
        }
    }
}
fn sync_blockers(
    mut commands: Commands,
    barriers: Res<Barriers>,
    blockers: Query<(Entity, &BarrierBlocker, Has<ColliderDisabled>)>,
) {
    for (entity, blocker, disabled) in &blockers {
        let Some(window) = barriers.windows.get(&blocker.0) else {
            continue;
        };
        let obstructed = matches!(
            window.boards.get(blocker.1),
            Some(BoardState::Closed | BoardState::Reserved(_) | BoardState::Pulling(_, _))
        );
        if obstructed && disabled {
            commands.entity(entity).remove::<ColliderDisabled>();
        } else if !obstructed && !disabled {
            commands.entity(entity).insert(ColliderDisabled);
        }
    }
}

fn audio(
    mut commands: Commands,
    clock: Res<crate::session::SessionClock>,
    time: Res<Time<Virtual>>,
    definition: Res<GameDefinition>,
    mut barriers: ResMut<Barriers>,
    mut windows: Query<&mut WindowFeedback>,
) {
    let barriers = &mut *barriers;
    let now = clock.milliseconds(&time);
    for &(window, trigger) in &barriers.feedback_order {
        let Ok(mut feedback) = windows.get_mut(trigger) else {
            continue;
        };
        let d = &definition.content.barriers[window];
        let Some(window) = barriers.windows.get(&d.id) else {
            continue;
        };
        let pose = feedback.pose;
        for (index, (playback, &state)) in
            feedback.boards.iter_mut().zip(&window.boards).enumerate()
        {
            let cues =
                playback.advance(state, &d.audio, &d.boards[index].audio, now as u64, || {
                    barriers.audio_random.crt()
                });
            for alias in [cues.hover, cues.sequence].into_iter().flatten() {
                crate::audio::emit(
                    &mut commands,
                    alias,
                    crate::audio::SoundSource::World(pose.translation),
                );
            }
            if let Some(phase) = cues.effect_phase {
                if phase == 0
                    && let Some(definition) = &d.repair_quake
                {
                    let range = |range: [f32; 2], random: &mut NativeRandom| {
                        range[0] as f64
                            + random.crt() as f64
                                * (range[1] as f64 - range[0] as f64)
                                * 3.051851e-05_f32 as f64
                    };
                    let scale = range(definition.scale, &mut barriers.audio_random) as f32;
                    let duration =
                        (range(definition.duration, &mut barriers.audio_random) * 1000.) as i32;
                    barriers.quakes.pending.push(RepairQuake {
                        start: now,
                        duration,
                        scale,
                        radius: definition.radius,
                        origin: pose.translation,
                    });
                }
                if let Some(effect) = &d.boards[index].repair_effects[phase] {
                    crate::native_fx::emit(
                        &mut commands,
                        &effect.name,
                        pose.mul_transform(Transform::from_translation(Vec3::from_array(
                            effect.offset,
                        ))),
                    );
                }
            }
        }
    }
}
fn animate(
    definition: Option<Res<GameDefinition>>,
    barriers: Res<Barriers>,
    mut assets: crate::animation::ClipAssets,
    mut boards: Query<(
        &BoardVisual,
        &mut Visibility,
        &mut Transform,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    let Some(definition) = definition else {
        return;
    };
    for (visual, mut visibility, mut pose, mut clips, mut player, mut graph) in &mut boards {
        let d = &definition.content.barriers[visual.window];
        let Some(state) = barriers
            .windows
            .get(&d.id)
            .and_then(|w| w.boards.get(visual.index))
            .copied()
        else {
            continue;
        };
        if state == BoardState::Missing {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let board = &d.boards[visual.index];
        let (elapsed, clip) = match state {
            BoardState::Opening(age) => (age, 1),
            BoardState::Closing(age) => (age, 0),
            _ => (board.repair_seconds, 0),
        };
        let animation = &definition.content.animations[visual.clips[clip]];
        let ready = clips.sample(
            &animation.path,
            elapsed,
            false,
            &mut player,
            &mut graph,
            &mut assets,
        );
        visibility.set_if_neq(if ready {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let root = animation
            .root_motion
            .as_ref()
            .expect("Required source board root motion");
        let seconds = elapsed.clamp(0., root.seconds);
        pose.set_if_neq(
            visual.base.mul_transform(
                Transform::from_translation(Vec3::from_array(root.translation_at(seconds)))
                    .with_rotation(Quat::from_array(root.rotation_at(seconds))),
            ),
        );
    }
}

#[test]
fn clearing_the_last_board_keeps_approaching_zombies_in_their_own_slots() {
    let mut barriers = Barriers::default();
    let id = ContentId("test.window".into());
    barriers.windows.insert(
        id.clone(),
        BarrierWindow::new(vec![BoardState::Closed], default()),
    );
    let mut world = World::new();
    let first = world.spawn_empty().id();
    let second = world.spawn_empty().id();
    let (board, slot) = barriers.claim(&id, first, 2).unwrap();
    let beside = barriers.slot(&id, second, 1).unwrap();
    assert_ne!(slot, beside);
    assert!(barriers.destroy(&id, board, first));
    assert!(!barriers.obstructed(&id));
    assert_eq!(barriers.slot(&id, first, 0), Some(slot));
    assert_eq!(barriers.slot(&id, second, 0), Some(beside));
    barriers.release(first);
    assert_eq!(barriers.held_slot(&id, first), None);
    assert_eq!(barriers.held_slot(&id, second), Some(beside));
}

#[test]
fn releasing_repair_between_polls_requires_a_fresh_hold() {
    for release in [0.05, 0.01] {
        let mut barriers = Barriers::default();
        for _ in 0..2 {
            for _ in 0..6 {
                assert!(!barriers.update_use(true, true, 0.05));
            }
            assert!(barriers.update_use(true, true, 0.05));
            assert!(!barriers.update_use(false, false, release));
            assert_eq!(barriers.use_progress(), 0.);
        }
    }
}

#[test]
fn pressing_repair_again_restarts_the_hold_without_restarting_the_poll_clock() {
    let mut barriers = Barriers::default();
    for _ in 0..6 {
        assert!(!barriers.update_use(true, true, 0.05));
    }
    assert!(!barriers.update_use(true, true, 0.04));
    // The new press crosses the existing poll boundary and earns its first tick.
    assert!(!barriers.update_use(true, false, 0.02));
    assert_eq!(barriers.use_progress(), 0.);
    for _ in 0..5 {
        assert!(!barriers.update_use(true, true, 0.05));
    }
    assert!(barriers.update_use(true, true, 0.05));
}

#[test]
fn blocker_collision_tracks_logical_boards_without_visuals() {
    let mut app = App::new();
    app.init_resource::<Barriers>()
        .add_systems(Update, sync_blockers);
    let id = ContentId("test.window".into());
    let blocker = app.world_mut().spawn(BarrierBlocker(id.clone(), 0)).id();
    for (state, disabled) in [
        (BoardState::Missing, true),
        (BoardState::Closing(0.1), true),
        (BoardState::Closed, false),
        (BoardState::Reserved(blocker), false),
        (BoardState::Pulling(blocker, 0.2), false),
        (BoardState::Opening(0.), true),
    ] {
        app.world_mut()
            .resource_mut::<Barriers>()
            .windows
            .insert(id.clone(), BarrierWindow::new(vec![state], default()));
        app.update();
        assert_eq!(
            app.world().get::<ColliderDisabled>(blocker).is_some(),
            disabled,
            "{state:?}"
        );
    }
}

#[test]
fn board_feedback_keeps_overlapping_cues_and_source_delays() {
    let audio = BarrierAudioDefinition {
        repair: [Some("start".into()), Some("end".into())],
        repair_delay: None,
    };
    let board = BoardAudioDefinition {
        opening: Some("pull".into()),
        hover: Some("hover".into()),
        repeat_pause: Some([0., 0.]),
        effect_delay: [0., 0.],
    };
    let mut playback = BoardAudioPlayback::default();
    let mut tick = |state, now| playback.advance(state, &audio, &board, now, || 0);
    assert_eq!(tick(BoardState::Opening(0.), 0).sequence, Some("pull"));
    tick(BoardState::Missing, 1);
    assert!(tick(BoardState::Missing, 1).sequence.is_none());
    assert!(tick(BoardState::Missing, 2).sequence.is_none());
    let overlap = tick(BoardState::Closing(0.), 3);
    assert_eq!(
        (overlap.hover, overlap.sequence),
        (Some("hover"), Some("pull"))
    );
    assert_eq!(tick(BoardState::Closed, 4).sequence, Some("start"));
    let repaired = tick(BoardState::Closed, 5);
    assert_eq!(
        (repaired.sequence, repaired.effect_phase),
        (Some("end"), Some(0))
    );
    assert!(tick(BoardState::Closed, 6).effect_phase.is_none());
    assert!(tick(BoardState::Closed, 7).effect_phase.is_none());
    assert_eq!(tick(BoardState::Closed, 8).effect_phase, Some(1));
    assert!(tick(BoardState::Closed, 9).effect_phase.is_none());
}

#[test]
fn a_repair_pays_once_after_the_authored_interval_and_cannot_be_queued_twice() {
    use crate::{
        life::{PlayerLethalPolicy, Vitality},
        test_support,
    };
    let definition = &test_support::GAME.content.barriers[0];
    let id = &definition.id;
    let mut app = App::new();
    let mut time = Time::<Fixed>::from_hz(64.);
    time.advance_by(time.timestep());
    app.insert_resource(time)
        .insert_resource(test_support::GAME.clone())
        .init_resource::<crate::powerups::PowerupEffects>()
        .add_systems(Update, tick);
    let player = app
        .world_mut()
        .spawn((
            test_support::standing_player(1.8, 1.6),
            Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
        ))
        .id();
    let mut session = Session::default();
    let start = session.points;
    let mut barriers = Barriers::default();
    barriers.windows.insert(
        id.clone(),
        BarrierWindow::new(
            vec![BoardState::Missing; definition.boards.len()],
            default(),
        ),
    );
    let mut draws = session.clone();
    let expected = draws.random() as usize % definition.boards.len();
    assert_eq!(barriers.repair(id, player, &mut session), Some(expected));
    assert_eq!(barriers.repair(id, player, &mut session), None);
    assert_eq!(session.seed, draws.seed);
    app.insert_resource(session).insert_resource(barriers);
    for _ in 1..(definition.repair_interval * 64.).ceil() as u32 {
        app.update();
    }
    assert_eq!(app.world().resource::<Session>().points, start);
    app.update();
    app.update();
    let world = app.world_mut();
    assert_eq!(
        world.resource::<Session>().points,
        start + definition.repair_points
    );
    assert_eq!(
        world
            .query::<&crate::audio::SoundRequest>()
            .iter(world)
            .count(),
        1
    );
    assert!(world.resource::<Barriers>().windows[id].repair.is_none());
}

#[test]
fn repair_cap_counts_base_points_and_resets_each_round() {
    let mut session = Session::default();
    let mut barriers = Barriers::default();
    let start = session.points;
    for _ in 0..4 {
        assert!(barriers.award_repair(&mut session, 10, 2));
    }
    assert!(!barriers.award_repair(&mut session, 10, 2));
    assert_eq!(session.points, start + 80);
    session.round = 2;
    assert!(barriers.award_repair(&mut session, 10, 1));
    assert_eq!(session.points, start + 90);
}
