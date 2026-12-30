use crate::{GameState, assets::GameDefinition, gameplay::GameStep, player::Player};
use avian3d::prelude::*;
use bevy::prelude::*;
pub mod brushes;
pub mod digging;
pub mod hazards;
pub mod parts;
pub mod support;
pub mod triggers;
pub mod weather;
#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct EnvironmentDefinition {
    pub mud: Option<MudDefinition>,
    pub triggers: Vec<triggers::TriggerDefinition>,
    pub brush_entities: Vec<brushes::BrushDefinition>,
    pub ownership: Vec<support::OwnershipDefinition>,
    pub digging: Option<digging::DigDefinition>,
    pub parts: Vec<parts::PartDefinition>,
    pub crafting_benches: Vec<crate::crafting::BenchDefinition>,
}
impl EnvironmentDefinition {
    pub(crate) fn trigger(&self, id: &str) -> Option<&triggers::TriggerDefinition> {
        self.triggers.iter().find(|trigger| trigger.id == id)
    }
}
#[derive(Clone, serde::Deserialize)]
pub struct MudDefinition {
    pub scale: f32,
    pub stamin_scale: f32,
    pub step: f32,
    pub stamin_step: f32,
    #[serde(deserialize_with = "crate::gameplay::clock::interval")]
    pub interval: f32,
    pub volumes: Vec<VolumeDefinition>,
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

#[derive(Clone, serde::Deserialize)]
pub struct VolumeDefinition {
    pub id: String,
    pub position: Vec3,
    pub vertices: Vec<Vec3>,
    #[serde(default)]
    pub contents: u32,
    #[serde(default)]
    pub surface_flags: Vec<u32>,
}
impl VolumeDefinition {
    pub(crate) fn collider(&self) -> Option<Collider> {
        if !self.position.is_finite() || self.vertices.iter().any(|vertex| !vertex.is_finite()) {
            return None;
        }
        Collider::convex_hull(&self.vertices)
    }
    pub(crate) fn transform(&self) -> Transform {
        Transform::from_translation(self.position)
    }
}
/// Avian casts include sensors. Skip authored triggers in movement queries
/// without changing the layers used by scripts or the game's own sensors.
#[derive(Component)]
#[require(Sensor)]
pub(crate) struct SceneSensor;

pub(crate) type SceneSensors<'w, 's> = Query<'w, 's, Entity, With<SceneSensor>>;

/// Stop at the first accepted collider. Avian can start another tree after
/// the callback returns false, so preserve the first match across trees.
pub(crate) fn any_overlap(
    query: &SpatialQuery,
    shape: &Collider,
    position: Vec3,
    rotation: Quat,
    filter: &SpatialQueryFilter,
    mut accept: impl FnMut(Entity) -> bool,
) -> bool {
    let mut found = false;
    query.shape_intersections_callback(shape, position, rotation, filter, |entity| {
        found = found || accept(entity);
        !found
    });
    found
}

pub(crate) fn is_clear(
    query: &SpatialQuery,
    shape: &Collider,
    position: Vec3,
    rotation: Quat,
    filter: &SpatialQueryFilter,
) -> bool {
    !any_overlap(query, shape, position, rotation, filter, |_| true)
}

pub fn solids(excluded: impl IntoIterator<Item = Entity>) -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(LayerMask::DEFAULT).with_excluded_entities(excluded)
}
pub const PLAYER_INGRESS_LAYER: u32 = 4;
pub const MONSTER_CLIP_LAYER: u32 = 64;
pub fn actor_solids(excluded: impl IntoIterator<Item = Entity>) -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(1u32 | MONSTER_CLIP_LAYER).with_excluded_entities(excluded)
}
pub fn player_solids(excluded: impl IntoIterator<Item = Entity>) -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(1u32 | PLAYER_INGRESS_LAYER).with_excluded_entities(excluded)
}
#[derive(Component)]
pub struct MudVolume;
#[derive(Message)]
pub struct Footstep {
    pub owner: Entity,
    pub position: Vec3,
}
#[derive(Component)]
pub struct TerrainMotion {
    pub muddy: bool,
    pub slick: bool,
    pub goo_contact: bool,
    pub cushioned: bool,
    pub(crate) slide_sound: Option<Entity>,
    pub step_up: f32,
    pub scale: f32,
    pub clock: f32,
}
impl Default for TerrainMotion {
    fn default() -> Self {
        Self {
            muddy: false,
            slick: false,
            goo_contact: false,
            cushioned: false,
            slide_sound: None,
            step_up: 0.,
            scale: 1.,
            clock: 0.,
        }
    }
}
pub struct EnvironmentPlugin;
impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                triggers::reset,
                crate::session::clear::<Footstep>,
                crate::session::clear::<support::EnvironmentalHit>,
                crate::session::clear::<digging::DigWeaponShared>,
            ),
        );
        app.add_systems(
            OnEnter(crate::GameState::StartingSession),
            (
                weather::reset.run_if(crate::maps::origins_only),
                crate::session::reset::<parts::Parts>,
                crate::session::reset::<digging::Digging>,
            )
                .in_set(crate::session::SessionSetup::Prepare),
        );
        triggers::register(app);
        app.add_message::<Footstep>()
            .add_plugins(support::SupportPlugin)
            .init_resource::<parts::Parts>()
            .register_required_components::<Player, hazards::BoundaryMonitor>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    triggers::spawn,
                    spawn,
                    hazards::spawn.run_if(crate::maps::origins_only),
                )
                    .in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                hazards::boundaries
                    .run_if(crate::maps::origins_only)
                    .in_set(GameStep::Combat)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                feedback
                    .in_set(GameStep::Movement)
                    .after(crate::player::move_player)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                slow.in_set(GameStep::Movement)
                    .before(crate::player::move_player)
                    .run_if(in_state(GameState::Playing)),
            );
        if crate::maps::is_origins(app) {
            app.add_plugins((weather::WeatherPlugin, digging::DiggingPlugin));
        } else {
            app.init_resource::<weather::Weather>()
                .init_resource::<digging::Digging>()
                .add_message::<digging::DigWeaponShared>();
        }
    }
}
fn spawn(mut commands: Commands, game: Res<GameDefinition>, existing: Query<(), With<MudVolume>>) {
    if !existing.is_empty() {
        return;
    }
    if let Some(mud) = &game.environment.mud {
        for volume in &mud.volumes {
            if let Some(shape) = volume.collider() {
                commands.spawn((
                    MudVolume,
                    crate::gameplay::SessionEntity,
                    shape,
                    Sensor,
                    CollisionLayers::new(2u32, LayerMask::NONE),
                    volume.transform(),
                    Name::new(volume.id.clone()),
                ));
            }
        }
    }
}
pub(crate) fn slow(
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    query: SpatialQuery,
    volumes: Query<(), With<MudVolume>>,
    mut players: Query<
        (
            &Transform,
            &Collider,
            &crate::perks::PerkInventory,
            &crate::life::Vitality,
            &mut TerrainMotion,
        ),
        With<Player>,
    >,
) {
    let Some(mud) = &game.environment.mud else {
        return;
    };
    for (pose, shape, owned, health, mut motion) in &mut players {
        let muddy = any_overlap(
            &query,
            shape,
            pose.translation,
            Quat::IDENTITY,
            &SpatialQueryFilter::from_mask(2u32),
            |entity| volumes.contains(entity),
        ) && matches!(
            health.state(),
            crate::life::LifeState::Standing | crate::life::LifeState::Downed
        );
        motion.muddy = muddy;
        let steps =
            crate::gameplay::clock::advance(&mut motion.clock, time.delta_secs(), mud.interval);
        if steps == 0 {
            continue;
        }
        let (target, step) = if !muddy {
            (1., 1.)
        } else if owned.effects(&game).any(|p| p.sprint.is_some()) {
            (mud.stamin_scale, mud.stamin_step)
        } else {
            (mud.scale, mud.step)
        };
        // Leaving mud or gaining Stamin-Up lifts the slowdown immediately.
        motion.scale = (motion.scale - step * steps as f32).max(target);
    }
}

fn feedback(
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &crate::life::Vitality,
        &crate::movement::SprintState,
        &crate::movement::Mobility,
        &crate::weapons::WeaponInventory,
        &mut crate::movement::MotionFeedback,
    )>,
    mut steps: MessageWriter<Footstep>,
    mut landings: MessageReader<crate::movement::Landing>,
    hands: crate::presentation::offhand::Inventories,
) {
    for landing in landings.read() {
        if let Ok((.., mut motion)) = players.get_mut(landing.owner) {
            motion.land(landing);
        }
    }
    for (owner, player, pose, health, sprint, mobility, inventory, mut motion) in &mut players {
        let selected = hands
            .get(owner)
            .ok()
            .and_then(|(_, lethal, tactical, mines, overrides)| {
                crate::presentation::offhand::selection(lethal, tactical, mines, overrides, &game)
            });
        let weapon = if let Some(selected) = &selected {
            game.content.weapon(&selected.weapon)
        } else {
            inventory.definition(&game.content.weapons)
        };
        let Some(weapon) = weapon else { continue };
        if motion.advance(
            player,
            sprint,
            mobility,
            inventory,
            weapon,
            if selected.is_some() {
                0.
            } else {
                inventory.ads
            },
            game.tuning.walk_speed / crate::assets::SOURCE_UNIT_METERS,
            time.delta_secs(),
        ) && health.state() == crate::life::LifeState::Standing
        {
            steps.write(Footstep {
                owner,
                position: pose.translation - Vec3::Y * player.height * 0.5,
            });
        }
    }
}

#[test]
fn any_overlap_preserves_filters_and_stops_across_physics_trees() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::test_support::fixed_physics_app();
    let ids = [RigidBody::Static, RigidBody::Kinematic].map(|body| {
        app.world_mut()
            .spawn((body, Collider::sphere(1.), Transform::IDENTITY))
            .id()
    });
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(move |spatial: SpatialQuery| {
            let shape = Collider::sphere(0.5);
            let touches = |p, filter: &SpatialQueryFilter| {
                spatial.shape_intersections(&shape, p, Quat::IDENTITY, filter)
            };
            assert_eq!(touches(Vec3::ZERO, &solids([])).len(), 2);
            for filter in [solids([]), solids([ids[0]]), solids([ids[1]]), solids(ids)] {
                for p in [Vec3::ZERO, Vec3::X, Vec3::Y * 2.] {
                    let hits = touches(p, &filter);
                    let mut visited = 0;
                    assert_eq!(
                        any_overlap(&spatial, &shape, p, Quat::IDENTITY, &filter, |_| {
                            visited += 1;
                            true
                        }),
                        !hits.is_empty()
                    );
                    assert_eq!(visited, usize::from(!hits.is_empty()));
                    for target in ids {
                        assert_eq!(
                            any_overlap(
                                &spatial,
                                &shape,
                                p,
                                Quat::IDENTITY,
                                &filter,
                                |other| other == target
                            ),
                            hits.contains(&target)
                        );
                    }
                }
            }
        })
        .unwrap();
}
