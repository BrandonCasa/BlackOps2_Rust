use super::*;
use crate::actions::Rumble;
use avian3d::prelude::RigidBody;
use std::collections::BTreeMap;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (
            emp_trip.before(GameStep::Interactions),
            (breach, power_doors, move_leaves, collapse)
                .chain()
                .in_set(UseMap),
        )
            .run_if(in_state(GameState::Playing)),
    );
}

#[derive(Component)]
pub(super) struct Door {
    #[cfg(feature = "dev-tools")]
    label: String,
    flag: String,
    input: Input,
    opened: bool,
    age: f32,
    hold: Vec<Volume>,
    ever_opened: bool,
}

impl Door {
    pub(super) fn opened_once(&self) -> bool {
        matches!(self.input, Input::Explosive) || self.ever_opened
    }
}
enum Input {
    Turbine,
    Mains,
    Explosive,
}

#[derive(Component)]
struct Leaf {
    door: Entity,
    visual: Entity,
    blocker: Option<Entity>,
    rest: Transform,
    end: Transform,
    audio: String,
    seconds: f32,
    clip: bool,
    opened: bool,
    elapsed: f32,
}

#[derive(Component)]
struct Bridge {
    trigger: Volume,
    elapsed: Option<f32>,
    sections: Vec<(Entity, Quat, Quat)>,
}
#[derive(Component)]
struct Trip(Volume);

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut brushes: Query<(Entity, &MapBrush, &mut Transform, Option<&Children>)>,
    solids: Query<(), With<RigidBody>>,
) {
    let mut owners = BTreeMap::new();
    for (entity, brush, mut pose, children) in &mut brushes {
        let Some(index) = brush
            .id
            .strip_prefix("brush.native.")
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(site) = game.sites.iter().find(|s| s.id == index) else {
            continue;
        };
        owners.insert(index, entity);
        if site.named("bridge_section") {
            *pose = site.pose;
        }
        if site.named("diner_hatch_collision")
            || game
                .sites
                .iter()
                .any(|s| s.named("town_bunker_door") && s.get("target") == site.get("targetname"))
        {
            for child in children
                .into_iter()
                .flat_map(|c| c.iter())
                .filter(|&e| solids.contains(e))
            {
                if site.named("diner_hatch_collision") {
                    commands.entity(child).remove::<ColliderDisabled>();
                } else {
                    commands.entity(child).insert(ColliderDisabled);
                }
            }
        }
    }
    let sections = game
        .sites
        .iter()
        .filter(|s| s.named("bridge_section"))
        .map(|s| {
            (
                owners[&s.id],
                s.pose.rotation,
                native_angles(s.get("script_angles")),
            )
        })
        .collect();
    commands.spawn((
        SessionEntity,
        Bridge {
            trigger: Volume::new(game.site("bridge_trig")),
            elapsed: None,
            sections,
        },
    ));
    commands.spawn((SessionEntity, Trip(Volume::new(game.site("zone_prr")))));
    for source in &game.sites {
        let input = match source.get("script_noteworthy") {
            "local_electric_door" => Input::Turbine,
            "electric_door" => Input::Mains,
            _ if source.named("town_bunker_door") => Input::Explosive,
            _ => continue,
        };
        let target = source.get("target");
        let vault = matches!(input, Input::Explosive);
        let mut hold = Vec::new();
        if !vault {
            hold.push(Volume::new(source));
            if !source.get("door_hold_trigger").is_empty() {
                hold.extend(volumes(&game, source.get("door_hold_trigger")));
            }
        }
        let mut site = UseSite::new("").disabled();
        if !vault {
            site.hint(if matches!(input, Input::Turbine) {
                "You need a source of local power"
            } else {
                "You must turn on the power first"
            });
        }
        let door = commands
            .spawn((
                SessionEntity,
                source.pose,
                site,
                Door {
                    #[cfg(feature = "dev-tools")]
                    label: target.into(),
                    flag: if target == "pf1766_auto2355" {
                        // Diner garage reuses the Depot's script string in the entity lump.
                        // Its reversible leaves do not control access to the station.
                        String::new()
                    } else {
                        source.get("script_flag").into()
                    },
                    input,
                    opened: false,
                    age: 3.,
                    hold,
                    ever_opened: false,
                },
            ))
            .id();
        if vault {
            let clip = game.site(target);
            let shape = clip.collider.clone().expect("bank vault clip");
            commands.entity(door).insert((
                shape,
                RigidBody::Static,
                blast_target(),
                ShootableEnvironment,
                EnvironmentOwner::Access,
            ));
        }
        let parts: Vec<_> = if vault {
            vec![source]
        } else {
            game.sites.iter().filter(|s| s.named(target)).collect()
        };
        for part in parts {
            let (visual, blocker) = match part.class() {
                "script_model" => (part.spawn(&mut commands, &game, &server), None),
                "script_brushmodel" => {
                    let Some(&visual) = owners.get(&part.id) else {
                        continue;
                    };
                    commands.entity(visual).insert(part.pose);
                    let blocker = part.collider.clone().map(|shape| {
                        commands
                            .spawn((SessionEntity, part.pose, shape, RigidBody::Static))
                            .id()
                    });
                    (visual, blocker)
                }
                _ => continue,
            };
            let mut end = part.pose;
            if !part.get("script_angles").is_empty() {
                end.rotation = native_angles(part.get("script_angles"));
            }
            if !part.get("script_vector").is_empty() {
                let mut numbers = part
                    .get("script_vector")
                    .split_whitespace()
                    .map(|s| s.parse().unwrap());
                end.translation += inches(
                    numbers.next().unwrap(),
                    numbers.next().unwrap(),
                    numbers.next().unwrap(),
                );
            }
            let seconds = if vault {
                0.2
            } else {
                part.get("script_transition_time").parse().unwrap_or(1.)
            };
            commands.spawn((
                SessionEntity,
                Leaf {
                    door,
                    visual,
                    blocker,
                    rest: part.pose,
                    end,
                    seconds,
                    audio: part.get("script_sound").into(),
                    clip: part.get("script_string") == "clip",
                    opened: false,
                    elapsed: seconds,
                },
            ));
        }
    }
}

fn emp_trip(
    mut pulses: MessageReader<EmpPulse>,
    trips: Query<&Trip>,
    power: Res<Power>,
    switches: Query<Entity, With<power::Switch>>,
    mut activations: MessageWriter<Activated>,
) {
    if !power.on {
        pulses.clear();
        return;
    }
    if let Ok(Trip(zone)) = trips.single()
        && pulses.read().any(|pulse| zone.contains(pulse.center))
        && let Ok(id) = switches.single()
    {
        activations.write(Activated(id));
    }
}

fn breach(
    mut commands: Commands,
    mut events: MessageReader<EnvironmentalHit>,
    mut doors: Query<(&mut Door, &Transform)>,
    mut access: ResMut<ZoneAccess>,
    game: Res<GameDefinition>,
    players: Query<(), With<Player>>,
) {
    for event in events.read() {
        let Ok((mut door, pose)) = doors.get_mut(event.target) else {
            continue;
        };
        if !matches!(door.input, Input::Explosive)
            || door.opened
            || event.amount <= 1
            || !players.contains(event.attacker)
            || !matches!(event.native_mod, Some(3..=6 | 15))
                && event.category != DamageCategory::Explosive
            || matches!(
                event.weapon.0.as_str(),
                "weapon.emp_grenade_zm" | "weapon.ray_gun_zm" | "weapon.ray_gun_upgraded_zm"
            )
        {
            continue;
        }
        native_fx::emit(&mut commands, "explosions/fx_default_explosion", *pose);
        sound(&mut commands, "exp_vault_explode", pose.translation);
        commands.entity(event.target).insert(ColliderDisabled);
        access.set_flag(&game.content, &game.access, &door.flag);
        door.opened = true;
        door.ever_opened = true;
        door.age = 0.;
    }
}

fn power_doors(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut doors: Query<(&mut Door, &Transform, &mut UseSite)>,
    power: Res<Power>,
    sources: Query<(&Transform, &Collider), Or<(With<Player>, With<Zombie>)>>,
    mut access: ResMut<ZoneAccess>,
) {
    let dt = time.delta_secs();
    let mut close = Vec::new();
    for (mut door, pose, mut prompt) in &mut doors {
        let previous = door.age;
        door.age += dt;
        let demand = match door.input {
            Input::Turbine => power.supplied(pose.translation),
            Input::Mains => power.on || power.supplied(pose.translation),
            Input::Explosive => {
                if door.opened && previous < 1. && door.age >= 1. {
                    sound(&mut commands, "zmb_cha_ching_loud", pose.translation);
                }
                continue;
            }
        };
        if demand == door.opened || door.age < 3. {
            continue;
        }
        if !demand
            && sources
                .iter()
                .any(|(pose, body)| door.hold.iter().any(|v| v.touches(pose, body)))
        {
            door.age = 2.;
            continue;
        }
        door.opened = demand;
        door.ever_opened |= demand;
        door.age = 0.;
        prompt.enabled = !demand;
        if door.flag.is_empty() {
            continue;
        }
        if demand {
            access.set_flag(&game.content, &game.access, &door.flag);
        } else {
            close.push(door.flag.clone());
        }
    }
    for flag in close {
        if doors
            .iter()
            .any(|(door, _, _)| door.opened && door.flag == flag)
        {
            continue;
        }
        access.flags.remove(&flag);
        if let Some(link) = game.access.flag_links.iter().find(|l| l.flag == flag) {
            for id in &link.connections {
                access.open.remove(id);
            }
            access.refresh(&game.content);
        }
    }
}

fn move_leaves(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    doors: Query<&Door>,
    mut leaves: Query<&mut Leaf>,
    mut transforms: Query<&mut Transform>,
) {
    for mut leaf in &mut leaves {
        let Ok(door) = doors.get(leaf.door) else {
            continue;
        };
        if door.opened != leaf.opened {
            leaf.opened = door.opened;
            leaf.elapsed = 0.;
            if let Some(blocker) = leaf.blocker {
                if door.opened {
                    commands.entity(blocker).insert(ColliderDisabled);
                } else {
                    commands.entity(blocker).remove::<ColliderDisabled>();
                }
            }
            if !leaf.audio.is_empty() {
                let cue = if leaf.opened {
                    leaf.audio.clone()
                } else {
                    format!("{}_close", leaf.audio)
                };
                sound(&mut commands, &cue, leaf.rest.translation);
            }
        }
        if leaf.clip || leaf.elapsed >= leaf.seconds {
            continue;
        }
        let Ok(mut pose) = transforms.get_mut(leaf.visual) else {
            continue;
        };
        leaf.elapsed += time.delta_secs();
        let ramp = if leaf.seconds >= 0.5 && leaf.rest.translation != leaf.end.translation {
            leaf.seconds * 0.25
        } else {
            0.
        };
        let t = motion::Motion::new(leaf.seconds, ramp, ramp).sample(leaf.elapsed);
        let alpha = if leaf.opened { t } else { 1. - t };
        pose.translation = leaf.rest.translation.lerp(leaf.end.translation, alpha);
        pose.rotation = leaf.rest.rotation.slerp(leaf.end.rotation, alpha);
    }
}

fn collapse(
    mut commands: Commands,
    mut bridges: Query<&mut Bridge>,
    mut poses: Query<&mut Transform, With<MapBrush>>,
    players: Query<(&Transform, &Collider), (With<Player>, Without<MapBrush>)>,
    mut effects: ResMut<Exploders>,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    mut buses: Query<&mut bus::Bus>,
) {
    let Ok(mut bridge) = bridges.single_mut() else {
        return;
    };
    let point = bridge.trigger.pose.translation;
    if bridge.elapsed.is_none() {
        if !players
            .iter()
            .any(|(p, body)| bridge.trigger.touches(p, body))
        {
            return;
        }
        bridge.elapsed = Some(0.);
        effects.trigger(150);
        sound(&mut commands, "evt_bridge_collapse_start", point);
        for &(entity, _, _) in &bridge.sections {
            if let Ok(pose) = poses.get(entity) {
                Rumble::explosion(
                    &mut commands,
                    pose.translation,
                    [
                        0.5 + 0.5 * (session.random() as f32 / u32::MAX as f32),
                        1.5,
                        1000. * INCH,
                    ],
                );
            }
        }
    }
    let previous = bridge.elapsed.unwrap();
    if previous >= 1.5 {
        return;
    }
    let age = previous + time.delta_secs();
    bridge.elapsed = Some(age);
    if previous < 1.
        && age >= 1.
        && let Ok(mut bus) = buses.single_mut()
    {
        bus.bridge(&mut commands, session.random() % 5);
    }
    if age >= 1.5 {
        sound(&mut commands, "evt_bridge_collapse_end", point);
    }
    for &(entity, rest, end) in &bridge.sections {
        if let Ok(mut pose) = poses.get_mut(entity) {
            pose.rotation = rest.slerp(end, motion::Motion::linear(1.5).sample(age));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let doors:Vec<_>=world.query::<(Entity,&Door,&Transform)>().iter(world).map(|(id,d,t)|json!({
        "entity":id.to_bits(),"target":d.label,"flag":d.flag,"open":d.opened,
        "opened_once":d.ever_opened,"point":t.translation.to_array(),
        "kind":match d.input{Input::Turbine=>"turbine",Input::Explosive=>"explosive",Input::Mains=>"mains"}
    })).collect();
    result["doors"] = json!(doors);
    if let Ok(b) = world.query::<&Bridge>().single(world) {
        result["bridge"] = json!({"trigger":b.trigger.pose.translation.to_array(),"collapsed":b.elapsed.is_some_and(|t|t>=1.5)});
    }
}
