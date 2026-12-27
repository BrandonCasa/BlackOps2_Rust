use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::GameStep,
    life::{LifeState, Vitality},
    player::{Player, move_player},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;
pub mod brushes;
pub mod digging;
pub mod hazards;
pub mod parts;
pub mod support;
pub mod triggers;
pub mod weather;

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct EnvironmentDefinition {
    pub triggers: Vec<triggers::TriggerDefinition>,
    pub ownership: Vec<support::OwnershipDefinition>,
    pub mud: Option<MudDefinition>,
    pub digging: Option<digging::DigDefinition>,
    pub brush_entities: Vec<brushes::BrushDefinition>,
    pub parts: Vec<parts::PartDefinition>,
    pub crafting_benches: Vec<crate::crafting::BenchDefinition>,
}

#[derive(Deserialize, Clone)]
pub struct VolumeDefinition {
    pub id: String,
    pub position: [f32; 3],
    pub vertices: Vec<[f32; 3]>,
    #[serde(default)]
    pub contents: u32,
    #[serde(default)]
    pub surface_flags: Vec<u32>,
}

impl VolumeDefinition {
    fn hull(&self) -> Option<Collider> {
        let points: Vec<Vec3> = self.vertices.iter().copied().map(Vec3::from).collect();
        Collider::convex_hull(&points)
    }
}
const EPS: f32 = 1e-6;
fn period<'a, D: serde::Deserializer<'a>>(d: D) -> Result<f32, D::Error> {
    let dt = f32::deserialize(d)?;
    if dt > EPS && dt.is_finite() {
        Ok(dt)
    } else {
        Err(serde::de::Error::custom(
            "mud interval must exceed the clock tolerance",
        ))
    }
}

#[derive(Deserialize, Clone)]
pub struct MudDefinition {
    pub step: f32,
    pub scale: f32,
    pub stamin_step: f32,
    pub stamin_scale: f32,
    pub volumes: Vec<VolumeDefinition>,
    #[serde(deserialize_with = "period")]
    pub interval: f32,
}

#[derive(Component)]
#[require(Sensor)]
pub(crate) struct SceneSensor;
pub(crate) type SceneSensors<'w, 's> = Query<'w, 's, Entity, With<SceneSensor>>;
pub const MONSTER_CLIP_LAYER: u32 = 64;
pub const PLAYER_INGRESS_LAYER: u32 = 4;
pub fn solids(excluded: impl IntoIterator<Item = Entity>) -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(LayerMask::DEFAULT).with_excluded_entities(excluded)
}
pub fn player_solids(excluded: impl IntoIterator<Item = Entity>) -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(PLAYER_INGRESS_LAYER | 1).with_excluded_entities(excluded)
}
pub fn actor_solids(excluded: impl IntoIterator<Item = Entity>) -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(MONSTER_CLIP_LAYER | 1).with_excluded_entities(excluded)
}

#[derive(Message)]
pub struct Footstep {
    pub owner: Entity,
    pub position: Vec3,
}

#[derive(Component)]
pub struct MudVolume;
#[derive(Component)]
pub struct TerrainMotion {
    pub muddy: bool,
    pub slick: bool,
    pub scale: f32,
    pub clock: f32,
}

impl Default for TerrainMotion {
    fn default() -> Self {
        Self {
            scale: 1.,
            clock: 0.,
            muddy: false,
            slick: false,
        }
    }
}
pub struct EnvironmentPlugin;
impl Plugin for EnvironmentPlugin {
    fn build(&self, a: &mut App) {
        use crate::{
            maps::origins_only,
            session::{SessionSetup, SessionTeardown, clear, reset},
        };
        let enter = OnEnter(GameState::StartingSession);
        a.add_systems(
            SessionTeardown,
            (
                triggers::reset,
                clear::<Footstep>,
                clear::<support::EnvironmentalHit>,
                clear::<digging::DigWeaponShared>,
            ),
        )
        .add_systems(
            enter.clone(),
            (
                weather::reset.run_if(origins_only),
                reset::<parts::Parts>,
                reset::<digging::Digging>,
                reset::<support::EnvironmentEvidence>,
            )
                .in_set(SessionSetup::Prepare),
        );
        triggers::register(a);
        a.init_resource::<parts::Parts>()
            .add_message::<Footstep>()
            .add_plugins(support::SupportPlugin)
            .register_required_components::<Player, hazards::BoundaryMonitor>()
            .add_systems(
                enter,
                (
                    triggers::spawn,
                    mud_sensors,
                    hazards::spawn.run_if(origins_only),
                )
                    .in_set(SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (
                    (hazards::boundaries, hazards::damage)
                        .in_set(GameStep::Combat)
                        .run_if(origins_only),
                    (slow.before(move_player), footfalls.after(move_player))
                        .in_set(GameStep::Movement),
                )
                    .run_if(in_state(GameState::Playing)),
            );
        if crate::maps::is_origins(a) {
            a.add_plugins((weather::WeatherPlugin, digging::DiggingPlugin));
        } else {
            a.init_resource::<digging::Digging>()
                .init_resource::<weather::Weather>()
                .add_message::<digging::DigWeaponShared>();
        }
    }
}

fn mud_sensors(mut c: Commands, g: Res<GameDefinition>, existing: Query<(), With<MudVolume>>) {
    let Some(m) = &g.environment.mud else { return };
    if !existing.is_empty() {
        return;
    }
    for v in &m.volumes {
        let Some(shape) = v.hull() else { continue };
        c.spawn((
            crate::gameplay::SessionEntity,
            MudVolume,
            Sensor,
            Name::new(v.id.clone()),
            shape,
            Transform::from_translation(v.position.into()),
            CollisionLayers::new(2u32, LayerMask::NONE),
        ));
    }
}
pub(crate) fn slow(
    g: Res<GameDefinition>,
    clock: Res<Time<Fixed>>,
    space: SpatialQuery,
    mud: Query<(), With<MudVolume>>,
    mut people: Query<
        (
            &Transform,
            &Collider,
            &crate::solo_revive::PerkInventory,
            &Vitality,
            &mut TerrainMotion,
        ),
        With<Player>,
    >,
) {
    let Some(m) = &g.environment.mud else { return };
    let mask = SpatialQueryFilter::from_mask(2u32);
    for (t, col, perks, h, mut motion) in &mut people {
        motion.muddy = matches!(h.state(), LifeState::Standing | LifeState::Downed)
            && space
                .shape_intersections(col, t.translation, Quat::IDENTITY, &mask)
                .into_iter()
                .any(|e| mud.contains(e));
        motion.clock += clock.delta_secs();
        if motion.clock + EPS < m.interval {
            continue;
        }
        let (goal, step) = if !motion.muddy {
            (1., 1.)
        } else if g
            .content
            .perks
            .iter()
            .any(|p| p.sprint.is_some() && perks.owned.contains(&p.id))
        {
            (m.stamin_scale, m.stamin_step)
        } else {
            (m.scale, m.step)
        };
        while motion.clock + EPS >= m.interval {
            motion.clock = (motion.clock - m.interval).max(0.);
            if motion.scale != goal {
                motion.scale = if motion.scale > goal + step {
                    motion.scale - step
                } else {
                    goal
                };
            }
        }
    }
}

fn footfalls(
    g: Res<GameDefinition>,
    clock: Res<Time<Fixed>>,
    hands: crate::presentation::offhand::Inventories,
    mut falls: MessageReader<crate::movement::Landing>,
    mut steps: MessageWriter<Footstep>,
    mut people: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &crate::movement::SprintState,
        &crate::movement::Mobility,
        &crate::weapons::WeaponInventory,
        &mut crate::movement::MotionFeedback,
    )>,
) {
    for fall in falls.read() {
        if let Ok((.., mut motion)) = people.get_mut(fall.owner) {
            motion.land(fall);
        }
    }
    let weapons = &g.content.weapons;
    for (owner, p, t, h, s, m, w, mut motion) in &mut people {
        let hand = hands
            .get(owner)
            .ok()
            .and_then(|(_, a, b, c, d)| crate::presentation::offhand::selection(a, b, c, d, &g));
        let (weapon, ads) = match hand {
            Some(sel) => (weapons.iter().find(|x| x.id == sel.weapon), 0.),
            None => (w.definition(weapons), w.ads),
        };
        let Some(weapon) = weapon else { continue };
        let speed = g.tuning.walk_speed / crate::assets::SOURCE_UNIT_METERS;
        if motion.advance(p, s, m, w, weapon, ads, speed, clock.delta_secs())
            && h.state() == LifeState::Standing
        {
            steps.write(Footstep {
                owner,
                position: t.translation - Vec3::Y * p.height * 0.5,
            });
        }
    }
}

#[test]
fn invalid_mud_intervals_fail_before_the_first_movement_tick() {
    let read = |interval| {
        serde_json::from_value::<MudDefinition>(serde_json::json!({
            "interval": interval, "scale": 0.6, "step": 0.1, "stamin_scale": 0.7,
            "stamin_step": 0.05, "volumes": []
        }))
    };
    for interval in [-1., 0., 1e-6] {
        assert!(read(interval).is_err());
    }
    assert_eq!(read(0.1).unwrap().interval, 0.1);
}
