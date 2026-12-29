use super::*;

const LAMP: &str = "p6_zm_bu_lantern_silver_on";
const GLOW: &str = "maps/zombie_buried/fx_buried_glow_lantern_ghost";
const REACH: f32 = 128. * INCH;
const MPH: f32 = 17.6 * INCH;

struct Node {
    point: Vec3,
    next: Vec<usize>,
}

#[derive(Resource, Default)]
pub(super) struct Lantern {
    nodes: Vec<Node>,
    start: usize,
    source: u32,
    fuel: u32,
    crashes: u32,
    spawns: u32,
}

#[derive(Component)]
pub(super) struct Lamp {
    target: usize,
    velocity: Vec3,
    spin: f32,
    crash: Option<f32>,
    resting: bool,
    age: f32,
    looping: Entity,
}
#[derive(Component)]
pub(super) struct Roof;

pub(super) fn setup(mut commands: Commands, game: Res<GameDefinition>, mut state: ResMut<Lantern>) {
    let points: Vec<_> = game
        .sites
        .iter()
        .filter(|s| {
            matches!(
                s.get("script_noteworthy"),
                "sq_ghost_lamp_start" | "sq_ghost_lamp_path"
            )
        })
        .collect();
    let start = points
        .iter()
        .position(|s| s.get("script_noteworthy") == "sq_ghost_lamp_start")
        .expect("lantern start");
    assert!(points.len() > 1, "Buried lantern needs a relocation point");
    let nodes = points
        .iter()
        .map(|p| {
            let next = points
                .iter()
                .enumerate()
                .filter_map(|(i, q)| {
                    let matches = (!p.get("target").is_empty() && q.named(p.get("target")))
                        || p.get("script_string").split_whitespace().any(|n| {
                            q.named(n) || q.get("targetname").strip_prefix("pf729_") == Some(n)
                        });
                    matches.then_some(i)
                })
                .collect::<Vec<_>>();
            assert!(
                !next.is_empty(),
                "Buried lantern node {} missing route",
                p.id
            );
            Node {
                point: p.pose.translation,
                next,
            }
        })
        .collect();
    *state = Lantern {
        nodes,
        start,
        source: points[start].id,
        ..default()
    };
    commands.spawn((
        SessionEntity,
        Roof,
        game.site("generator_use_trigger").pose,
        UseSite::new("").disabled(),
    ));
}

fn phase(commands: &mut Commands, point: Vec3) {
    native_fx::emit(commands, BURST, Transform::from_translation(point));
    sound(commands, "zmb_sq_glantern_impact", point);
}

fn next(state: &Lantern, index: usize, session: &mut Session) -> usize {
    let choices = &state.nodes[index].next;
    *session.draw(choices).expect("validated lantern route")
}

fn relocate(
    commands: &mut Commands,
    state: &Lantern,
    session: &mut Session,
    lamp: &mut Lamp,
    pose: &mut Transform,
) {
    phase(commands, pose.translation);
    loop {
        let i = session.random() as usize % state.nodes.len();
        if i != state.start {
            pose.translation = state.nodes[i].point;
            pose.rotation = Quat::IDENTITY;
            lamp.target = next(state, i, session);
            lamp.velocity = Vec3::ZERO;
            lamp.resting = false;
            lamp.crash = None;
            lamp.age = 0.;
            phase(commands, pose.translation);
            break;
        }
    }
}

pub(super) fn flight(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Lantern>,
    mut quest: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    mut session: ResMut<Session>,
    mut inventory: ResMut<Assembly>,
    mut shots: MessageReader<EnvironmentalHit>,
    mut uses: MessageReader<Activated>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    players: Query<(&Player, &Transform), Without<Lamp>>,
    mut lamps: Query<(Entity, &mut Lamp, &mut Transform, &mut UseSite)>,
) {
    if quest.stage != Stage::Lantern {
        return;
    }
    let dt = time.delta_secs();
    let Ok((e, mut lamp, mut pose, mut prompt)) = lamps.single_mut() else {
        let node = &state.nodes[state.start];
        let pose = Transform::from_translation(node.point);
        let e = prop(&mut commands, &game, &server, LAMP, pose);
        let mut prompt = UseSite::new("pick up the lantern").disabled();
        prompt.reach = 48. * INCH;
        prompt.offset.y = 20. * INCH;
        let trigger = game.sites.by_id(state.source).unwrap();
        let hit = Collider::compound(vec![(
            Vec3::Y * 10. * INCH,
            Quat::IDENTITY,
            Collider::cylinder(5. * INCH, 20. * INCH),
        )]);
        native_fx::attach(&mut commands, GLOW, e, Transform::IDENTITY);
        sound(&mut commands, "zmb_sq_glantern_impact", node.point);
        let looping = audio::emit_loop(
            &mut commands,
            "zmb_sq_glantern_full_loop_3d",
            SoundSource::attached(e),
        );
        commands.entity(e).insert((
            damage_shape(pose, hit, trigger),
            prompt,
            Lamp {
                target: next(&state, state.start, &mut session),
                velocity: Vec3::ZERO,
                spin: 0.,
                age: 0.,
                crash: None,
                resting: false,
                looping,
            },
        ));
        state.spawns += 1;
        return;
    };
    for hit in shots.read() {
        if hit.target != e || lamp.crash.is_some() || !matches!(hit.native_mod, Some(3 | 4)) {
            continue;
        }
        lamp.crash = Some(30.);
        let side = if session.random() % 2 == 0 { 1. } else { -1. };
        lamp.velocity += Vec3::new(0., 100., side) * INCH;
        lamp.spin = side * (180. + (session.random() % 211) as f32).to_radians();
        sound(&mut commands, "zmb_sq_glantern_impact", pose.translation);
        voices.stage(
            quest.side.unwrap(),
            if quest.maxis() { &["gl_2"] } else { &["gl_1"] },
        );
        state.crashes += 1;
        prompt.enabled = true;
    }
    if let Some(left) = lamp.crash {
        if let Ok((player, body)) = players.single() {
            // The source uses a 48-inch cylinder, 32 inches tall. The shared
            // focus query measures from the eye. Compensate for its height so
            // a standing player can reach the same footprint as a crouched one.
            let bottom = feet(player, body).y - pose.translation.y;
            prompt.enabled = bottom <= 32. * INCH && bottom + player.height >= 0.;
            let vertical = player.eye(body).y - pose.translation.y - prompt.offset.y;
            prompt.reach = (48. * INCH).hypot(vertical);
        }
        if prompt.enabled
            && uses.read().any(|a| a.0 == e)
            && let Ok((player, pose)) = players.single()
        {
            receive(
                &mut commands,
                &game,
                &server,
                &mut inventory,
                Recipe::Lantern,
                feet(player, pose),
            );
            audio::fade_out(&mut commands, lamp.looping, 0.1);
            commands.entity(e).despawn();
            quest.enter(Stage::Fuel);
            voices.stage(quest.side.unwrap(), &["pl_0"]);
            return;
        }
        if left <= dt {
            relocate(&mut commands, &state, &mut session, &mut lamp, &mut pose);
            state.spawns += 1;
            prompt.enabled = false;
            return;
        }
        lamp.crash = Some(left - dt);
        if lamp.resting {
            return;
        }
        let gravity = 800. * INCH;
        let movement = lamp.velocity * dt - Vec3::Y * gravity * dt * dt * 0.5;
        lamp.velocity.y -= gravity * dt;
        let dir = Dir3::new(movement).unwrap_or(Dir3::NEG_Y);
        if let Some(hit) = spatial.cast_ray_predicate(
            pose.translation,
            dir,
            movement.length(),
            false,
            &crate::environment::solids([e]),
            &|hit| !sensors.contains(hit),
        ) {
            pose.translation += *dir * hit.distance + hit.normal * 0.1 * INCH;
            if hit.normal.y > 0.4 {
                lamp.velocity = Vec3::ZERO;
                lamp.resting = true;
                sound(&mut commands, "zmb_sq_glantern_impact", pose.translation);
            } else {
                lamp.velocity = lamp.velocity.reject_from_normalized(hit.normal);
            }
        } else {
            pose.translation += movement;
        }
        pose.rotate_y(lamp.spin * dt);
        return;
    }
    let node = &state.nodes[lamp.target];
    if pose.translation.distance_squared(node.point) < REACH * REACH {
        if quest.maxis() && session.random() % 100 < 50 {
            relocate(&mut commands, &state, &mut session, &mut lamp, &mut pose);
        } else {
            lamp.target = next(&state, lamp.target, &mut session);
        }
    }
    // heli_quadrotor2_zm goal steering uses separate horizontal and vertical
    // acceleration limits. G_SetVehicleMaxSpeed converts mph by 17.6.
    lamp.age += dt;
    let t = lamp.age;
    let offset = Vec3::new((t * 0.72).sin(), (t * 1.31).sin(), (t * 0.85).cos()) * REACH;
    let remaining = state.nodes[lamp.target].point - pose.translation;
    let goal = remaining + offset * (remaining.length() / (4. * REACH)).clamp(0., 1.);
    let horizontal = goal.with_y(0.);
    let speed = 5. * MPH;
    let prior = lamp.velocity;
    let horizontal_speed = prior
        .with_y(0.)
        .move_towards(horizontal.normalize_or_zero() * speed, speed * dt);
    let climb = (goal.y * speed / horizontal.length().max(INCH)).clamp(-45. * MPH, 45. * MPH);
    lamp.velocity =
        horizontal_speed.with_y(prior.y + (climb - prior.y).clamp(-25. * MPH * dt, 25. * MPH * dt));
    pose.translation += (prior + lamp.velocity) * (dt * 0.5);
    let facing = Quat::from_rotation_y((-lamp.velocity.z).atan2(lamp.velocity.x));
    pose.rotation = pose
        .rotation
        .rotate_towards(facing, 600f32.to_radians() * dt);
}

pub(super) fn fill(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Lantern>,
    mut quest: ResMut<Quest>,
    mut inventory: ResMut<Assembly>,
    mut voices: ResMut<Dialogue>,
    mut brushes: ResMut<Brushes>,
    mut deaths: MessageReader<EnemyDeath>,
    mut uses: MessageReader<Activated>,
    players: Query<(&Player, &Transform)>,
    actors: Query<(&Transform, Has<ghosts::Ghost>), With<Zombie>>,
    mut roofs: Query<(Entity, &Transform, &mut UseSite), With<Roof>>,
) {
    if quest.stage != Stage::Fuel {
        return;
    }
    let Ok((player, body)) = players.single() else {
        return;
    };
    let Ok((roof, pose, mut prompt)) = roofs.single_mut() else {
        return;
    };
    let carrying = inventory.carrying(Recipe::Lantern);
    for death in deaths.read() {
        if state.fuel >= 10 || !carrying {
            continue;
        }
        let hit = &death.0.impact;
        let Ok((z, ghost)) = actors.get(hit.target) else {
            continue;
        };
        if feet(player, body).distance_squared(z.translation - Vec3::Y * 36. * INCH)
            >= (256. * INCH).powi(2)
        {
            continue;
        }
        if quest.maxis() {
            let nonplayer = matches!(hit.source, ImpactSource::Environment(_))
                || hit.source.id().contains("equip_")
                || !players.contains(hit.attacker);
            if ghost || !nonplayer {
                continue;
            }
        } else if !ghost {
            continue;
        }
        state.fuel += 1;
        sound(
            &mut commands,
            &format!("zmb_lantern_fill_{}", state.fuel),
            body.translation,
        );
        native_fx::emit(&mut commands, if quest.maxis() { ORANGE } else { BLUE }, *z);
        if state.fuel == 10 {
            sound(&mut commands, "zmb_lantern_fill_done", body.translation);
            voices.stage(quest.side.unwrap(), &["ll_0"]);
            brushes.shift(&mut commands, "sq_lantern_symbol", Vec3::Y * 2. * INCH);
        }
    }
    if state.fuel == 10 && carrying {
        if !prompt.enabled {
            prompt.prompt("place the charged lantern", motion::wait(3.));
        }
        if uses.read().any(|a| a.0 == roof) && inventory.attach(Recipe::Lantern) {
            let site = game.site("sq_lantern_symbol").pose;
            let e = prop(
                &mut commands,
                &game,
                &server,
                LAMP,
                site.with_translation(site.translation + Vec3::Y * 2. * INCH),
            );
            native_fx::attach(&mut commands, GLOW, e, Transform::IDENTITY);
            sound(&mut commands, "zmb_buildable_complete", pose.translation);
            prompt.enabled = false;
            quest.enter(Stage::Signs);
        }
    } else if prompt.enabled {
        prompt.enabled = false;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let state = world.resource::<Lantern>();
    result["lantern"] =
        serde_json::json!({"fuel":state.fuel,"crashes":state.crashes,"spawns":state.spawns});
    if let Some((lamp, pose)) = world.query::<(&Lamp, &Transform)>().iter(world).next() {
        result["lantern"]["flight"] = serde_json::json!({"position":pose.translation,"velocity":lamp.velocity,"remaining":lamp.crash,"landed":lamp.resting});
    }
}
