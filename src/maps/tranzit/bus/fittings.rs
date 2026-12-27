use super::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Shape {
    pub(super) doors_open: bool,
    pub plow: bool,
    pub ladder: bool,
    pub hatch: bool,
    pub torn: bool,
}
impl Shape {
    pub(super) fn collider(self, game: &GameDefinition) -> Collider {
        game.mover_shapes
            .collider(BUS, |bone| match bone {
                "tag_hatch_attach_ladder" => self.hatch,
                "tag_hatch_pristine" => !self.hatch && !self.torn,
                "tag_hatch_damaged" => !self.hatch && self.torn,
                "tag_plow_attach" => self.plow,
                name if name.starts_with("doors_") => !self.doors_open,
                _ => true,
            })
            .expect("TranZit vehicle collision")
    }
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Control {
    Door,
    Upgrade(Recipe),
    Diner,
}

#[derive(Component)]
pub(super) struct Fitting {
    offset: Option<Vec3>,
    control: Control,
}

pub(super) fn spawn(
    commands: &mut Commands,
    game: &GameDefinition,
    bus: &Transform,
    doors: &[ColliderAabb; 2],
) -> [Entity; 2] {
    let mut emitters = Vec::with_capacity(doors.len());
    for site in &game.sites {
        let control = match site.get("targetname") {
            "bus_door_trigger" => Control::Door,
            "bus_ladder_trigger" => Control::Upgrade(Recipe::Ladder),
            "bus_hatch_bottom_trigger" => Control::Upgrade(Recipe::Hatch),
            "trigger_plow" => Control::Upgrade(Recipe::Plow),
            "diner_hatch_trigger" => Control::Diner,
            _ => continue,
        };
        let mut offset = (control != Control::Diner).then(|| local(bus, site.pose.translation));
        let mut prompt = UseSite::new("").disabled();
        if control == Control::Door {
            prompt.reach = 92. * INCH;
            // Use a point in the door plane so the closed mesh does not obscure it from inside.
            let point = offset.as_mut().expect("bus door offset");
            point.z = doors
                .iter()
                .find(|d| (d.min.x..=d.max.x).contains(&point.x))
                .expect("bus door trigger outside door")
                .center()
                .z;
        }
        let entity = commands
            .spawn((
                SessionEntity,
                site.pose,
                Fitting { offset, control },
                prompt,
            ))
            .id();
        if control == Control::Door {
            emitters.push(entity);
        }
    }
    emitters.try_into().expect("front and rear door triggers")
}

pub(super) fn refresh(
    buses: Query<(&Bus, &Transform)>,
    mut points: Query<(&Fitting, &mut Transform, &mut UseSite), Without<Bus>>,
    assembly: Res<Assembly>,
    players: Query<(&Transform, &Collider, Has<BusAscent>), (With<Player>, Without<Fitting>)>,
) {
    let (Ok((bus, pose)), Ok((body, collider, climbing))) = (buses.single(), players.single())
    else {
        return;
    };
    for (fitting, mut marker, mut site) in &mut points {
        if let Some(offset) = fitting.offset {
            marker.translation = pose.transform_point(offset);
        }
        site.enabled = false;
        if climbing {
            continue;
        }
        match fitting.control {
            Control::Door => {
                if bus.door_cd <= 0.
                    && !bus.driver.locked()
                    && (!bus.opened || !bus.doorway_occupied(pose, body, collider))
                {
                    site.prompt(
                        if bus.opened {
                            "close bus doors"
                        } else {
                            "open bus doors"
                        },
                        0.,
                    );
                }
            }
            Control::Upgrade(recipe) if assembly.carrying(recipe) => {
                site.prompt(
                    match recipe {
                        Recipe::Ladder => "attach ladder to bus",
                        Recipe::Hatch => "install bus roof hatch",
                        _ => "attach plow to bus",
                    },
                    3.,
                );
            }
            Control::Upgrade(Recipe::Ladder) if bus.shape.ladder => {
                site.prompt("climb bus ladder", 0.)
            }
            Control::Upgrade(Recipe::Hatch)
                if bus.shape.hatch && local(pose, body.translation).y < 144. * INCH =>
            {
                site.prompt("climb through bus hatch", 0.)
            }
            Control::Diner if assembly.carrying(Recipe::Hatch) => {
                site.prompt("install diner roof hatch", 3.)
            }
            Control::Diner
                if bus.diner_hatch && body.translation.y < marker.translation.y + 45. * INCH =>
            {
                site.prompt("climb through diner hatch", 0.)
            }
            _ => {}
        }
    }
}

pub(super) fn use_controls(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut messages: MessageReader<Activated>,
    mut buses: Query<(&mut Bus, &Transform)>,
    fixtures: Query<(&Fitting, &UseSite, &Transform)>,
    mut assembly: ResMut<Assembly>,
    mut session: ResMut<Session>,
    players: Query<(Entity, &Transform, &Player)>,
    brushes: Query<(&MapBrush, &Children)>,
    solids: Query<(), With<avian3d::prelude::RigidBody>>,
    mut access: ResMut<ZoneAccess>,
) {
    let (Ok((mut bus, pose)), Ok((owner, body, player))) = (buses.single_mut(), players.single())
    else {
        return;
    };
    for activated in messages.read() {
        let Ok((fitting, prompt, marker)) = fixtures.get(activated.0) else {
            continue;
        };
        if !prompt.enabled {
            continue;
        }
        match fitting.control {
            Control::Door => {
                if bus.driver.locked() || bus.door_cd > 0. {
                    continue;
                }
                bus.toggle_doors(&mut commands);
                if bus.driver.cooldown <= 0. {
                    let cue = if bus.opened {
                        "doors_open"
                    } else {
                        "doors_close"
                    };
                    bus.driver.line(&mut commands, cue, session.random() % 5);
                }
            }
            Control::Upgrade(recipe) if assembly.attach(recipe) => {
                let flag = match recipe {
                    Recipe::Ladder => {
                        let offset = Transform::from_translation(inches(-48.56, 72.794, 53.481))
                            .with_rotation(Quat::from_rotation_y(2. * 0.7394579f32.asin()));
                        let model = prop(
                            &mut commands,
                            &game,
                            &server,
                            "com_stepladder_large_closed",
                            offset,
                        );
                        commands.entity(model).insert(ChildOf(bus.id));
                        "ladder_attached"
                    }
                    Recipe::Hatch => "hatch_attached",
                    _ => "catcher_attached",
                };
                access.set_flag(&game.content, &game.access, flag);
                bus.sfx(&mut commands, "zmb_powerup_grabbed");
            }
            Control::Diner if assembly.attach(Recipe::Hatch) => {
                bus.diner_hatch = true;
                game.site("diner_hatch")
                    .spawn(&mut commands, &game, &server);
                let id = format!("brush.native.{}", game.site("diner_hatch_collision").id);
                for (brush, children) in &brushes {
                    if brush.id == id {
                        for entity in children.iter().filter(|&e| solids.contains(e)) {
                            commands.entity(entity).insert(ColliderDisabled);
                        }
                    }
                }
                sound(&mut commands, "zmb_powerup_grabbed", marker.translation);
            }
            _ => {
                let (start, rim, end) = match fitting.control {
                    Control::Upgrade(Recipe::Ladder) if bus.shape.ladder => (
                        local(pose, body.translation),
                        inches(-49., 86., 152.),
                        inches(-49., 35., 152.),
                    ),
                    Control::Upgrade(Recipe::Hatch) if bus.shape.hatch => (
                        local(pose, body.translation),
                        inches(226., 0., 155.),
                        inches(185., 0., 155.),
                    ),
                    Control::Diner if bus.diner_hatch => {
                        let rim = game.site("diner_hatch").pose.translation;
                        (body.translation, rim, rim + inches(45., 0., 6.))
                    }
                    _ => continue,
                };
                let half = Vec3::Y * player.height * 0.5;
                commands.entity(owner).insert(BusAscent {
                    bus: fitting.offset.is_some(),
                    elapsed: 0.,
                    start,
                    rim: rim + half,
                    end: end + half,
                });
            }
        }
    }
}

pub(super) fn carry(
    mut commands: Commands,
    buses: Query<&Transform, With<Bus>>,
    time: Res<Time<Fixed>>,
    mut players: Query<
        (
            Entity,
            &mut Player,
            &mut Transform,
            &mut BusAscent,
            &mut PlatformSupport,
        ),
        Without<Bus>,
    >,
) {
    let (Ok(bus), Ok((id, mut player, mut pose, mut climb, mut support))) =
        (buses.single(), players.single_mut())
    else {
        return;
    };
    climb.elapsed += time.delta_secs();
    let t = (climb.elapsed / 1.25).min(1.);
    let height = t / 0.75;
    let travel = (t - 0.75) / 0.25;
    let point = if t < 0.75 {
        climb
            .start
            .lerp(climb.rim, height * height * (3. - 2. * height))
    } else {
        climb
            .rim
            .lerp(climb.end, travel * travel * (3. - 2. * travel))
    };
    support.entity = None;
    pose.translation = if climb.bus {
        bus.transform_point(point)
    } else {
        point
    };
    player.velocity = Vec3::ZERO;
    player.grounded = false;
    if t >= 1. {
        commands.entity(id).remove::<BusAscent>();
    }
}

impl Bus {
    fn doorway_occupied(&self, pose: &Transform, body: &Transform, collider: &Collider) -> bool {
        let bounds = collider.aabb(local(pose, body.translation), pose.rotation.inverse(), 0.);
        self.doorways.iter().any(|d| d.intersects(&bounds))
    }
}

pub(super) fn collision(
    players: Query<(&Transform, &Collider), (With<Player>, Without<Bus>)>,
    mut buses: Query<(&mut Bus, &mut Collider, &mut Transform)>,
    assembly: Res<Assembly>,
    game: Res<GameDefinition>,
) {
    let Ok((mut bus, mut collider, mut pose)) = buses.single_mut() else {
        return;
    };
    // The slower rear leaf clears a standing player on frame 17. On
    // closing, let anyone already in the opening finish crossing.
    let elapsed = DOOR_SECONDS - bus.door_cd;
    let doors_open = if bus.opened {
        elapsed >= 17. / 30.
    } else {
        elapsed < 4. / 30.
            || bus.shape.doors_open
                && players
                    .iter()
                    .any(|(body, collider)| bus.doorway_occupied(&pose, body, collider))
    };
    let next = Shape {
        doors_open,
        plow: assembly.built(Recipe::Plow),
        ladder: assembly.built(Recipe::Ladder),
        hatch: !bus.diner_hatch && assembly.built(Recipe::Hatch),
        torn: bus.torn,
    };
    if next != bus.shape {
        *collider = next.collider(&game);
        bus.shape = next;
        pose.set_changed();
    }
}

pub(super) fn collisions(
    mut buses: Query<(&mut Bus, &Transform)>,
    mut queue: ResMut<DamageQueue>,
    time: Res<Time<Fixed>>,
    mut players: Query<(Entity, &mut Player, &Transform, &Collider)>,
    on: Res<OnBus>,
    zombies: Query<(
        Entity,
        &Transform,
        &crate::life::Vitality,
        &Zombie,
        &Collider,
    )>,
) {
    let Ok((mut bus, pose)) = buses.single_mut() else {
        return;
    };
    if bus.route.mph <= 0. {
        return;
    }
    let overhead =
        |v: Vec3| v.y > 126. && v.y < 210. && (-100.0..380.).contains(&v.x) && v.z.abs() < 76.;
    bus.overhead_cd = (bus.overhead_cd - time.delta_secs()).max(0.);
    for (player, mut state, body, collider) in &mut players {
        let feet = body.translation - Vec3::Y * state.height * 0.5;
        let point = local(pose, feet) / INCH;
        if !on.0 && bus.hits_front(pose, body, collider) {
            let side = if point.z > 0. { 1. } else { -1. };
            state.velocity = pose.rotation
                * (Vec3::new(0.25, 0.8660254, side * 0.4330127) * (512. * INCH)
                    + Vec3::X * (bus.route.mph * 17.6 * INCH));
        } else if overhead(point)
            && !state.crouched
            && !state.prone
            && bus.overhead_cd <= 0.
            && bus.overhead.iter().any(|v| v.touches(body, collider))
        {
            impact(
                &mut queue,
                bus.id,
                player,
                body.translation,
                ImpactSource::Vehicle("vehicle.bus".into()),
                DamageCategory::Crush,
                1,
            );
            bus.overhead_cd = 0.1;
        }
    }
    for (enemy, body, life, actor, collider) in &zombies {
        if actor.crawler() || life.state() != crate::life::LifeState::ActorAlive {
            continue;
        }
        if body.translation.distance_squared(pose.translation) > (550. * INCH).powi(2) {
            continue;
        }
        let point = local(pose, body.translation) / INCH;
        if overhead(point) && bus.overhead.iter().any(|v| v.touches(body, collider)) {
            impact(
                &mut queue,
                bus.id,
                enemy,
                body.translation,
                ImpactSource::Vehicle("vehicle.bus".into()),
                DamageCategory::Crush,
                life.current().unwrap_or_default().saturating_add(100),
            );
        }
    }
}

pub(super) fn confirm(
    mut commands: Commands,
    mut buses: Query<(&mut Bus, &Transform)>,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    mut session: ResMut<Session>,
) {
    let Ok((mut bus, pose)) = buses.single_mut() else {
        return;
    };
    for death in deaths.read() {
        let hit = &death.0.impact;
        if hit.attacker != bus.id || hit.source.id() != "vehicle.bus" {
            continue;
        }
        // Neither overhead obstructions nor the plow spend the round budget.
        session.pending += 1;
        if let Some(point) = hit.point
            && local(pose, point).y < 126. * INCH
        {
            bus.plowed += 1;
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_lava_torso_explo",
                Transform::from_translation(point),
            );
        }
    }
}

#[derive(Component)]
pub(super) struct Rig(Vec<(Entity, Joint)>);
#[derive(Clone, Copy)]
enum Joint {
    Plow,
    Ladder,
    Closed,
    Torn,
    Light,
    Wheel,
}

pub(super) fn bones(
    mut commands: Commands,
    buses: Query<(&Bus, Option<&Rig>, &crate::animation::SceneClips)>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut transforms: Query<&mut Transform>,
) {
    let Ok((bus, rig, clips)) = buses.single() else {
        return;
    };
    let owned;
    let joints = if let Some(rig) = rig {
        &rig.0
    } else {
        if !clips.ready {
            return;
        }
        owned = children
            .iter_descendants(bus.id)
            .filter_map(|entity| {
                let joint = match names.get(entity).ok()?.as_str() {
                    "tag_plow_attach" => Joint::Plow,
                    "tag_hatch_attach_ladder" => Joint::Ladder,
                    "tag_hatch_pristine" => Joint::Closed,
                    "tag_hatch_damaged" => Joint::Torn,
                    "tag_light_front_on" => Joint::Light,
                    "left_wheel_01_jnt" | "left_wheel_02_jnt" | "right_wheel_01_jnt"
                    | "right_wheel_02_jnt" => Joint::Wheel,
                    _ => return None,
                };
                Some((entity, joint))
            })
            .collect::<Vec<_>>();
        &owned
    };
    for &(entity, ref joint) in joints {
        let Ok(mut transform) = transforms.get_mut(entity) else {
            continue;
        };
        let shown = match joint {
            Joint::Plow => bus.shape.plow,
            Joint::Ladder => bus.shape.hatch,
            Joint::Closed => !bus.shape.hatch && !bus.shape.torn,
            Joint::Torn => !bus.shape.hatch && bus.shape.torn,
            Joint::Light => bus.emp < 2. && bus.emp_pending <= 0.,
            Joint::Wheel => {
                transform.rotation = Quat::from_rotation_y(bus.route.travelled / (26.7017 * INCH));
                continue;
            }
        };
        let size = Vec3::splat(if shown { 1. } else { 0.0001 });
        if transform.scale != size {
            transform.scale = size
        }
    }
    if rig.is_none() && !joints.is_empty() {
        commands.entity(bus.id).insert(Rig(joints
            .iter()
            .map(|(entity, joint)| (*entity, *joint))
            .collect()));
    }
}
