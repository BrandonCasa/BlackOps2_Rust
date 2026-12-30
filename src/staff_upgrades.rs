use crate::{
    GameState,
    gameplay::{GameStep, SessionEntity},
    input::GameInput,
    interactions::InteractionFocus,
    life::{LifeState, Vitality},
    player::Player,
    quests::{Element, MainQuest, QuestStage, SoulCollected, SoulCollector},
    weapons::{WeaponAction, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::prelude::*;
pub(crate) mod lights;
pub const ELEMENTS: [Element; 4] = [
    Element::Fire,
    Element::Ice,
    Element::Wind,
    Element::Lightning,
];
pub const WEAPONS: [&str; 4] = [
    "weapon.staff_fire_zm",
    "weapon.staff_water_zm",
    "weapon.staff_air_zm",
    "weapon.staff_lightning_zm",
];
pub(crate) const UPGRADED: [&str; 4] = [
    "weapon.staff_fire_upgraded_zm",
    "weapon.staff_water_upgraded_zm",
    "weapon.staff_air_upgraded_zm",
    "weapon.staff_lightning_upgraded_zm",
];
pub(crate) const RECIPES: [&str; 4] = [
    "elemental_staff_fire",
    "elemental_staff_water",
    "elemental_staff_air",
    "elemental_staff_lightning",
];

/// Portal, scoreboard and fist pickup order is Fire, Wind, Lightning, Ice.
/// Each entry indexes the upgrade stations (Fire, Ice, Wind, Lightning).
pub(crate) const CHAMBER_ORDER: [usize; 4] = [0, 2, 3, 1];

fn reveal_glow(index: usize) -> String {
    let family = ["fire", "ice", "air", "elec"][index];
    format!("maps/zombie_tomb/fx_tomb_elem_reveal_{family}_glow")
}

#[derive(Component)]
struct LoosePart;

fn spin_parts(time: Res<Time<Fixed>>, mut parts: Query<&mut Transform, With<LoosePart>>) {
    for mut pose in &mut parts {
        pose.rotate_y(time.delta_secs());
    }
}

pub(crate) fn part_glow(commands: &mut Commands, entity: Entity, id: &str) {
    let Some((recipe, piece)) = id.strip_prefix("part.").and_then(|s| s.split_once('.')) else {
        return;
    };
    let Some(index) = RECIPES.iter().position(|r| *r == recipe) else {
        return;
    };
    let center = match piece {
        "upper_staff" => Vec3::Y * [0.168, 0.186, 0.073, 0.171][index],
        "middle_staff" => Vec3::X * 0.119,
        "lower_staff" => Vec3::X * 0.059,
        "gem" => Vec3::X * 0.162,
        _ => return,
    };
    if matches!(
        (recipe, piece),
        (
            "elemental_staff_water",
            "upper_staff" | "middle_staff" | "lower_staff"
        ) | ("elemental_staff_fire", "middle_staff" | "lower_staff")
    ) {
        commands.entity(entity).insert(LoosePart);
    }
    crate::native_fx::attach(
        commands,
        reveal_glow(index),
        entity,
        Transform::from_translation(center),
    );
}

const PEDESTALS: [(Vec3, [f32; 3]); 4] = [
    (
        Vec3::new(4.266184, -17.765776, -5.59689),
        [345.447, 55.307, 0.713097],
    ),
    (
        Vec3::new(-1.671066, -17.84223, -6.888226),
        [345., 105.7, 0.],
    ),
    (
        Vec3::new(-4.290314, -17.77492, -5.576062),
        [346., 133.2, 0.],
    ),
    (Vec3::new(1.61798, -17.80413, -6.872478), [345.1, 77.6, 0.]),
];
const CHARGERS: [Vec3; 4] = [
    Vec3::new(256.6416, -9.179052, 207.057752),
    Vec3::new(268.6304, -9.230106, 195.06946),
    Vec3::new(268.88186, -9.205468, 206.8068),
    Vec3::new(256.6416, -9.230868, 195.083176),
];
#[derive(Resource, Default)]
pub struct StaffUpgrades {
    pub rings: [u8; 4],
    pub orb_shot: [bool; 4],
    pub unlocked: [bool; 4],
    pub inserted: [bool; 4],
    pub charged: [bool; 4],
    pub souls: [u32; 4],
    latched: bool,
    ring_delay: f32,
    readiness: [f32; 4],
    pickup_delay: [f32; 4],
    deposited: [Option<crate::weapons::AmmoSnapshot>; 4],
    reload_ready: [bool; 4],
    arrivals: Vec<(usize, f32)>,
}
impl StaffUpgrades {
    fn deposit(
        &mut self,
        index: usize,
        snapshot: Option<crate::weapons::AmmoSnapshot>,
        collector: Option<&mut SoulCollector>,
    ) {
        let full = self.charged[index]
            && snapshot
                .as_ref()
                .is_some_and(|s| s.reserve >= s.reserve_capacity);
        if self.charged[index] {
            self.deposited[index] = snapshot;
            self.reload_ready[index] = full;
        }
        self.inserted[index] = true;
        if let Some(collector) = collector {
            collector.active = !full;
            collector.collected = 0;
            collector.required = if self.charged[index] { u32::MAX } else { 20 };
        }
    }

    pub(crate) fn weapon(&self, index: usize) -> &'static str {
        if self.charged[index] {
            UPGRADED[index]
        } else {
            WEAPONS[index]
        }
    }
}
#[derive(Component)]
pub(crate) enum Target {
    Lever(usize),
    Charger(usize),
}
impl Target {
    pub(crate) fn use_point(&self, pose: &Transform) -> Vec3 {
        match self {
            Self::Lever(_) => pose.transform_point(Vec3::Y * 0.95),
            Self::Charger(_) => pose.translation,
        }
    }
}
#[derive(Component)]
pub(crate) struct Orb(pub(crate) usize);
#[derive(Component, Default)]
struct OrbPresentation {
    glow: Option<Entity>,
    trail: Option<Entity>,
    sound: Option<Entity>,
    shot: bool,
    started: bool,
    arrived: bool,
}
#[derive(Component)]
struct OrbApproach {
    phase: u8,
    looking: f32,
    poll: f32,
    path: Vec<Vec3>,
    next: usize,
}
#[derive(Component)]
struct OrbTransit {
    path: Vec<Vec3>,
    next: usize,
    teleport: usize,
}
#[derive(Component)]
struct Disc(usize);
#[derive(Component)]
struct StaffModel(usize);
#[derive(Component)]
#[require(Visibility)]
struct ChargerPresentation {
    phase: u8,
    model: Entity,
    pedestal: Transform,
    glow: Option<Entity>,
    sound: Option<Entity>,
}

#[cfg(feature = "dev-tools")]
pub(crate) fn start_at(world: &mut World, player: Entity, upgraded: bool, inserted: bool) {
    world
        .run_system_cached_with(crate::crafting::start_at, (player, inserted))
        .expect("staff crafting prerequisites");
    if !upgraded {
        return;
    }
    crate::staff_puzzles::stage_complete(world);
    let mut state = world.resource_mut::<StaffUpgrades>();
    state.orb_shot = [true; 4];
    state.unlocked = [true; 4];
    state.charged = [true; 4];
    state.souls = [20; 4];
    state.inserted = [inserted; 4];
    for (orb, mut visual, mut pose) in world
        .query::<(&Orb, &mut OrbPresentation, &mut Transform)>()
        .iter_mut(world)
    {
        visual.started = true;
        visual.shot = true;
        pose.translation = Vec3::from_array(crate::staff_puzzles::source::ORB_RETURN[orb.0][2]);
    }
    let shaft = upgraded_model(world.resource(), world.resource());
    for mut root in world
        .query_filtered::<&mut WorldAssetRoot, With<StaffModel>>()
        .iter_mut(world)
    {
        *root = shaft.clone();
    }
}

fn upgraded_model(game: &crate::assets::GameDefinition, server: &AssetServer) -> WorldAssetRoot {
    let scene = crate::assets::native_scene(game, "t6_wpn_zmb_staff_upg_world")
        .expect("upgraded staff model");
    WorldAssetRoot(server.load(scene.clone()))
}

pub struct StaffUpgradePlugin;
impl Plugin for StaffUpgradePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StaffUpgrades>()
            .add_observer(attach_staff_parts)
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (orbs, progress)
                    .chain()
                    .in_set(GameStep::Rewards)
                    .after(crate::quests::souls)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (charger_presentation, spin_parts)
                    .in_set(GameStep::Rewards)
                    .after(progress)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                select_interaction.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                FixedUpdate,
                interact
                    .in_set(GameStep::Interactions)
                    .after(crate::staff_puzzles::relay)
                    .run_if(in_state(GameState::Playing)),
            );
        lights::install(app);
    }
}
fn randomize(state: &mut StaffUpgrades, session: &mut crate::gameplay::Session) {
    let mut previous = 0;
    for ring in &mut state.rings {
        *ring = (previous + 1 + session.random() as u8 % 2) % 4;
        previous = *ring;
    }
}
fn setup(
    mut commands: Commands,
    mut state: ResMut<StaffUpgrades>,
    mut session: ResMut<crate::gameplay::Session>,
    game: Res<crate::assets::GameDefinition>,
    server: Res<AssetServer>,
    props: Query<(Entity, &Name), With<crate::assets::StaticPropRoot>>,
) {
    *state = default();
    randomize(&mut state, &mut session);
    let lever = crate::assets::native_scene(&game, "p6_zm_tm_puzzle_lever_switch")
        .expect("excavation ring lever");
    for (index, point) in crate::staff_puzzles::source::LEVERS {
        let yaw = [20., 336., 240.2, 114.][*index];
        commands.spawn((
            SessionEntity,
            Target::Lever(*index),
            WorldAssetRoot(server.load(lever.clone())),
            Transform::from_translation(Vec3::from_array(*point))
                .with_rotation(crate::staff_puzzles::native_rotation(0., yaw, 0.)),
        ));
    }
    for index in 0..4 {
        let family = ["fire", "water", "air", "bolt"][index];
        let asset = format!("t6_wpn_zmb_staff_{family}_world");
        let scene = crate::assets::native_scene(&game, &asset).expect("staff world model");
        let (point, [pitch, yaw, roll]) = PEDESTALS[index];
        let pedestal = Transform::from_translation(point)
            .with_rotation(crate::staff_puzzles::native_rotation(pitch, yaw, roll));
        let model = commands
            .spawn((
                SessionEntity,
                StaffModel(index),
                WorldAssetRoot(server.load(scene.clone())),
                pedestal,
                Visibility::Hidden,
            ))
            .id();
        let pitch = [344.8, 345.1, 344.9, 345.9][index];
        let yaw = if index == 2 { 0. } else { 270. };
        commands.spawn((
            SessionEntity,
            Target::Charger(index),
            ChargerPresentation {
                phase: 0,
                model,
                pedestal,
                glow: None,
                sound: None,
            },
            Transform::from_translation(CHARGERS[index])
                .with_rotation(crate::staff_puzzles::native_rotation(pitch, yaw, 0.)),
            SoulCollector {
                radius: 76.2,
                collected: 0,
                required: 20,
                active: false,
                ordinary_only: true,
            },
        ));
    }
    for (index, point) in [
        [0.8128, -14.3256, 0.8128],
        [-0.8128, -14.3256, -0.8128],
        [0.8128, -14.3256, -0.8128],
        [-0.8128, -14.3256, 0.8128],
    ]
    .into_iter()
    .enumerate()
    {
        let mut orb = commands.spawn((
            SessionEntity,
            Orb(index),
            OrbPresentation::default(),
            Transform::from_translation(Vec3::from_array(point)),
            Visibility::Hidden,
            ColliderDisabled,
            Collider::sphere(0.4),
            Sensor,
            CollisionLayers::new(crate::environment::brushes::BRUSH_LAYER, LayerMask::NONE),
            crate::environment::support::EnvironmentOwner::Quest,
        ));
        let model = [
            "p6_zm_tm_orb_fire_lod0",
            "p6_zm_tm_orb_ice_lod0",
            "p6_zm_tm_orb_wind_lod0",
            "p6_zm_tm_orb_lightning_lod0",
        ][index];
        if let Some(scene) = game
            .content
            .presentations
            .iter()
            .filter_map(|p| p.scene.as_ref())
            .find(|s| s.contains(model))
        {
            orb.insert(WorldAssetRoot(server.load(scene.clone())));
        }
    }
    let scene = game
        .content
        .presentations
        .iter()
        .filter_map(|p| p.scene.as_ref())
        .find(|s| s.contains("p6_zm_tm_chamber_mid_piece_lod0"));
    for (index, point) in [
        [-0.0254, -11.9888, 0.0127],
        [-0.0254, -10.5664, 0.0127],
        [-0.0254, -9.144, 0.0127],
        [-0.0508, -7.7216, 0.0254],
    ]
    .into_iter()
    .enumerate()
    {
        let mut disc = commands.spawn((
            SessionEntity,
            Disc(index),
            Transform::from_translation(Vec3::from_array(point)),
        ));
        if let Some(scene) = scene {
            disc.insert(WorldAssetRoot(server.load(scene.clone())));
        }
    }
    for (entity, name) in &props {
        if name.as_str().contains("p6_zm_tm_chamber_mid_piece") {
            commands.entity(entity).insert(Visibility::Hidden);
        }
    }
}
fn attach_staff_parts(
    event: On<bevy::world_serialization::WorldInstanceReady>,
    mut commands: Commands,
    staffs: Query<&StaffModel>,
    state: Res<StaffUpgrades>,
    game: Res<crate::assets::GameDefinition>,
    server: Res<AssetServer>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok(staff) = staffs.get(event.entity) else {
        return;
    };
    let id = state.weapon(staff.0);
    let definition = game.content.weapon_named(id).expect("staff definition");
    for (tag, model) in &definition.world_parts {
        let socket = children
            .iter_descendants(event.entity)
            .find(|&e| names.get(e).is_ok_and(|name| name.as_str() == tag))
            .expect("staff world socket");
        let scene = crate::assets::native_scene(&game, model).expect("staff attachment");
        commands.spawn((
            ChildOf(socket),
            WorldAssetRoot(server.load(scene.clone())),
            Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        ));
    }
}

fn charger_presentation(
    mut commands: Commands,
    state: Res<StaffUpgrades>,
    crafting: Res<crate::crafting::Crafting>,
    quest: Res<MainQuest>,
    game: Res<crate::assets::GameDefinition>,
    server: Res<AssetServer>,
    players: Query<&WeaponInventory, With<Player>>,
    holders: Query<(&crate::main_quest::Target, &Transform)>,
    mut models: Query<
        (&mut Transform, &mut Visibility),
        (Without<Target>, Without<crate::main_quest::Target>),
    >,
    mut chargers: Query<(Entity, &Target, &Transform, &mut ChargerPresentation)>,
) {
    for (entity, target, pose, mut visual) in &mut chargers {
        let Target::Charger(index) = target else {
            continue;
        };
        let phase = if !state.inserted[*index] {
            0
        } else if state.charged[*index] {
            2
        } else {
            1
        };
        if let Ok((mut transform, mut visibility)) = models.get_mut(visual.model) {
            let available = crafting.crafted.contains(RECIPES[*index])
                && !players.iter().any(|w| w.owns_staff(state.weapon(*index)));
            let mut display = if phase > 0 { *pose } else { visual.pedestal };
            if quest.placed.contains(&ELEMENTS[*index])
                && let Some((_, holder)) = holders.iter().find(|(t, _)| {
                    matches!(t,
                    crate::main_quest::Target::Staff { index: slot, .. } if slot == index)
                })
            {
                display = *holder
                    * Transform::from_xyz(0.254, 1.2192, 0.)
                        .with_rotation(Quat::from_rotation_z(15_f32.to_radians()));
            }
            transform.set_if_neq(display);
            visibility.set_if_neq(if available {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        if phase != visual.phase {
            if let Some(glow) = visual.glow.take() {
                commands.entity(glow).try_despawn();
            }
            if let Some(sound) = visual.sound.take() {
                commands.entity(sound).try_despawn();
            }
            if phase == 2 {
                if visual.phase == 1 {
                    commands
                        .entity(visual.model)
                        .insert(upgraded_model(&game, &server));
                }
                visual.sound = Some(crate::audio::emit_loop(
                    &mut commands,
                    "zmb_squest_charge_soul_full_loop",
                    crate::audio::SoundSource::attached(entity),
                ));
            }
            visual.phase = phase;
        }
        if phase == 2 && state.pickup_delay[*index] <= 0. && visual.glow.is_none() {
            visual.glow = Some(crate::native_fx::attach(
                &mut commands,
                reveal_glow(*index),
                entity,
                Transform::from_xyz(0., 0.2032, 0.),
            ));
        }
    }
}
fn orbs(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<StaffUpgrades>,
    puzzles: Res<crate::staff_puzzles::StaffPuzzles>,
    mut hits: MessageReader<crate::environment::support::EnvironmentalHit>,
    mut orbs: Query<(
        Entity,
        &Orb,
        &mut Transform,
        &mut Visibility,
        Option<&mut OrbTransit>,
        Option<&mut OrbApproach>,
        &mut OrbPresentation,
    )>,
    players: Query<(&Player, &Transform), Without<Orb>>,
    mut discs: Query<(&Disc, &mut Transform), (Without<Orb>, Without<Player>)>,
    mut session: ResMut<crate::gameplay::Session>,
) {
    state.ring_delay = (state.ring_delay - time.delta_secs()).max(0.);
    for hit in hits.read() {
        if let Ok((_, orb, _, _, None, None, presentation)) = orbs.get(hit.target)
            && presentation.arrived
            && puzzles.first[orb.0]
            && puzzles.second[orb.0]
            && !state.unlocked[orb.0]
            && hit.weapon.0 == WEAPONS[orb.0]
        {
            state.orb_shot[orb.0] = true;
        }
    }
    for (entity, orb, mut pose, mut visibility, transit, approach, mut presentation) in &mut orbs {
        if puzzles.first[orb.0] && !presentation.started {
            presentation.started = true;
            let returning = crate::staff_puzzles::source::ORB_RETURN[orb.0];
            pose.translation = Vec3::from_array(returning[1]);
            *visibility = Visibility::Inherited;
            commands.entity(entity).insert(OrbApproach {
                phase: 1,
                looking: 0.,
                poll: 0.,
                path: Vec::new(),
                next: 0,
            });
            crate::audio::emit(
                &mut commands,
                "zmb_squest_crystal_leave",
                crate::audio::SoundSource::attached(entity),
            );
            presentation.sound = Some(crate::audio::emit_loop(
                &mut commands,
                "zmb_squest_crystal_loop",
                crate::audio::SoundSource::attached(entity),
            ));
            continue;
        }
        if let Some(mut approach) = approach {
            if approach.phase == 1 {
                approach.poll += time.delta_secs();
                while approach.poll >= 0.1 {
                    approach.poll -= 0.1;
                    let occupied = players.iter().any(|(_, body)| {
                        (body.translation - Vec3::new(262.636, -7.9756, 200.8124))
                            .with_y(0.)
                            .length_squared()
                            < 45.72_f32.powi(2)
                    });
                    let looking = players.iter().any(|(player, body)| {
                        let delta = pose.translation - (body.translation - Vec3::Y * 0.85);
                        let forward = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.)
                            * Vec3::NEG_Z;
                        delta.with_y(0.).length_squared() < 4.572_f32.powi(2)
                            && delta.normalize_or_zero().dot(forward) > 30_f32.to_radians().cos()
                    });
                    approach.looking = if !occupied || looking {
                        approach.looking + 0.1
                    } else {
                        0.
                    };
                }
                if approach.looking >= 1. {
                    let returning = crate::staff_puzzles::source::ORB_RETURN[orb.0];
                    approach.path = vec![
                        Vec3::from_array(returning[0]),
                        Vec3::from_array(returning[0]) + Vec3::Y * 25.4,
                    ];
                    approach.phase = 2;
                    presentation.trail = Some(crate::native_fx::attach(
                        &mut commands,
                        "maps/zombie_tomb/fx_tomb_puzzle_plinth_trail",
                        entity,
                        Transform::IDENTITY,
                    ));
                }
            } else if approach.phase == 3 {
                if puzzles.second[orb.0] {
                    approach.path = crate::staff_puzzles::source::ORB_DESCENT
                        .iter()
                        .map(|p| Vec3::from_array(*p))
                        .collect();
                    approach.path.push(Vec3::from_array(
                        [
                            [0.8128, -14.3256, 0.8128],
                            [-0.8128, -14.3256, -0.8128],
                            [0.8128, -14.3256, -0.8128],
                            [-0.8128, -14.3256, 0.8128],
                        ][orb.0],
                    ));
                    approach.next = 0;
                    approach.phase = 4;
                    *visibility = Visibility::Inherited;
                    state.ring_delay = f32::MAX;
                }
            } else if approach.next < approach.path.len() {
                let destination = approach.path[approach.next];
                let delta = destination - pose.translation;
                pose.translation += delta.clamp_length_max(7.62 * time.delta_secs());
                if pose.translation.distance(destination) < 0.001 {
                    approach.next += 1;
                }
            } else if approach.phase == 2 {
                pose.translation =
                    Vec3::from_array(crate::staff_puzzles::source::ORB_DESCENT[0]) + Vec3::Y * 76.2;
                *visibility = Visibility::Hidden;
                approach.phase = 3;
            } else {
                presentation.arrived = true;
                state.ring_delay = 0.;
                commands
                    .entity(entity)
                    .remove::<(OrbApproach, ColliderDisabled)>()
                    .insert(crate::environment::support::ShootableEnvironment);
                if let Some(trail) = presentation.trail.take() {
                    commands.entity(trail).try_despawn();
                }
                crate::audio::emit(
                    &mut commands,
                    "zmb_squest_crystal_arrive",
                    crate::audio::SoundSource::attached(entity),
                );
            }
            continue;
        }
        if state.orb_shot[orb.0] && !presentation.shot {
            if let Some(sound) = presentation.sound.take() {
                commands.entity(sound).try_despawn();
            }
            presentation.shot = true;
            crate::audio::emit(
                &mut commands,
                "zmb_squest_crystal_charge",
                crate::audio::SoundSource::attached(entity),
            );
            presentation.sound = Some(crate::audio::emit_loop(
                &mut commands,
                "zmb_squest_crystal_charge_loop",
                crate::audio::SoundSource::attached(entity),
            ));
        }
        if let Some(mut transit) = transit {
            if transit.next < transit.path.len() {
                let destination = transit.path[transit.next];
                let delta = destination - pose.translation;
                if transit.next == transit.teleport {
                    pose.translation = destination;
                } else {
                    pose.translation += delta.clamp_length_max(7.62 * time.delta_secs());
                }
                if pose.translation.distance(destination) < 0.001 {
                    transit.next += 1;
                    if transit.next == 1 {
                        randomize(&mut state, &mut session);
                        state.ring_delay = 1.;
                    }
                }
            } else {
                if let Some(trail) = presentation.trail.take() {
                    commands.entity(trail).try_despawn();
                }
                state.unlocked[orb.0] = true;
                commands.entity(entity).remove::<OrbTransit>();
                crate::audio::emit(
                    &mut commands,
                    "zmb_squest_crystal_arrive",
                    crate::audio::SoundSource::attached(entity),
                );
            }
            continue;
        }
        let available = presentation.arrived && !state.unlocked[orb.0];
        visibility.set_if_neq(if available || state.unlocked[orb.0] {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if (presentation.shot || state.unlocked[orb.0]) && presentation.glow.is_none() {
            presentation.glow = Some(crate::native_fx::attach(
                &mut commands,
                reveal_glow(orb.0),
                entity,
                Transform::IDENTITY,
            ));
        }
        let orientation = [2, 0, 3, 1][orb.0];
        if available
            && state.orb_shot[orb.0]
            && state.ring_delay <= 0.
            && state.rings.into_iter().all(|r| r == orientation)
        {
            let ascent = crate::staff_puzzles::source::ORB_ASCENT;
            let mut path = vec![Vec3::new(
                pose.translation.x,
                ascent[0][1],
                pose.translation.z,
            )];
            path.extend(ascent.iter().map(|p| Vec3::from_array(*p)));
            path.push(*path.last().unwrap() + Vec3::Y * 50.8);
            let teleport = path.len();
            let returning = crate::staff_puzzles::source::ORB_RETURN[orb.0];
            path.push(Vec3::from_array(returning[0]) + Vec3::Y * 25.4);
            path.extend(returning.iter().map(|p| Vec3::from_array(*p)));
            commands
                .entity(entity)
                .insert((
                    OrbTransit {
                        path,
                        next: 0,
                        teleport,
                    },
                    ColliderDisabled,
                ))
                .remove::<crate::environment::support::ShootableEnvironment>();
            presentation.trail = Some(crate::native_fx::attach(
                &mut commands,
                "maps/zombie_tomb/fx_tomb_puzzle_plinth_trail",
                entity,
                Transform::IDENTITY,
            ));
            state.ring_delay = f32::MAX;
            crate::audio::emit(
                &mut commands,
                "zmb_squest_crystal_leave",
                crate::audio::SoundSource::attached(entity),
            );
        }
    }
    for (disc, mut pose) in &mut discs {
        pose.rotation =
            Quat::from_rotation_y(state.rings[disc.0] as f32 * std::f32::consts::FRAC_PI_2);
    }
}

#[test]
fn staff_charger_propagates_visibility_to_its_reveal_glow() {
    let mut world = World::new();
    let charger = world.spawn(ChargerPresentation {
        phase: 0,
        model: Entity::PLACEHOLDER,
        pedestal: Transform::IDENTITY,
        glow: None,
        sound: None,
    });
    assert_eq!(charger.get::<Visibility>(), Some(&Visibility::Inherited));
    assert!(charger.contains::<InheritedVisibility>());
}

#[test]
fn orb_collision_changes_only_on_arrival_and_departure() {
    use crate::environment::support::{EnvironmentalHit, ShootableEnvironment};

    let mut app = App::new();
    app.init_resource::<Time<Fixed>>()
        .init_resource::<StaffUpgrades>()
        .init_resource::<crate::staff_puzzles::StaffPuzzles>()
        .init_resource::<crate::gameplay::Session>()
        .add_message::<EnvironmentalHit>()
        .add_systems(Update, orbs);
    let orb = app
        .world_mut()
        .spawn((
            Orb(0),
            OrbPresentation::default(),
            Transform::IDENTITY,
            Visibility::Hidden,
            ColliderDisabled,
        ))
        .id();
    fn changed<C: Component>(app: &App, orb: Entity) -> u32 {
        app.world()
            .entity(orb)
            .get_ref::<C>()
            .unwrap()
            .last_changed()
            .get()
    }
    let disabled_at = changed::<ColliderDisabled>(&app, orb);
    app.update();
    assert_eq!(changed::<ColliderDisabled>(&app, orb), disabled_at);
    app.world_mut().entity_mut(orb).insert(OrbApproach {
        phase: 4,
        looking: 0.,
        poll: 0.,
        path: Vec::new(),
        next: 0,
    });
    app.update();
    assert!(app.world().get::<ColliderDisabled>(orb).is_none());
    let enabled_at = changed::<ShootableEnvironment>(&app, orb);
    app.update();
    assert_eq!(changed::<ShootableEnvironment>(&app, orb), enabled_at);
    let mut state = app.world_mut().resource_mut::<StaffUpgrades>();
    state.orb_shot[0] = true;
    state.rings = [2; 4];
    app.update();
    assert!(app.world().get::<ShootableEnvironment>(orb).is_none());
    assert!(app.world().get::<ColliderDisabled>(orb).is_some());
}

fn progress(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<StaffUpgrades>,
    mut events: MessageReader<SoulCollected>,
    targets: Query<(Entity, &Target, &Transform)>,
    mut collectors: Query<&mut SoulCollector>,
    enemies: Query<&Transform, With<crate::enemies::Zombie>>,
    mut quest: ResMut<MainQuest>,
) {
    let dt = time.delta_secs();
    for event in events.read() {
        let Ok((_, Target::Charger(index), center)) = targets.get(event.collector) else {
            continue;
        };
        if let Ok(pose) = enemies.get(event.enemy) {
            crate::quests::soul_effect(
                &mut commands,
                pose.translation,
                center.translation + Vec3::Y * 0.127,
                1.,
                0.5,
            );
        }
        if state.charged[*index] {
            state.arrivals.push((*index, 1.5));
            continue;
        }
        state.souls[*index] = (state.souls[*index] + 1).min(20);
        if event.completed {
            state.readiness[*index] = 0.5;
        }
    }
    for (index, timer) in &mut state.arrivals {
        *timer -= dt;
        let _ = index;
    }
    let arrived: Vec<_> = state
        .arrivals
        .iter()
        .filter(|(_, t)| *t <= 0.)
        .map(|(i, _)| *i)
        .collect();
    state.arrivals.retain(|(_, t)| *t > 0.);
    for index in arrived {
        if let Some(snapshot) = state.deposited[index].as_mut() {
            let capacity = snapshot.reserve_capacity;
            snapshot.reserve = snapshot.reserve.saturating_add(capacity / 20).min(capacity);
            if snapshot.reserve == capacity
                && let Some((entity, _, _)) = targets
                    .iter()
                    .find(|(_, target, _)| matches!(target, Target::Charger(i) if *i == index))
                && let Ok(mut collector) = collectors.get_mut(entity)
            {
                collector.active = false;
            }
            state.reload_ready[index] = true;
        }
    }
    for (index, element) in ELEMENTS.into_iter().enumerate() {
        state.pickup_delay[index] = (state.pickup_delay[index] - dt).max(0.);
        if state.readiness[index] > 0. {
            state.readiness[index] = (state.readiness[index] - dt).max(0.);
            if state.readiness[index] == 0. {
                state.charged[index] = true;
                state.pickup_delay[index] = 0.65;
                quest.upgraded.insert(element);
                if let Some((entity, _, _)) = targets
                    .iter()
                    .find(|(_, t, _)| matches!(t,Target::Charger(i) if *i==index))
                {
                    crate::audio::emit(
                        &mut commands,
                        "zmb_squest_charge_soul_full",
                        crate::audio::SoundSource::attached(entity),
                    );
                }
            }
        }
    }
    if quest.upgraded.len() == 4 {
        quest.transition(QuestStage::UpgradeStaffs, QuestStage::PlaceStaffs);
    }
}
fn select_interaction(
    search: Res<crate::interactions::InteractionSearch>,
    spatial: SpatialQuery,
    state: Res<StaffUpgrades>,
    targets: Query<(Entity, &Target, &Transform)>,
    inventories: Query<&WeaponInventory>,
) {
    let Ok(inventory) = inventories.get(search.owner) else {
        return;
    };
    for (entity, target, pose) in &targets {
        if let Some(score) = search.visible(&spatial, target.use_point(pose), 3.048, 0.7, 0.1) {
            let fallback = match target {
                Target::Lever(_) => false,
                Target::Charger(i) => {
                    !state.unlocked[*i]
                        || !state.inserted[*i]
                            && !inventory
                                .active()
                                .is_some_and(|w| w.definition.0 == state.weapon(*i))
                }
            };
            search.offer(entity, score, fallback);
        }
    }
}

pub(crate) fn interact(
    mut commands: Commands,
    input: Res<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    mut state: ResMut<StaffUpgrades>,
    mut focus: ResMut<InteractionFocus>,
    game: Res<crate::assets::GameDefinition>,
    mut targets: Query<(Entity, &Target, &Transform, Option<&mut SoulCollector>), Without<Player>>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &mut WeaponInventory,
        Has<crate::perks::PerkDrinking>,
        Option<&crate::actions::HandReservation>,
    )>,
) {
    if !input.continuing_use() {
        state.latched = false;
    }
    let Ok((_, _, _, health, mut inventory, drinking, reservation)) = players.single_mut() else {
        return;
    };
    if health.state() != LifeState::Standing {
        return;
    }
    let Some(entity) = focus.target else {
        return;
    };
    let Ok((_, target, _, collector)) = targets.get_mut(entity) else {
        return;
    };
    let key = settings.label(crate::input::Action::Interact);
    let pressed = input.use_held
        && !state.latched
        && !drinking
        && reservation.is_none()
        && inventory.action == WeaponAction::Ready;
    match target {
        Target::Lever(index) => {
            focus.prompt = format!(
                "Press {key} to rotate excavation ring ({})",
                state.rings[*index]
            );
            if !pressed || state.ring_delay > 0. {
                return;
            }
            state.rings[*index] = (state.rings[*index] + 3) % 4;
            state.ring_delay = 1.;
            crate::audio::emit(
                &mut commands,
                "zmb_crypt_lever",
                crate::audio::SoundSource::attached(entity),
            );
        }
        Target::Charger(index) => {
            if !state.unlocked[*index] {
                focus.prompt = "Complete the elemental puzzles and excavation alignment".into();
                return;
            }
            if state.inserted[*index]
                && (!state.charged[*index]
                    || state.pickup_delay[*index] > 0.
                    || state.deposited[*index].is_some() && !state.reload_ready[*index])
            {
                focus.prompt = format!("Staff charging: {}/20", state.souls[*index]);
                return;
            }
            focus.prompt = if state.inserted[*index] {
                format!("Press {key} to retrieve upgraded staff")
            } else {
                format!("Press {key} to insert staff")
            };
            if !pressed {
                return;
            }
            if state.inserted[*index] {
                let id = state.weapon(*index);
                let Some(definition) = game.content.weapon_named(id) else {
                    return;
                };
                if inventory.exchange_staff(definition).is_err() {
                    return;
                }
                if let Some(snapshot) = state.deposited[*index].take() {
                    inventory.restore_received(definition, &snapshot);
                } else {
                    inventory.fill_received(definition);
                }
                state.inserted[*index] = false;
                if let Some(mut collector) = collector {
                    collector.active = false;
                }
                state.arrivals.retain(|(i, _)| *i != *index);
            } else {
                let expected = state.weapon(*index);
                if !inventory
                    .active()
                    .is_some_and(|w| w.definition.0 == expected)
                {
                    return;
                }
                let snapshot = game
                    .content
                    .weapon_named(expected)
                    .and_then(|w| inventory.ammo_snapshot(w));
                if inventory.deposit_active().is_err() {
                    return;
                }
                state.deposit(*index, snapshot, collector.map(|c| c.into_inner()));
                if inventory.active().is_none()
                    && let Some(fists) = game.content.weapon_named("weapon.zombie_fists_zm")
                {
                    let _ = inventory.grant(fists);
                }
            }
            crate::audio::emit(
                &mut commands,
                "zmb_squest_charge_place_staff",
                crate::audio::SoundSource::attached(entity),
            );
        }
    }
    state.latched = true;
    focus.accepted += 1;
}

#[test]
fn a_full_upgraded_staff_needs_no_soul_to_retrieve() {
    let weapons = crate::test_support::weapons();
    let mut state = StaffUpgrades::default();
    state.charged[0] = true;
    let staff = weapons.iter().find(|w| w.id.0 == state.weapon(0)).unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(staff).unwrap();
    inventory.fill_received(staff);
    let mut snapshot = inventory.ammo_snapshot(staff).unwrap();
    let mut collector = SoulCollector {
        radius: 76.2,
        collected: 0,
        required: 20,
        active: false,
        ordinary_only: true,
    };
    state.deposit(0, Some(snapshot.clone()), Some(&mut collector));
    assert!(state.inserted[0] && state.reload_ready[0]);
    assert!(!collector.active);
    snapshot.reserve -= 1;
    state.deposit(0, Some(snapshot), Some(&mut collector));
    assert!(collector.active && !state.reload_ready[0]);
}
