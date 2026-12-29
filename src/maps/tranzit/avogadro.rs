//! TranZit's reactor inmate is a single persistent actor outside the wave population.
use super::*;
use crate::{
    actions::Rumble,
    gameplay::Navigation,
    life::{LifeState, Vitality},
    movement::MotionFeedback,
    origins::{AnimationDefinition, ZoneId},
    player::MotionShape,
};
use avian3d::prelude::{MoveAndSlide, SpatialQuery};
use std::collections::BTreeMap;

mod combat;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (
            (
                combat::fade,
                sockets,
                storm,
                combat::think,
                combat::travel,
                combat::projectile,
                animate,
            )
                .chain()
                .in_set(GameStep::EnemyIntent),
            combat::damage
                .after(GameStep::Combat)
                .before(GameStep::Damage),
        )
            .run_if(in_state(GameState::Playing)),
    );
}

struct Region {
    #[cfg(feature = "dev-tools")]
    name: &'static str,
    zones: &'static [&'static str],
    exploder: u32,
    thunder: [f32; 3],
}
impl Region {
    fn occupied(&self, access: &ZoneAccess) -> bool {
        access
            .occupied
            .iter()
            .any(|z| self.zones.contains(&z.0.as_str()))
    }
}
const POWER: usize = 4;
const REGIONS: [Region; 6] = [
    Region {
        #[cfg(feature = "dev-tools")]
        name: "bus",
        zones: &["zone.pri", "zone.station_ext"],
        exploder: 200,
        thunder: [-6909., 4531., 396.],
    },
    Region {
        #[cfg(feature = "dev-tools")]
        name: "diner",
        zones: &[
            "zone.roadside_west",
            "zone.din",
            "zone.roadside_east",
            "zone.gas",
            "zone.gar",
        ],
        exploder: 220,
        thunder: [-5239., -6842., 457.],
    },
    Region {
        #[cfg(feature = "dev-tools")]
        name: "farm",
        zones: &["zone.far", "zone.far_ext", "zone.brn", "zone.farm_house"],
        exploder: 230,
        thunder: [7954., -5799., 582.],
    },
    Region {
        #[cfg(feature = "dev-tools")]
        name: "cornfield",
        zones: &["zone.amb_cornfield", "zone.cornfield_prototype"],
        exploder: 240,
        thunder: [10278., -662., 324.],
    },
    Region {
        #[cfg(feature = "dev-tools")]
        name: "power",
        zones: &["zone.prr", "zone.pow", "zone.pcr", "zone.pow_warehouse"],
        exploder: 250,
        thunder: [10391., 7604., -70.],
    },
    Region {
        #[cfg(feature = "dev-tools")]
        name: "town",
        zones: &[
            "zone.tow",
            "zone.bar",
            "zone.ban",
            "zone.ban_vault",
            "zone.town_north",
            "zone.town_west",
            "zone.town_south",
            "zone.town_barber",
            "zone.town_church",
            "zone.town_east",
        ],
        exploder: 260,
        thunder: [1460., -416., 318.],
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Chamber,
    WaitForPlayer,
    Returning,
    Trapped,
    Exiting,
    Cloud,
    Arrival,
    Waiting,
    Chasing,
    ChasingBus,
    Phasing,
    Melee,
    Ranged,
    Pain,
    AttackingBus,
    StayAttached,
}
impl State {
    fn targetable(self) -> bool {
        !matches!(
            self,
            Self::Chamber
                | Self::WaitForPlayer
                | Self::Returning
                | Self::Trapped
                | Self::Cloud
                | Self::Exiting
                | Self::Phasing
                | Self::Arrival
        )
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Leave {
    Released,
    Empty,
    Defeated,
    Bus,
}

#[derive(Clone)]
struct Spawn {
    zone: ZoneId,
    region: usize,
    pose: Transform,
}
#[derive(Clone)]
struct Bolt {
    entity: Entity,
    source: Vec3,
    target: Vec3,
    age: f32,
    trail: Option<Entity>,
}
#[derive(Component, Clone)]
pub(super) struct Avogadro {
    state: State,
    next: State,
    age: f32,
    clips: BTreeMap<String, usize>,
    clip: &'static str,
    frame: f32,
    origin: Transform,
    core: Transform,
    reactor: Volume,
    storm: Entity,
    thunder: Option<Entity>,
    sound: Option<Entity>,
    spawns: Vec<Spawn>,
    region: usize,
    weather: f32,
    storm_from: Vec3,
    respawn: u32,
    leave: Leave,
    pub position: Vec3,
    shield: bool,
    wounds: u8,
    absorbed: u32,
    pub stun: Option<Vec3>,
    pub stabbed: bool,
    pub shot: bool,
    stuns: u32,
    pub defeated: u32,
    attacks: u32,
    pub shocks: u32,
    hand: Option<Entity>,
    spine: Option<Entity>,
    eye: Option<Entity>,
    arrivals: u32,
    health_pulse: f32,
    shield_shock: f32,
    bolt: Option<Bolt>,
    destination: Option<Vec3>,
    waypoint: Vec3,
    path_in: f32,
    vertical: f32,
    stuck: f32,
    body: Collider,
    phase_in: f32,
    phase_trail: Option<Entity>,
    teleport: Option<Transform>,
    back_door: Transform,
    windows: [usize; 4],
    window: usize,
    on_bus: bool,
    disable_in: f32,
    shock_in: f32,
    vo: f32,
}
// The reactor and tower both follow the same actor. A tool summon borrows
// it until the encounter ends or its undo handle is removed.
#[derive(Component)]
struct Summon {
    handle: Entity,
    saved: Avogadro,
    original: Transform,
    landing: Transform,
}

pub(crate) fn summon_avogadro(
    world: &mut World,
    landing: Transform,
) -> Result<Entity, &'static str> {
    let (id, actor, original) = world
        .query_filtered::<(Entity, &Avogadro, &Transform), Without<Summon>>()
        .single(world)
        .map_err(|_| "Avogadro is already summoned")?;
    if !matches!(
        actor.state,
        State::Chamber | State::Trapped | State::WaitForPlayer | State::Cloud
    ) {
        return Err("Avogadro is already active");
    }
    let saved = actor.clone();
    let original = *original;
    let handle = world.spawn(SessionEntity).id();
    world.entity_mut(id).insert(Summon {
        handle,
        saved,
        original,
        landing,
    });
    Ok(handle)
}

impl Avogadro {
    fn arrive(&mut self, commands: &mut Commands, id: Entity, landing: Transform) {
        self.origin = landing;
        self.arrivals += 1;
        self.health_pulse = 0.;
        self.vertical = 0.;
        self.stuck = 0.;
        self.path_in = 0.;
        self.change(State::Arrival, "arrival");
        self.sound = Some(audio::emit_loop(
            commands,
            "zmb_avogadro_loop",
            SoundSource::attached(id),
        ));
        sound(commands, "zmb_avogadro_spawn_3d", landing.translation);
        native_fx::emit(commands, "maps/zombie/fx_zmb_avog_descend", landing);
    }

    fn change(&mut self, state: State, clip: &'static str) {
        self.state = state;
        self.age = 0.;
        self.destination = None;
        self.play(clip);
        self.frame = 0.;
    }
    fn play(&mut self, clip: &'static str) {
        if self.clip != clip {
            self.clip = clip;
            self.frame = 0.;
        }
    }
    fn track<'a>(&self, game: &'a GameDefinition, clip: &str) -> &'a AnimationDefinition {
        &game.content.animations[self.clips[clip]]
    }
    fn current<'a>(&self, game: &'a GameDefinition) -> &'a AnimationDefinition {
        self.track(game, self.clip)
    }
    fn at(&self, game: &GameDefinition, event: &str, dt: f32) -> bool {
        self.current(game)
            .notifications
            .iter()
            .any(|n| n.event == event && self.frame <= n.seconds && self.frame + dt > n.seconds)
    }
    fn root(&self, game: &GameDefinition, frame: f32) -> Vec3 {
        self.current(game)
            .root_motion
            .as_ref()
            .map_or(Vec3::ZERO, |m| Vec3::from_array(m.translation_at(frame)))
    }
    fn vox(&mut self, commands: &mut Commands, owner: Entity, key: &str, seconds: f32) {
        if self.vo > 0. {
            return;
        }
        audio::voice(commands, &format!("avogadro_{key}"), owner);
        self.vo = seconds;
    }
    fn close_sound(&mut self, commands: &mut Commands) {
        for v in [&mut self.thunder, &mut self.sound] {
            if let Some(id) = v.take() {
                audio::fade_out(commands, id, 0.5);
            }
        }
    }
    fn exit(&mut self, commands: &mut Commands, pose: &Transform, from: Leave) {
        self.close_sound(commands);
        self.origin = *pose;
        self.shield = true;
        self.leave = from;
        self.on_bus = false;
        let alias = match from {
            Leave::Released | Leave::Bus => "zmb_avogadro_death_short",
            _ => "zmb_avogadro_death",
        };
        let clip = match from {
            Leave::Released => "chamber_trans_out",
            Leave::Bus => "bus_attack_knocked_off",
            _ => "exit",
        };
        sound(commands, alias, pose.translation);
        native_fx::emit(
            commands,
            if from == Leave::Bus {
                "maps/zombie/fx_zmb_avog_ascend_aerial"
            } else {
                "maps/zombie/fx_zmb_avog_ascend"
            },
            *pose,
        );
        self.change(State::Exiting, clip);
    }
    pub(super) fn active(&self) -> bool {
        self.state.targetable()
    }
}

fn setup(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    let core = game.site("core_model").pose;
    let bus = game.site("the_bus").pose;
    let door = game.site("back_door_node").pose;
    let back_door = Transform::from_translation(local(&bus, door.translation))
        .with_rotation(bus.rotation.inverse() * door.rotation);
    let actor = prop(&mut commands, &game, &server, "c_zom_avagadro_fb", core);
    let storm = commands.spawn((SessionEntity, Transform::IDENTITY)).id();
    let body = Collider::capsule(14. * INCH, 44. * INCH);
    let clips = game
        .content
        .animations
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            a.id.0
                .strip_prefix("animation.c_zom_avagadro_fb.ai_zombie_avogadro_")
                .map(|k| (k.to_owned(), i))
        })
        .collect();
    let spawns = game
        .sites
        .spawners("avogadro_location")
        .filter_map(|(site, zone)| {
            let region = REGIONS
                .iter()
                .position(|r| r.zones.contains(&zone.0.as_str()))?;
            Some(Spawn {
                zone,
                region,
                pose: site.pose,
            })
        })
        .collect();
    let shape = Collider::compound(vec![(Vec3::Y * 36. * INCH, Quat::IDENTITY, body.clone())]);
    let mut animation = ScriptAnimation::default();
    animation.play("ai_zombie_avogadro_chamber_idle", true);
    commands.entity(actor).insert((
        shootable(shape, EnvironmentOwner::Enemy),
        blast_target(),
        ColliderDisabled,
        animation,
        Avogadro {
            state: State::Chamber,
            next: State::Chasing,
            age: 0.,
            clips,
            clip: "chamber_idle",
            frame: 0.,
            core,
            origin: core,
            reactor: Volume::new(game.site("zone_prr")),
            storm,
            thunder: None,
            sound: None,
            spawns,
            region: POWER,
            weather: 0.,
            storm_from: Vec3::ZERO,
            respawn: 0,
            leave: Leave::Released,
            position: core.translation,
            shield: true,
            wounds: 0,
            absorbed: 0,
            stun: None,
            stabbed: false,
            shot: false,
            stuns: 0,
            defeated: 0,
            attacks: 0,
            shocks: 0,
            hand: None,
            eye: None,
            spine: None,
            arrivals: 0,
            health_pulse: 0.,
            shield_shock: 0.,
            bolt: None,
            destination: None,
            waypoint: core.translation,
            path_in: 0.,
            vertical: 0.,
            stuck: 0.,
            body,
            phase_in: 0.,
            phase_trail: None,
            teleport: None,
            back_door,
            windows: [0, 1, 2, 3],
            window: 0,
            on_bus: false,
            disable_in: 20.,
            shock_in: 2.,
            vo: 0.,
        },
    ));
}

fn landing_site(
    spawns: &[Spawn],
    region: usize,
    access: &ZoneAccess,
    session: &mut Session,
) -> Option<Transform> {
    let occupied = |s: &Spawn| access.occupied.contains(&s.zone);
    let local = spawns.iter().filter(|s| {
        s.region == region
            && (occupied(s)
                || (access.reachable.contains(&s.zone)
                    && (s.zone.0 != "zone.pri" || access.flags.contains("OnPriDoorYar2"))))
    });
    session
        .choose(local)
        .or_else(|| session.choose(spawns.iter().filter(|s| occupied(s))))
        .map(|s| s.pose)
}

fn storm(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    power: Res<Power>,
    switches: Query<&power::Switch>,
    mut session: ResMut<Session>,
    mut actors: Query<(Entity, &mut Avogadro, &mut Transform, Option<&mut Summon>)>,
    players: Query<(Entity, &Player, &Transform, &MotionFeedback), Without<Avogadro>>,
    mut clouds: Query<&mut Transform, (Without<Avogadro>, Without<Player>)>,
    access: Res<ZoneAccess>,
    mut fx: ResMut<Exploders>,
    spatial: SpatialQuery,
) {
    let (Ok((id, mut a, mut pose, summon)), Ok((owner, player, body, aim))) =
        (actors.single_mut(), players.single())
    else {
        return;
    };
    let summoned = summon.is_some();
    if let Some(mut summon) = summon {
        if commands.get_entity(summon.handle).is_err()
            || a.state == State::Exiting && a.frame >= a.current(&game).seconds
            || a.state == State::Trapped && !summon.is_added()
        {
            if let Some(sound) = a.sound.take() {
                audio::fade_out(&mut commands, sound, 0.1);
            }
            if let Some(trail) = a.phase_trail.take() {
                native_fx::stop(&mut commands, trail);
            }
            if let Some(bolt) = a.bolt.take() {
                commands.entity(bolt.entity).try_despawn();
            }
            std::mem::swap(&mut *a, &mut summon.saved);
            *pose = summon.original;
            commands.entity(id).remove::<Summon>();
            commands.entity(summon.handle).try_despawn();
            return;
        }
        if summon.is_added() {
            a.thunder = None;
            if let Some(index) = REGIONS.iter().position(|region| region.occupied(&access)) {
                a.region = index;
            }
            *pose = summon.landing;
            a.arrive(&mut commands, id, *pose);
            return;
        }
    }
    let dt = time.delta_secs();
    a.age += dt;
    a.vo -= dt;
    a.shield_shock -= dt;
    a.phase_in = (a.phase_in - dt).max(0.);
    let progress = switches
        .single()
        .ok()
        .and_then(|s| s.elapsed)
        .map_or(0., |t| ((t - 0.3) / 30.).clamp(0., 1.));
    let mut core = a.core;
    core.translation.y += 160. * INCH * if power.on { 1. - progress } else { progress };
    match a.state {
        State::Trapped | State::Chamber => {
            *pose = core;
            if a.state == State::Trapped && !power.on {
                a.change(State::Chamber, "chamber_idle");
            } else if a.state == State::Chamber && power.on {
                a.change(State::WaitForPlayer, "chamber_idle");
            }
        }
        State::Returning => {
            pose.translation = a
                .origin
                .translation
                .lerp(core.translation, (a.age - 0.2).clamp(0., 1.));
            if a.age >= 1.3 {
                *pose = core;
                a.end_phase(&mut commands, *pose);
                a.change(State::Trapped, "chamber_idle");
            }
        }
        State::WaitForPlayer => {
            let dir = (pose.translation - body.translation).normalize_or_zero();
            if dir.dot(aim.aim_rotation(player) * Vec3::NEG_Z) > 0.707 {
                a.vox(&mut commands, owner, "reveal", 30.);
                a.exit(&mut commands, &pose, Leave::Released);
            }
        }
        State::Exiting => {
            pose.translation = a.origin.transform_point(a.root(&game, a.frame));
            if a.frame >= a.current(&game).seconds || a.leave == Leave::Released && a.age >= 0.4 {
                a.wounds = 0;
                a.absorbed = 0;
                a.respawn = session.round
                    + if a.leave == Leave::Empty {
                        1
                    } else {
                        2 + session.random() % 3
                    };
                a.weather = 0.;
                a.change(State::Cloud, "chamber_idle");
                fx.set(500, false);
                a.thunder = Some(audio::emit_loop(
                    &mut commands,
                    "zmb_avogadro_thunder_overhead",
                    SoundSource::attached(a.storm),
                ));
            }
        }
        State::Cloud => {
            let Ok(mut sound_pos) = clouds.get_mut(a.storm) else {
                return;
            };
            a.weather -= dt;
            if a.weather <= 0. {
                let first = a.age <= dt;
                if !first {
                    fx.set(REGIONS[a.region].exploder, false);
                }
                a.region = if first {
                    POWER
                } else {
                    session.random() as usize % REGIONS.len()
                };
                a.storm_from = sound_pos.translation;
                a.weather = 30.;
                fx.set(REGIONS[a.region].exploder, true);
            }
            let region = &REGIONS[a.region];
            let [x, y, z] = region.thunder;
            sound_pos.translation = a
                .storm_from
                .lerp(inches(x, y, z), ((30. - a.weather) / 3.).min(1.));
            if a.vo <= 0. && a.age > 5. {
                let nearby = region.occupied(&access);
                a.vox(
                    &mut commands,
                    owner,
                    if nearby { "above" } else { "storm" },
                    if nearby { 90. } else { 120. },
                );
            }
            if session.round < a.respawn {
                return;
            }
            let Some(mut landing) = landing_site(&a.spawns, a.region, &access, &mut session) else {
                return;
            };
            landing.translation = fog::ground(&spatial, landing.translation, id);
            a.close_sound(&mut commands);
            fx.set(region.exploder, false);
            a.arrive(&mut commands, id, landing);
            *pose = landing;
        }
        State::Arrival => {
            pose.translation = a.origin.transform_point(a.root(&game, a.frame));
            if a.frame >= a.current(&game).seconds {
                *pose = a.origin;
                a.change(State::Waiting, "walk_v1");
            }
        }
        State::Waiting => {
            if summoned || REGIONS[a.region].occupied(&access) {
                a.vox(&mut commands, owner, "arrive", 60.);
                a.change(State::Chasing, "run_v1");
            } else if a.age >= 30. {
                a.exit(&mut commands, &pose, Leave::Empty);
            }
        }
        _ => {}
    }
}

fn sockets(
    mut actors: Query<(Entity, &mut Avogadro, &crate::animation::SceneClips)>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok((id, mut a, clips)) = actors.single_mut() else {
        return;
    };
    if !clips.ready || a.hand.is_some() {
        return;
    }
    for bone in children.iter_descendants(id) {
        let Ok(name) = names.get(bone) else {
            continue;
        };
        match name.as_str() {
            "tag_weapon_right" => a.hand = Some(bone),
            "tag_eye" => a.eye = Some(bone),
            "j_spineupper" => a.spine = Some(bone),
            _ => {}
        }
    }
}

fn animate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut actors: Query<(
        Entity,
        &mut Avogadro,
        &Transform,
        &mut ScriptAnimation,
        &mut Visibility,
        Has<ColliderDisabled>,
    )>,
) {
    for (id, mut a, pose, mut animation, mut visible, disabled) in &mut actors {
        let dt = time.delta_secs();
        a.position = pose.translation;
        let track = a.current(&game);
        animation.play(track.id.0.rsplit('.').next().unwrap(), track.looping);
        a.frame += dt;
        if disabled && a.active() {
            commands.entity(id).remove::<ColliderDisabled>();
        }
        if !disabled && !a.active() {
            commands.entity(id).insert(ColliderDisabled);
        }
        *visible = if matches!(
            a.state,
            State::Cloud | State::Waiting | State::Chasing | State::ChasingBus
        ) || matches!(a.state, State::Phasing | State::Returning) && a.age > 0.1
        {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if (a.active() || a.state == State::Arrival) && a.shield {
            a.health_pulse -= dt;
            if a.health_pulse <= 0. {
                a.health_pulse = 0.4;
                let effect = match a.wounds {
                    0 => "maps/zombie/fx_zmb_avog_health_full",
                    1 | 2 => "maps/zombie/fx_zmb_avog_health_half",
                    _ => "maps/zombie/fx_zmb_avog_health_low",
                };
                native_fx::attach(
                    &mut commands,
                    effect,
                    a.spine.unwrap_or(id),
                    if a.spine.is_some() {
                        Transform::IDENTITY
                    } else {
                        Transform::from_translation(inches(0., 0., 52.))
                    },
                );
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Ok(a) = world.query::<&Avogadro>().single(world) {
        result["avogadro"] = serde_json::json!({
            "state":a.state, "position":a.position.to_array(), "region":REGIONS[a.region].name,
            "return_round":a.respawn, "weather_seconds":a.weather, "phase":a.phase_in,
            "clip":a.clip, "frame_seconds":a.frame, "shielded":a.shield, "wounds":a.wounds,
            "rig_bound":a.eye.is_some() && a.spine.is_some() && a.hand.is_some(),
            "shocks":a.shocks,"waypoint":a.waypoint.to_array(),"stuck":a.stuck,
            "arrivals":a.arrivals,"attacks":a.attacks,"on_bus":a.on_bus,"stuns":a.stuns,"defeated":a.defeated,
        });
    }
}

#[test]
fn storm_respects_the_depot_door_and_falls_back_to_an_occupied_region() {
    let spawns = [(0, "zone.pri"), (1, "zone.din")].map(|(region, name)| Spawn {
        region,
        zone: ZoneId(name.into()),
        pose: Transform::from_xyz(region as f32, 0., 0.),
    });
    let mut session = Session::default();
    let mut access = ZoneAccess::default();
    access.reachable.insert(spawns[0].zone.clone());
    let seed = session.seed;
    assert!(landing_site(&spawns, 0, &access, &mut session).is_none());
    assert_eq!(session.seed, seed);
    access.occupied.insert(spawns[1].zone.clone());
    assert_eq!(
        landing_site(&spawns, 0, &access, &mut session),
        Some(spawns[1].pose)
    );
    access.flags.insert("OnPriDoorYar2".into());
    assert_eq!(
        landing_site(&spawns, 0, &access, &mut session),
        Some(spawns[0].pose)
    );
    access.flags.clear();
    access.occupied.insert(spawns[0].zone.clone());
    assert_eq!(
        landing_site(&spawns, 0, &access, &mut session),
        Some(spawns[0].pose)
    );
}
