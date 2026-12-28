use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    input::GameInput,
    life::{LifeState, Vitality},
    movement::platforms::{MovingPlatform, PlatformSupport},
    origins::content::{DamageCategory, WeaponId},
    player::Player,
    weapons::{HitRegion, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::{prelude::*, world_serialization::WorldAssetRoot};

#[derive(Clone, serde::Deserialize)]
pub struct ThrowableDefinition {
    pub slot: ThrowableSlot,
    pub initial: u32,
    pub capacity: u32,
    pub round_award: u32,
    pub prime_seconds: f32,
    pub throw_seconds: f32,
    pub release_delay: f32,
    pub fuse_seconds: f32,
    pub speed: f32,
    pub up_speed: f32,
    #[serde(default)]
    pub relative_up_speed: f32,
    #[serde(default)]
    pub rotating: bool,
    pub radius: f32,
    pub inner_radius: f32,
    pub inner_damage: u32,
    pub outer_damage: u32,
    pub tangent_bounce: [f32; 32],
    pub normal_bounce: [f32; 32],
    pub collision_radius: f32,
    #[serde(default)]
    pub collision_half_extents: Option<[f32; 3]>,
    #[serde(default)]
    pub native_launch: Option<GrenadeLaunch>,
    pub cook_in_hand: bool,
    pub sticky: bool,
}
#[derive(Clone, Default, serde::Deserialize)]
pub struct GrenadeLaunch {
    pub right_speed: f32,
    pub horizontal_speed: f32,
    pub rolling: bool,
    pub rotating: bool,
    pub rotation_mode: u32,
    pub preserve_rotation: bool,
    pub rest_speed: f32,
    pub friction: [f32; 2],
    pub friction_speed: f32,
    pub bump_frequency: f32,
    pub bump_magnitude: f32,
    pub bump_speed: f32,
    pub wobble_frequency: f32,
    pub wobble_forward: f32,
    pub wobble_side: f32,
    pub wobble_damping: f32,
    pub curve: f32,
    pub restitution_max: f32,
    pub view_kick: [f32; 3],
    pub restore_seconds: f32,
}

const ROLL_SPEED: f32 = 100. * 0.0254;
const NATIVE_STEP: f32 = 0.05;

impl GrenadeLaunch {
    pub(crate) fn rolling(rotating: bool, preserve_rotation: bool) -> Self {
        Self {
            rolling: true,
            rotating,
            preserve_rotation,
            rest_speed: 20. * 0.0254,
            friction: [0.01, 0.4],
            friction_speed: ROLL_SPEED,
            restitution_max: 0.3,
            view_kick: [0.175, 0.5, 90.],
            ..default()
        }
    }

    fn retention(&self, speed: f32, dt: f32) -> f32 {
        let loss = self.friction[usize::from(speed > self.friction_speed)];
        (1. - loss).powf(dt / NATIVE_STEP)
    }
}

pub(crate) fn native_launch_velocity(
    tuning: &ThrowableDefinition,
    rotation: Quat,
    player_velocity: Vec3,
) -> Vec3 {
    // Keep a cardinal throw from losing an inch/sec to quaternion roundoff before truncation.
    let forward = (rotation * Vec3::NEG_Z).normalize();
    let up = (rotation * Vec3::Y).normalize();
    let mut initial = forward * (tuning.speed / 0.0254).round()
        + Vec3::Y * (tuning.up_speed / 0.0254).round()
        + up * (tuning.relative_up_speed / 0.0254).round();
    if let Some(native) = &tuning.native_launch {
        initial += (rotation * Vec3::X).normalize() * (native.right_speed / 0.0254).round()
            + forward.with_y(0.).normalize_or_zero() * (native.horizontal_speed / 0.0254).round();
    }
    let direction = initial.normalize_or_zero();
    let snapped = Vec3::from_array(initial.to_array().map(f32::trunc)) * 0.0254;
    snapped + direction * direction.dot(player_velocity)
}
#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThrowableSlot {
    Lethal,
    Tactical,
}
#[derive(Clone, Copy, Debug, Default)]
pub enum ThrowState {
    #[default]
    Ready,
    Priming {
        remaining: f32,
    },
    Cooking {
        remaining: f32,
    },
    Releasing {
        remaining: f32,
        fuse: f32,
    },
    Recovery {
        remaining: f32,
    },
}

impl ThrowState {
    pub(crate) fn interrupted_fuse(self, tuning: &ThrowableDefinition) -> Option<f32> {
        match self {
            Self::Priming { .. } => Some(tuning.fuse_seconds),
            Self::Cooking { remaining } => Some(remaining),
            Self::Releasing { fuse, .. } => Some(fuse),
            Self::Ready | Self::Recovery { .. } => None,
        }
    }
}

// Several seconds of 60 Hz fuse ticks can leave a few microseconds at expiry.
const THROW_EPSILON: f32 = 0.00001;

#[derive(Component)]
pub struct GrenadeInventory {
    pub definition: WeaponId,
    pub count: u32,
    pub capacity: u32,
    pub state: ThrowState,
    held: bool,
    recovery: f32,
}
impl GrenadeInventory {
    pub fn new(id: WeaponId, tuning: &ThrowableDefinition) -> Self {
        Self {
            definition: id,
            count: tuning.initial,
            capacity: tuning.capacity,
            state: default(),
            held: false,
            recovery: 0.,
        }
    }
    pub fn busy(&self) -> bool {
        !matches!(self.state, ThrowState::Ready)
    }
    pub fn cancel(&mut self) {
        self.state = ThrowState::Ready;
        self.held = false;
        self.recovery = 0.;
    }
    pub(crate) fn advance(
        &mut self,
        held: bool,
        tuning: &ThrowableDefinition,
        dt: f32,
    ) -> Option<(f32, bool)> {
        match self.state {
            ThrowState::Priming { remaining } => {
                self.state = if remaining <= dt + THROW_EPSILON {
                    ThrowState::Cooking {
                        remaining: tuning.fuse_seconds,
                    }
                } else {
                    ThrowState::Priming {
                        remaining: remaining - dt,
                    }
                };
            }
            ThrowState::Cooking { remaining } => {
                if tuning.cook_in_hand && remaining <= dt + THROW_EPSILON {
                    return Some((0., true));
                }
                let fuse = if tuning.cook_in_hand {
                    remaining - dt
                } else {
                    remaining
                };
                self.state = if !held {
                    self.recovery = tuning.throw_seconds;
                    ThrowState::Releasing {
                        remaining: tuning.release_delay,
                        fuse,
                    }
                } else {
                    ThrowState::Cooking { remaining: fuse }
                };
            }
            ThrowState::Releasing { remaining, fuse } => {
                self.recovery = (self.recovery - dt).max(0.);
                let fuse = if tuning.cook_in_hand { fuse - dt } else { fuse };
                if tuning.cook_in_hand && fuse <= THROW_EPSILON {
                    return Some((0., true));
                }
                if remaining <= dt + THROW_EPSILON {
                    return Some((fuse, false));
                }
                self.state = ThrowState::Releasing {
                    remaining: remaining - dt,
                    fuse,
                };
            }
            ThrowState::Recovery { remaining } => {
                self.state = if remaining <= dt + THROW_EPSILON {
                    ThrowState::Ready
                } else {
                    ThrowState::Recovery {
                        remaining: remaining - dt,
                    }
                };
            }
            ThrowState::Ready => {}
        }
        None
    }
    pub fn receive(
        &mut self,
        weapon: &crate::origins::content::WeaponDefinition,
    ) -> Result<(), EquipmentError> {
        let tuning = weapon
            .throwable
            .as_ref()
            .filter(|t| t.slot == ThrowableSlot::Lethal)
            .ok_or(EquipmentError::Unsupported)?;
        if self.busy() {
            return Err(EquipmentError::Busy);
        }
        if self.definition == weapon.id && self.count == self.capacity {
            return Err(EquipmentError::Full);
        }
        self.definition = weapon.id.clone();
        self.capacity = tuning.capacity;
        self.count = tuning.initial;
        Ok(())
    }
}

#[cfg(test)]
fn test_weapons() -> Vec<crate::origins::WeaponDefinition> {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    weapons
}

#[test]
fn releasing_a_cooked_frag_keeps_elapsed_fuse_and_throw_velocity() {
    let frag = test_weapons()
        .into_iter()
        .find(|w| w.id.0 == "weapon.frag_grenade_zm")
        .unwrap();
    let tuning = frag.throwable.as_ref().unwrap();
    let mut slot = GrenadeInventory::new(frag.id.clone(), tuning);
    slot.state = ThrowState::Cooking {
        remaining: tuning.fuse_seconds,
    };
    let dt = 1. / 60.;
    for _ in 0..60 {
        assert_eq!(slot.advance(true, tuning, dt), None);
    }
    let release_ticks = (tuning.release_delay / dt).ceil() as usize;
    for _ in 0..release_ticks {
        assert_eq!(slot.advance(false, tuning, dt), None);
    }
    let (fuse, in_hand) = slot.advance(false, tuning, dt).unwrap();
    assert!(!in_hand);
    let elapsed = 1. + (release_ticks + 1) as f32 * dt;
    assert!((fuse - (tuning.fuse_seconds - elapsed)).abs() < 1e-5);
    let still = native_launch_velocity(tuning, Quat::IDENTITY, Vec3::ZERO);
    let direction = still.normalize();
    let reverse = native_launch_velocity(tuning, Quat::IDENTITY, -direction * 2.);
    assert!(reverse.abs_diff_eq(still - direction * 2., 1e-5));
}

#[test]
fn frag_inherits_only_motion_along_the_throw_and_keeps_rolling_between_ticks() {
    let mut frag = test_weapons()
        .into_iter()
        .find(|w| w.id.0 == "weapon.frag_grenade_zm")
        .unwrap()
        .throwable
        .unwrap();
    frag.relative_up_speed = 120. * 0.0254;
    frag.up_speed = 0.;
    frag.native_launch = Some(GrenadeLaunch::rolling(true, true));
    let launch = |motion| native_launch_velocity(&frag, Quat::IDENTITY, motion);
    let still = launch(Vec3::ZERO);
    assert!(still.abs_diff_eq(Vec3::new(0., 3.048, -23.368), 1e-5));
    let east = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
    assert!(
        native_launch_velocity(&frag, east, Vec3::ZERO)
            .abs_diff_eq(Vec3::new(23.368, 3.048, 0.), 1e-5)
    );
    assert_eq!(launch(Vec3::X * 4.), still);
    let sprint = launch(Vec3::NEG_Z * 7.);
    assert!(sprint.y > still.y && sprint.z < still.z);
    assert!(sprint.normalize().abs_diff_eq(still.normalize(), 1e-5));

    let native = frag.native_launch.unwrap();
    for (speed, retained) in [(2., 0.99), (5., 0.6)] {
        let per_tick = native.retention(speed, 1. / 60.);
        assert!((per_tick.powi(3) - retained).abs() < 1e-5);
    }
}

#[test]
fn tactical_throws_keep_their_world_up_boost_without_side_drift() {
    let mut monkey = test_weapons()
        .into_iter()
        .find(|w| w.id.0 == "weapon.cymbal_monkey_zm")
        .unwrap()
        .throwable
        .unwrap();
    monkey.up_speed = 100. * 0.0254;
    let launch = native_launch_velocity(&monkey, Quat::IDENTITY, Vec3::X * 4.);
    assert!(launch.abs_diff_eq(Vec3::new(0., 2.54, -20.32), 1e-5));
}

#[test]
fn frag_cooks_off_on_the_last_fuse_tick_and_monkey_priming_ends_on_time() {
    let weapons = test_weapons();
    let dt = 1. / 60.;
    for (id, prime_ticks) in [
        ("weapon.frag_grenade_zm", 33),
        ("weapon.cymbal_monkey_zm", 114),
    ] {
        let weapon = weapons.iter().find(|w| w.id.0 == id).unwrap();
        let tuning = weapon.throwable.as_ref().unwrap();
        let mut slot = GrenadeInventory::new(weapon.id.clone(), tuning);
        slot.state = ThrowState::Priming {
            remaining: tuning.prime_seconds,
        };
        for _ in 0..prime_ticks {
            assert!(matches!(slot.state, ThrowState::Priming { .. }));
            assert_eq!(slot.advance(true, tuning, dt), None);
        }
        assert!(matches!(slot.state, ThrowState::Cooking { .. }));
        if tuning.cook_in_hand {
            for _ in 1..210 {
                assert_eq!(slot.advance(true, tuning, dt), None);
            }
            assert_eq!(slot.advance(true, tuning, dt), Some((0., true)));
        }
    }
}

#[derive(Component, Default)]
pub struct TacticalInventory(pub Option<GrenadeInventory>);
impl TacticalInventory {
    pub fn busy(&self) -> bool {
        self.0.as_ref().is_some_and(GrenadeInventory::busy)
    }
    pub fn receive(
        &mut self,
        weapon: &crate::origins::content::WeaponDefinition,
    ) -> Result<(), EquipmentError> {
        if !weapon.tactical() {
            return Err(EquipmentError::Unsupported);
        }
        if self.busy() {
            return Err(EquipmentError::Busy);
        }
        if self
            .0
            .as_ref()
            .is_some_and(|i| i.definition == weapon.id && i.count == i.capacity)
        {
            return Err(EquipmentError::Full);
        }
        self.0 = Some(match weapon.throwable.as_ref() {
            Some(tuning) => GrenadeInventory::new(weapon.id.clone(), tuning),
            None => GrenadeInventory {
                definition: weapon.id.clone(),
                count: 1,
                capacity: 1,
                state: ThrowState::Ready,
                held: false,
                recovery: 0.,
            },
        });
        Ok(())
    }
}
#[derive(Debug)]
pub enum EquipmentError {
    Busy,
    Full,
    Unsupported,
}
#[derive(Clone, Copy)]
pub(crate) enum GrenadeMotion {
    Flying(Vec3),
    Rolling {
        velocity: Vec3,
        surface_speed: f32,
    },
    Resting,
    Attached {
        target: Entity,
        offset: Vec3,
        rotation: Quat,
    },
}
#[derive(Component)]
pub struct Grenade {
    pub owner: Entity,
    pub definition: WeaponId,
    motion: GrenadeMotion,
    trail: Option<Entity>,
    pub remaining: f32,
    elapsed: f32,
    radius: f32,
    fresh: bool,
    angular_velocity: Vec3,
    angles: Vec3,
    wobble: f32,
    curve: f32,
    random: u64,
    contacts: u32,
    next_safety_check: Option<f32>,
    rest_normal: Vec3,
    pub lure_active: bool,
}
impl Grenade {
    pub(crate) fn is_live(&self) -> bool {
        self.next_safety_check.is_some() && self.remaining > 0.
    }

    pub(crate) fn warning<'a>(&self, game: &'a GameDefinition) -> Option<&'a ThrowableDefinition> {
        let fast = match self.motion {
            GrenadeMotion::Flying(v) => v.length_squared() > ROLL_SPEED * ROLL_SPEED,
            GrenadeMotion::Rolling { surface_speed, .. } => surface_speed > ROLL_SPEED,
            GrenadeMotion::Resting | GrenadeMotion::Attached { .. } => false,
        };
        if !self.is_live() || fast {
            return None;
        }
        game.content
            .weapons
            .iter()
            .find(|weapon| weapon.id == self.definition)?
            .throwable
            .as_ref()
            .filter(|t| t.slot == ThrowableSlot::Lethal)
    }

    fn advance_time(&mut self, dt: f32) -> f32 {
        let dt = if self.fresh {
            self.fresh = false;
            0.
        } else {
            dt
        };
        let live_dt = dt.min(self.remaining.max(0.));
        self.remaining -= dt;
        if self.remaining <= THROW_EPSILON {
            self.remaining = 0.;
        }
        self.elapsed += live_dt;
        live_dt
    }

    pub fn settled(&self) -> bool {
        matches!(
            self.motion,
            GrenadeMotion::Resting | GrenadeMotion::Attached { .. }
        )
    }
}
fn damage_view_kick(
    game: Res<GameDefinition>,
    mut damage: MessageReader<crate::player_health::PlayerDamage>,
    mut players: Query<(
        &Player,
        &Transform,
        &Vitality,
        &mut crate::movement::MotionFeedback,
    )>,
    poses: Query<&Transform>,
) {
    if damage.is_empty() {
        return;
    }
    let [scale, min, max] = game
        .content
        .weapons
        .iter()
        .find(|weapon| weapon.id.0 == "weapon.frag_grenade_zm")
        .and_then(|weapon| weapon.throwable.as_ref())
        .and_then(|profile| profile.native_launch.as_ref())
        .map_or([0.175, 0.5, 90.], |native| native.view_kick);
    for event in damage.read() {
        let Ok((player, pose, vitality, mut feedback)) = players.get_mut(event.impact.target)
        else {
            continue;
        };
        if vitality.state() != LifeState::Standing {
            continue;
        }
        let percent = event.impact.amount.saturating_mul(100) / game.player_health.maximum.max(1);
        let amount = (percent.min(127) as f32 * scale).clamp(min, max);
        let direction = event
            .impact
            .point
            .or_else(|| {
                poses
                    .get(event.impact.attacker)
                    .ok()
                    .map(|pose| pose.translation)
            })
            .and_then(|origin| (pose.translation - origin).try_normalize());
        let rotation = feedback.aim_rotation(player);
        let angles = direction.map_or(Vec2::new(-amount, 0.), |direction| {
            Vec2::new(
                direction.dot(rotation * Vec3::NEG_Z) * amount,
                direction.dot(rotation * Vec3::X) * amount,
            )
        });
        feedback.damage(angles);
    }
}
pub(crate) fn dig_grenade(
    commands: &mut Commands,
    server: &AssetServer,
    game: &GameDefinition,
    owner: Entity,
    position: Vec3,
    velocity: Vec3,
) {
    let Some(weapon) = game
        .content
        .weapons
        .iter()
        .find(|w| w.id.0 == "weapon.frag_grenade_zm")
    else {
        return;
    };
    let Some(tuning) = weapon.throwable.as_ref() else {
        return;
    };
    let mut entity = commands.spawn((
        SessionEntity,
        Grenade {
            owner,
            definition: weapon.id.clone(),
            motion: GrenadeMotion::Flying(velocity),
            trail: None,
            remaining: 3.,
            elapsed: 0.,
            radius: tuning.collision_radius,
            fresh: true,
            angular_velocity: Vec3::ZERO,
            angles: Vec3::ZERO,
            wobble: 0.,
            curve: 0.,
            random: owner.to_bits(),
            contacts: 0,
            next_safety_check: Some(0.25),
            rest_normal: Vec3::ZERO,
            lure_active: false,
        },
        Transform::from_translation(position),
        Visibility::Inherited,
    ));
    if let Some(scene) = weapon
        .pickup
        .as_ref()
        .and_then(|id| game.content.presentations.iter().find(|p| p.id == *id))
        .and_then(|p| p.scene.as_ref())
    {
        entity.insert(WorldAssetRoot(server.load(scene.clone())));
    }
}
pub struct BlastRequest {
    pub(crate) session: crate::session::SessionId,
    pub owner: Entity,
    pub definition: WeaponId,
    pub center: Vec3,
    pub radius: f32,
    pub inner_radius: f32,
    pub inner_damage: u32,
    pub outer_damage: u32,
    pub direction: Option<(Vec3, f32)>,
    pub category: Option<DamageCategory>,
    pub player_damage: Option<[u32; 2]>,
    pub source: Option<crate::damage::ImpactSource>,
}
#[derive(Resource, Default)]
pub struct BlastQueue(pub Vec<BlastRequest>);

type ExplosionColliders<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static crate::assets::WorldContents>,
        Option<&'static crate::movement::physics::SurfaceFlags>,
        Option<&'static Vitality>,
    ),
>;

fn explosion_surface(
    query: &SpatialQuery,
    colliders: &ExplosionColliders,
    center: Vec3,
    rest_normal: Vec3,
    attached: bool,
    contents_mask: u32,
    force_normal_up: bool,
    excluded: Option<Entity>,
) -> (u8, Vec3) {
    assert_ne!(
        contents_mask, 0,
        "Original grenade explosion clipmask is required"
    );
    let (start, end) = if attached {
        (
            center + rest_normal * (4. * 0.0254),
            center - rest_normal * (16. * 0.0254),
        )
    } else {
        (center, center - Vec3::Y * (16. * 0.0254))
    };
    let delta = end - start;
    let hit = Dir3::new(delta).ok().and_then(|direction| {
        query.cast_ray_predicate(
            start,
            direction,
            delta.length(),
            true,
            &SpatialQueryFilter::from_excluded_entities(excluded),
            &|entity| {
                colliders.get(entity).is_ok_and(|(contents, _, vitality)| {
                    contents.map_or_else(
                        || {
                            vitality.is_some_and(|vitality| {
                                matches!(
                                    vitality.state(),
                                    LifeState::Standing | LifeState::Downed | LifeState::ActorAlive
                                )
                            }) && contents_mask & 0x02000000 != 0
                        },
                        |contents| contents.0 & contents_mask != 0,
                    )
                })
            },
        )
    });
    let surface = hit.as_ref().map_or(0, |hit| {
        let (_, flags, _) = colliders.get(hit.entity).expect("traced source collider");
        flags.map_or(0, |flags| ((flags.0 >> 20) & 63) as u8)
    });
    let normal = if force_normal_up {
        Vec3::Y
    } else {
        hit.filter(|hit| hit.distance < delta.length())
            .map_or(rest_normal, |hit| hit.normal)
    };
    (surface, normal)
}

#[derive(Resource, Default)]
pub struct EquipmentEvidence {
    pub retired_blasts: u32,
    pub round_awards: u32,
    pub primed: u32,
    pub thrown: u32,
    pub cooked_off: u32,
    pub bounces: u32,
    pub rolling_ticks: u32,
    pub duds: u32,
    pub detonations: u32,
    pub obstructed: u32,
    pub self_impacts: u32,
    pub enemy_impacts: u32,
    pub surface_attachments: u32,
    pub actor_attachments: u32,
    pub attached_motion: f32,
    pub events: Vec<serde_json::Value>,
}
impl EquipmentEvidence {
    fn record(&mut self, event: serde_json::Value) {
        if self.events.len() < 128 {
            self.events.push(event);
        }
    }
}
pub struct EquipmentPlugin;
impl Plugin for EquipmentPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                |mut queue: ResMut<BlastQueue>| queue.0.clear(),
                crate::session::reset::<crate::lures::Attractions>,
            ),
        );
        app.add_systems(
            OnEnter(crate::GameState::StartingSession),
            crate::session::reset::<EquipmentEvidence>
                .in_set(crate::session::SessionSetup::Prepare),
        );
        crate::mines::install(app);
        crate::lures::install(app);
        app.register_required_components::<MovingPlatform, PlatformStart>()
            .add_systems(
                FixedFirst,
                snapshot_platforms.run_if(any_with_component::<Grenade>),
            )
            .init_resource::<BlastQueue>()
            .init_resource::<EquipmentEvidence>()
            .add_systems(
                FixedUpdate,
                damage_view_kick
                    .in_set(GameStep::Damage)
                    .after(crate::damage::resolve)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (
                    (throw_input, flight)
                        .chain()
                        .before(crate::gameplay::combat),
                    resolve_blasts.after(crate::gameplay::combat),
                )
                    .in_set(GameStep::Combat)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                replenish
                    .in_set(GameStep::Rounds)
                    .after(crate::rounds::advance)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn replenish(
    session: Res<crate::session::SessionId>,
    mut started: MessageReader<crate::rounds::RoundStarted>,
    definition: Res<GameDefinition>,
    mut players: Query<&mut GrenadeInventory, With<Player>>,
    mut evidence: ResMut<EquipmentEvidence>,
) {
    for event in started.read() {
        if event.session != *session {
            continue;
        }
        for mut inventory in &mut players {
            let Some(profile) = definition
                .content
                .weapons
                .iter()
                .find(|w| w.id == inventory.definition)
                .and_then(|w| w.throwable.as_ref())
            else {
                continue;
            };
            if profile.round_award == 0 {
                continue;
            }
            let before = inventory.count;
            inventory.count = inventory
                .count
                .saturating_add(profile.round_award)
                .min(profile.capacity);
            evidence.round_awards += 1;
            evidence.record(
                serde_json::json!({"event":"round_award","round":event.round,
                "weapon":inventory.definition.0,"before":before,"after":inventory.count}),
            );
        }
    }
}
#[derive(bevy::ecs::query::QueryData)]
pub(crate) struct EquipmentLocks {
    reserved: Has<crate::actions::HandReservation>,
    stomp: Has<crate::robots::StompReaction>,
    transit: Has<crate::robots::RobotTransit>,
    rescue: Has<crate::tank::TankRescue>,
    equipment: &'static crate::crafting::BuildableInventory,
}

impl EquipmentLocksItem<'_, '_> {
    pub(crate) fn active(&self) -> bool {
        self.reserved || self.stomp || self.transit || self.rescue || self.equipment.shield_held
    }
}

pub(crate) fn throw_input(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    input: Res<GameInput>,
    definition: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &mut GrenadeInventory,
        &mut WeaponInventory,
        &crate::mines::MineInventory,
        &mut TacticalInventory,
        Has<crate::perks::PerkDrinking>,
        EquipmentLocks,
        &crate::movement::MotionFeedback,
        Option<&PlatformSupport>,
    )>,
    mut evidence: ResMut<EquipmentEvidence>,
) {
    for (
        owner,
        player,
        transform,
        health,
        mut lethal,
        mut weapons,
        mines,
        mut tactical,
        drinking,
        locks,
        feedback,
        platform,
    ) in &mut players
    {
        let standing = health.state() == LifeState::Standing;
        if locks.active() {
            lethal.cancel();
            lethal.held = input.grenade_held;
            if let Some(tactical) = tactical.0.as_mut() {
                tactical.cancel();
                tactical.held = input.tactical_held;
            }
            continue;
        }
        if standing && drinking {
            continue;
        }
        for tactical_slot in [false, true] {
            let other_busy = if tactical_slot {
                lethal.busy()
            } else {
                tactical.busy()
            };
            let held = if tactical_slot {
                input.tactical_held
            } else {
                input.grenade_held
            };
            let inventory = if tactical_slot {
                let Some(inventory) = tactical.0.as_mut() else {
                    continue;
                };
                inventory
            } else {
                &mut *lethal
            };
            let pressed = held && !inventory.held;
            inventory.held = held;
            let Some(weapon) = definition
                .content
                .weapons
                .iter()
                .find(|w| w.id == inventory.definition)
            else {
                continue;
            };
            let Some(tuning) = &weapon.throwable else {
                continue;
            };
            let dt = time.delta_secs();
            let mut launch = None;
            match inventory.state {
                state if !standing => {
                    let fuse = state.interrupted_fuse(tuning);
                    if !matches!(state, ThrowState::Ready) {
                        evidence.record(
                            serde_json::json!({"event":"interrupted","weapon":weapon.id.0,
                            "state":format!("{state:?}"),"fuse":fuse}),
                        );
                    }
                    inventory.state = ThrowState::Ready;
                    launch = fuse.map(|fuse| (fuse, false, true));
                }
                ThrowState::Ready
                    if pressed && inventory.count > 0 && !mines.busy() && !other_busy =>
                {
                    weapons.cancel_action();
                    inventory.state = ThrowState::Priming {
                        remaining: tuning.prime_seconds,
                    };
                    evidence.primed += 1;
                }
                previous => {
                    launch = inventory
                        .advance(held, tuning, dt)
                        .map(|(fuse, cooked)| (fuse, cooked, false));
                    if launch.is_some_and(|(_, cooked, _)| cooked) {
                        evidence.cooked_off += 1;
                    }
                    if matches!(previous, ThrowState::Cooking { .. })
                        && matches!(inventory.state, ThrowState::Releasing { .. })
                    {
                        evidence.record(serde_json::json!({"event":"release_started",
                            "weapon":weapon.id.0,"release_delay":tuning.release_delay,
                            "throw_seconds":tuning.throw_seconds}));
                    }
                    if matches!(previous, ThrowState::Recovery { .. })
                        && matches!(inventory.state, ThrowState::Ready)
                    {
                        let restore = tuning
                            .native_launch
                            .as_ref()
                            .map(|native| native.restore_seconds)
                            .filter(|seconds| *seconds > 0.)
                            .unwrap_or_else(|| {
                                weapons
                                    .definition(&definition.content.weapons)
                                    .map_or(0., |weapon| weapon.mechanics.quick_equip_seconds)
                            });
                        if restore > 0. {
                            weapons.restore_offhand(restore + dt);
                        }
                    }
                }
            }
            if let Some((fuse, cooked, dropped)) = launch {
                inventory.count = inventory.count.saturating_sub(1);
                // Zombies disables grenade suicide. A cook-off still resolves the normal blast.
                let rotation = feedback.aim_rotation(player);
                let position = if dropped || cooked {
                    transform.translation + Vec3::Y * (40. * 0.0254 - player.height * 0.5)
                } else {
                    player.eye(transform)
                };
                let carried = platform.map_or(Vec3::ZERO, PlatformSupport::carried_velocity);
                let velocity = if cooked {
                    Vec3::ZERO
                } else if dropped {
                    carried
                } else {
                    native_launch_velocity(tuning, rotation, player.velocity) + carried
                };
                let seed = owner.to_bits().wrapping_add(evidence.primed as u64);
                let (angles, angular_velocity) =
                    grenade_spin(tuning, velocity, seed, !cooked && !dropped);
                let entity = commands.spawn_empty().id();
                let pose =
                    Transform::from_translation(position).with_rotation(source_rotation(angles));
                let trail = weapon
                    .mechanics
                    .projectile_trail
                    .as_deref()
                    .filter(|_| !cooked && !dropped)
                    .map(|name| crate::native_fx::follow(&mut commands, name, entity, pose));
                commands.entity(entity).insert((
                    Grenade {
                        owner,
                        definition: weapon.id.clone(),
                        motion: if cooked {
                            GrenadeMotion::Resting
                        } else {
                            GrenadeMotion::Flying(velocity)
                        },
                        trail,
                        remaining: fuse,
                        elapsed: 0.,
                        radius: tuning.collision_radius,
                        fresh: true,
                        angular_velocity,
                        angles,
                        wobble: 0.,
                        curve: 0.,
                        random: seed,
                        contacts: 0,
                        next_safety_check: Some(0.25),
                        rest_normal: Vec3::ZERO,
                        lure_active: false,
                    },
                    SessionEntity,
                    pose,
                    Visibility::default(),
                ));
                if let Some(scene) = weapon
                    .pickup
                    .as_ref()
                    .and_then(|id| {
                        definition
                            .content
                            .presentations
                            .iter()
                            .find(|p| p.id == *id)
                    })
                    .and_then(|p| p.scene.as_ref())
                {
                    commands.entity(entity).with_children(|parent| {
                        let mut child = parent.spawn(WorldAssetRoot(server.load(scene.to_owned())));
                        if let Some(lure) = &weapon.lure
                            && let Some(clip) = definition
                                .content
                                .animations
                                .iter()
                                .find(|a| a.id == lure.animation)
                        {
                            child.insert(crate::lures::LureRig::new(
                                entity,
                                server.load(clip.path.clone()),
                            ));
                        }
                    });
                }
                inventory.state = if dropped {
                    ThrowState::Ready
                } else {
                    ThrowState::Recovery {
                        remaining: if cooked {
                            tuning.throw_seconds
                        } else {
                            inventory.recovery
                        },
                    }
                };
                evidence.thrown += u32::from(!cooked && !dropped);
                evidence.record(serde_json::json!({"event":"launch","weapon":weapon.id.0,"cooked":cooked,"dropped":dropped,"fuse":fuse,"release_delay":tuning.release_delay,"position":position.to_array(),"velocity":velocity.to_array(),"count":inventory.count}));
            }
        }
    }
}
fn source_rotation(angles: Vec3) -> Quat {
    Quat::from_rotation_y(angles.y)
        * Quat::from_rotation_z(-angles.x)
        * Quat::from_rotation_x(angles.z)
}

fn grenade_spin(
    tuning: &ThrowableDefinition,
    velocity: Vec3,
    seed: u64,
    thrown: bool,
) -> (Vec3, Vec3) {
    let mut angles = Vec3::new(
        (-velocity.y).atan2(velocity.xz().length()),
        (-velocity.z).atan2(velocity.x),
        0.,
    );
    let rotating = tuning
        .native_launch
        .as_ref()
        .map_or(tuning.rotating, |native| native.rotating);
    if !rotating || !thrown {
        return (angles, Vec3::ZERO);
    }
    angles.x -= 120_f32.to_radians();
    let spin = if tuning
        .native_launch
        .as_ref()
        .is_some_and(|native| native.rotation_mode == 1)
    {
        Vec3::new(1500_f32.to_radians(), 0., 0.)
    } else {
        let signed = |offset: u64, low: f32, high: f32| {
            let sign = if crate::weapons::sample(seed.wrapping_add(offset)) < 0.5 {
                -1.
            } else {
                1.
            };
            ((low + (high - low) * crate::weapons::sample(seed.wrapping_add(offset + 1))) * sign)
                .trunc()
                .to_radians()
        };
        Vec3::new(signed(1, 340., 800.), 0., signed(3, 180., 540.))
    };
    (angles, spin)
}

impl Grenade {
    fn random(&mut self) -> f32 {
        self.random = self.random.wrapping_add(1);
        crate::weapons::sample(self.random)
    }
}

fn native_contact(
    grenade: &mut Grenade,
    tuning: &ThrowableDefinition,
    native: &GrenadeLaunch,
    velocity: Vec3,
    normal: Vec3,
    surface: usize,
    gravity: f32,
    dt: f32,
) -> (Vec3, bool, bool, Vec3) {
    let impact_speed = velocity.dot(normal);
    let mut next = velocity - normal * impact_speed * if native.rolling { 1. } else { 2. };
    let mut displacement = Vec3::ZERO;
    let mut rolling = false;
    if velocity.length_squared() > 0. && impact_speed <= 0. {
        if native.rolling {
            let speed = next.length();
            let direction = next.normalize_or_zero();
            if impact_speed.abs() >= 25. * 0.0254 {
                next *= native.retention(speed, NATIVE_STEP);
                let restitution = tuning.normal_bounce.get(surface).copied().unwrap_or(0.);
                let restitution = (1. - (1. - restitution) * normal.y)
                    .min(native.restitution_max.max(restitution));
                next -= normal * (restitution * impact_speed);
            } else {
                rolling = true;
                // Rolling friction is per 50 ms, even when flight is sampled every fixed tick.
                let ticks = dt / NATIVE_STEP;
                next *= native.retention(speed, dt);
                if native.bump_frequency > 0.
                    && grenade.random() < 1. - (1. - native.bump_frequency).powf(ticks)
                {
                    let bump = (native.bump_magnitude * speed).min(native.bump_speed);
                    if bump > gravity * dt {
                        next += normal * bump;
                    }
                }
                if normal.y > 0.7 && (native.wobble_frequency > 0. || native.curve > 0.) {
                    let previous = grenade.wobble;
                    grenade.wobble = (previous
                        + native.wobble_frequency * speed * dt * std::f32::consts::TAU)
                        .rem_euclid(std::f32::consts::TAU);
                    let oscillation = grenade.wobble.sin() - previous.sin();
                    if speed > 0.01 * 0.0254 {
                        next *= (speed + native.wobble_forward * oscillation) / speed;
                    }
                    let side = direction.cross(normal);
                    let damping = 1. - native.wobble_damping * speed;
                    if damping > 0. {
                        displacement = side * native.wobble_side * oscillation * damping;
                    }
                    if grenade.curve == 0. {
                        grenade.curve = grenade.random() * 2. - 1.;
                    }
                    next += side * native.curve * grenade.curve * ticks;
                }
                grenade.angles.y = (-next.z).atan2(next.x);
                grenade.angles.z = std::f32::consts::FRAC_PI_2;
                grenade.angular_velocity = Vec3::new(next.length() / (5. * 0.0254), 0., 0.);
            }
        } else {
            let tangent = tuning.tangent_bounce.get(surface).copied().unwrap_or(0.);
            let restitution = tuning.normal_bounce.get(surface).copied().unwrap_or(0.);
            next = next * tangent + normal * next.dot(normal) * (restitution - tangent);
        }
    }
    let speed = next.length();
    let resting = (speed < 1. * 0.0254 || normal.y > 0.7) && speed < native.rest_speed;
    if !native.preserve_rotation && (resting || (!rolling && next.dot(normal) > 25. * 0.0254)) {
        if normal.y > 0.1 {
            let (sin, cos) = grenade.angles.y.sin_cos();
            let pitch = ((normal.x * cos - normal.z * sin) / normal.y).atan();
            if resting {
                grenade.angles.x = pitch
                    + if grenade.angles.x.sin().atan2(grenade.angles.x.cos()).abs()
                        > std::f32::consts::FRAC_PI_2
                    {
                        std::f32::consts::PI
                    } else {
                        0.
                    };
                if native.rotation_mode != 0 {
                    grenade.angles.z = std::f32::consts::FRAC_PI_2;
                }
            }
        }
    }
    if resting {
        grenade.angular_velocity = Vec3::ZERO;
    }
    (next, resting, rolling, displacement)
}

#[derive(Component, Default)]
pub(crate) struct PlatformStart(Option<Transform>);

impl PlatformStart {
    fn before_move(&self, pose: &Transform) -> Option<Transform> {
        self.0.filter(|from| from != pose)
    }
}

fn snapshot_platforms(mut platforms: Query<(&Transform, &mut PlatformStart)>) {
    for (pose, mut start) in &mut platforms {
        start.0 = Some(*pose);
    }
}

fn remap_point(point: Vec3, from: &Transform, to: &Transform) -> Vec3 {
    to.transform_point(from.compute_affine().inverse().transform_point3(point))
}

fn grenade_trace(
    query: &SpatialQuery,
    start: Vec3,
    delta: Vec3,
    shape: Option<&Collider>,
    filter: &SpatialQueryFilter,
    include: &dyn Fn(Entity) -> bool,
) -> Option<(Entity, Vec3, Vec3, f32, Option<Vec3>)> {
    let direction = Dir3::new(delta).ok()?;
    if let Some(shape) = shape {
        let hit = query.cast_shape_predicate(
            shape,
            start,
            Quat::IDENTITY,
            direction,
            &ShapeCastConfig::from_max_distance(delta.length()),
            filter,
            include,
        )?;
        return Some((
            hit.entity,
            start + direction.as_vec3() * hit.distance.max(0.),
            hit.normal1,
            (hit.distance / delta.length()).clamp(0., 1.),
            None,
        ));
    }
    let mut hit = query
        .cast_ray_predicate(start, direction, delta.length(), true, filter, include)
        .map(|hit| {
            (
                hit.entity,
                start + direction.as_vec3() * hit.distance.max(0.),
                hit.normal,
                (hit.distance / delta.length()).clamp(0., 1.),
                None,
            )
        });
    if hit.is_none_or(|(_, _, normal, _, _)| normal.y > 0.7) {
        let end = hit.map_or(start + delta, |(_, point, _, _, _)| point);
        let top = end + Vec3::Y * (0.135 * 0.0254);
        const CLEARANCE: f32 = 1.5 * 0.0254;
        let length = 0.135 * 0.0254 + CLEARANCE;
        if let Some(ground) =
            query.cast_ray_predicate(top, Dir3::NEG_Y, length, true, filter, include)
            && ground.normal.y > 0.7
            && delta.dot(ground.normal) <= 0.
        {
            // A raised sill can clear the centre ray but still block a rolling grenade.
            if direction.y.abs() < 0.7
                && let Some(edge) = query.cast_ray_predicate(
                    start + Vec3::Y * CLEARANCE,
                    direction,
                    start.distance(end),
                    true,
                    filter,
                    include,
                )
                && edge.normal.y.abs() < 0.7
                && edge.normal.dot(delta) < 0.
            {
                return Some((
                    edge.entity,
                    start + direction.as_vec3() * edge.distance.max(0.),
                    edge.normal,
                    (edge.distance / delta.length()).clamp(0., 1.),
                    None,
                ));
            }
            hit = Some((
                ground.entity,
                top + Vec3::Y * (CLEARANCE - ground.distance),
                ground.normal,
                hit.map_or(1., |(_, _, _, fraction, _)| fraction),
                Some(top - Vec3::Y * ground.distance),
            ));
        }
    }
    hit
}

#[test]
fn rolling_frag_clears_the_floor_but_catches_the_freight_lip() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::new(PostUpdate),
    ));
    app.finish();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(2., 0.2, 2.),
        Transform::from_xyz(0., -0.1, 0.),
    ));
    // The Die Rise freight wall starts 1.64 inches above the deck.
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(0.004, 0.1, 0.2),
        Transform::from_xyz(0.017, 1.64 * 0.0254 + 0.05, 0.),
    ));
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(|query: SpatialQuery| {
            let roll = |z| {
                grenade_trace(
                    &query,
                    Vec3::new(0., 1.5 * 0.0254, z),
                    Vec3::new(0.03, -0.5 * 20.32 / (60. * 60.), 0.),
                    None,
                    &SpatialQueryFilter::default(),
                    &|_| true,
                )
                .unwrap()
            };
            let (_, flat, normal, fraction, floor) = roll(0.5);
            assert!(flat.abs_diff_eq(Vec3::new(0.03, 0.0381, 0.5), 1e-5));
            assert_eq!((normal, fraction), (Vec3::Y, 1.));
            assert!(floor.is_some());
            let (_, _, normal, fraction, floor) = roll(0.);
            assert_eq!(normal, Vec3::NEG_X);
            assert!((fraction - 0.5).abs() < 1e-4);
            assert!(floor.is_none());
        })
        .unwrap();
}

fn attach_grenade(target: Entity, pose: &Transform, grenade: &Transform) -> GrenadeMotion {
    GrenadeMotion::Attached {
        target,
        offset: pose
            .compute_affine()
            .inverse()
            .transform_point3(grenade.translation),
        rotation: pose.rotation.inverse() * grenade.rotation,
    }
}

pub(crate) fn flight(
    mut commands: Commands,
    session: Res<crate::session::SessionId>,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut grenades: Query<(Entity, &mut Grenade, &mut Transform)>,
    lava: Query<&crate::maps::Lava>,
    targets: Query<(), (With<Vitality>, With<Transform>, Without<Grenade>)>,
    poses: Query<(&Transform, &GlobalTransform, Has<ChildOf>), Without<Grenade>>,
    platforms: Query<
        (Entity, &PlatformStart, &Transform, &ColliderAabb),
        (Without<Grenade>, Without<ColliderDisabled>),
    >,
    surfaces: Query<(
        &crate::audio::SurfaceSound,
        Option<&crate::movement::physics::SurfaceFlags>,
    )>,
    effect_colliders: ExplosionColliders,
    effects: Res<crate::native_fx::Catalog>,
    query: SpatialQuery,
    mut blasts: ResMut<BlastQueue>,
    mut lures: ResMut<crate::lures::LureEvidence>,
    mut evidence: ResMut<EquipmentEvidence>,
) {
    if grenades.is_empty() {
        return;
    }
    let moving = platforms
        .iter()
        .any(|(_, start, pose, _)| start.before_move(pose).is_some());
    for (entity, mut grenade, mut transform) in &mut grenades {
        let Some(weapon) = definition
            .content
            .weapons
            .iter()
            .find(|w| w.id == grenade.definition)
        else {
            continue;
        };
        let Some(tuning) = weapon.throwable.as_ref() else {
            continue;
        };
        let was_rolling = matches!(grenade.motion, GrenadeMotion::Rolling { .. });
        let mut bounced = false;
        let settled = grenade.settled();
        let motion_dt = grenade.advance_time(time.delta_secs());
        if let GrenadeMotion::Attached {
            target,
            offset,
            rotation,
        } = grenade.motion
        {
            if let Ok((local, global, parent)) = poses.get(target) {
                let pose = if !parent {
                    *local
                } else {
                    global.compute_transform()
                };
                let next = pose.compute_affine().transform_point3(offset);
                evidence.attached_motion += transform.translation.distance(next);
                transform.translation = next;
                transform.rotation = pose.rotation * rotation;
            } else {
                grenade.motion = GrenadeMotion::Flying(Vec3::ZERO);
            }
        }
        let velocity = match grenade.motion {
            GrenadeMotion::Flying(v) | GrenadeMotion::Rolling { velocity: v, .. } => Some(v),
            GrenadeMotion::Resting if moving && !tuning.sticky => Some(Vec3::ZERO),
            _ => None,
        };
        if let Some(mut velocity) = velocity
            && motion_dt > 0.
        {
            let before = velocity;
            let position_before = transform.translation;
            let before_angles = grenade.angles;
            let angular_velocity = grenade.angular_velocity;
            if !settled {
                grenade.angles += angular_velocity * motion_dt;
                transform.rotation = source_rotation(grenade.angles);
            }
            let gravity_step = if settled {
                0.
            } else {
                definition.tuning.gravity * motion_dt
            };
            let delta = (velocity - Vec3::Y * gravity_step * 0.5) * motion_dt;
            velocity.y -= gravity_step;
            if delta.is_finite() {
                let filter = crate::environment::solids([grenade.owner]);
                let shape = tuning.native_launch.is_none().then(|| {
                    tuning.collision_half_extents.map_or_else(
                        || Collider::sphere(grenade.radius),
                        |half| Collider::cuboid(half[0] * 2., half[1] * 2., half[2] * 2.),
                    )
                });
                let mut hit = grenade_trace(
                    &query,
                    position_before,
                    delta,
                    shape.as_ref(),
                    &filter,
                    &|id| {
                        !moving
                            || !platforms
                                .get(id)
                                .is_ok_and(|(_, start, pose, _)| start.before_move(pose).is_some())
                    },
                );
                // Movers already advanced this tick. Sweep in each new frame so a lift,
                // wheel arch or door cannot cross the grenade between casts.
                let end = position_before + delta;
                for (id, previous, pose, bounds) in &platforms {
                    let Some(from) = previous.before_move(pose) else {
                        continue;
                    };
                    let start = remap_point(position_before, &from, pose);
                    let path = ColliderAabb::from_min_max(start.min(end), start.max(end));
                    if bounds.grow(Vec3::splat(grenade.radius)).intersects(&path)
                        && let Some(platform_hit) = grenade_trace(
                            &query,
                            start,
                            end - start,
                            shape.as_ref(),
                            &filter,
                            &|other| other == id,
                        )
                        && hit.is_none_or(|world_hit| platform_hit.3 < world_hit.3)
                    {
                        hit = Some(platform_hit);
                    }
                }
                if let Some((hit_entity, contact, normal, fraction, ground_point)) = hit {
                    transform.translation = contact;
                    if tuning.native_launch.is_some() {
                        velocity = before - Vec3::Y * gravity_step * fraction;
                        grenade.angles = before_angles + angular_velocity * motion_dt * fraction;
                    } else {
                        transform.translation += normal * 0.003;
                    }
                    let surface = surfaces.get(hit_entity).ok();
                    let actor = targets.contains(hit_entity);
                    let alias = || {
                        let kind = if tuning.sticky || weapon.id.0 == "weapon.beacon_zm" {
                            "wpn_sticky_gren_bounce"
                        } else if weapon.lure.is_some() {
                            "zmb_monkey_land"
                        } else {
                            "wpn_grenade_bounce"
                        };
                        let material = surface
                            .map_or(if actor { "flesh" } else { "default" }, |(s, _)| {
                                s.0.as_str()
                            });
                        definition.audio.surface_alias(kind, material)
                    };
                    if tuning.sticky {
                        grenade.rest_normal = normal;
                        crate::audio::emit(
                            &mut commands,
                            alias(),
                            crate::audio::SoundSource::World(transform.translation),
                        );
                        transform.rotation = Quat::from_rotation_arc(Vec3::Y, normal);
                        grenade.motion = if let Ok((local, global, parent)) = poses.get(hit_entity)
                        {
                            let pose = if !parent {
                                *local
                            } else {
                                global.compute_transform()
                            };
                            attach_grenade(hit_entity, &pose, &transform)
                        } else {
                            GrenadeMotion::Resting
                        };
                        evidence.actor_attachments += u32::from(actor);
                        evidence.surface_attachments += u32::from(!actor);
                        evidence.record(serde_json::json!({"event":"attach","target":hit_entity.to_bits(),"actor":actor,"position":transform.translation.to_array()}));
                    } else {
                        let surface_index = surface
                            .and_then(|(_, flags)| flags)
                            .map_or(if actor { 7 } else { 0 }, |flags| {
                                ((flags.0 >> 20) & 0x3f) as usize
                            });
                        let platform = platforms.get(hit_entity).ok();
                        let carried = if let Some((_, start, pose, _)) = platform
                            && let Some(from) = start.before_move(pose)
                        {
                            (contact - remap_point(contact, pose, &from)) / time.delta_secs()
                        } else {
                            Vec3::ZERO
                        };
                        velocity -= carried;
                        let incident = velocity;
                        let (resting, rolling) = if let Some(native) = &tuning.native_launch {
                            let (next, resting, rolling, wobble) = native_contact(
                                &mut grenade,
                                tuning,
                                native,
                                velocity,
                                normal,
                                surface_index,
                                definition.tuning.gravity,
                                motion_dt,
                            );
                            velocity = next;
                            if let Ok(direction) = Dir3::new(wobble) {
                                let distance = query
                                    .cast_ray(
                                        transform.translation,
                                        direction,
                                        wobble.length(),
                                        true,
                                        &filter,
                                    )
                                    .map_or(wobble.length(), |hit| hit.distance.max(0.));
                                transform.translation += direction.as_vec3() * distance;
                            }
                            if !resting {
                                transform.translation +=
                                    Vec3::new(normal.x, normal.y.min(0.), normal.z)
                                        * (0.1 * 0.0254);
                            }
                            transform.rotation = source_rotation(grenade.angles);
                            (resting, rolling)
                        } else {
                            let perpendicular = normal * velocity.dot(normal);
                            let tangent = tuning
                                .tangent_bounce
                                .get(surface_index)
                                .copied()
                                .unwrap_or(0.);
                            let restitution = tuning
                                .normal_bounce
                                .get(surface_index)
                                .copied()
                                .unwrap_or(0.);
                            velocity =
                                (velocity - perpendicular) * tangent - perpendicular * restitution;
                            (normal.y > 0.6 && velocity.length() < 0.5, false)
                        };
                        let dud = grenade.next_safety_check.is_none();
                        let audible = !dud
                            && !rolling
                            && (velocity.distance_squared(incident) > ROLL_SPEED * ROLL_SPEED
                                || grenade.contacts == 0 && tuning.native_launch.is_none());
                        if audible {
                            crate::audio::emit(
                                &mut commands,
                                alias(),
                                crate::audio::SoundSource::World(transform.translation),
                            );
                        }
                        grenade.motion = if resting {
                            grenade.rest_normal = normal;
                            platform.map_or(GrenadeMotion::Resting, |(_, _, pose, _)| {
                                attach_grenade(hit_entity, pose, &transform)
                            })
                        } else if rolling {
                            GrenadeMotion::Rolling {
                                velocity: velocity + carried,
                                surface_speed: velocity.length(),
                            }
                        } else {
                            GrenadeMotion::Flying(velocity + carried)
                        };
                        grenade.contacts += 1;
                        bounced = !rolling || !was_rolling;
                        evidence.bounces += u32::from(!rolling);
                        evidence.rolling_ticks += u32::from(rolling);
                        if bounced || resting || grenade.contacts % 16 == 0 {
                            evidence.record(serde_json::json!({"event":if bounced {"bounce"} else {"roll"},"entity":entity.to_bits(),
                                "audible":audible,"dud":dud,"flight_seconds":grenade.elapsed,
                                "motion":if resting {"resting"} else if rolling {"rolling"} else {"bouncing"},
                                "normal":normal.to_array(),"surface":surface_index,
                                "position":transform.translation.to_array(),"position_before":position_before.to_array(),
                                "position_after":transform.translation.to_array(),"ground_point":ground_point.map(|point| point.to_array()),
                                "speed":velocity.length(),"velocity":velocity.to_array(),"resting":resting,
                                "rotation":transform.rotation.to_array()}));
                        }
                    }
                } else if !settled {
                    transform.translation += delta;
                    grenade.motion = GrenadeMotion::Flying(velocity);
                }
            }
        }
        // The map script polls every 250 ms and on bounce/stationary.
        // A dud may finish rolling, but cannot attract or detonate.
        if let Some(next) = grenade.next_safety_check
            && (bounced || !settled && grenade.settled() || grenade.elapsed >= next)
            && let Ok(lava) = lava.single()
        {
            if lava.lava_at(transform.translation) {
                grenade.next_safety_check = None;
                grenade.lure_active = false;
                grenade.remaining = 3.;
                evidence.duds += 1;
                evidence.record(serde_json::json!({"event":"dud","entity":entity.to_bits(),
                    "position":transform.translation.to_array(),"flight_seconds":grenade.elapsed}));
            } else {
                grenade.next_safety_check = Some(grenade.elapsed + 0.25);
            }
        }
        if (bounced || grenade.settled() || !grenade.is_live())
            && let Some(trail) = grenade.trail.take()
        {
            crate::native_fx::finish_trail(&mut commands, trail, *transform);
        }
        if grenade.next_safety_check.is_none() {
            if grenade.remaining <= 0. {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let beacon = weapon.id.0 == "weapon.beacon_zm";
        if (weapon.lure.is_some() || beacon)
            && !settled
            && grenade.settled()
            && !grenade.lure_active
        {
            grenade.lure_active = true;
            grenade.remaining = tuning.fuse_seconds;
            lures.activated += 1;
            lures.record(serde_json::json!({"event":"activate","bomb":entity.to_bits(),"flight_seconds":grenade.elapsed,"fuse":grenade.remaining,"position":transform.translation.to_array()}));
        }
        if grenade.remaining > 0. {
            continue;
        }
        // The artillery system owns a landed G-Strike. A missed beacon has no
        // grenade blast of its own, even if it outlives the flight timeout.
        if beacon {
            commands.entity(entity).despawn();
            continue;
        }
        if weapon.lure.is_some() {
            lures.detonation += 1;
            lures.record(serde_json::json!({"event":"detonate","bomb":entity.to_bits(),"elapsed":grenade.elapsed,"position":transform.translation.to_array()}));
        }
        evidence.detonations += 1;
        let center = transform.translation;
        let mechanics = &weapon.mechanics;
        let attached = matches!(mechanics.projectile_stickiness, 1 | 2) && grenade.settled();
        let (surface, normal) = explosion_surface(
            &query,
            &effect_colliders,
            center,
            if attached {
                transform.rotation * Vec3::Y
            } else {
                grenade.rest_normal
            },
            attached,
            mechanics.projectile_clipmask,
            mechanics.projectile_explosion_force_normal_up,
            Some(entity),
        );
        effects.emit_explosion(
            &mut commands,
            mechanics.impact_type,
            surface,
            mechanics.projectile_effect.as_deref(),
            center,
            normal,
        );
        blasts.0.push(BlastRequest {
            session: *session,
            owner: grenade.owner,
            definition: grenade.definition.clone(),
            center,
            radius: tuning.radius,
            inner_radius: tuning.inner_radius,
            inner_damage: tuning.inner_damage,
            outer_damage: tuning.outer_damage,
            direction: None,
            category: None,
            player_damage: None,
            source: None,
        });
        evidence.record(serde_json::json!({"event":"detonate","position":center.to_array(),"flight_seconds":grenade.elapsed}));
        commands.entity(entity).despawn();
    }
}
pub(crate) fn blast_blocked(
    query: &SpatialQuery,
    center: Vec3,
    delta: Vec3,
    owner: Entity,
    target: Entity,
    actor: impl Fn(Entity) -> bool,
) -> bool {
    Dir3::new(delta).is_ok_and(|direction| {
        query
            .cast_ray_predicate(
                center,
                direction,
                delta.length(),
                true,
                &crate::environment::solids([target, owner]),
                &|entity| !actor(entity),
            )
            .is_some()
    })
}

pub(crate) fn resolve_blasts(
    mut commands: Commands,
    session: Res<crate::session::SessionId>,
    game: Res<GameDefinition>,
    mut queue: ResMut<BlastQueue>,
    query: SpatialQuery,
    effect_colliders: ExplosionColliders,
    effects: Res<crate::native_fx::Catalog>,
    targets: Query<(
        Entity,
        &Vitality,
        &Transform,
        Has<Player>,
        Option<&crate::hit_regions::Hitboxes>,
    )>,
    mut impacts: ResMut<crate::damage::DamageQueue>,
    mut evidence: ResMut<EquipmentEvidence>,
    environmental: crate::environment::support::DamageTriggerTargets,
    mut environment_hits: MessageWriter<crate::environment::support::EnvironmentalHit>,
    mut ragdoll_explosions: MessageWriter<crate::enemies::RagdollExplosion>,
) {
    for blast in queue.0.drain(..) {
        if blast.session != *session {
            evidence.retired_blasts += 1;
            continue;
        }
        let center = blast.center;
        if blast.definition.0 == "weapon.emp_grenade_zm" {
            commands.write_message(crate::maps::EmpPulse {
                owner: blast.owner,
                center,
                radius: 420. * crate::assets::SOURCE_UNIT_METERS,
            });
        }
        if let Some(weapon) = game
            .content
            .weapons
            .iter()
            .find(|weapon| weapon.id == blast.definition)
        {
            crate::actions::Rumble::explosion(
                &mut commands,
                center,
                weapon.mechanics.view_motion.explosion_shake,
            );
            if weapon.mine.is_some() {
                let mechanics = &weapon.mechanics;
                let (surface, normal) = explosion_surface(
                    &query,
                    &effect_colliders,
                    center,
                    Vec3::ZERO,
                    false,
                    mechanics.projectile_clipmask,
                    mechanics.projectile_explosion_force_normal_up,
                    None,
                );
                effects.emit_explosion(
                    &mut commands,
                    mechanics.impact_type,
                    surface,
                    mechanics.projectile_effect.as_deref(),
                    center,
                    normal,
                );
            }
        }
        if matches!(
            blast.category.unwrap_or(DamageCategory::Explosive),
            DamageCategory::Explosive
        ) && blast.inner_damage.max(blast.outer_damage) > 0
        {
            ragdoll_explosions.write(crate::enemies::RagdollExplosion {
                center,
                inner_radius: blast.inner_radius,
                radius: blast.radius,
                direction: blast.direction,
                magnitude: 1.,
            });
        }
        for (target, shape, pose, state, trigger) in &environmental {
            if !state.enabled || state.spawnflags & 0x40 != 0 {
                continue;
            }
            let bounds = shape.aabb(pose.translation, pose.rotation, 0.);
            let point = if trigger.brush {
                center.clamp(bounds.min, bounds.max)
            } else {
                pose.translation
            };
            let delta = point - center;
            let distance = delta.length();
            if distance >= blast.radius {
                continue;
            }
            if let Some((forward, cosine)) = blast.direction
                && distance > 0.001
                && forward.dot(delta / distance) < cosine
            {
                continue;
            }
            let midpoint = (bounds.min + bounds.max) * 0.5;
            let half = (bounds.max - bounds.min) * 0.5;
            let mut toward = (center - midpoint).normalize_or_zero();
            if toward.xz().length_squared() < 0.001 {
                toward = Vec3::X;
            }
            let right = Vec3::Y.cross(toward).normalize_or_zero();
            let up = toward.cross(right);
            let right = right * right.abs().dot(half);
            let up = up * up.abs().dot(half);
            if ![
                midpoint,
                midpoint + right + up,
                midpoint + right - up,
                midpoint - right + up,
                midpoint - right - up,
            ]
            .into_iter()
            .any(|sample| {
                let delta = sample - center;
                if let Some((forward, cosine)) = blast.direction
                    && delta.length_squared() > 0.
                    && forward.dot(delta.normalize()) < cosine
                {
                    return false;
                }
                Dir3::new(delta).map_or(true, |direction| {
                    query
                        .cast_ray(
                            center,
                            direction,
                            delta.length(),
                            true,
                            &crate::environment::solids([blast.owner, target]),
                        )
                        .is_none()
                })
            }) {
                continue;
            }
            let ratio = ((distance - blast.inner_radius) / (blast.radius - blast.inner_radius))
                .clamp(0., 1.);
            let amount = (blast.inner_damage as f32
                + (blast.outer_damage as f32 - blast.inner_damage as f32) * ratio)
                .max(1.) as u32;
            let native_mod = game
                .content
                .weapons
                .iter()
                .find(|weapon| weapon.id == blast.definition)
                .map(|weapon| if weapon.throwable.is_some() { 4 } else { 6 })
                .or(Some(15));
            environment_hits.write(crate::environment::support::EnvironmentalHit {
                target,
                attacker: blast.owner,
                weapon: blast.definition.clone(),
                category: blast.category.unwrap_or(DamageCategory::Explosive),
                native_mod,
                amount,
                point: center,
                direction: pose.translation - center + Vec3::Y * (24. * 0.0254),
            });
        }
        crate::audio::binding(
            &mut commands,
            &game,
            &format!("{}.explode", blast.definition.0),
            crate::audio::SoundSource::World(center),
        );
        for (target, vitality, pose, player, _hitboxes) in &targets {
            if !matches!(
                vitality.state(),
                LifeState::Standing | LifeState::ActorAlive
            ) {
                continue;
            }
            let delta = pose.translation - center;
            let distance = delta.length();
            if distance > blast.radius {
                continue;
            }
            if blast_blocked(&query, center, delta, blast.owner, target, |entity| {
                targets.contains(entity)
            }) {
                evidence.obstructed += 1;
                evidence.record(serde_json::json!({"event":"obstructed","target":target.to_bits(),"center":center.to_array(),"position":pose.translation.to_array()}));
                continue;
            }
            if let Some((forward, cosine)) = blast.direction
                && distance > 0.001
                && forward.dot(delta / distance) < cosine
            {
                continue;
            }
            let ratio = ((distance - blast.inner_radius) / (blast.radius - blast.inner_radius))
                .clamp(0., 1.);
            let [inner, outer] = if player {
                blast
                    .player_damage
                    .unwrap_or([blast.inner_damage, blast.outer_damage])
            } else {
                [blast.inner_damage, blast.outer_damage]
            };
            let raw_damage = inner as f32 + (outer as f32 - inner as f32) * ratio;
            let weapon_damage = !player
                && blast.source.as_ref().is_none_or(|source| {
                    matches!(
                        source,
                        crate::damage::ImpactSource::Weapon(_)
                            | crate::damage::ImpactSource::Projectile(_)
                    )
                });
            let damage = if weapon_damage
                && let Some(weapon) = game
                    .content
                    .weapons
                    .iter()
                    .find(|weapon| weapon.id == blast.definition)
            {
                (raw_damage as f64 * weapon.mechanics.hit_multipliers[0] as f64)
                    .trunc()
                    .max(1.) as u32
            } else {
                raw_damage.round() as u32
            };
            impacts.0.push(crate::damage::Impact {
                point: Some(center),
                attacker: blast.owner,
                target,
                source: blast.source.clone().unwrap_or_else(|| {
                    crate::damage::ImpactSource::Projectile(blast.definition.clone())
                }),
                category: blast.category.unwrap_or(DamageCategory::Explosive),
                region: HitRegion::None,
                amount: damage,
            });
            if player {
                evidence.self_impacts += 1;
            } else {
                evidence.enemy_impacts += 1;
            }
            evidence.record(serde_json::json!({"event":"blast_impact","target":target.to_bits(),"self":player,"distance":distance,"damage":damage}));
        }
    }
}
