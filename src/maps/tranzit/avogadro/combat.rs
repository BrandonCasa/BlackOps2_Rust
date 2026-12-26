use super::*;

const PHASES: [&str; 12] = [
    "teleport_forward_long",
    "teleport_forward_med",
    "teleport_forward_short",
    "teleport_left_long",
    "teleport_left_med",
    "teleport_left_short",
    "teleport_right_long",
    "teleport_right_med",
    "teleport_right_short",
    "teleport_back_long",
    "teleport_back_med",
    "teleport_back_short",
];

const WINDOWS: [(&str, [f32; 3], f32); 4] = [
    ("bus_attack_back", [-102.805, 31.633, 48.350], 0.),
    ("bus_attack_front", [385.455, -27.989, 48.350], 180.),
    ("bus_attack_left", [170.234, 87., 48.350], -90.),
    ("bus_attack_right", [114.357, -87., 48.350], 90.),
];
fn window(bus: &Transform, index: usize) -> Transform {
    let (_, [x, y, z], yaw) = WINDOWS[index];
    bus.mul_transform(
        Transform::from_translation(inches(x, y, z))
            .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
    )
}
pub(super) fn fade(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut players: Query<(Entity, &mut Electrified)>,
) {
    for (id, mut status) in &mut players {
        status.0 -= time.delta_secs();
        if status.0 <= 0. {
            commands.entity(id).remove::<Electrified>();
        }
    }
}
fn shock(commands: &mut Commands, actor: &mut Avogadro, player: Entity, point: Vec3, seconds: f32) {
    actor.shocks += 1;
    commands.entity(player).insert(Electrified(seconds));
    sound(commands, "zmb_avogadro_electrified", point);
    Rumble::explosion(commands, point, [0.55, seconds, 100. * INCH]);
}
fn electrocute(queue: &mut DamageQueue, player: Entity, point: Vec3, amount: u32) {
    impact(
        queue,
        player,
        player,
        point,
        ImpactSource::Environment("avogadro".into()),
        DamageCategory::Lightning,
        amount,
    );
}

impl Avogadro {
    fn start_phase(
        &mut self,
        commands: &mut Commands,
        id: Entity,
        pose: Transform,
        clip: &'static str,
        next: State,
    ) {
        self.origin = pose;
        self.teleport = None;
        self.next = next;
        self.change(State::Phasing, clip);
        self.phase_trail = Some(native_fx::attach(
            commands,
            "maps/zombie/fx_zmb_avog_phase_trail",
            id,
            Transform::IDENTITY,
        ));
        native_fx::emit(commands, "maps/zombie/fx_zmb_avog_phasing", pose);
        sound(commands, "zmb_avogadro_warp_out", pose.translation);
    }
    pub(super) fn end_phase(&mut self, commands: &mut Commands, pose: Transform) {
        if let Some(trail) = self.phase_trail.take() {
            native_fx::stop(commands, trail);
        }
        native_fx::emit(commands, "maps/zombie/fx_zmb_avog_phasing", pose);
        sound(commands, "zmb_avogadro_warp_in", pose.translation);
        self.phase_in = 2.;
        self.path_in = 0.;
        self.stuck = 0.;
    }
    fn board(&mut self, commands: &mut Commands, id: Entity, pose: Transform) {
        self.start_phase(
            commands,
            id,
            pose,
            "teleport_forward_long",
            State::AttackingBus,
        );
        self.shock_in = 2.;
    }
    fn warp(&mut self, commands: &mut Commands, id: Entity, pose: Transform, target: Transform) {
        self.on_bus = false;
        self.shield = true;
        self.start_phase(commands, id, pose, "teleport_forward_long", State::Chasing);
        self.teleport = Some(target);
    }
    fn detach(
        &mut self,
        commands: &mut Commands,
        spatial: &SpatialQuery,
        id: Entity,
        pose: Transform,
        bus: &Transform,
    ) {
        let mut target = pose;
        target.translation = fog::ground(spatial, bus.transform_point(inches(-144., 0., 24.)), id);
        self.warp(commands, id, pose, target);
    }
}

pub(super) fn think(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut actors: Query<(Entity, &mut Avogadro, &mut Transform)>,
    players: Query<(Entity, &Player, &Transform, &Vitality), Without<Avogadro>>,
    mut buses: Query<(&mut bus::Bus, &Transform), Without<Avogadro>>,
    aboard: Res<OnBus>,
    tags: Query<&GlobalTransform>,
    mut session: ResMut<Session>,
    access: Res<ZoneAccess>,
    mut queue: ResMut<DamageQueue>,
    spatial: SpatialQuery,
) {
    let (Ok((id, mut a, mut pose)), Ok((owner, player, body, life)), Ok((mut bus, bus_pose))) =
        (actors.single_mut(), players.single(), buses.single_mut())
    else {
        return;
    };
    let dt = time.delta_secs();
    let feet = body.translation - Vec3::Y * player.height * 0.5;
    let delta = feet - pose.translation;
    let distance = delta.length();
    let forward = delta.with_y(0.).normalize_or_zero();
    let facing = Quat::from_rotation_y((-forward.z).atan2(forward.x));
    let riding = aboard.0 && life.state() == LifeState::Standing;
    let eye = player.eye(body);
    let actor_eye = a
        .eye
        .and_then(|joint| tags.get(joint).ok())
        .map_or(pose.translation + Vec3::Y * (64. * INCH), |joint| {
            joint.translation()
        });
    let clear = || fog::clear(&spatial, actor_eye, eye, owner);
    let center = pose.mul_transform(Transform::from_xyz(0., 36. * INCH, 0.));
    if matches!(
        a.state,
        State::Chasing | State::Ranged | State::Melee | State::Pain
    ) && !a.on_bus
        && (bus.in_pit(&center, &a.body)
            || bus.mph() > 5. && bus.hits_front(bus_pose, &center, &a.body))
    {
        let target = bus_pose.mul_transform(a.back_door);
        a.warp(&mut commands, id, *pose, target);
        return;
    }
    match a.state {
        State::Waiting
        | State::Chamber
        | State::WaitForPlayer
        | State::Trapped
        | State::Returning
        | State::Exiting
        | State::Cloud
        | State::Arrival => {}
        State::Chasing | State::ChasingBus => {
            if !riding
                && !REGIONS[a.region].occupied(&access)
                && (distance > 3000. * INCH || life.state() != LifeState::Standing)
            {
                a.exit(&mut commands, &pose, Leave::Empty);
                return;
            }
            let mut target = feet;
            if riding {
                a.state = State::ChasingBus;
                a.play("sprint_v1");
                target = (0..4)
                    .map(|k| window(bus_pose, k).translation)
                    .min_by(|p, q| {
                        p.distance_squared(pose.translation)
                            .total_cmp(&q.distance_squared(pose.translation))
                    })
                    .unwrap();
                if target.distance_squared(pose.translation) < (120. * INCH).powi(2) {
                    for i in 0..3 {
                        let pick = i + session.random() as usize % (4 - i);
                        a.windows.swap(i, pick);
                    }
                    a.window = 0;
                    a.disable_in = 20.;
                    a.board(&mut commands, id, *pose);
                    return;
                }
            } else {
                a.state = State::Chasing;
                a.play("run_v1");
            }
            let in_front = (pose.rotation * Vec3::X).dot(delta.normalize_or_zero()) > 0.99;
            if !riding && distance < 66. * INCH && clear() {
                pose.rotation = facing;
                a.change(State::Melee, "melee_attack_v1");
                return;
            }
            if riding && bus.mph() > 5. || a.phase_in <= 0. {
                let clip = if riding {
                    "teleport_forward_long"
                } else {
                    PHASES[session.random() as usize % PHASES.len()]
                };
                let m = a.track(&game, clip).root_motion.as_ref().unwrap();
                let step = Vec3::from_array(m.translation_at(m.seconds));
                let dest = pose.translation + facing * step;
                let source = pose.translation + Vec3::Y * 36. * INCH;
                if fog::clear(&spatial, source, dest + Vec3::Y * 36. * INCH, owner)
                    && spatial
                        .cast_ray(
                            dest + Vec3::Y * 36. * INCH,
                            Dir3::NEG_Y,
                            86. * INCH,
                            true,
                            &crate::environment::solids([owner]),
                        )
                        .is_some()
                {
                    pose.rotation = facing;
                    let next = if riding {
                        State::ChasingBus
                    } else {
                        State::Chasing
                    };
                    a.start_phase(&mut commands, id, *pose, clip, next);
                    return;
                }
                a.phase_in = 0.1;
            }
            if !riding && distance > 120. * INCH && distance < 600. * INCH && in_front && clear() {
                pose.rotation = facing;
                a.change(State::Ranged, "ranged_attack_v1");
                return;
            }
            a.destination = Some(target);
        }
        State::Phasing => {
            if let Some(target) = a.teleport {
                pose.translation = a
                    .origin
                    .translation
                    .lerp(target.translation, (a.age - 0.2).clamp(0., 1.));
                if a.age >= 1.3 {
                    *pose = target;
                    a.teleport = None;
                    a.end_phase(&mut commands, *pose);
                    a.change(State::Chasing, "run_v1");
                }
                return;
            }
            if a.next == State::AttackingBus {
                let target = window(bus_pose, a.windows[a.window]);
                pose.translation = a
                    .origin
                    .translation
                    .lerp(target.translation, ((a.age - 0.2) / 0.5).clamp(0., 1.));
                if a.age >= 0.9 {
                    *pose = target;
                    a.end_phase(&mut commands, *pose);
                    a.on_bus = true;
                    a.shield = false;
                    let (clip, _, _) = WINDOWS[a.windows[a.window]];
                    a.change(State::AttackingBus, clip);
                    a.vox(&mut commands, owner, "onbus", 45.);
                }
                return;
            }
            pose.translation = a.origin.transform_point(a.root(&game, a.frame));
            if a.frame >= a.current(&game).seconds {
                pose.translation = fog::ground(&spatial, pose.translation, id);
                a.end_phase(&mut commands, *pose);
                let next = a.next;
                a.change(next, "run_v1");
            }
        }
        State::Melee => {
            if a.at(&game, "fire", dt) && distance < 90. * INCH && clear() {
                shock(&mut commands, &mut a, owner, body.translation, 0.25);
                electrocute(&mut queue, owner, body.translation, 5);
                a.attacks += 1;
            }
            if a.frame >= a.current(&game).seconds {
                a.change(State::Chasing, "run_v1");
            }
        }
        State::Ranged => {
            if a.at(&game, "fire", dt) {
                a.shield = false;
                let source = a.hand.and_then(|joint| tags.get(joint).ok()).map_or_else(
                    || pose.transform_point(inches(32., -10., 55.)),
                    |joint| joint.translation(),
                );
                let entity = commands
                    .spawn((
                        SessionEntity,
                        Transform::from_translation(source),
                        Visibility::Inherited,
                        Flight,
                    ))
                    .id();
                a.bolt = Some(Bolt {
                    entity,
                    source,
                    target: eye,
                    age: 0.,
                    trail: None,
                });
                a.attacks += 1;
            }
            if a.frame >= a.current(&game).seconds {
                match a.clip {
                    "ranged_attack_v1" => a.play("ranged_attack_v1_loop"),
                    "ranged_attack_v1_loop" => a.play("ranged_attack_v1_end"),
                    _ => {
                        a.shield = true;
                        a.change(State::Chasing, "run_v1");
                    }
                }
            }
        }
        State::Pain => {
            if a.on_bus {
                *pose = window(bus_pose, a.windows[a.window]);
            }
            if a.frame >= a.current(&game).seconds || a.age >= 4. {
                a.phase_in = 0.;
                if !a.on_bus {
                    a.change(State::Chasing, "run_v1");
                } else if !riding {
                    a.detach(&mut commands, &spatial, id, *pose, bus_pose);
                } else if a.disable_in <= 0. {
                    a.shield = false;
                    let (clip, _, _) = WINDOWS[a.windows[a.window]];
                    a.change(State::StayAttached, clip);
                } else if a.window == 3 {
                    a.exit(&mut commands, &pose, Leave::Bus);
                } else {
                    a.window += 1;
                    a.board(&mut commands, id, *pose);
                }
            }
        }
        State::AttackingBus | State::StayAttached => {
            if !riding {
                a.detach(&mut commands, &spatial, id, *pose, bus_pose);
                return;
            }
            *pose = window(bus_pose, a.windows[a.window]);
            a.shock_in -= dt;
            if a.shock_in <= 0. {
                shock(&mut commands, &mut a, owner, body.translation, 1.);
                a.shock_in = 2.;
                a.vox(&mut commands, owner, "attack", 30.);
            }
            if a.state == State::AttackingBus {
                a.disable_in -= dt;
                if a.disable_in <= 0. {
                    bus.disable(&mut commands, 30.);
                    a.vo = 0.;
                    a.vox(&mut commands, owner, "stopbus", 45.);
                    a.state = State::StayAttached;
                }
            }
        }
    }
}

pub(super) fn travel(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut actors: Query<(Entity, &mut Avogadro, &mut Transform)>,
    players: Query<Entity, With<Player>>,
    mut nav: ResMut<Navigation>,
    access: Res<ZoneAccess>,
    slide: MoveAndSlide,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
) {
    let Ok((id, mut a, mut pose)) = actors.single_mut() else {
        return;
    };
    let Some(dest) = a.destination else { return };
    let dt = time.delta_secs();
    let here = pose.translation;
    let center = here + Vec3::Y * 36. * INCH;
    let filter = crate::environment::actor_solids([id].into_iter().chain(&players).chain(&sensors));
    a.path_in -= dt;
    if a.path_in <= 0. || a.waypoint.distance_squared(here) < (8. * INCH).powi(2) {
        let delta = dest - here;
        let direct = Dir3::new(delta).is_ok_and(|dir| {
            spatial
                .cast_ray(center, dir, delta.length(), true, &filter)
                .is_none()
        });
        a.waypoint = if direct {
            dest
        } else if a.stuck > 0.7 {
            nav.alternate(here, dest, a.waypoint, &access)
        } else {
            nav.walk_destination(here, dest, Some(a.waypoint), &access)
        };
        a.path_in = 0.12;
    }
    let dir = (a.waypoint - here).with_y(0.).normalize_or_zero();
    if dir != Vec3::ZERO {
        pose.rotation = Quat::from_rotation_y((-dir.z).atan2(dir.x));
    }
    let grounded = spatial
        .cast_ray(here + Vec3::Y * 0.1, Dir3::NEG_Y, 0.26, false, &filter)
        .is_some_and(|h| h.normal.y > 0.5);
    a.vertical = if grounded {
        -0.4
    } else {
        a.vertical - game.tuning.gravity * dt
    };
    let motion = a.current(&game).root_motion.as_ref().unwrap();
    let speed = motion.loop_displacement(a.frame, a.frame + dt)[0].abs() / dt;
    let result = crate::player::slide_character(
        &slide,
        &spatial,
        MotionShape {
            collider: &a.body,
            radius: 14. * INCH,
            step_height: game.tuning.step_height,
            grounded,
        },
        center,
        dir * speed + Vec3::Y * a.vertical,
        time.delta(),
        &filter,
    );
    pose.translation = result.position - Vec3::Y * 36. * INCH;
    a.vertical = result.projected_velocity.y;
    if pose.translation.xz().distance_squared(here.xz()) < (dt * 0.3).powi(2) {
        a.stuck += dt;
    } else {
        a.stuck = 0.;
    }
}

#[derive(Component)]
pub(super) struct Flight;

pub(super) fn projectile(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut queue: ResMut<DamageQueue>,
    mut actors: Query<&mut Avogadro>,
    players: Query<(Entity, &Player, &Transform, &Vitality)>,
    mut bolts: Query<&mut Transform, (With<Flight>, Without<Player>)>,
    spatial: SpatialQuery,
) {
    let (Ok(mut a), Ok((owner, player, body, life))) = (actors.single_mut(), players.single())
    else {
        return;
    };
    let Some(ref mut bolt) = a.bolt else { return };
    let Ok(mut pose) = bolts.get_mut(bolt.entity) else {
        return;
    };
    bolt.age += time.delta_secs();
    if bolt.age < 0.1 {
        return;
    }
    if bolt.trail.is_none() {
        sound(&mut commands, "zmb_avogadro_attack", bolt.source);
        bolt.trail = Some(native_fx::attach(
            &mut commands,
            "maps/zombie/fx_zombie_tesla_bolt_secondary",
            bolt.entity,
            Transform::IDENTITY,
        ));
    }
    pose.translation = bolt
        .source
        .lerp(bolt.target, ((bolt.age - 0.1) / 0.2).min(1.));
    if bolt.age < 0.3 {
        return;
    }
    let eye = player.eye(body);
    let entity = bolt.entity;
    if life.state() == LifeState::Standing
        && eye.distance_squared(bolt.target) < (64. * INCH).powi(2)
        && fog::clear(&spatial, bolt.target, eye, owner)
    {
        electrocute(&mut queue, owner, body.translation, 60);
        shock(&mut commands, &mut a, owner, body.translation, 1.);
    }
    commands.entity(entity).try_despawn();
    a.bolt = None;
}

pub(super) fn damage(
    mut commands: Commands,
    mut actors: Query<(Entity, &mut Avogadro, &Transform)>,
    mut hits: MessageReader<EnvironmentalHit>,
    mut emp: MessageReader<EmpPulse>,
    players: Query<(Entity, &Transform), With<Player>>,
    power: Res<Power>,
) {
    let (Ok((id, mut a, pose)), Ok((owner, body))) = (actors.single_mut(), players.single()) else {
        return;
    };
    a.stun = None;
    a.stabbed = false;
    a.shot = false;
    if !a.active() {
        hits.clear();
        emp.clear();
        return;
    }
    for event in hits.read().filter(|e| e.target == id) {
        if event.category != DamageCategory::Melee {
            a.shot = true;
            if a.wounds > 0 {
                a.absorbed = a.absorbed.saturating_add(event.amount);
                if a.absorbed >= 1000 {
                    a.absorbed = 0;
                    a.wounds -= 1;
                }
            }
        } else if event.attacker == owner {
            if a.shield {
                if a.shield_shock <= 0. {
                    shock(&mut commands, &mut a, owner, body.translation, 0.25);
                    a.shield_shock = 0.25;
                }
            } else {
                a.wounds += if event.weapon.0 == "weapon.tazer_knuckles_zm" {
                    2
                } else {
                    1
                };
                a.shield = true;
                a.stabbed = true;
                a.vox(&mut commands, owner, "wound", 30.);
            }
        }
    }
    if a.wounds < 4
        && emp
            .read()
            .any(|p| p.center.distance_squared(pose.translation) < (600. * INCH).powi(2))
    {
        a.wounds += 4;
        a.stun = Some(pose.translation);
        a.stuns += 1;
    }
    if !(a.stabbed || a.stun.is_some()) {
        return;
    }
    sound(&mut commands, "zmb_avogadro_pain", pose.translation);
    if a.wounds >= 4 {
        a.defeated += 1;
        if power.on && a.reactor.contains(pose.translation) {
            a.start_phase(
                &mut commands,
                id,
                *pose,
                "teleport_forward_long",
                State::Trapped,
            );
            a.state = State::Returning;
            a.wounds = 0;
            a.absorbed = 0;
            a.shield = true;
        } else {
            a.exit(&mut commands, pose, Leave::Defeated);
            a.vox(&mut commands, owner, "flee", 30.);
        }
    } else {
        let clip = if !a.on_bus {
            "pain_long"
        } else if a.windows[a.window] == 0 {
            "bus_back_pain_long"
        } else {
            "bus_pain_long"
        };
        a.change(State::Pain, clip);
    }
}
