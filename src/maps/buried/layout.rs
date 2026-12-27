//! Opening catwalk and tunnel breakouts, mansion cases, maze and fountains.
use super::*;
use crate::{
    audio::{self, SoundSource},
    movement::Mobility,
};
use avian3d::prelude::{ColliderAabb, SimpleCollider};

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Layout>()
            .init_resource::<Scenes>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (
                    (
                        ambient,
                        (bookcases, wobble).chain(),
                        hedges,
                        (catch_ledge, movers::climb).chain(),
                    )
                        .in_set(GameStep::Movement)
                        .before(crate::movement::platforms::SyncPlatforms),
                    chute
                        .in_set(GameStep::Movement)
                        .before(crate::player::move_player),
                    (breakables, fountains).chain().in_set(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Resource, Default)]
pub(super) struct Scenes {
    triggers: BTreeMap<String, Vec<(Entity, Option<String>)>>,
    clock: bool,
}

impl Scenes {
    fn bind(
        &mut self,
        commands: &mut Commands,
        game: &GameDefinition,
        server: &AssetServer,
        site: &Site,
    ) {
        let model = site.model();
        let name = site.get("fxanim_scene_1");
        let event = site.get("fxanim_waittill_1");
        let base = model.trim_end_matches("_mod");
        let clip = match name {
            "noose_med" | "noose_sml" | "fountain_grave" | "fountain_maze" => {
                format!("fxanim_zom_buried_{name}_anim")
            }
            "rocks_graveyard" | "rocks_mansion" | "rocks_church" => {
                format!("fxanim_zom_buried_falling_{name}_anim")
            }
            "livingstone_sign_fast" => format!("{base}_fast_anim"),
            _ => format!("{base}_anim"),
        };
        let clip = native_scene(game, model)
            .and_then(|path| game.scene_animations.get(path))
            .and_then(|tracks| tracks.get(&clip))
            .and_then(Option::as_ref)
            .map(|_| clip);
        let entity = site.spawn(commands, game, server);
        // WorldInstanceReady binds each animated mesh exactly once. Delayed
        // clips must already own a player when the model finishes loading.
        if clip.is_some() {
            commands.entity(entity).insert(ScriptAnimation::default());
        }
        if event.is_empty() {
            if let Some(clip) = clip {
                let delay = motion::wait(site.get("fxanim_wait").parse().unwrap_or_default());
                commands.entity(entity).insert(DelayedClip { delay, clip });
            }
        } else {
            self.triggers
                .entry(event.into())
                .or_default()
                .push((entity, clip));
        }
    }
    pub(super) fn play(&self, commands: &mut Commands, name: &str) {
        for (entity, clip) in self.triggers.get(name).into_iter().flatten() {
            if let Some(clip) = clip {
                let mut animation = ScriptAnimation::default();
                animation.play(clip, name == "power_on");
                commands.entity(*entity).insert(animation);
            } else {
                // Some falling boards are authored as a static submodel.
                commands.entity(*entity).insert(Visibility::Hidden);
            }
        }
    }
}

#[derive(Component)]
struct DelayedClip {
    delay: f32,
    clip: String,
}
fn ambient(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    power: Res<Power>,
    mut scenes: ResMut<Scenes>,
    mut delayed: Query<(Entity, &mut DelayedClip)>,
) {
    if power.on && !scenes.clock {
        scenes.play(&mut commands, "power_on");
        scenes.clock = true;
    }
    for (e, mut pending) in &mut delayed {
        pending.delay -= time.delta_secs();
        if pending.delay <= 0. {
            let mut animation = ScriptAnimation::default();
            animation.play(&pending.clip, true);
            commands.entity(e).remove::<DelayedClip>().insert(animation);
        }
    }
}

struct Catwalk {
    trigger: Volume,
    lip: ColliderAabb,
}

impl Catwalk {
    fn new(game: &GameDefinition) -> Self {
        let site = game.site("start_platform");
        let id = format!("brush.native.{}", site.id);
        let mantle = game
            .environment
            .brush_entities
            .iter()
            .find(|b| b.id == id)
            .and_then(|b| b.volumes.iter().find(|v| v.contents & 0x0100_0000 != 0))
            .expect("Buried catwalk mantle brush");
        let shape = crate::environment::brushes::compound(std::slice::from_ref(mantle), &[])
            .expect("Buried catwalk ledge");
        Self {
            trigger: Volume::new(game.site("start_platform_trig")),
            lip: shape.aabb(site.pose.translation, site.pose.rotation, 0.),
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct Layout {
    catwalk: Option<Catwalk>,
    chute: Option<Volume>,
    slide_sound: Option<Entity>,
    shaking: Option<f32>,
    pub(super) fallen: bool,
    pub(super) breaches: u8,
    maze: Maze,
    fountain: Fountain,
}

impl Layout {
    pub(super) fn teleported(&self) -> bool {
        self.fountain.transits > 0
    }
    pub(super) fn maze_gates(&self) -> (usize, &'static [u8]) {
        (self.maze.changes, self.maze.active())
    }
}

#[derive(Default)]
struct Fountain {
    health: u32,
    water: Option<Volume>,
    level: f32,
    court: bool,
    exits: Vec<Transform>,
    transits: usize,
    transit: Option<f32>,
}

#[derive(Default)]
struct Maze {
    order: [usize; 6],
    inside: Option<Volume>,
    seen: Option<Volume>,
    index: usize,
    next: f32,
    changes: usize,
}

const GATES: [&[u8]; 6] = [
    &[1, 2, 3, 4],
    &[5, 6, 7, 8, 9],
    &[1, 10, 6, 4, 11],
    &[1, 3, 4, 12],
    &[5, 6, 12, 13],
    &[4, 6, 14],
];
impl Maze {
    fn active(&self) -> &'static [u8] {
        if self.changes == 0 {
            &[]
        } else {
            GATES[self.order[self.index]]
        }
    }
    fn visible(&self, player: &Player, pose: &Transform, body: &Collider) -> bool {
        let Some(volume) = self.inside.as_ref() else {
            return false;
        };
        volume.touches(pose, body)
            || (self.seen.as_ref().is_some_and(|s| s.touches(pose, body))
                && forward(player)
                    .dot((volume.pose.translation - player.eye(pose)).normalize_or_zero())
                    > 0.5)
    }
}

#[derive(Component)]
struct Hedge {
    number: u8,
    top: Vec3,
    up: bool,
    moving: Option<f32>,
}

#[derive(Component)]
struct Case {
    trigger: Volume,
    openings: u32,
    closed: Vec3,
    delta: Vec3,
    opening: bool,
    moving: Option<(Motion, f32)>,
    check: f32,
}

#[derive(Component)]
struct Board {
    volume: Volume,
    target: String,
    animation: String,
    exploder: u32,
    index: u8,
}

#[derive(Component)]
struct Basin;

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut layout: ResMut<Layout>,
    mut brushes: ResMut<Brushes>,
    mut scenes: ResMut<Scenes>,
    mut session: ResMut<Session>,
) {
    *scenes = Scenes::default();
    for site in sites(&game, "fxanim_dlc3") {
        scenes.bind(&mut commands, &game, &server, site);
    }
    *layout = Layout {
        catwalk: Some(Catwalk::new(&game)),
        chute: Some(Volume::new(game.site("sndSlide"))),
        maze: Maze {
            inside: Some(Volume::new(game.site("maze_player_volume"))),
            seen: Some(Volume::new(game.site("maze_player_can_see_volume"))),
            order: [0, 1, 2, 3, 4, 5],
            next: 0.1,
            ..default()
        },
        fountain: Fountain {
            health: 1000,
            water: Some(Volume::new(game.site("maze_fountain_water_trigger"))),
            exits: sites(&game, "fountain_transport_end_location")
                .map(|s| s.pose)
                .collect(),
            ..default()
        },
        ..default()
    };
    crate::economy::source_shuffle(&mut layout.maze.order, &mut session);
    for (index, site) in sites(&game, "hole_breakthrough").enumerate() {
        let target = site.get("target");
        let boards = sites(&game, target)
            .find(|s| s.get("script_noteworthy") != "clip")
            .expect("tunnel boards");
        commands.spawn((
            damage_volume(boards),
            Board {
                volume: Volume::new(site),
                target: target.into(),
                index: index as u8,
                animation: site.get("script_string").into(),
                exploder: site.get("script_int").parse().unwrap(),
            },
        ));
    }
    commands.spawn((damage_volume(game.site("maze_fountain_trigger")), Basin));
    brushes.show(&mut commands, "maze_fountain_water", false, false);
    brushes.shift(&mut commands, "maze_fountain_water", -Vec3::Y * 475. * INCH);
    let shape = game
        .mover_shapes
        .collider("p6_zm_bu_hedge_gate", |_| true)
        .expect("maze hedge collision");
    for gate in sites(&game, "maze_blocker") {
        let number = gate
            .get("script_noteworthy")
            .trim_start_matches("blocker_")
            .parse()
            .unwrap();
        let entity = gate.spawn(&mut commands, &game, &server);
        commands.entity(entity).insert((
            Hedge {
                number,
                top: gate.pose.translation,
                up: false,
                moving: None,
            },
            platform(shape.clone()),
            Visibility::Hidden,
            ColliderDisabled,
        ));
    }
    for trigger in game
        .sites
        .iter()
        .filter(|s| s.get("script_noteworthy") == "zombie_sliding_bookcase")
    {
        let name = trigger.get("target");
        let model = sites(&game, name)
            .find(|s| s.class() == "script_model")
            .unwrap();
        let wall = sites(&game, name)
            .find(|s| s.class() == "script_brushmodel")
            .unwrap();
        let original = Volume::new(wall);
        let offset =
            wall.pose.rotation.inverse() * (model.pose.translation - wall.pose.translation);
        let relative = wall.pose.rotation.inverse() * model.pose.rotation;
        brushes.remove(&mut commands, name);
        let root = commands
            .spawn((
                SessionEntity,
                wall.pose,
                Visibility::Inherited,
                Case {
                    trigger: Volume::new(trigger),
                    openings: 0,
                    closed: wall.pose.translation,
                    delta: vector(trigger, "script_vector"),
                    opening: false,
                    moving: None,
                    check: 0.,
                },
                platform(original.shape),
            ))
            .id();
        let e = model.spawn(&mut commands, &game, &server);
        commands.entity(e).insert((
            ChildOf(root),
            Transform::from_translation(offset).with_rotation(relative),
            Shelf {
                reference: relative,
                from: relative,
                to: relative,
                elapsed: 0.5,
                reset: true,
            },
        ));
    }
}

fn hedges(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut layout: ResMut<Layout>,
    mut session: ResMut<Session>,
    players: Query<(&Player, &Transform, &Collider)>,
    mut gates: Query<(Entity, &mut Hedge, &mut Transform), Without<Player>>,
) {
    let maze = &mut layout.maze;
    let dt = time.delta_secs();
    maze.next -= dt;
    if maze.next <= 0. {
        maze.next += 10.;
        if !players.iter().any(|(p, t, c)| maze.visible(p, t, c)) {
            let previous = maze.active();
            maze.index += 1;
            if maze.index == maze.order.len() {
                crate::economy::source_shuffle(&mut maze.order, &mut session);
                maze.index = 0;
            }
            maze.changes += 1;
            let next = maze.active();
            for (e, mut gate, mut pose) in &mut gates {
                let rise = next.contains(&gate.number);
                if rise == gate.up {
                    continue;
                }
                let order = if rise {
                    next.iter()
                        .filter(|n| !previous.contains(n))
                        .position(|n| *n == gate.number)
                        .unwrap()
                } else {
                    previous.iter().position(|n| *n == gate.number).unwrap()
                };
                gate.up = rise;
                gate.moving = Some(-(order as f32 * 0.25 + if rise { 0.05 } else { 0. }));
                if rise {
                    pose.translation = gate.top - Vec3::Y * 96. * INCH;
                    commands
                        .entity(e)
                        .remove::<ColliderDisabled>()
                        .insert(Visibility::Inherited);
                }
            }
        }
    }
    for (e, mut gate, mut pose) in &mut gates {
        let Some(elapsed) = gate.moving else { continue };
        let t = elapsed + dt;
        gate.moving = Some(t);
        if t < 0. {
            continue;
        }
        let progress = Motion::linear(if gate.up { 0.65 } else { 1. }).sample(t);
        let sink = if gate.up { 1. - progress } else { progress };
        pose.translation = gate.top - Vec3::Y * 96. * INCH * sink;
        if progress >= 1. {
            gate.moving = None;
            if !gate.up {
                commands
                    .entity(e)
                    .insert((ColliderDisabled, Visibility::Hidden));
            }
        }
    }
}

#[derive(Component)]
struct Shelf {
    reference: Quat,
    from: Quat,
    to: Quat,
    elapsed: f32,
    reset: bool,
}

fn wobble(
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    doors: Query<&Case>,
    mut models: Query<(&ChildOf, &mut Transform, &mut Shelf)>,
) {
    let motion = Motion::new(0.5, 0.125, 0.125);
    let interval = super::super::motion::wait(0.375);
    for (parent, mut pose, mut shelf) in &mut models {
        let Ok(door) = doors.get(parent.parent()) else {
            continue;
        };
        if shelf.elapsed >= interval && (door.moving.is_some() || !shelf.reset) {
            shelf.from = pose.rotation;
            shelf.elapsed = 0.;
            shelf.reset = door.moving.is_none();
            shelf.to = if shelf.reset {
                shelf.reference
            } else {
                let mut delta = |width: f32| {
                    ((session.random() as f32 / u32::MAX as f32 - 0.5) * width).to_radians()
                };
                let pitch = delta(5.);
                let yaw = delta(1.);
                let roll = delta(1.);
                shelf.reference * Quat::from_euler(EulerRot::YZX, yaw, pitch, roll)
            };
        }
        if shelf.elapsed < 0.5 {
            shelf.elapsed += time.delta_secs();
            pose.rotation = shelf.from.slerp(shelf.to, motion.sample(shelf.elapsed));
        }
    }
}

fn bookcases(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    players: Query<(&Transform, &Collider), Or<(With<Player>, With<super::ghosts::Ghost>)>>,
    mut doors: Query<(&mut Case, &mut Transform), (Without<Player>, Without<super::ghosts::Ghost>)>,
) {
    let dt = time.delta_secs();
    for (mut case, mut pose) in &mut doors {
        if let Some((motion, elapsed)) = case.moving {
            let progress = motion.sample(elapsed + dt);
            pose.translation = case.closed
                + case.delta
                    * if case.opening {
                        progress
                    } else {
                        1. - progress
                    };
            case.moving = (progress < 1.).then_some((motion, elapsed + dt));
            continue;
        }
        case.check -= dt;
        if case.check > 0. {
            continue;
        }
        case.check = 0.1;
        let occupied = players.iter().any(|(t, c)| case.trigger.touches(t, c));
        if occupied == case.opening {
            continue;
        }
        case.opening = occupied;
        case.openings += u32::from(occupied);
        let speed = if occupied { 15. } else { 13. };
        let duration = case.delta.length() / (speed * INCH);
        let ramp = (duration * 0.25).min(1.);
        case.moving = Some((Motion::new(duration, ramp, ramp), 0.));
        sound(
            &mut commands,
            if occupied {
                "zmb_sliding_bookcase_open"
            } else {
                "zmb_sliding_bookcase_close"
            },
            pose.translation,
        );
    }
}

fn catch_ledge(
    mut commands: Commands,
    layout: Res<Layout>,
    input: Res<crate::input::GameInput>,
    players: Query<(Entity, &Player, &Transform, &Mobility), Without<Climb>>,
) {
    let (Some(catwalk), Ok((id, player, pose, mobility))) = (&layout.catwalk, players.single())
    else {
        return;
    };
    if layout.fallen
        || !mobility.airborne
        || mobility.jump_recovery == 0.
        || mobility.busy()
        || input.movement.y <= 0.
        || player.velocity.z <= 0.
    {
        return;
    }
    let feet = feet(player, pose);
    let lip = &catwalk.lip;
    let height = lip.max.y - feet.y;
    // Only a jump that gets the player's shoulders up to the marked front edge can catch.
    if !(lip.min.x..=lip.max.x).contains(&feet.x)
        || !(0. ..=24. * INCH).contains(&(lip.min.z - feet.z))
        || !(0. ..=player.eye_height - 6. * INCH).contains(&height)
    {
        return;
    }
    let rim = pose.translation + Vec3::Y * (height + INCH);
    commands.entity(id).insert(Climb {
        platform: None,
        duration: 0.5,
        elapsed: 0.,
        start: pose.translation,
        rim,
        end: rim.with_z(lip.max.z + 20. * INCH),
    });
    audio::emit(
        &mut commands,
        "fly_gear_mantle_plr",
        SoundSource::attached(id),
    );
}

fn chute(
    mut commands: Commands,
    mut layout: ResMut<Layout>,
    mut players: Query<
        (
            Entity,
            &Transform,
            &Collider,
            &mut crate::environment::TerrainMotion,
        ),
        With<Player>,
    >,
) {
    let (Some(chute), Ok((id, pose, body, mut terrain))) = (&layout.chute, players.single_mut())
    else {
        return;
    };
    let inside = chute.touches(pose, body);
    if inside == terrain.cushioned {
        return;
    }
    terrain.cushioned = inside;
    terrain.slick = inside;
    let source = SoundSource::attached(id);
    if inside {
        audio::emit(&mut commands, "zmb_slide_start", source);
        layout.slide_sound = Some(audio::emit_loop(&mut commands, "zmb_slide_loop", source));
    } else if let Some(sound) = layout.slide_sound.take() {
        audio::fade_out(&mut commands, sound, 0.1);
        audio::emit(&mut commands, "zmb_slide_end", source);
    }
}

fn breakables(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut layout: ResMut<Layout>,
    mut brushes: ResMut<Brushes>,
    scenes: Res<Scenes>,
    mut fx: ResMut<Exploders>,
    players: Query<(&Player, &Transform, &Collider, &WeaponInventory)>,
    holes: Query<(Entity, &Board)>,
    basins: Query<(), With<Basin>>,
    mut hits: MessageReader<EnvironmentalHit>,
) {
    let Ok((player, pose, body, weapons)) = players.single() else {
        return;
    };
    if let Some(catwalk) = &layout.catwalk {
        let point = catwalk.trigger.pose.translation;
        if let Some(elapsed) = layout.shaking {
            let t = elapsed + time.delta_secs();
            if !layout.fallen
                && (t >= 2.
                    || weapons
                        .owned()
                        .any(|(_, w)| w.definition.0 == "weapon.lsat_zm"))
            {
                layout.fallen = true;
                layout.shaking = Some(0.);
                brushes.remove(&mut commands, "start_platform");
                scenes.play(&mut commands, "cw_fall");
                fx.trigger(410);
                sound(&mut commands, "zmb_catwalk_fall", point);
            } else if layout.fallen && t >= 3. {
                brushes.remove(&mut commands, "start_platform_delayed_clip");
                layout.catwalk = None;
                layout.shaking = None;
            } else {
                layout.shaking = Some(t);
            }
        } else if player.grounded
            && feet(player, pose).y >= catwalk.lip.min.y
            && catwalk.trigger.touches(pose, body)
        {
            sound(&mut commands, "zmb_catwalk_shake", point);
            commands.write_message(crate::actions::Rumble {
                origin: feet(player, pose),
                radius: 128. * INCH,
                seconds: 3.,
                strength: 0.3,
            });
            layout.shaking = Some(0.);
        }
    }
    let mut cracked = 0u8;
    for hit in hits.read() {
        if !matches!(hit.native_mod, Some(3..=6) | Some(15)) || !players.contains(hit.attacker) {
            continue;
        }
        if let Ok((_, boards)) = holes.get(hit.target)
            && hit.amount > 1
            && !matches!(
                hit.weapon.0.as_str(),
                "weapon.emp_grenade_zm" | "weapon.ray_gun_zm" | "weapon.ray_gun_upgraded_zm"
            )
        {
            cracked |= 1 << boards.index;
        }
        if basins.contains(hit.target) && hit.amount >= 50 && layout.fountain.health > 0 {
            layout.fountain.health = layout.fountain.health.saturating_sub(hit.amount);
            if layout.fountain.health == 0 {
                commands.entity(hit.target).despawn();
                brushes.remove(&mut commands, "maze_fountain_clip");
                brushes.remove(&mut commands, "maze_fountain_collmap");
                scenes.play(&mut commands, "maze_fountain_start");
                if let Some(volume) = &layout.fountain.water {
                    let point = volume.pose.translation.with_y(0.);
                    native_fx::emit(
                        &mut commands,
                        "maps/zombie_buried/fx_buried_fountain_break",
                        Transform::from_translation(point),
                    );
                    sound(&mut commands, "zmb_maze_fountain_dest", point);
                    sound(&mut commands, "zmb_maze_fountain_pieces", point);
                }
            }
        }
    }
    for (e, boards) in &holes {
        if (cracked & (1 << boards.index)) == 0 && !boards.volume.touches(pose, body) {
            continue;
        }
        layout.breaches |= 1 << boards.index;
        brushes.remove(&mut commands, &boards.target);
        scenes.play(&mut commands, &boards.animation);
        fx.trigger(boards.exploder);
        sound(
            &mut commands,
            "zmb_floor_collapse",
            boards.volume.pose.translation,
        );
        commands.entity(e).despawn();
    }
}

fn fountains(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    access: Res<ZoneAccess>,
    mut layout: ResMut<Layout>,
    mut brushes: ResMut<Brushes>,
    scenes: Res<Scenes>,
    mut vision: ResMut<BuriedVision>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &Collider,
        &mut Mobility,
    )>,
) {
    let state = &mut layout.fountain;
    let dt = time.delta_secs();
    vision.flash = if let Some(left) = state.transit {
        (1. - left / 0.2).clamp(0., 1.)
    } else {
        (vision.flash - dt / 0.2).max(0.)
    };
    if !state.court {
        if !access.flags.contains("courtyard_fountain_open") {
            return;
        }
        state.court = true;
        let court = game.site("courtyard_fountain_struct").pose;
        scenes.play(&mut commands, "sloth_fountain_start");
        brushes.remove(&mut commands, "sloth_fountain_clip");
        brushes.show(&mut commands, "maze_fountain_water", true, false);
        native_fx::emit(
            &mut commands,
            "maps/zombie_buried/fx_buried_fountain_break",
            court,
        );
        native_fx::emit(
            &mut commands,
            "maps/zombie_buried/fx_buried_fountain_spray",
            court,
        );
        audio::emit_loop(
            &mut commands,
            "zmb_fountain_spray",
            SoundSource::World(court.translation + Vec3::Y * 100. * INCH),
        );
    }
    if state.level < 6. {
        state.level = (state.level + dt).min(6.);
        let offset = Vec3::Y * INCH * (398. * (state.level / 6.) - 475.);
        brushes.shift(&mut commands, "maze_fountain_water", offset);
        if state.level == 6. {
            let pose = game.site("maze_fountain_water_trigger").pose;
            native_fx::emit(
                &mut commands,
                "maps/zombie_buried/fx_buried_fountain_swirl",
                pose.with_translation(pose.translation + offset),
            );
        }
    }
    if state.health != 0 {
        return;
    }
    let Ok((entity, mut player, mut pose, body, mut mobility)) = players.single_mut() else {
        return;
    };
    if let Some(remaining) = state.transit {
        if remaining > dt {
            state.transit = Some(remaining - dt);
            return;
        }
        let exit = state.exits[state.transits % state.exits.len()];
        let facing = exit.rotation * Vec3::X;
        player.yaw = (-facing.x).atan2(-facing.z);
        player.pitch = facing.y.clamp(-1., 1.).asin();
        crate::portals::relocate(
            &mut commands,
            entity,
            &mut player,
            &mut pose,
            &mut mobility,
            exit.translation,
        );
        state.transits += 1;
        state.transit = None;
        vision.flash = 1.;
        native_fx::emit(
            &mut commands,
            "maps/zombie_buried/fx_buried_teleport_flash",
            *pose,
        );
        return;
    }
    if let Some(volume) = &state.water {
        let offset = Vec3::Y * INCH * (398. * (state.level / 6.) - 475.);
        let relative = pose.with_translation(pose.translation - offset);
        if volume.touches(&relative, body) {
            sound(&mut commands, "zmb_buried_teleport", pose.translation);
            native_fx::emit(
                &mut commands,
                "maps/zombie_buried/fx_buried_teleport_flash",
                *pose,
            );
            state.transit = Some(0.25);
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Some(l) = world.get_resource::<Layout>() {
        result["catwalk"] = serde_json::json!({"collapsed":l.fallen,"elapsed":l.shaking,"pos":l.catwalk.as_ref().map(|v|v.trigger.pose.translation)});
        result["breaches"] = serde_json::json!(l.breaches);
        result["maze"] = serde_json::json!({"blockers":l.maze.active(),"changes":l.maze.changes,"next":l.maze.next});
        let game = world.resource::<GameDefinition>();
        result["fountain"] = serde_json::json!({"impact":game.site("maze_fountain_trigger").pose.translation,
        "well":game.site("maze_fountain_water_trigger").pose.translation,"courtyard":l.fountain.court,"health":l.fountain.health,"water":l.fountain.level,"transits":l.fountain.transits});
    }
    result["boards"] = serde_json::json!(
        world
            .query::<&Board>()
            .iter(world)
            .map(|b| b.volume.pose.translation)
            .collect::<Vec<_>>()
    );
    result["bookcases"]=serde_json::json!(world.query::<(&Case,&Transform)>().iter(world)
        .map(|(c,p)|serde_json::json!({"point":c.trigger.pose.translation,"openings": c.openings, "opened":c.opening,"moving":c.moving.is_some(),"position":p.translation})).collect::<Vec<_>>());
}
