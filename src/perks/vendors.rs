use crate::animation::BlendGraphHandle;
use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Session, SessionEntity},
    input::GameInput,
    interactions::{InteractionFocus, InteractionRejection},
    life::{LifeState, Vitality},
    origins::{ContentId, PerkId},
    player::Player,
    solo_revive::PerkInventory,
    weapons::{WeaponAction, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::{prelude::*, world_serialization::WorldAssetRoot};

const MACHINES: [[f32; 3]; 6] = [
    [-6.8072, -7.5184, -94.2848],
    [23.5712, 7.6708, 87.1728],
    [67.564, 3.0988, -1.940306],
    [-59.944, 5.842, -4.4704],
    [19.6088, -3.2512, -64.6176],
    [75.3872, -9.3472, -136.3472],
];
#[derive(Component)]
pub(crate) struct Machine {
    index: usize,
    generator: Option<ContentId>,
}
#[derive(Component)]
#[require(crate::animation::SceneClips)]
struct MachineVisual {
    source: Option<Handle<Gltf>>,
    active: bool,
    mode: u8,
    age: f32,
    location_clock: f32,
    light_mode: u8,
    lights: Vec<Entity>,
    ball: Option<Entity>,
    roll: u32,
    cycling: bool,
    cycle_age: f32,
    pulse_clock: f32,
    motor: Option<Entity>,
    vortex: Option<Entity>,
    vortex_stop: Option<f32>,
    steam: f32,
    steam_clock: f32,
}
#[derive(Clone, Debug)]
pub enum BottlePhase {
    Idle,
    Rolling {
        owner: Entity,
        perk: PerkId,
        remaining: f32,
        bear: bool,
        refund: u32,
    },
    Available {
        owner: Entity,
        perk: PerkId,
        remaining: f32,
        refund: u32,
    },
    Moving(f32),
}
#[derive(Resource)]
pub struct Wunderfizz {
    pub active: usize,
    pub phase: BottlePhase,
    pub rolls: u32,
    pub collected: u32,
    pub expired: u32,
    pub moves: u32,
    uses: u32,
    move_after: u32,
    latched: bool,
    rotation: Vec<PerkId>,
}
impl Default for Wunderfizz {
    fn default() -> Self {
        Self {
            active: 2,
            phase: BottlePhase::Idle,
            rolls: 0,
            collected: 0,
            expired: 0,
            moves: 0,
            uses: 0,
            move_after: 4,
            latched: false,
            rotation: Vec::new(),
        }
    }
}
#[derive(Component)]
pub struct PerkBottle {
    pub perk: PerkId,
    pub remaining: f32,
}
pub struct VendorPlugin;
impl Plugin for VendorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wunderfizz>();
        app.add_systems(
            OnEnter(GameState::StartingSession),
            setup.in_set(crate::session::SessionSetup::World),
        )
        .add_systems(
            FixedUpdate,
            select_interaction.in_set(crate::interactions::SelectInteraction),
        )
        .add_systems(
            FixedUpdate,
            (
                tick,
                interact,
                ground_bottles,
                presentation,
                machine_presentation,
            )
                .chain()
                .in_set(GameStep::Interactions)
                .after(crate::tank::interact)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            PostUpdate,
            ball_visibility
                .in_set(crate::animation::AnimationPoseModifiers)
                .run_if(in_state(GameState::Playing)),
        );
    }
}
fn setup(
    mut commands: Commands,
    mut state: ResMut<Wunderfizz>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    *state = default();
    state.active = 2 + session.random() as usize % 2;
    state.move_after = 4 + session.random() % 3;
    state.rotation = [
        "juggernog",
        "quick_revive",
        "speed_cola",
        "double_tap",
        "stamin_up",
        "deadshot",
        "mule_kick",
        "phd_flopper",
        "electric_cherry",
    ]
    .into_iter()
    .map(|id| PerkId(format!("perk.{id}")))
    .collect();
    for (i, position) in MACHINES.iter().enumerate() {
        let mut entity = commands.spawn((
            Machine::new(i, &game),
            SessionEntity,
            Transform::from_translation(Vec3::from_array(*position)).with_rotation(
                Quat::from_rotation_y([0_f32, 0., 210., 270., 315., 270.][i].to_radians()),
            ),
            Visibility::Inherited,
        ));
        let mut source = None;
        if let Some(scene) = crate::assets::native_scene(&game, "p6_zm_vending_diesel_magic") {
            entity.insert(WorldAssetRoot(server.load(scene.clone())));
            source = Some(server.load(scene.split('#').next().unwrap_or(scene).to_owned()));
        }
        entity.insert(MachineVisual {
            source,
            active: false,
            mode: u8::MAX,
            age: 0.,
            location_clock: 0.,
            light_mode: u8::MAX,
            lights: Vec::new(),
            ball: None,
            roll: 0,
            cycling: false,
            cycle_age: 0.,
            pulse_clock: 0.,
            motor: None,
            vortex: None,
            vortex_stop: None,
            steam: 0.,
            steam_clock: 0.,
        });
        commands.spawn((
            VendorBottle {
                index: i,
                scene: None,
            },
            SessionEntity,
            Transform::default(),
            Visibility::Hidden,
        ));
    }
}
impl Machine {
    fn new(index: usize, game: &GameDefinition) -> Self {
        let point = Vec3::from_array(MACHINES[index]);
        let generator = game
            .content
            .generators
            .iter()
            .filter_map(|g| {
                game.content
                    .placements
                    .iter()
                    .find(|p| p.id == g.placement)
                    .map(|p| (&g.id, Vec3::from_array(p.position).distance_squared(point)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id.clone());
        Self { index, generator }
    }
    fn powered(&self, generators: &crate::generators::Generators) -> bool {
        self.generator
            .as_ref()
            .is_some_and(|id| generators.powered(id))
    }
}

#[test]
fn each_wunderfizz_site_tracks_its_nearest_generator_through_power_changes() {
    use crate::generators::{Capture, GeneratorState, Generators};
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let machines: [_; MACHINES.len()] = std::array::from_fn(|index| Machine::new(index, &game));
    for (active, name) in [
        "tank_trench",
        "church",
        "nml_right",
        "nml_left",
        "mid_trench",
        "start_bunker",
    ]
    .iter()
    .enumerate()
    {
        let mut generators = Generators::default();
        let mut site = Capture::default();
        site.state = GeneratorState::Active;
        generators
            .sites
            .insert(ContentId(format!("generator.generator_{name}")), site);
        for (index, machine) in machines.iter().enumerate() {
            assert_eq!(machine.powered(&generators), index == active);
        }
    }
}

fn eligible(
    game: &GameDefinition,
    perks: &PerkInventory,
    id: &PerkId,
    pending: Option<&PerkId>,
) -> bool {
    if perks.owned.contains(id) || pending == Some(id) {
        return false;
    }
    if *id == game.solo_revive.perk {
        return perks.can_buy_solo(&game.solo_revive).is_ok();
    }
    game.content
        .perks
        .iter()
        .any(|perk| perk.id == *id && perk.has_supported_effect())
}
fn roll(
    game: &GameDefinition,
    perks: &PerkInventory,
    state: &mut Wunderfizz,
    session: &mut Session,
) -> Option<PerkId> {
    let mut keys: Vec<_> = (0..state.rotation.len()).collect();
    crate::economy::source_shuffle(&mut keys, session);
    let mut extra = Vec::new();
    for id in [
        "double_tap",
        "deadshot",
        "mule_kick",
        "phd_flopper",
        "electric_cherry",
    ] {
        if session.random() % 4 == 0 {
            extra.insert(0, PerkId(format!("perk.{id}")));
        }
    }
    crate::economy::source_shuffle(&mut extra, session);
    crate::economy::source_shuffle(&mut state.rotation, session);
    state.rotation.extend(extra);
    state
        .rotation
        .iter()
        .find(|id| eligible(game, perks, id, None))
        .cloned()
}
#[derive(Component)]
struct VendorBottle {
    index: usize,
    scene: Option<String>,
}
fn bottle_scene<'a>(game: &'a GameDefinition, perk: &PerkId) -> Option<&'a String> {
    let bottle = game
        .content
        .perks
        .iter()
        .find(|p| p.id == *perk)?
        .drink
        .as_ref()?;
    let weapon = game
        .content
        .weapons
        .iter()
        .find(|w| w.id == bottle.bottle)?;
    game.content
        .presentations
        .iter()
        .find(|p| Some(&p.id) == weapon.pickup.as_ref())?
        .scene
        .as_ref()
}
fn presentation(
    mut commands: Commands,
    state: Res<Wunderfizz>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut bottles: Query<(Entity, &mut VendorBottle, &mut Transform, &mut Visibility)>,
) {
    for (entity, mut bottle, mut pose, mut visibility) in &mut bottles {
        let (perk, elapsed, rolling, bear) = match &state.phase {
            BottlePhase::Rolling {
                perk,
                remaining,
                bear,
                ..
            } if bottle.index == state.active => (
                perk,
                (if *bear { 7. } else { 4. }) - *remaining,
                true,
                *bear,
            ),
            BottlePhase::Available {
                perk, remaining, ..
            } if bottle.index == state.active => (perk, 4. + 10. - *remaining, false, false),
            _ => {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            }
        };
        if elapsed < 1. {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let selected = if rolling && elapsed < 4. {
            &state.rotation[(((elapsed - 1.) / 0.2) as usize) % state.rotation.len()]
        } else {
            perk
        };
        let scene = if bear && elapsed >= 4. {
            crate::assets::native_scene(&game, "t6_wpn_zmb_perk_bottle_bear_world")
        } else {
            bottle_scene(&game, selected)
        };
        if let Some(scene) = scene {
            if bottle.scene.as_ref() != Some(scene) {
                commands
                    .entity(entity)
                    .insert(WorldAssetRoot(server.load(scene.clone())));
                bottle.scene = Some(scene.clone());
            }
            visibility.set_if_neq(Visibility::Inherited);
        }
        let yaw = [0_f32, 0., 210., 270., 315., 270.][bottle.index].to_radians();
        let movement = Quat::from_rotation_y(yaw) * Vec3::Z * 0.254;
        let outward = elapsed < 4.;
        let clock = if outward {
            (elapsed - 1.) / 3.
        } else {
            (elapsed - 4.) / 10.
        };
        let eased = source_motion(clock.clamp(0., 1.));
        let fraction = if outward { eased } else { 1. - eased };
        pose.translation = Vec3::from_array(MACHINES[bottle.index]) + Vec3::Y * (53. * 0.0254)
            - movement * (1. - fraction);
        pose.rotation = Quat::from_rotation_y(
            yaw + if outward {
                eased * std::f32::consts::TAU * 2.
            } else {
                eased * std::f32::consts::FRAC_PI_2
            },
        );
    }
}
fn source_motion(t: f32) -> f32 {
    if t < 0.5 {
        4. / 3. * t * t
    } else {
        (4. * t - 1.) / 3.
    }
}
fn machine_presentation(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    state: Res<Wunderfizz>,
    game: Res<GameDefinition>,
    generators: Res<crate::generators::Generators>,
    mut session: ResMut<Session>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut clips: crate::animation::ClipAssets,
    mut machines: Query<(
        Entity,
        &Machine,
        &Transform,
        &mut MachineVisual,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, machine, pose, mut visual, mut scene_clips, mut player, mut graph) in &mut machines
    {
        let active =
            state.active == machine.index && !matches!(state.phase, BottlePhase::Moving(_));
        let cycling = active
            && matches!(
                state.phase,
                BottlePhase::Rolling { .. } | BottlePhase::Available { .. }
            );
        let leaving = active
            && matches!(state.phase, BottlePhase::Rolling { bear: true, remaining, .. } if remaining <= 3.);
        visual.age += dt;
        if active && !visual.active {
            visual.location_clock = 0.;
        }
        if !active && visual.active {
            visual.steam = 5.;
            visual.steam_clock = 0.;
        }
        let mode = if !active || leaving {
            3
        } else if cycling {
            2
        } else if !visual.active || (visual.mode == 1 && visual.age < 9.) {
            1
        } else {
            0
        };
        if mode != visual.mode {
            visual.mode = mode;
            visual.age = 0.;
        }
        if mode == 1 && visual.age >= 5. && visual.age - dt < 5. {
            crate::audio::emit(
                &mut commands,
                "zmb_rand_perk_ball_drop",
                crate::audio::SoundSource::attached(entity),
            );
        }
        if let Some(source) = &visual.source {
            let (clip_name, duration, looping) = match mode {
                1 => ("o_zombie_dlc4_vending_diesel_turn_on", 9., false),
                2 => (
                    "o_zombie_dlc4_vending_diesel_ballspin_loop",
                    1.4666667,
                    true,
                ),
                3 => ("o_zombie_dlc4_vending_diesel_turn_off", 3.4666667, false),
                _ => ("o_zombie_dlc4_vending_diesel_on_idle", 5.9666667, true),
            };
            let path = crate::animation::clip_path(&game, source, clip_name)
                .expect("Wunderfizz machine clip exported");
            scene_clips.sample_transition(
                Some(path),
                if looping {
                    visual.age % duration
                } else {
                    visual.age.min(duration)
                },
                looping,
                crate::animation::ClipBlend::crossfade(0.2),
                1.,
                dt,
                &mut player,
                &mut graph,
                &mut clips,
            );
        }
        let light = if !machine.powered(&generators) {
            0
        } else if active {
            2
        } else {
            1
        };
        if light != visual.light_mode {
            for old in visual.lights.drain(..) {
                commands.entity(old).despawn();
            }
            if let Some(old) = visual.ball.take() {
                commands.entity(old).despawn();
            }
            if light > 0 {
                visual.lights.push(crate::native_fx::attach(
                    &mut commands,
                    if light == 2 {
                        "maps/zombie_tomb/fx_tomb_dieselmagic_light_green"
                    } else {
                        "maps/zombie_tomb/fx_tomb_dieselmagic_light_red"
                    },
                    entity,
                    Transform::default(),
                ));
            }
            visual.light_mode = light;
        }
        if light == 2 && visual.ball.is_none() {
            if let Some(ball) = children.iter_descendants(entity).find(|child| {
                names
                    .get(*child)
                    .is_ok_and(|name| name.as_str() == "j_ball")
            }) {
                visual.ball = Some(crate::native_fx::attach(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_dieselmagic_light",
                    ball,
                    Transform::default(),
                ));
            }
        }
        if active {
            visual.location_clock -= dt;
            if visual.location_clock <= 0. {
                crate::native_fx::emit(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_dieselmagic_identify",
                    Transform::from_translation(pose.translation),
                );
                visual.location_clock += 3. + session.random() as f32 / u32::MAX as f32;
            }
        }
        if cycling && visual.roll != state.rolls {
            visual.roll = state.rolls;
            visual.cycle_age = 0.;
            visual.pulse_clock = 0.;
            visual.vortex_stop = None;
            crate::audio::emit(
                &mut commands,
                "zmb_rand_perk_start",
                crate::audio::SoundSource::attached(entity),
            );
            let sound = crate::audio::emit_loop(
                &mut commands,
                "zmb_rand_perk_loop",
                crate::audio::SoundSource::attached(entity),
            );
            commands.entity(sound).insert(crate::audio::SoundFade {
                remaining: 0.5,
                duration: 0.5,
                out: false,
            });
            visual.motor = Some(sound);
            crate::audio::emit(
                &mut commands,
                "zmb_rand_perk_vortex_sparks",
                crate::audio::SoundSource::attached(entity),
            );
        }
        if (!cycling || leaving)
            && let Some(sound) = visual.motor.take()
        {
            crate::audio::fade_out(&mut commands, sound, 1.);
            crate::audio::emit(
                &mut commands,
                if leaving || !active {
                    "zmb_rand_perk_leave"
                } else {
                    "zmb_rand_perk_stop"
                },
                crate::audio::SoundSource::attached(entity),
            );
        }
        if cycling {
            visual.cycle_age += dt;
            if visual.cycle_age >= 0.5 && visual.vortex.is_none() {
                visual.vortex = Some(crate::audio::emit_loop(
                    &mut commands,
                    "zmb_rand_perk_vortex",
                    crate::audio::SoundSource::attached(entity),
                ));
            }
        }
        if visual.cycling && !cycling {
            crate::audio::emit(
                &mut commands,
                "zmb_rand_perk_vortex_sparks",
                crate::audio::SoundSource::attached(entity),
            );
            visual.vortex_stop = Some(0.5);
        }
        let electricity = cycling || visual.vortex_stop.is_some();
        if electricity {
            visual.pulse_clock -= dt;
            if visual.pulse_clock <= 0. {
                crate::native_fx::attach(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_dieselmagic_on",
                    entity,
                    Transform::default(),
                );
                if cycling && visual.cycle_age >= 0.5 {
                    crate::native_fx::attach(
                        &mut commands,
                        "maps/zombie_tomb/fx_tomb_dieselmagic_portal",
                        entity,
                        Transform::default(),
                    );
                }
                visual.pulse_clock += 0.1;
            }
        }
        if let Some(remaining) = visual.vortex_stop.as_mut() {
            *remaining -= dt;
            if *remaining <= 0. {
                if let Some(sound) = visual.vortex.take() {
                    commands.entity(sound).try_despawn();
                }
                visual.vortex_stop = None;
            }
        }
        if visual.steam > 0. {
            visual.steam -= dt;
            visual.steam_clock -= dt;
            if visual.steam_clock <= 0. {
                crate::native_fx::attach(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_dieselmagic_steam",
                    entity,
                    Transform::default(),
                );
                visual.steam_clock += 0.1;
            }
        }
        visual.active = active;
        visual.cycling = cycling;
    }
}
fn ball_visibility(
    state: Res<Wunderfizz>,
    machines: Query<(Entity, &Machine)>,
    children: Query<&Children>,
    mut bones: Query<(&Name, &mut Transform)>,
) {
    for (entity, machine) in &machines {
        let active =
            machine.index == state.active && !matches!(state.phase, BottlePhase::Moving(_));
        for child in children.iter_descendants(entity) {
            if let Ok((name, mut pose)) = bones.get_mut(child)
                && name.as_str() == "j_ball"
            {
                let scale = Vec3::splat(if active { 1. } else { 0. });
                if pose.scale != scale {
                    pose.scale = scale;
                }
            }
        }
    }
}
fn tick(
    time: Res<Time<Fixed>>,
    mut state: ResMut<Wunderfizz>,
    mut session: ResMut<Session>,
    players: Query<&PerkInventory, With<Player>>,
) {
    let dt = time.delta_secs();
    state.phase = match std::mem::replace(&mut state.phase, BottlePhase::Idle) {
        BottlePhase::Rolling {
            owner,
            perk,
            mut remaining,
            bear,
            refund,
        } => {
            remaining -= dt;
            if remaining > 0. {
                BottlePhase::Rolling {
                    owner,
                    perk,
                    remaining,
                    bear,
                    refund,
                }
            } else if bear {
                session.points = session.points.saturating_add(refund);
                BottlePhase::Moving(10.)
            } else {
                BottlePhase::Available {
                    owner,
                    perk,
                    remaining: 10.,
                    refund,
                }
            }
        }
        BottlePhase::Available {
            owner,
            perk,
            remaining,
            refund,
        } => BottlePhase::Available {
            owner,
            perk,
            remaining: remaining - dt,
            refund,
        },
        BottlePhase::Moving(mut remaining) => {
            remaining -= dt;
            if remaining <= 0. {
                let previous = state.active;
                state.active = (previous + 1 + session.random() as usize % (MACHINES.len() - 1))
                    % MACHINES.len();
                state.uses = 0;
                state.move_after = 4 + session.random() % 3;
                state.moves += 1;
                BottlePhase::Idle
            } else {
                BottlePhase::Moving(remaining)
            }
        }
        BottlePhase::Idle => BottlePhase::Idle,
    };
    if let BottlePhase::Available {
        owner,
        perk,
        remaining,
        refund,
    } = &state.phase
    {
        let unavailable = players
            .get(*owner)
            .is_ok_and(|p| p.owned.contains(perk) || p.owned.len() >= p.purchase_limit());
        if unavailable || *remaining <= 0. {
            if unavailable {
                session.points = session.points.saturating_add(*refund);
            }
            state.expired += 1;
            state.phase = BottlePhase::Idle;
        }
    }
}

#[test]
fn wunderfizz_bear_returns_the_price_without_awarding_score() {
    let mut session = Session::default();
    session.award(1500);
    let before = (session.points, session.score);
    session.purchase(1500, || Ok(())).unwrap();
    let mut app = App::new();
    app.insert_resource(session)
        .insert_resource(Wunderfizz {
            phase: BottlePhase::Rolling {
                owner: Entity::PLACEHOLDER,
                perk: PerkId("perk.deadshot".into()),
                remaining: 0.,
                bear: true,
                refund: 1500,
            },
            ..default()
        })
        .init_resource::<Time<Fixed>>()
        .add_systems(Update, tick);
    app.update();
    app.update();
    let session = app.world().resource::<Session>();
    assert_eq!((session.points, session.score), before);
}

fn select_interaction(
    search: Res<crate::interactions::InteractionSearch>,
    spatial: SpatialQuery,
    machines: Query<(Entity, &Machine, &Transform)>,
    state: Res<Wunderfizz>,
) {
    for (entity, machine, pose) in &machines {
        let point = pose.translation + Vec3::Y * 1.2;
        if let Some(score) = search.visible(&spatial, point, 2.4, 0.8, 0.1) {
            search.offer(entity, score, machine.index != state.active);
        }
    }
}

pub(crate) fn interact(
    mut commands: Commands,
    input: Res<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    game: Res<GameDefinition>,
    generators: Res<crate::generators::Generators>,
    mut state: ResMut<Wunderfizz>,
    mut focus: ResMut<InteractionFocus>,
    mut session: ResMut<Session>,
    reserved: Query<(), With<crate::actions::HandReservation>>,
    machines: Query<(Entity, &Machine, &Transform), Without<Player>>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &Vitality,
            &PerkInventory,
            &mut WeaponInventory,
            Has<super::PerkDrinking>,
            &crate::equipment::TacticalInventory,
            &crate::equipment::GrenadeInventory,
            &crate::mines::MineInventory,
        ),
        With<Player>,
    >,
) {
    if !input.use_held {
        state.latched = false;
    }
    let Ok((owner, _, _, health, perks, mut inventory, drinking, tactical, grenades, mines)) =
        players.single_mut()
    else {
        return;
    };
    if health.state() != LifeState::Standing {
        return;
    }
    let Some((_, machine, _)) = focus.target.and_then(|e| machines.get(e).ok()) else {
        return;
    };
    let index = machine.index;
    if index != state.active {
        focus.prompt = "Wunderfizz is at another location".into();
        return;
    }
    if !machine.powered(&generators) {
        focus.prompt = "Wunderfizz requires generator power".into();
        focus.rejection = Some(InteractionRejection::NoPower);
        return;
    }
    let key = settings.label(crate::input::Action::Interact);
    let pressed = input.use_held && !state.latched;
    if pressed {
        state.latched = true;
    }
    if drinking {
        return;
    }
    let busy = !matches!(
        inventory.action,
        WeaponAction::Ready | WeaponAction::Reloading { .. } | WeaponAction::ShellReload { .. }
    ) || tactical.busy()
        || grenades.busy()
        || mines.busy()
        || reserved.contains(owner);
    match state.phase.clone() {
        BottlePhase::Idle => {
            focus.prompt = format!("Press {key} for Wunderfizz [Cost: 1500]");
            if !pressed {
                return;
            }
            if busy {
                focus.rejection = Some(InteractionRejection::Busy);
                return;
            }
            if perks.owned.len() >= perks.purchase_limit() {
                focus.rejection = Some(InteractionRejection::PerkLimit);
                return;
            }
            if !state
                .rotation
                .iter()
                .any(|id| eligible(&game, perks, id, None))
            {
                focus.rejection = Some(InteractionRejection::Unavailable);
                return;
            }

            if let Err(error) = session.purchase(1500, || Ok::<_, InteractionRejection>(())) {
                focus.rejection = Some(error);
                return;
            }
            let perk = roll(&game, perks, &mut state, &mut session).expect("eligible vendor perk");
            state.uses += 1;
            state.rolls += 1;
            let bear = state.uses >= state.move_after;
            state.phase = BottlePhase::Rolling {
                owner,
                perk,
                remaining: if bear { 7. } else { 4. },
                bear,
                refund: 1500,
            };
            focus.accepted += 1;
        }
        BottlePhase::Available {
            owner: buyer,
            perk,
            remaining,
            ..
        } => {
            let Some(definition) = game.content.perks.iter().find(|p| p.id == perk) else {
                return;
            };
            focus.prompt = format!("Press {key} to take {} [{remaining:.0}s]", definition.name);
            if !pressed || buyer != owner || busy {
                return;
            }
            if perks.owned.len() >= perks.purchase_limit() {
                focus.rejection = Some(InteractionRejection::PerkLimit);
                return;
            }
            match super::PerkDrinking::new(definition, &inventory, &game) {
                Ok(drink) => {
                    inventory.cancel_action();
                    commands.entity(owner).insert(drink);
                    state.phase = BottlePhase::Idle;
                    state.collected += 1;
                    focus.accepted += 1;
                    focus.prompt.clear();
                }
                Err(error) => focus.rejection = Some(error),
            }
        }
        BottlePhase::Rolling { .. } => focus.prompt = "Wunderfizz rolling".into(),
        BottlePhase::Moving(_) => focus.prompt = "Wunderfizz relocating".into(),
    }
}
fn ground_bottles(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut bottles: Query<(Entity, &mut PerkBottle, &Transform), Without<Player>>,
    players: Query<
        (
            Entity,
            &Vitality,
            &Transform,
            &PerkInventory,
            &WeaponInventory,
            Has<super::PerkDrinking>,
        ),
        With<Player>,
    >,
) {
    let mut collecting = std::collections::HashSet::new();
    for (entity, mut bottle, pose) in &mut bottles {
        bottle.remaining -= time.delta_secs();
        if bottle.remaining <= 0. {
            commands.entity(entity).despawn();
            continue;
        }
        for (owner, health, body, perks, inventory, drinking) in &players {
            if collecting.contains(&owner)
                || health.state() != LifeState::Standing
                || drinking
                || perks.owned.contains(&bottle.perk)
                || body.translation.distance_squared(pose.translation) > 2.25
            {
                continue;
            }
            if let Some(perk) = game.content.perks.iter().find(|p| p.id == bottle.perk)
                && let Ok(drink) = super::PerkDrinking::new(perk, inventory, &game)
            {
                collecting.insert(owner);
                commands.entity(owner).insert(drink);
                commands.entity(entity).despawn();
                break;
            }
        }
    }
}

pub(crate) fn grant_random_perk(
    game: &GameDefinition,
    perks: &mut PerkInventory,
    pending: Option<&PerkId>,
    session: &mut Session,
) -> Option<PerkId> {
    let mut candidates: Vec<_> = game
        .content
        .interactions
        .iter()
        .filter_map(|site| {
            let crate::origins::InteractionAction::Perk { perk } = &site.action else {
                return None;
            };
            eligible(game, perks, perk, pending).then_some(perk.clone())
        })
        .collect();
    crate::economy::source_shuffle(&mut candidates, session);
    let perk = candidates.first()?.clone();
    if perk == game.solo_revive.perk {
        perks.buy_solo(&game.solo_revive).ok()?;
    } else {
        perks.owned.insert(perk.clone());
    }
    Some(perk)
}
