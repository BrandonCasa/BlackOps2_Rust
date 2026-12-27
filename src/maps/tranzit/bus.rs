use super::*;
use crate::movement::platforms::PlatformSupport;
use avian3d::prelude::{ColliderAabb, SimpleCollider};
use route::{Event, Route, Stop, Voice};

mod cargo;
mod driver;
mod fittings;
mod route;
mod windows;

const BUS: &str = "veh_t6_civ_bus_zombie";
const DOOR_SECONDS: f32 = 40. / 30.;

pub(super) fn install(app: &mut App) {
    windows::install(app);
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (
            posture
                .after(drive)
                .in_set(GameStep::Movement)
                .before(crate::player::move_player),
            (driver::respond, drive, movers::climb, cargo::carry)
                .chain()
                .in_set(GameStep::Movement)
                .before(crate::movement::platforms::SyncPlatforms),
            (riders, wall_buy, fittings::refresh)
                .chain()
                .after(GameStep::Movement)
                .before(crate::interactions::SelectInteraction),
            fittings::use_controls.in_set(UseMap),
            (fittings::collision, driver::target, driver::animate)
                .chain()
                .after(GameStep::Interactions)
                .before(GameStep::Combat),
            fittings::collisions.in_set(GameStep::Combat),
            fittings::confirm
                .after(GameStep::Rewards)
                .before(GameStep::Zombies),
        )
            .run_if(in_state(GameState::Playing)),
    )
    .add_systems(
        PostUpdate,
        fittings::bones
            .in_set(crate::animation::AnimationPoseModifiers)
            .run_if(in_state(GameState::Playing)),
    );
}

#[derive(Component)]
pub(super) struct Bus {
    id: Entity,
    interior: Entity,
    route: Route,
    stop: Option<Stop>,
    waits: [f32; 5],
    dwell: f32,
    early: f32,
    grace: f32,
    initial: bool,
    visits: [u32; 5],
    moving_for: f32,
    emp: f32,
    emp_pending: f32,
    smash: Volume,
    depot: [Volume; 2],
    at_depot_node: bool,
    no_windows: Vec<Volume>,
    overhead: Vec<Volume>,
    overhead_cd: f32,
    opened: bool,
    door_cd: f32,
    doorways: [ColliderAabb; 2],
    door_emitters: [Entity; 2],
    changes: u32,
    paths_disconnected: bool,
    shape: fittings::Shape,
    diner_hatch: bool,
    torn: bool,
    driver: driver::Driver,
    engine: Option<Entity>,
    passenger_loop: Option<Entity>,
    lava_fx: bool,
    lava_audio: [Option<Entity>; 2],
    check_wheels: f32,
    station: [Volume; 2],
    passenger_time: f32,
    signal: f32,
    enter_left: bool,
    scrapes: u32,
    bridge_collapsed: bool,
    plowed: u32,
}

#[derive(Component)]
enum BusLight {
    Headlights(Option<Entity>),
    Flare(Option<Entity>),
    Flash(Option<Entity>),
    Brake(Option<Entity>),
    Left(Option<Entity>),
    Right(Option<Entity>),
    Fire(Option<Entity>),
}

impl BusLight {
    fn on_tag(name: &str) -> Option<Self> {
        Some(match name {
            "tag_headlights" => Self::Headlights(None),
            "tag_headlight_left" | "tag_headlight_right" => Self::Flare(None),
            "tag_flashing_lights" => Self::Flash(None),
            "tag_brakelights" => Self::Brake(None),
            "tag_turnsignal_left" => Self::Left(None),
            "tag_turnsignal_right" => Self::Right(None),
            _ => return None,
        })
    }
}

fn posture(
    on: Res<OnBus>,
    mut input: ResMut<crate::input::GameInput>,
    buses: Query<(&Bus, &Transform)>,
    mut players: Query<(&Player, &Transform, &mut crate::environment::TerrainMotion)>,
    game: Res<GameDefinition>,
) {
    if on.0 {
        input.sprint = false;
        input.prone = false;
    }
    let Ok((player, body, mut terrain)) = players.single_mut() else {
        return;
    };
    terrain.step_up = 0.;
    let Ok((bus, pose)) = buses.single() else {
        return;
    };
    if !bus.shape.doors_open {
        return;
    }
    // The bottom edge of each door meets the first tread, above a normal
    // street step. Use the regular swept step only at an open entrance.
    let feet = body.translation - Vec3::Y * (player.height * 0.5);
    let point = local(pose, feet);
    for door in bus.doorways {
        if (door.min.x..=door.max.x).contains(&point.x)
            && (door.min.z..=door.max.z + game.tuning.radius * 2.).contains(&point.z)
        {
            let tread = pose.transform_point(Vec3::new(point.x, door.min.y, door.max.z));
            terrain.step_up = (tread.y - feet.y + game.tuning.physics.ground_probe)
                .clamp(0., game.tuning.step_height * 2.);
        }
    }
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
) {
    let source = game.site("the_bus");
    let id = source.spawn(&mut commands, &game, &server);
    let interior = prop(
        &mut commands,
        &game,
        &server,
        "fxanim_zom_bus_interior_mod",
        Transform::from_translation(inches(145.27, 0., 20.)),
    );
    commands
        .entity(interior)
        .insert((ChildOf(id), ScriptAnimation::default()));
    let driver = driver::spawn(&mut commands, &game, &server, id, &source.pose);
    spawn_wall_buy(&mut commands, &game, &server, id, source.pose);
    let shape = fittings::Shape::default();
    let mut smash = Volume::new(game.site("trigger_plow"));
    smash.pose.translation = local(&source.pose, smash.pose.translation);
    smash.pose.rotation = source.pose.rotation.inverse() * smash.pose.rotation;
    let doorways = ["doors_front_", "doors_rear_"].map(|prefix| {
        game.mover_shapes
            .collider(BUS, |bone| bone.starts_with(prefix))
            .expect("bus doorway geometry")
            .aabb(Vec3::ZERO, Quat::IDENTITY, 0.)
    });
    let mut bus = Bus {
        smash,
        depot: ["depot_lava_pit", "depot_pit_traverse"].map(|s| Volume::new(game.site(s))),
        at_depot_node: false,
        id,
        interior,
        driver,
        shape,
        route: Route::load(&game),
        waits: std::array::from_fn(|_| 40. + (session.random() % 140) as f32),
        stop: None,
        initial: true,
        visits: [0; 5],
        dwell: 0.,
        early: 0.,
        grace: 0.,
        moving_for: 0.,
        emp: 0.,
        emp_pending: 0.,
        no_windows: volumes(&game, "bus_ignore_windows"),
        overhead: volumes(&game, "bus_knock_off"),
        overhead_cd: 0.,
        opened: false,
        door_cd: 0.,
        door_emitters: fittings::spawn(&mut commands, &game, &source.pose, &doorways),
        doorways,
        changes: 0,
        paths_disconnected: false,
        diner_hatch: false,
        torn: false,
        engine: None,
        passenger_loop: None,
        lava_fx: false,
        lava_audio: [None; 2],
        check_wheels: 0.,
        station: ["zone_pri", "zone_station_ext"].map(|s| Volume::new(game.site(s))),
        passenger_time: 0.,
        signal: 0.,
        enter_left: false,
        scrapes: 0,
        bridge_collapsed: false,
        plowed: 0,
    };
    bus.engine(&mut commands, Some("zmb_bus_start_move"), 0.);
    commands.entity(id).insert((
        bus,
        BusLight::Fire(None),
        movers::platform(shape.collider(&game)),
        crate::movement::platforms::PassengerDeck::new(source.pose),
        crate::environment::support::DamageEmitter::Vehicle("vehicle.bus".into()),
        ScriptAnimation::default(),
    ));
    windows::spawn(&mut commands, &game, &server, id, &source.pose);
}

impl Bus {
    pub(super) fn disable(&mut self, commands: &mut Commands, seconds: f32) {
        self.emp_pending = self.emp_pending.max(seconds);
        self.engine(commands, None, 0.5);
        self.sfx(commands, "zmb_bus_emp_shutdown");
    }
    pub(super) fn upgraded(&self) -> bool {
        self.shape.hatch && self.shape.plow && self.shape.ladder
    }
    pub(super) fn hits_front(
        &self,
        pose: &Transform,
        actor: &Transform,
        collider: &Collider,
    ) -> bool {
        let center = pose.transform_point(self.smash.pose.translation);
        if center.distance_squared(actor.translation) > (160. * INCH).powi(2) {
            return false;
        }
        avian3d::collision::collider::contact_query::intersection_test(
            &self.smash.shape,
            center,
            pose.rotation * self.smash.pose.rotation,
            collider,
            actor.translation,
            actor.rotation,
        )
        .unwrap_or(false)
    }
    pub(super) fn in_pit(&self, actor: &Transform, collider: &Collider) -> bool {
        self.at_depot_node && self.depot[0].touches(actor, collider)
    }
    pub(super) fn mph(&self) -> f32 {
        self.route.mph
    }

    pub(super) fn bridge(&mut self, commands: &mut Commands, line: u32) {
        self.bridge_collapsed = true;
        self.driver.line(commands, "bridge_collapse", line);
    }
    fn sfx(&self, commands: &mut Commands, alias: &str) {
        audio::emit(commands, alias, SoundSource::attached(self.id));
    }
    fn engine(&mut self, commands: &mut Commands, alias: Option<&str>, fade: f32) {
        if let Some(previous) = self.engine.take() {
            audio::fade_out(commands, previous, fade)
        }
        self.engine = alias.map(|alias| {
            audio::emit_loop(
                commands,
                alias,
                SoundSource::Entity {
                    entity: self.id,
                    offset: inches(0., 65.47, 0.),
                },
            )
        });
    }
    fn toggle_doors(&mut self, commands: &mut Commands) {
        self.opened = !self.opened;
        self.door_cd = DOOR_SECONDS;
        self.changes += 1;
        let alias = if self.opened {
            "zmb_bus_door_open"
        } else {
            "zmb_bus_door_close"
        };
        for emitter in self.door_emitters {
            audio::emit(commands, alias, SoundSource::attached(emitter));
        }
    }
    fn signal(&mut self, left: bool) {
        self.enter_left = left;
        self.signal = 8.;
    }
    fn depart(&mut self, commands: &mut Commands, stop: Stop) {
        self.stop = None;
        self.route.depart(stop);
        self.grace = 0.;
        self.moving_for = 0.;
        self.sfx(commands, "zmb_bus_horn_leave");
        self.engine(commands, Some("zmb_bus_start_move"), 2.);
    }
    fn schedule(&mut self, commands: &mut Commands, access: &ZoneAccess, on: bool, dt: f32) {
        let Some(stop) = self.stop else { return };
        if self.initial {
            if !access.flags.contains("OnPriDoorYar")
                && !access.flags.contains("OnPriDoorYar2")
                && !access.open.iter().any(|c| {
                    c.0.starts_with("connection.OnPriDoorYar.")
                        || c.0.starts_with("connection.OnPriDoorYar2.")
                })
            {
                return;
            }
            self.initial = false;
        }
        self.dwell += dt;
        if self.grace > 0. {
            self.grace -= dt;
            if self.grace <= 0. {
                self.depart(commands, stop);
            }
            return;
        }
        if self.dwell >= 15. && on {
            self.early += dt;
        } else {
            self.early = 0.;
        }
        if self.dwell >= self.waits[stop as usize] || self.early >= 6. {
            self.grace = 10.;
            self.signal(true);
            self.engine(commands, Some("zmb_bus_start_idle"), 0.05);
            self.sfx(commands, "zmb_bus_horn_warn");
        }
    }
    fn arrive(&mut self, commands: &mut Commands, stop: Stop, nearby: bool) {
        if !self.initial && (!nearby || self.driver.skip) {
            if nearby {
                self.driver.skip = false
            }
            self.route.depart(stop);
            return;
        }
        self.stop = Some(stop);
        self.visits[stop as usize] += 1;
        self.route.pause();
        self.dwell = 0.;
        self.early = 0.;
        self.moving_for = 0.;
        self.sfx(commands, "zmb_bus_horn_leave");
        self.sfx(commands, "zmb_bus_stop_move");
        self.sfx(commands, "zmb_bus_car_scrape");
        self.engine(commands, None, 3.);
        if !self.initial {
            self.driver.arrival(commands, stop.arrival());
        }
    }
    fn wheels(
        &mut self,
        commands: &mut Commands,
        pose: &Transform,
        world: &world::WorldState,
        dt: f32,
    ) {
        self.check_wheels -= dt;
        if self.check_wheels > 0. {
            return;
        }
        let moving = self.stop.is_none() && self.emp <= 0.;
        self.check_wheels = if moving { 2. } else { 1. };
        let wheels = [inches(0., 65.47, 0.), inches(275.368, -65.47, 0.)];
        let burning = moving
            && !in_any(&self.station, pose.translation)
            && wheels
                .iter()
                .any(|p| world.lava_at(pose.transform_point(*p)));
        for (looping, offset) in self.lava_audio.iter_mut().zip(wheels) {
            if burning && looping.is_none() {
                *looping = Some(audio::emit_loop(
                    commands,
                    "zmb_bus_lava_wheels_loop",
                    SoundSource::Entity {
                        entity: self.id,
                        offset,
                    },
                ));
            } else if !burning && let Some(sound) = looping.take() {
                audio::fade_out(commands, sound, 1.);
            }
        }
    }
    fn lights_enabled(&self) -> bool {
        self.emp <= 2. && self.emp_pending <= 0.
    }
    fn headlamps(&self, commands: &mut Commands, lights: &mut Query<(Entity, &mut BusLight)>) {
        let enabled = self.lights_enabled();
        let flash = self.grace > 0. && (10. - self.grace) % 5. < 2.5;
        let brake = self.stop.is_some() && (self.dwell < 5. || (self.dwell - 5.) % 1.6 < 0.8);
        let turn = self.signal > 0. && self.signal % 2. < 1.;
        for (socket, mut light) in lights {
            let (slot, active, effect) = match &mut *light {
                BusLight::Headlights(slot) => {
                    (slot, enabled, "maps/zombie/fx_zmb_tranzit_bus_headlight")
                }
                BusLight::Flare(slot) => {
                    (slot, enabled, "lens_flares/fx_lf_zmb_tranzit_bus_headlight")
                }
                BusLight::Flash(slot) => (
                    slot,
                    enabled && flash,
                    "maps/zombie/fx_zmb_tranzit_bus_flashing_lights",
                ),
                BusLight::Brake(slot) => (
                    slot,
                    enabled && brake,
                    "maps/zombie/fx_zmb_tranzit_bus_brakelights",
                ),
                BusLight::Left(slot) => (
                    slot,
                    enabled && turn && self.enter_left,
                    "maps/zombie/fx_zmb_tranzit_bus_turnsignal_left",
                ),
                BusLight::Right(slot) => (
                    slot,
                    enabled && turn && !self.enter_left,
                    "maps/zombie/fx_zmb_tranzit_bus_turnsignal_right",
                ),
                BusLight::Fire(slot) => (
                    slot,
                    self.lava_fx,
                    "maps/zombie/fx_zmb_tranzit_bus_fire_driving",
                ),
            };
            if active {
                if slot.is_none() {
                    let pose = if socket == self.id {
                        Transform::IDENTITY
                    } else {
                        Transform::from_matrix(crate::rendering::world::source_frame().inverse())
                    };
                    *slot = Some(native_fx::attach(commands, effect, socket, pose));
                }
            } else if let Some(entity) = slot.take() {
                native_fx::stop(commands, entity)
            }
        }
    }
    fn event(&mut self, commands: &mut Commands, event: Event, access: &ZoneAccess, rider: bool) {
        match event {
            Event::Stop(stop) => self.arrive(commands, stop, rider || stop.nearby(access)),
            Event::Signal(left) => self.signal(left),
            Event::Arriving => {
                self.sfx(commands, "zmb_bus_horn_leave");
                self.signal(false);
            }
            Event::Bridge => {
                if self.bridge_collapsed {
                    self.driver.arrival(commands, "bridge");
                }
            }
            Event::Scrape => {
                self.scrapes += 1;
                self.sfx(commands, "zmb_bus_car_scrape");
            }
            Event::Fog => {
                native_fx::attach(
                    commands,
                    "maps/zombie/fx_zmb_tranzit_bus_fog_intersect",
                    self.id,
                    Transform::from_translation(inches(382.1, 0., 59.1)),
                );
            }
            Event::Lava(on) => self.lava_fx = on,
            Event::None => {}
        }
    }
}

fn drive(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut buses: Query<(&mut Bus, &mut Transform)>,
    mut lights: Query<(Entity, &mut BusLight)>,
    players: Query<(Entity, &Player, &Transform), Without<Bus>>,
    world: Query<&world::WorldState>,
    access: Res<ZoneAccess>,
    on: Res<OnBus>,
    mut emp: MessageReader<EmpPulse>,
    mut session: ResMut<Session>,
) {
    let Ok((mut bus, mut pose)) = buses.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    bus.at_depot_node = false;
    bus.signal = (bus.signal - dt).max(0.);
    bus.door_cd = (bus.door_cd - dt).max(0.);
    for pulse in emp.read() {
        let rear = pose.translation.xz();
        let front = pose.transform_point(inches(275., 0., 0.)).xz();
        if rear
            .distance_squared(pulse.center.xz())
            .min(front.distance_squared(pulse.center.xz()))
            >= pulse.radius.powi(2)
        {
            continue;
        }
        bus.disable(&mut commands, 90.);
    }
    if bus.emp_pending > 0.
        && (bus.stop.is_some()
            || !in_any(&bus.no_windows, pose.transform_point(inches(140., 0., 60.))))
    {
        bus.emp = bus.emp.max(bus.emp_pending);
        bus.emp_pending = 0.;
    }
    if bus.emp > 0. {
        bus.emp = (bus.emp - dt).max(0.);
        if bus.emp == 0. {
            bus.sfx(&mut commands, "zmb_bus_horn_leave");
            bus.moving_for = 0.;
            bus.engine(&mut commands, Some("zmb_bus_start_move"), 0.5);
        }
    }
    if bus.stop.is_some() {
        if bus.emp == 0. {
            bus.schedule(&mut commands, &access, on.0, dt)
        }
    } else {
        let disabled = bus.emp > 0.;
        let (event, voice) = bus.route.advance(dt, disabled);
        *pose = bus.route.pose();
        if !disabled {
            let first = bus.moving_for < 7.;
            bus.moving_for += dt;
            if first && bus.moving_for >= 7. {
                bus.engine(&mut commands, Some("zmb_bus_exterior_loop"), 3.);
            }
        }
        bus.at_depot_node = event == Event::Stop(Stop::Depot);
        bus.event(&mut commands, event, &access, on.0);
        if on.0
            && event == Event::Arriving
            && let Ok((owner, ..)) = players.single()
        {
            bus.driver.arriving(&mut commands, &mut session, owner);
        }
        if on.0
            && matches!(event, Event::Stop(_))
            && bus.stop.is_some()
            && let Ok((_, p, t)) = players.single()
        {
            crate::actions::Rumble::explosion(
                &mut commands,
                t.translation + Vec3::Y * (32. * INCH - 0.5 * p.height),
                [
                    0.3 + 0.1 * (session.random() as f32 / u32::MAX as f32),
                    0.2 + 0.2 * (session.random() as f32 / u32::MAX as f32),
                    150. * INCH,
                ],
            );
        }
        if let Some(voice) = voice
            && !disabled
        {
            match voice {
                Voice::Location(cue) if on.0 => {
                    if let Ok((id, ..)) = players.single() {
                        bus.driver.location(&mut commands, &mut session, id, cue);
                    }
                }
                Voice::Ride => bus
                    .driver
                    .line(&mut commands, "ride_generic", session.random() % 5),
                Voice::Tunnel if bus.route.laps == 1 => {
                    bus.driver.line(&mut commands, "exit_tunnel1", 0)
                }
                Voice::Approaching(area) => bus.driver.arrival(&mut commands, area),
                _ => {}
            }
        }
    }
    bus.headlamps(&mut commands, &mut lights);
    if let Ok(world) = world.single() {
        bus.wheels(&mut commands, &pose, world, dt);
    }
}

#[derive(Component)]
struct CeilingGun(Vec3);

fn spawn_wall_buy(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    bus: Entity,
    start: Transform,
) {
    use crate::interactions::Usable;
    use crate::origins::{
        InteractionAction, InteractionId, InteractionPlacement, PlacementId, WeaponId,
    };
    let source = game
        .sites
        .iter()
        .find(|s| s.get("script_noteworthy") == "bus_buyable_weapon1")
        .expect("B23R bus trigger");
    let gun = game.site(source.get("target"));
    let mut offset = gun.pose;
    offset.translation = local(&start, gun.pose.translation);
    offset.rotation = start.rotation.inverse() * gun.pose.rotation;
    let model = prop(commands, game, server, gun.model(), offset);
    commands.entity(model).insert(ChildOf(bus));

    let placement = PlacementId("placement.wall.beretta93r_zm.bus".into());
    commands.spawn((
        SessionEntity,
        Inaccessible,
        placement.clone(),
        source.pose,
        CeilingGun(local(&start, source.pose.translation)),
        Usable {
            source: InteractionPlacement {
                id: InteractionId("interaction.wall.beretta93r_zm.bus".into()),
                placement,
                reach: 2.,
                hold_seconds: 0.,
                hidden_prompt: false,
                source_trigger: None,
                generator: None,
                action: InteractionAction::Weapon {
                    weapon: WeaponId(format!("weapon.{}", source.get("zombie_weapon_upgrade"))),
                    price: 1000,
                    ammo_price: Some(500),
                },
            },
            door_triggers: Vec::new(),
        },
    ));
}

fn wall_buy(
    mut commands: Commands,
    buses: Query<&Transform, With<Bus>>,
    passengers: Query<(&Player, &Transform), Without<CeilingGun>>,
    on: Res<OnBus>,
    mut wall: Query<(Entity, &CeilingGun, &mut Transform, Has<Inaccessible>), Without<Bus>>,
) {
    let (Ok(bus), Ok((player, body)), Ok((entity, marker, mut pose, blocked))) =
        (buses.single(), passengers.single(), wall.single_mut())
    else {
        return;
    };
    pose.translation = bus.transform_point(marker.0);
    let feet = local(bus, body.translation - Vec3::Y * player.height * 0.5);
    let inside = on.0 && feet.y < 120. * INCH;
    if inside && blocked {
        commands.entity(entity).remove::<Inaccessible>();
    } else if !inside && !blocked {
        commands.entity(entity).insert(Inaccessible);
    }
}

fn riders(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut buses: Query<(&mut Bus, &Transform, &Collider)>,
    mut on: ResMut<OnBus>,
    mut navigation: ResMut<crate::navigation::Navigation>,
    spatial: avian3d::prelude::SpatialQuery,
    players: Query<(Entity, &Transform, &Player, &PlatformSupport)>,
) {
    let (Ok((mut bus, pose, hull)), Ok((owner, player_pose, player, support))) =
        (buses.single_mut(), players.single())
    else {
        return;
    };
    let point = local(
        pose,
        player_pose.translation - Vec3::Y * player.height * 0.5,
    ) / INCH;
    let on_board = support.entity == Some(bus.id)
        || ((-86.0..378.).contains(&point.x)
            && point.z.abs() < 60.
            && (29.0..196.).contains(&point.y));
    // Boarders use the window jump points. Street traffic must go around a stopped bus.
    let obstructing = !on_board && bus.route.mph == 0.;
    if obstructing != bus.paths_disconnected {
        if obstructing {
            let bounds = hull.aabb(pose.translation, pose.rotation, 0.);
            bus.paths_disconnected = navigation.disconnect_paths(
                bus.id,
                bounds.center(),
                bounds.min.distance(bounds.max) * 0.5,
                &spatial,
            );
        } else {
            navigation.connect_paths(bus.id);
            bus.paths_disconnected = false;
        }
    }
    if on_board {
        bus.passenger_time += time.delta_secs()
    }
    let running = on_board && bus.stop.is_none() && bus.emp <= 0. && bus.emp_pending <= 0.;
    if running && bus.passenger_loop.is_none() {
        bus.passenger_loop = Some(audio::emit_loop(
            &mut commands,
            "zmb_bus_interior_loop",
            SoundSource::attached(owner),
        ));
    } else if !running && let Some(id) = bus.passenger_loop.take() {
        audio::fade_out(&mut commands, id, 0.5);
    }
    if on_board != on.0 {
        on.0 = on_board;
        if bus.emp <= 0. && bus.driver.cooldown <= 0. {
            bus.driver.line(
                &mut commands,
                if on_board {
                    "player_enter"
                } else {
                    "player_exit"
                },
                0,
            );
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let Ok((bus, pose)) = world.query::<(&Bus, &Transform)>().single(world) else {
        return;
    };
    let point = |x, y, z| pose.transform_point(inches(x, y, z)).to_array();
    let fixed = bus.route.pose();
    result["bus"] = json!({
        "id":bus.id.to_bits(),"position":pose.translation.to_array(),"driver":point(327.,36.5,86.),
        "deck":point(110.,0.,41.),"roof":point(110.,0.,154.),"door":point(58.,-77.,67.),
        "fixed_position":fixed.translation.to_array(),"fixed_rotation":fixed.rotation.to_array(),
        "node":bus.route.index(),"laps":bus.route.laps.saturating_sub(1),"mph":bus.route.mph,
        "metres":bus.route.travelled,"stopped":bus.stop,"visits":bus.visits,
        "waiting_for_exit":bus.initial,"dwell":bus.dwell,"grace":bus.grace,
        "passenger":world.resource::<OnBus>().0,"ride_seconds":bus.passenger_time,
        "open":bus.opened,"passable":bus.shape.doors_open,"door_changes":bus.changes,"locked":bus.driver.locked(),
        "driver_hits":bus.driver.hits,"emp":bus.emp,"diner_hatch":bus.diner_hatch,
        "ladder":bus.shape.ladder,"plow":bus.shape.plow,"hatch":bus.shape.hatch,
        "scrapes":bus.scrapes,"plowed":bus.plowed,"torn":bus.torn
    });
    windows::inspect(world, result);
}
