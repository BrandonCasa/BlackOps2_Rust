use crate::animation::BlendGraphHandle;
use crate::{
    GameState,
    access::ZoneAccess,
    assets::GameDefinition,
    crafting::Crafting,
    gameplay::{GameStep, SessionEntity},
    input::GameInput,
    interactions::{InteractionFocus, InteractionRejection},
    life::{LifeState, Vitality},
    player::Player,
    weapons::{WeaponAction, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::prelude::*;
mod crystals;
mod source;
const OPEN_SECONDS: f32 = 12.;
const CLOSE_SECONDS: f32 = 5.9666667;
const FLASH_HOLD: f32 = 0.3;
const FLASH_FADE: f32 = 0.5;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PortalPhase {
    #[default]
    Closed,
    Opening(f32),
    Open,
    Closing(f32),
}
#[derive(Resource, Default)]
pub struct Portals {
    pub gramophone: Option<usize>,
    pub entrances: [PortalPhase; 4],
    pub returns: [f32; 4],
    return_closing: [f32; 4],
    pub excavation_open: bool,
    pub trips: u32,
    pub visited: [bool; 4],
    pub return_unlocked: [bool; 4],
    pub crystals_ready: [bool; 4],
    excavation_covers: Vec<Entity>,
    opening_stairs: f32,
    latched: bool,
    cooldown: f32,
    flash_remaining: f32,
}
impl Portals {
    pub(crate) fn flash_opacity(&self) -> f32 {
        (self.flash_remaining / FLASH_FADE).clamp(0., 1.)
    }
}
#[derive(Component)]
pub(crate) struct Transit {
    remaining: f32,
    destination: source::SourcePose,
    effect: Entity,
}
#[derive(Component)]
#[require(crate::animation::SceneClips)]
struct PortalFrame {
    element: usize,
    exit: bool,
    source: Handle<Gltf>,
    effect: Option<Entity>,
    sound: Option<Entity>,
    phase: u8,
}
#[derive(Component)]
pub(crate) enum Target {
    Gramophone(usize),
    Entrance,
    Return(usize),
}
pub struct PortalPlugin;
impl Plugin for PortalPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Portals>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                select_interaction.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                FixedUpdate,
                (tick, interact, travel, crystals::update, presentation)
                    .chain()
                    .in_set(GameStep::Interactions)
                    .after(crate::perks::vendors_interaction)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn setup(
    mut commands: Commands,
    mut portals: ResMut<Portals>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    props: Query<(Entity, &Name), With<crate::assets::StaticPropRoot>>,
    children: Query<&Children>,
    brushes: Query<(Entity, &crate::environment::brushes::MapBrush)>,
) {
    *portals = default();
    for source in &game.environment.brush_entities {
        let Some(name) = source.source.get("targetname") else {
            continue;
        };
        if !matches!(
            name.as_str(),
            "chamber_entrance" | "junk_nml_chamber_clip" | "junk_nml_chamber"
        ) {
            continue;
        }
        let Some((entity, _)) = brushes.iter().find(|(_, brush)| brush.id == source.id) else {
            continue;
        };
        portals.excavation_covers.push(entity);
        let mut cover = commands.entity(entity);
        cover
            .remove::<ColliderDisabled>()
            .insert(Visibility::Inherited);
        if name == "chamber_entrance" {
            cover.remove::<Sensor>().insert((
                RigidBody::Static,
                crate::assets::WorldContents(1),
                crate::assets::world_collision_layers(1),
            ));
        }
    }
    for (entity, name) in &props {
        if name.as_str() == "fxanim_zom_tomb_portal_mod"
            || name.as_str().starts_with("p6_zm_tm_elm_plinth_top_")
        {
            commands
                .entity(entity)
                .insert((Visibility::Hidden, ColliderDisabled));
            for child in children.iter_descendants(entity) {
                commands.entity(child).insert(ColliderDisabled);
            }
        }
    }
    let gramophone =
        crate::assets::native_scene(&game, "p6_zm_tm_gramophone").expect("Gramophone scene");
    for (index, position) in source::GRAMOPHONES.iter().enumerate() {
        let yaw = [283.8_f32, 173.4, 273.8, 7., 277.4][index];
        commands.spawn((
            SessionEntity,
            Target::Gramophone(index),
            WorldAssetRoot(server.load(gramophone.clone())),
            Visibility::Hidden,
            Transform::from_translation(Vec3::from_array(*position))
                .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
        ));
    }
    for i in 0..4 {
        commands.spawn((
            SessionEntity,
            Target::Entrance,
            Transform::from_translation(Vec3::from_array(source::ENTRANCES[i])),
        ));
        commands.spawn((
            SessionEntity,
            Target::Return(i),
            Transform::from_translation(Vec3::from_array(source::EXITS[i])),
        ));
        if let Some(scene) = crate::assets::native_scene(&game, "fxanim_zom_tomb_portal_mod") {
            for (exit, pose) in [
                (false, source::ENTRANCE_FRAMES[i]),
                (true, source::RETURN_FRAMES[i]),
            ] {
                commands.spawn((
                    SessionEntity,
                    PortalFrame {
                        element: i,
                        exit,
                        effect: None,
                        sound: None,
                        phase: 0,
                        source: server
                            .load_builder()
                            .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                                settings.load_animations = false;
                            })
                            .load(scene.split('#').next().unwrap_or(scene).to_owned()),
                    },
                    WorldAssetRoot(
                        server
                            .load_builder()
                            .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                                settings.load_animations = false;
                            })
                            .load(scene.clone()),
                    ),
                    Transform::from_translation(Vec3::from_array(pose.feet)).with_rotation(
                        Quat::from_rotation_y(pose.yaw + std::f32::consts::FRAC_PI_2),
                    ),
                    Visibility::Hidden,
                ));
            }
        }
    }
    crystals::spawn(&mut commands, &game, &server);
}
fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut portals: ResMut<Portals>,
    mut access: ResMut<ZoneAccess>,
    game: Res<GameDefinition>,
) {
    let dt = time.delta_secs();
    portals.cooldown = (portals.cooldown - dt).max(0.);
    portals.flash_remaining = (portals.flash_remaining - dt).max(0.);
    for index in 0..4 {
        let phase = &mut portals.entrances[index];
        *phase = match *phase {
            PortalPhase::Opening(t) if t <= dt => PortalPhase::Open,
            PortalPhase::Opening(t) => PortalPhase::Opening(t - dt),
            PortalPhase::Closing(t) if t <= dt => PortalPhase::Closed,
            PortalPhase::Closing(t) => PortalPhase::Closing(t - dt),
            p => p,
        };
        if *phase == PortalPhase::Open {
            portals.return_unlocked[index] = true;
        }
    }
    for index in 0..4 {
        portals.return_closing[index] = (portals.return_closing[index] - dt).max(0.);
        let previous = portals.returns[index];
        portals.returns[index] = (previous - dt).max(0.);
        if previous > 0. && portals.returns[index] == 0. {
            portals.return_closing[index] = CLOSE_SECONDS;
        }
    }
    if portals.excavation_open {
        return;
    }
    let unlocked = access.is_changed()
        && game.access.flag_links.iter().any(|link| {
            link.flag == "activate_zone_crypt"
                && link.connections.iter().any(|id| access.opened(id))
        });
    let opening = portals.opening_stairs > 0.;
    if opening {
        portals.opening_stairs -= dt;
    }
    if unlocked || (opening && portals.opening_stairs <= 0.) {
        open_excavation(&mut commands, &game, &mut access, &mut portals);
    }
}

fn open_excavation(
    commands: &mut Commands,
    game: &GameDefinition,
    access: &mut ZoneAccess,
    portals: &mut Portals,
) {
    portals.opening_stairs = 0.;
    portals.excavation_open = true;
    access.set_flag(&game.content, &game.access, "activate_zone_crypt");
    for &entity in &portals.excavation_covers {
        commands
            .entity(entity)
            .insert((ColliderDisabled, Visibility::Hidden));
    }
}

fn unlock_chamber(game: &GameDefinition, access: &mut ZoneAccess) {
    access
        .activated
        .insert(crate::origins::ZoneId("zone.chamber_0".into()));
    access.set_flag(&game.content, &game.access, "activate_zone_chamber");
}

#[cfg(feature = "dev-tools")]
pub(crate) fn start_visited(world: &mut World, in_chamber: bool) {
    use crate::movement::Mobility;
    use bevy::ecs::system::RunSystemOnce;

    let setup =
        move |mut commands: Commands,
              game: Res<GameDefinition>,
              mut portals: ResMut<Portals>,
              mut access: ResMut<ZoneAccess>,
              mut sites: Query<(&Target, &mut Visibility)>,
              mut plinths: Query<&mut crystals::CrystalPlinth>,
              player: Single<(Entity, &mut Player, &mut Transform, &mut Mobility)>| {
            open_excavation(&mut commands, &game, &mut access, &mut portals);
            unlock_chamber(&game, &mut access);
            access.refresh(&game.content);
            portals.visited = [true; 4];
            portals.return_unlocked = [true; 4];
            portals.crystals_ready = [true; 4];
            crystals::mark_ready(&mut plinths);
            portals.trips = 8;
            if in_chamber {
                portals.gramophone = Some(3);
                portals.entrances[2] = PortalPhase::Open;
                portals.trips += 1;
                for (site, mut visibility) in &mut sites {
                    if matches!(site, Target::Gramophone(3)) {
                        *visibility = Visibility::Inherited;
                    }
                }
                let (entity, mut player, mut pose, mut mobility) = player.into_inner();
                let arrival = source::ARRIVAL_POSES[2][0];
                relocate(
                    &mut commands,
                    entity,
                    &mut player,
                    &mut pose,
                    &mut mobility,
                    Vec3::from_array(arrival.feet),
                );
                player.yaw = arrival.yaw;
                player.pitch = arrival.pitch;
            }
        };
    world.run_system_once(setup).expect("Portal checkpoint");
}

pub fn relocate(
    commands: &mut Commands,
    entity: Entity,
    player: &mut Player,
    pose: &mut Transform,
    mobility: &mut crate::movement::Mobility,
    feet: Vec3,
) {
    pose.translation = feet + Vec3::Y * player.height * 0.5;
    player.velocity = Vec3::ZERO;
    player.grounded = false;
    mobility.airborne = false;
    mobility.fall_speed = 0.;
    mobility.peak = feet.y;
    mobility.dive = None;
    commands.entity(entity).insert((
        // Movement may have already synced this body's old position this tick.
        // Avian gives a changed Position precedence over Transform on writeback.
        Position(pose.translation),
        crate::movement::platforms::PlatformSupport::default(),
        crate::player::PreviousEye(player.eye(pose)),
    ));
    commands.queue(crate::rendering::reset_history);
}
const RECORDS: [&str; 5] = ["master", "fire", "air", "elec", "ice"];

fn select_interaction(
    search: Res<crate::interactions::InteractionSearch>,
    spatial: SpatialQuery,
    portals: Res<Portals>,
    crafting: Res<Crafting>,
    targets: Query<(Entity, &Target, &Transform)>,
) {
    for (entity, target, pose) in &targets {
        let fallback = match target {
            Target::Entrance => continue,
            Target::Return(i) if !portals.return_unlocked[*i] => continue,
            Target::Return(_) => false,
            Target::Gramophone(i) => {
                portals.gramophone != Some(*i)
                    && (!crafting.gramophone || !crafting.records.contains(RECORDS[*i]))
            }
        };
        if let Some(score) = search.visible(&spatial, pose.translation, 2.54, 0.7, 0.15) {
            search.offer(entity, score, fallback);
        }
    }
}

pub(crate) fn interact(
    mut commands: Commands,
    input: Res<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    game: Res<GameDefinition>,
    mut portals: ResMut<Portals>,
    mut crafting: ResMut<Crafting>,
    mut access: ResMut<ZoneAccess>,
    mut focus: ResMut<InteractionFocus>,
    targets: Query<(Entity, &Target, &Transform), Without<Player>>,
    mut players: Query<
        (
            Entity,
            &mut Player,
            &mut Transform,
            &Vitality,
            &WeaponInventory,
            &mut crate::movement::Mobility,
            Has<crate::perks::PerkDrinking>,
        ),
        With<Player>,
    >,
) {
    if !input.use_held {
        portals.latched = false;
    }
    let Ok((owner, _, _, health, inventory, mobility, drinking)) = players.single_mut() else {
        return;
    };
    if health.state() != LifeState::Standing {
        return;
    }
    let Some((entity, target, _)) = focus.target.and_then(|e| targets.get(e).ok()) else {
        return;
    };
    let key = settings.label(crate::input::Action::Interact);
    let pressed = input.use_held && !portals.latched;
    if pressed {
        portals.latched = true;
    }
    let busy = drinking || inventory.action != WeaponAction::Ready || mobility.busy();
    match target {
        Target::Gramophone(index) => {
            if portals.gramophone == Some(*index) {
                focus.prompt = format!("Press {key} to retrieve Gramophone");
                if *index == 0 && !portals.excavation_open
                    || *index > 0
                        && matches!(portals.entrances[*index - 1], PortalPhase::Opening(_))
                {
                    focus.prompt = "Gramophone playing".into();
                    return;
                }
                if pressed && !busy {
                    portals.gramophone = None;
                    commands.entity(entity).insert(Visibility::Hidden);
                    crafting.gramophone = true;
                    if *index > 0 {
                        portals.entrances[*index - 1] = PortalPhase::Closing(CLOSE_SECONDS);
                    }
                    crate::audio::emit(
                        &mut commands,
                        "zmb_craftable_pickup",
                        crate::audio::SoundSource::attached(owner),
                    );
                    focus.accepted += 1;
                }
                return;
            }
            let record = RECORDS[*index];
            if !crafting.records.contains(record)
                || !crafting.gramophone
                || portals.gramophone.is_some()
            {
                focus.prompt = if portals.gramophone.is_some() {
                    "Gramophone is placed elsewhere"
                } else if !crafting.gramophone {
                    "Requires Gramophone"
                } else {
                    "Correct Record Unavailable"
                }
                .into();
                focus.rejection = Some(InteractionRejection::Unavailable);
                return;
            }
            focus.prompt = format!("Press {key} to place Gramophone");
            if !pressed || busy {
                return;
            }
            crafting.gramophone = false;
            portals.gramophone = Some(*index);
            commands.entity(entity).insert(Visibility::Inherited);
            if *index == 0 {
                if !portals.excavation_open {
                    portals.opening_stairs = 16.;
                    crate::audio::emit(
                        &mut commands,
                        "zmb_crypt_stairs",
                        crate::audio::SoundSource::attached(entity),
                    );
                }
            } else {
                portals.entrances[*index - 1] = PortalPhase::Opening(OPEN_SECONDS);
                unlock_chamber(&game, &mut access);
            }
            focus.accepted += 1;
        }
        Target::Entrance => {}
        Target::Return(index) => {
            focus.prompt = format!("Press {key} to open the return portal");
            if portals.returns[*index] > 0. || portals.return_closing[*index] > 0. {
                focus.prompt = "Return portal active".into();
                return;
            }
            if pressed && !busy {
                portals.returns[*index] = OPEN_SECONDS + 20.;
                focus.accepted += 1;
            }
        }
    }
}

fn travel(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut portals: ResMut<Portals>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &Vitality,
        &mut WeaponInventory,
        &mut crate::movement::Mobility,
        &mut crate::equipment::GrenadeInventory,
        &mut crate::equipment::TacticalInventory,
        &mut crate::mines::MineInventory,
        Option<&mut Transit>,
        Has<ColliderDisabled>,
        &crate::panzer::CapturedByPanzer,
    )>,
    mut frames: Query<(&PortalFrame, &mut Visibility), Without<Player>>,
) {
    for (frame, mut visibility) in &mut frames {
        *visibility = if !frame.exit || portals.return_unlocked[frame.element] {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    for (
        entity,
        mut player,
        mut pose,
        health,
        mut inventory,
        mut mobility,
        mut grenades,
        mut tactical,
        mut mines,
        transit,
        disabled,
        captured,
    ) in &mut players
    {
        if let Some(mut transit) = transit {
            transit.remaining -= time.delta_secs();
            if transit.remaining <= 0. || health.state() != LifeState::Standing {
                relocate(
                    &mut commands,
                    entity,
                    &mut player,
                    &mut pose,
                    &mut mobility,
                    Vec3::from_array(transit.destination.feet),
                );
                player.yaw = transit.destination.yaw;
                player.pitch = transit.destination.pitch;
                if health.state() == LifeState::Standing {
                    portals.flash_remaining = FLASH_HOLD + FLASH_FADE;
                }
                commands.entity(transit.effect).try_despawn();
                commands
                    .entity(entity)
                    .remove::<(Transit, crate::actions::HandReservation, ColliderDisabled)>();
            }
            continue;
        }
        if disabled
            || captured.0.is_some()
            || health.state() != LifeState::Standing
            || mobility.stance == crate::movement::Stance::Prone
            || portals.cooldown > 0.
        {
            continue;
        }
        let feet = pose.translation - Vec3::Y * player.height * 0.5;
        let destination = (0..4).find_map(|i| {
            if portals.entrances[i] == PortalPhase::Open
                && feet.distance_squared(Vec3::from_array(source::ENTRANCES[i]) - Vec3::Y * 0.762)
                    < 1.27_f32.powi(2)
            {
                portals.visited[i] = true;
                Some(source::ARRIVAL_POSES[i][0])
            } else if portals.return_unlocked[i]
                && portals.returns[i] > 0.
                && portals.returns[i] <= 20.
                && feet.distance_squared(Vec3::from_array(source::EXITS[i])) < 3.048_f32.powi(2)
            {
                Some(source::RETURN_POSES[i][0])
            } else {
                None
            }
        });
        let Some(destination) = destination else {
            continue;
        };
        inventory.cancel_action();
        grenades.cancel();
        if let Some(g) = tactical.0.as_mut() {
            g.cancel();
        }
        mines.cancel();
        crate::native_fx::emit(
            &mut commands,
            "maps/zombie_tomb/fx_tomb_teleport_3p",
            Transform::from_translation(pose.translation),
        );
        crate::audio::emit(
            &mut commands,
            "zmb_teleporter_tele_3d",
            crate::audio::SoundSource::World(pose.translation),
        );
        let room = Vec3::from_array(source::IMAGE_ROOM.feet);
        let lift = if mobility.stance == crate::movement::Stance::Crouched {
            20. * 0.0254
        } else {
            0.
        };
        relocate(
            &mut commands,
            entity,
            &mut player,
            &mut pose,
            &mut mobility,
            room + Vec3::Y * lift,
        );
        player.yaw = source::IMAGE_ROOM.yaw;
        player.pitch = source::IMAGE_ROOM.pitch;
        // spawn_stargate_fx_origins places the burst 120 units ahead, facing back into the room.
        let view = crate::movement::MotionFeedback::rotation(&player, Vec3::ZERO);
        let effect = crate::native_fx::emit(
            &mut commands,
            "maps/zombie_tomb/fx_tomb_teleport_1p",
            Transform::from_translation(
                room + (Vec3::Y * 64. + view * Vec3::NEG_Z * 120.) * 0.0254,
            )
            .with_rotation(view * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)),
        );
        commands.entity(entity).insert((
            Transit {
                remaining: 2.,
                destination,
                effect,
            },
            crate::actions::HandReservation::held(crate::actions::HandAction::Portal),
            ColliderDisabled,
        ));
        crate::audio::emit(
            &mut commands,
            "zmb_teleporter_tele_2d",
            crate::audio::SoundSource::attached(entity),
        );

        portals.trips += 1;
        portals.cooldown = 2.;
        portals.flash_remaining = FLASH_HOLD + FLASH_FADE;
    }
}

#[test]
fn portals_wait_for_other_player_movement_locks_to_end() {
    use bevy::ecs::system::RunSystemOnce;
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let frag = weapons
        .iter()
        .find(|weapon| weapon.id.0 == "weapon.frag_grenade_zm")
        .unwrap();
    let mut world = World::new();
    world.init_resource::<Time<Fixed>>();
    world.init_resource::<Portals>();
    world.resource_mut::<Portals>().entrances[0] = PortalPhase::Open;
    let origin = Vec3::from_array(source::ENTRANCES[0]);
    let player = world
        .spawn((
            Player {
                yaw: 0.,
                pitch: 0.,
                velocity: Vec3::ZERO,
                height: 1.8,
                grounded: true,
                crouched: false,
                prone: false,
                eye_height: 1.6,
            },
            Transform::from_translation(origin),
            Vitality::human(
                100,
                100,
                1,
                crate::life::PlayerLethalPolicy::SoloOrLastEligiblePlayer,
            )
            .unwrap(),
            WeaponInventory::default(),
            crate::movement::Mobility::default(),
            crate::equipment::GrenadeInventory::new(
                frag.id.clone(),
                frag.throwable.as_ref().unwrap(),
            ),
            ColliderDisabled,
        ))
        .id();
    world.run_system_once(travel).unwrap();
    assert!(world.get::<Transit>(player).is_none());
    world.entity_mut(player).remove::<ColliderDisabled>();
    world
        .get_mut::<crate::panzer::CapturedByPanzer>(player)
        .unwrap()
        .0 = Some(Entity::PLACEHOLDER);
    world.run_system_once(travel).unwrap();
    assert_eq!(world.resource::<Portals>().trips, 0);
    assert_eq!(world.get::<Transform>(player).unwrap().translation, origin);
    world
        .get_mut::<crate::panzer::CapturedByPanzer>(player)
        .unwrap()
        .0 = None;
    world.run_system_once(travel).unwrap();
    let effect = world.get::<Transit>(player).unwrap().effect;
    let burst = *world.get::<Transform>(effect).unwrap();
    let room = Vec3::from_array(source::IMAGE_ROOM.feet);
    let eye = room + Vec3::Y * 1.6256;
    let center = room + Vec3::Y * 0.9;
    assert_eq!(world.get::<Position>(player).unwrap().0, center);
    assert_eq!(world.resource::<Portals>().flash_opacity(), 1.);
    assert!(burst.translation.distance(eye - Vec3::Z * 3.048) < 0.0001);
    assert!((burst.rotation * Vec3::X).dot(Vec3::Z) > 0.999);
    assert_eq!(world.resource::<Portals>().trips, 1);
    world.get_mut::<Transit>(player).unwrap().remaining = 0.;
    world.run_system_once(travel).unwrap();
    assert!(world.get::<Transit>(player).is_none());
    assert!(world.get::<ColliderDisabled>(player).is_none());
    assert!(world.get_entity(effect).is_err());

    let mut portals = world.resource_mut::<Portals>();
    portals.cooldown = 0.;
    portals.return_unlocked[0] = true;
    portals.returns[0] = 18.;
    world.get_mut::<Transform>(player).unwrap().translation = Vec3::from_array(source::EXITS[0]);
    world
        .get_mut::<crate::movement::Mobility>(player)
        .unwrap()
        .stance = crate::movement::Stance::Crouched;
    world.run_system_once(travel).unwrap();
    let returning = world.get::<Transit>(player).unwrap().effect;
    assert_eq!(*world.get::<Transform>(returning).unwrap(), burst);
    let feet = world.get::<Transform>(player).unwrap().translation
        - Vec3::Y * world.get::<Player>(player).unwrap().height * 0.5;
    assert!(feet.distance(room + Vec3::Y * 0.508) < 0.0001);
    assert_eq!(
        world.get::<Position>(player).unwrap().0,
        world.get::<Transform>(player).unwrap().translation,
    );
    world.get_mut::<Transit>(player).unwrap().remaining = 0.;
    world.run_system_once(travel).unwrap();
    assert!(world.get_entity(returning).is_err());
    assert_eq!(
        world.get::<Player>(player).unwrap().yaw,
        source::RETURN_POSES[0][0].yaw
    );
}

fn presentation(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    portals: Res<Portals>,
    game: Res<GameDefinition>,
    mut assets: crate::animation::ClipAssets,
    mut frames: Query<(
        Entity,
        &mut PortalFrame,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    for (entity, mut frame, mut clips, mut player, mut graph) in &mut frames {
        let phase = if frame.exit {
            if portals.returns[frame.element] > 20. {
                PortalPhase::Opening(portals.returns[frame.element] - 20.)
            } else if portals.returns[frame.element] > 0. {
                PortalPhase::Open
            } else if portals.return_closing[frame.element] > 0. {
                PortalPhase::Closing(portals.return_closing[frame.element])
            } else {
                PortalPhase::Closed
            }
        } else {
            portals.entrances[frame.element]
        };
        let stage = match phase {
            PortalPhase::Closed => 0,
            PortalPhase::Opening(_) => 1,
            PortalPhase::Open => 2,
            PortalPhase::Closing(_) => 3,
        };
        if stage != frame.phase {
            frame.phase = stage;
            if let Some(sound) = frame.sound.take() {
                commands.entity(sound).try_despawn();
            }
            if stage != 2
                && let Some(effect) = frame.effect.take()
            {
                commands.entity(effect).try_despawn();
            }
            if stage == 1 || stage == 2 {
                frame.sound = Some(crate::audio::emit_loop(
                    &mut commands,
                    if stage == 1 {
                        "zmb_teleporter_loop_pre"
                    } else {
                        "zmb_teleporter_loop_post"
                    },
                    crate::audio::SoundSource::attached(entity),
                ));
            }
            if stage == 2 {
                let i = frame.element;
                let (origin, yaw) = if frame.exit {
                    (source::EXITS[i], source::EXIT_YAW[i])
                } else {
                    (source::ENTRANCES[i], source::ENTRANCE_YAW[i])
                };
                frame.effect = Some(crate::native_fx::emit(
                    &mut commands,
                    format!(
                        "maps/zombie_tomb/fx_tomb_portal_{}",
                        ["fire", "air", "elec", "ice"][i]
                    ),
                    Transform::from_translation(Vec3::from_array(origin))
                        .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
                ));
            } else if stage == 3 {
                crate::audio::emit(
                    &mut commands,
                    "zmb_teleporter_anim_collapse_pew",
                    crate::audio::SoundSource::attached(entity),
                );
            }
        }
        let (clip, seconds) = match phase {
            PortalPhase::Opening(t) => ("fxanim_zom_tomb_portal_open_anim", OPEN_SECONDS - t),
            PortalPhase::Open => ("fxanim_zom_tomb_portal_open_anim", OPEN_SECONDS),
            PortalPhase::Closing(t) => ("fxanim_zom_tomb_portal_collapse_anim", CLOSE_SECONDS - t),
            PortalPhase::Closed => ("fxanim_zom_tomb_portal_collapse_anim", CLOSE_SECONDS),
        };
        let path = crate::animation::clip_path(&game, &frame.source, clip)
            .expect("Portal source clip binding");
        clips.sample_transition(
            Some(path),
            seconds,
            false,
            crate::animation::ClipBlend::crossfade(0.1),
            1.,
            time.delta_secs(),
            &mut player,
            &mut graph,
            &mut assets,
        );
    }
}
