use super::super::time_bomb::{Rewound, TimeMachine};
use super::*;
use crate::{enemies::ActorRig, rounds::Gait};

const ORBIT: &str = "maps/zombie_buried/fx_buried_richt_whisp_orbit";
const ORBS: [&str; 5] = [
    "tag_orb_fx1",
    "tag_orb_fx2",
    "tag_orb_fx3",
    "tag_orb_fx4",
    "tag_orb_fx5",
];

#[derive(Component)]
pub(super) struct Sign {
    model: String,
    target: String,
    bit: u8,
    drone: Option<Entity>,
    pulse: f32,
}

#[derive(Clone, Copy)]
struct Node {
    point: Vec3,
    speed: f32,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Chase {
    #[default]
    Inactive,
    Release,
    Escort,
    Hunt,
    WaitAtTower,
    Seek,
    Possess,
    Return,
}

#[derive(Resource, Default)]
pub(super) struct Wisp {
    masks: [u8; 2],
    selection: u8,
    revealed: bool,
    path: Vec<Node>,
    next: usize,
    start: Vec3,
    origin: Vec3,
    attack: Option<Entity>,
    orb: Option<Entity>,
    crystal: Option<Entity>,
    drone: Option<Entity>,
    state: Chase,
    pulse: f32,
    check: f32,
    delay: f32,
    charge: i32,
    orbs: u32,
    failures: u32,
    arrivals: u32,
    resets: u32,
    empowered: u32,
    tubes: [Option<Entity>; 2],
    tube_fx: f32,
    tube_sound: Option<Entity>,
}

#[derive(Component)]
pub(super) struct Powered {
    time: f32,
    left: bool,
    effect: &'static str,
    drone: Entity,
}

pub(super) fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Wisp>,
    mut session: ResMut<Session>,
    quest: Res<Quest>,
) {
    let mut order = [1u8, 2, 4, 8, 16];
    crate::economy::source_shuffle(&mut order, &mut session);
    *state = Wisp {
        masks: [
            order[0] | order[1] | order[2],
            order[0] | order[3] | order[4],
        ],
        ..default()
    };
    for (i, s) in sites(&game, "sq_tunnel_sign").enumerate() {
        let e = s.spawn(&mut commands, &game, &server);
        let hit = Collider::compound(vec![(
            Vec3::NEG_Y * 15. * INCH,
            Quat::IDENTITY,
            Collider::cuboid(2. * INCH, 31. * INCH, 46. * INCH),
        )]);
        commands.entity(e).insert((
            damage_shape(s.pose, hit, s),
            Sign {
                model: s.model().to_owned(),
                target: s.get("target").to_owned(),
                bit: 1 << i,
                drone: None,
                pulse: 0.,
            },
        ));
    }
    let towers = quest.towers.unwrap();
    for (i, tag) in ["j_vaccume_01", "j_vaccume_02", "j_crystal_01"]
        .into_iter()
        .enumerate()
    {
        let e = commands.spawn((SessionEntity, Transform::IDENTITY)).id();
        anchor(&mut commands, towers[usize::from(i == 2)], tag, e);
        if i == 2 {
            state.crystal = Some(e);
        } else {
            state.tubes[i] = Some(e);
        }
    }
}

fn route(game: &GameDefinition, session: &mut Session, sign: &Sign, maxis: bool) -> Vec<Node> {
    let class = if maxis {
        "info_vehicle_node"
    } else {
        "script_struct"
    };
    let mut path = Vec::new();
    let mut target = sign.target.as_str();
    let mut speed = 10.;
    while !target.is_empty() && path.len() < game.sites.len() {
        let Some(site) = sites(game, target)
            .filter(|s| s.class() == class)
            .enumerate()
            .fold(None, |prior, (i, s)| {
                if i == 0 || session.random() as usize % (i + 1) == 0 {
                    Some(s)
                } else {
                    prior
                }
            })
        else {
            break;
        };
        speed = site.get("speed").parse().unwrap_or(speed);
        path.push(Node {
            point: site.pose.translation,
            speed: speed * 17.6 * INCH,
        });
        target = site.get("target");
    }
    path
}

fn clear(
    commands: &mut Commands,
    wisp: &mut Wisp,
    signs: &mut Query<(Entity, &Transform, &mut Sign)>,
) {
    for (_, _, mut sign) in signs.iter_mut() {
        if let Some(e) = sign.drone.take() {
            audio::fade_out(commands, e, 2.);
        }
    }
    wisp.selection = 0;
}

pub(super) fn signs(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Wisp>,
    mut quest: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    mut session: ResMut<Session>,
    mut hits: MessageReader<EnvironmentalHit>,
    mut signs: Query<(Entity, &Transform, &mut Sign)>,
    mut machine: ResMut<TimeMachine>,
    mut rewinds: MessageReader<Rewound>,
) {
    for rewind in rewinds.read() {
        if quest.stage == Stage::TimeBomb
            && quest.maxis()
            && !rewind.wisp_complete
            && !rewind.future
        {
            machine.wisp_complete = false;
            state.resets += 1;
            clear(&mut commands, &mut state, &mut signs);
            quest.enter(Stage::Signs);
        }
    }
    if quest.stage != Stage::Signs {
        return;
    }
    if !state.revealed {
        let mask = state.masks[usize::from(!quest.maxis())];
        let mut codes = signs
            .iter()
            .filter(|(_, _, s)| s.bit & mask != 0)
            .map(|(_, _, s)| (s.bit, s.model.as_str()))
            .collect::<Vec<_>>();
        codes.sort_by_key(|s| s.0);
        for (spot, (_, model)) in sites(&game, "sq_code_pos").zip(codes) {
            let model = format!("{}_code", model.replace("consumption", "consump"));
            prop(&mut commands, &game, &server, &model, spot.pose);
        }
        state.revealed = true;
        voices.stage(
            quest.side.unwrap(),
            if quest.maxis() {
                &["signs_0", "signs_1"]
            } else {
                &["signs_0", "signs_1", "signs_2"]
            },
        );
    }
    for hit in hits.read() {
        let Ok((e, pose, mut sign)) = signs.get_mut(hit.target) else {
            continue;
        };
        let weapon = hit.weapon.0.trim_start_matches("weapon.");
        if !matches!(
            weapon,
            "knife_ballistic_bowie_zm"
                | "knife_ballistic_bowie_upgraded_zm"
                | "bowie_knife_zm"
                | "tazer_knuckles_zm"
        ) {
            continue;
        }
        state.selection ^= sign.bit;
        if let Some(drone) = sign.drone.take() {
            audio::fade_out(&mut commands, drone, 2.);
        } else {
            sound(&mut commands, "zmb_sq_wisp_spawn", pose.translation);
            sign.drone = Some(audio::emit_loop(
                &mut commands,
                "zmb_sq_wisp_wall_loop",
                SoundSource::attached(e),
            ));
            sign.pulse = 0.;
        }
        if !state.masks.contains(&state.selection) {
            continue;
        }
        let path = route(&game, &mut session, &sign, quest.maxis());
        if path.is_empty() {
            continue;
        }
        state.path = path;
        state.next = 0;
        state.charge = 30;
        state.start = pose.translation - Vec3::Y * 20. * INCH;
        state.origin = state.start;
        state.delay = 3.;
        state.check = 1.;
        state.pulse = 0.;
        state.state = Chase::Release;
        let pose = Transform::from_translation(state.start);
        let orb = if quest.maxis() {
            commands.spawn((SessionEntity, pose)).id()
        } else {
            let e = prop(
                &mut commands,
                &game,
                &server,
                "fxanim_zom_buried_orbs_mod",
                pose,
            );
            let mut animation = ScriptAnimation::default();
            animation.play("fxanim_zom_buried_orbs_anim", true);
            commands.entity(e).insert((animation, Visibility::Hidden));
            e
        };
        state.orb = Some(orb);
        state.drone = Some(audio::emit_loop(
            &mut commands,
            if quest.maxis() {
                "zmb_sq_wisp_loop"
            } else {
                "zmb_sq_wisp_loop_guillotine"
            },
            SoundSource::attached(orb),
        ));
        state.attack = None;
        voices.stage(quest.side.unwrap(), &["ctw_0", "ctw_1"]);
        quest.enter(Stage::Wisp);
        break;
    }
    for (_, pose, mut sign) in &mut signs {
        if sign.drone.is_none() {
            continue;
        }
        sign.pulse -= time.delta_secs();
        if sign.pulse <= 0. {
            sign.pulse += 0.3;
            let position =
                pose.translation + pose.rotation * Vec3::X * 2. * INCH - Vec3::Y * 20. * INCH;
            native_fx::emit(&mut commands, TRAIL, Transform::from_translation(position));
        }
    }
}

fn charge(
    commands: &mut Commands,
    e: Entity,
    zombie: &mut Zombie,
    vitality: &mut Vitality,
    maxis: bool,
) {
    let hp = vitality.maximum().saturating_mul(2);
    if let Ok(stronger) = Vitality::ordinary_actor(hp, hp) {
        *vitality = stronger;
    }
    zombie.gait = Gait::Sprint;
    let drone = audio::emit_loop(commands, "zmb_sq_wisp_possess", SoundSource::attached(e));
    commands.entity(e).insert(Powered {
        time: 0.,
        left: false,
        effect: if maxis { ORANGE } else { BLUE },
        drone,
    });
}

type Candidates<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static mut Zombie,
        &'static mut Vitality,
    ),
    (Without<ghosts::Ghost>, Without<Powered>),
>;

fn choose(
    commands: &mut Commands,
    spatial: &SpatialQuery,
    sensors: &crate::environment::SceneSensors,
    actors: &mut Candidates,
    session: &mut Session,
    point: Vec3,
    maxis: bool,
    owner: Entity,
) -> Option<Entity> {
    let mut result = None;
    let mut count = 0;
    let radius = if maxis { 256. } else { 512. } * INCH;
    for (e, pose, mut zombie, mut life) in actors.iter_mut() {
        if life.state() != LifeState::ActorAlive
            || !zombie.completed_emerging()
            || (pose.translation - Vec3::Y * 36. * INCH).distance_squared(point) >= radius * radius
        {
            continue;
        }
        let delta = pose.translation - point;
        if let Ok(direction) = Dir3::new(delta)
            && spatial
                .cast_ray_predicate(
                    point,
                    direction,
                    delta.length(),
                    false,
                    &crate::environment::solids([e, owner]),
                    &|hit| !sensors.contains(hit),
                )
                .is_some()
        {
            continue;
        }
        if maxis {
            charge(commands, e, &mut zombie, &mut life, true);
        }
        count += 1;
        if session.random() % count == 0 {
            result = Some(e);
        }
    }
    result
}

fn finish(commands: &mut Commands, state: &mut Wisp) {
    state.state = Chase::Inactive;
    state.attack = None;
    if let Some(orb) = state.orb.take() {
        commands.entity(orb).try_despawn();
    }
    if let Some(drone) = state.drone.take() {
        audio::fade_out(commands, drone, 0.15);
    }
}

pub(super) fn follow(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<Wisp>,
    mut quest: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    mut session: ResMut<Session>,
    players: Query<(Entity, &Player, &Transform, &PerkInventory)>,
    mut signs: Query<(Entity, &Transform, &mut Sign)>,
    mut actors: Candidates,
    targets: Query<(&Transform, &Vitality), (With<Zombie>, With<Powered>)>,
    transforms: Query<&Transform>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    mut machine: ResMut<TimeMachine>,
    children: Query<&Children>,
    joints: Query<(&Name, &GlobalTransform)>,
) {
    let dt = time.delta_secs();
    if quest.tubes > 0 {
        state.tube_fx -= dt;
        if state.tube_fx <= 0. {
            state.tube_fx += 0.5;
            for &tube in state.tubes.iter().flatten().take(quest.tubes as usize) {
                if let Ok(t) = transforms.get(tube) {
                    native_fx::emit(&mut commands, ORANGE, *t);
                }
            }
        }
    }
    if quest.stage != Stage::Wisp {
        return;
    }
    let Ok((owner, player, pose, perks)) = players.single() else {
        return;
    };
    let pos = feet(player, pose);
    let maxis = quest.maxis();
    let visible = perks.owned.iter().any(|k| k.0 == "perk.vulture_aid");
    let mut fail = false;
    let mut success = false;
    let mut elapsed = dt;
    state.delay -= dt;
    let phase = state.state;
    match phase {
        Chase::Inactive => return,
        Chase::Release => {
            state.origin = state.start.lerp(
                state.path[0].point,
                Motion::new(2., 0.5, 0.5).sample(3. - state.delay),
            );
            if state.delay <= 0. {
                clear(&mut commands, &mut state, &mut signs);
                state.state = if maxis { Chase::Escort } else { Chase::Hunt };
                state.check = if maxis { 1. } else { 0.1 };
                state.delay = 12.;
                state.origin = state.path[0].point;
            }
        }
        Chase::Escort => {
            while elapsed > 0. && state.next < state.path.len() {
                let node = state.path[state.next];
                let distance = state.origin.distance(node.point);
                if distance > node.speed * elapsed {
                    state.origin = state.origin.move_towards(node.point, node.speed * elapsed);
                    break;
                }
                elapsed -= distance / node.speed;
                state.next += 1;
                state.origin = node.point;
            }
            state.check -= dt;
            if state.next >= state.path.len() {
                success = true;
            } else if state.check <= 0. {
                state.check += 1.;
                if choose(
                    &mut commands,
                    &spatial,
                    &sensors,
                    &mut actors,
                    &mut session,
                    state.origin,
                    true,
                    owner,
                )
                .is_some()
                {
                    state.charge = (state.charge + 10).min(30);
                    state.empowered += 1;
                } else {
                    state.charge -= 1;
                }
                fail = state.charge <= 0
                    || pos.distance_squared(state.origin) >= (512. * INCH).powi(2);
            }
        }
        Chase::Hunt => {
            state.check -= dt;
            if state.delay <= 0. {
                fail = true;
            } else if state.check <= 0. {
                state.check += 0.1;
                if visible && pos.distance_squared(state.origin) < (64. * INCH).powi(2) {
                    state.next += 1;
                    if state.next < state.path.len() {
                        state.origin = state.path[state.next].point;
                        state.delay = 12.;
                        state.check = 0.15;
                    } else {
                        state.state = Chase::WaitAtTower;
                        state.delay = 2.05;
                    }
                }
            }
        }
        Chase::WaitAtTower => {
            if state.delay <= 0. {
                state.state = Chase::Seek;
                state.delay = 4.;
                state.start = state.origin;
                if let Some(e) = state.crystal
                    && let Ok(t) = transforms.get(e)
                    && t.translation != Vec3::ZERO
                {
                    state.origin = t.translation;
                }
            }
        }
        Chase::Seek => {
            if state.delay <= 0. {
                if let Some(e) = choose(
                    &mut commands,
                    &spatial,
                    &sensors,
                    &mut actors,
                    &mut session,
                    state.origin,
                    false,
                    owner,
                ) {
                    state.attack = Some(e);
                    state.state = Chase::Possess;
                    state.origin = state.start;
                }
                state.delay = 1.;
            }
        }
        Chase::Possess => {
            let e = state.attack.unwrap();
            if let Ok((_, target, mut actor, mut health)) = actors.get_mut(e)
                && health.state() == LifeState::ActorAlive
            {
                state.origin = state
                    .origin
                    .move_towards(target.translation, 32. * INCH * dt / 0.05);
                if state.origin.distance_squared(target.translation) <= (32. * INCH).powi(2) {
                    charge(&mut commands, e, &mut actor, &mut health, false);
                    if state.empowered == 0 {
                        voices.say(Side::Richtofen, "ctw_3");
                    }
                    state.empowered += 1;
                }
            } else if let Ok((target, life)) = targets.get(e) {
                if life.state() == LifeState::ActorAlive {
                    state.origin = target.translation;
                } else {
                    state.orbs += 1;
                    state.state = Chase::Return;
                    state.origin = target.translation - Vec3::Y * 36. * INCH;
                    state.attack = None;
                }
            } else {
                state.state = Chase::Seek;
                state.attack = None;
                state.delay = 1.;
            }
        }
        Chase::Return => {
            state.origin = state
                .origin
                .move_towards(state.start, 32. * INCH * dt / 0.05);
            if state.origin.distance_squared(state.start) <= (32. * INCH).powi(2) {
                if state.orbs == 5 {
                    success = true;
                } else {
                    state.state = Chase::Seek;
                    state.delay = 4.;
                    state.origin = state
                        .crystal
                        .and_then(|e| transforms.get(e).ok())
                        .map_or(state.start, |t| t.translation);
                }
            }
        }
    }
    if fail {
        state.failures += 1;
        finish(&mut commands, &mut state);
        quest.enter(Stage::Signs);
        if maxis {
            voices.stage(Side::Maxis, &["ctw_8"]);
        }
        return;
    }
    if success {
        state.arrivals += 1;
        finish(&mut commands, &mut state);
        machine.wisp_complete = true;
        if maxis {
            quest.tubes += 1;
            if state.tube_sound.is_none() {
                state.tube_sound = Some(audio::emit_loop(
                    &mut commands,
                    "zmb_sq_wisp_loop",
                    SoundSource::attached(quest.towers.unwrap()[0]),
                ));
            }
            if quest.tubes == 2 {
                quest.enter(Stage::Puzzle);
            } else {
                quest.enter(Stage::TimeBomb);
                voices.stage(Side::Maxis, &["ctw_5", "ctw_6", "ctw_7"]);
            }
        } else {
            quest.enter(Stage::TimeBomb);
            machine.future_ready = true;
            voices.stage(Side::Richtofen, &["ctw_4", "step8_0", "step8_1", "step8_2"]);
        }
        return;
    }
    let orb = state.orb.unwrap();
    let at_tower = matches!(state.state, Chase::Seek | Chase::Possess | Chase::Return);
    let position = if at_tower {
        state
            .crystal
            .and_then(|e| transforms.get(e).ok())
            .map_or(state.start, |t| t.translation)
    } else {
        state.origin
    };
    commands
        .entity(orb)
        .insert(Transform::from_translation(position));
    state.pulse -= dt;
    if state.pulse <= 0. {
        let point = Transform::from_translation(state.origin);
        if maxis {
            state.pulse += 0.3;
            native_fx::emit(&mut commands, ORANGE, point);
            if state.charge > 15 {
                native_fx::emit(&mut commands, BURST, point);
            }
        } else {
            state.pulse += 0.25;
            if at_tower || visible {
                native_fx::emit(&mut commands, BLUE, point);
            }
            if visible {
                let count = if at_tower { state.orbs as usize } else { 5 };
                for joint in children.iter_descendants(orb) {
                    if let Ok((name, t)) = joints.get(joint)
                        && ORBS[..count].contains(&name.as_str())
                    {
                        native_fx::emit(
                            &mut commands,
                            ORBIT,
                            Transform::from_translation(t.translation()),
                        );
                    }
                }
            }
        }
    }
}

pub(super) fn powered(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut powered: Query<(Entity, &mut Powered, &Transform, &Vitality)>,
    rigs: Query<&ActorRig>,
    joints: Query<&GlobalTransform>,
) {
    for (e, mut buff, pose, life) in &mut powered {
        if life.state() != LifeState::ActorAlive {
            audio::fade_out(&mut commands, buff.drone, 0.2);
            commands.entity(e).remove::<Powered>();
            continue;
        }
        buff.time -= time.delta_secs();
        if buff.time > 0. {
            continue;
        }
        buff.time += 0.25;
        let hand = if buff.left {
            "j_wrist_le"
        } else {
            "j_wrist_ri"
        };
        buff.left = !buff.left;
        let position = rigs
            .iter()
            .find_map(|r| r.joint(e, hand))
            .and_then(|joint| joints.get(joint).ok())
            .map_or(pose.translation, |t| t.translation());
        native_fx::emit(
            &mut commands,
            buff.effect,
            Transform::from_translation(position),
        );
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let state = world.resource::<Wisp>();
    let maxis = world.resource::<Quest>().maxis();
    let solution = state.masks[usize::from(!maxis)];
    result["wisp"] = serde_json::json!({
        "active":state.state,"position":state.origin,"charge":state.charge,"steps":state.path.len(),"step":state.next,
        "destination":state.path.get(state.next).map(|n|n.point),"remaining":state.delay,
        "target":state.attack.map(|e|e.to_bits()),"orbs":state.orbs,"empowered":state.empowered,"escorts":state.arrivals,
        "failed":state.failures,"rewinds":state.resets,"selected":state.selection,"solution":solution,
    });
    result["signs"]=serde_json::json!(world.query::<(&Sign,&Transform)>().iter(world).map(|(s,t)|serde_json::json!({
        "model":s.model,"bit":s.bit,"needed":s.bit&solution!=0,"active":s.drone.is_some(),"facing":t.rotation*Vec3::X,
        "position":t.translation-Vec3::Y*15.*INCH
    })).collect::<Vec<_>>());
}
