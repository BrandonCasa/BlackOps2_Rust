use super::*;

#[derive(Component)]
pub(super) struct Orb {
    index: usize,
    home: Transform,
    ledge: Transform,
    delay: f32,
    ready: bool,
}

#[derive(Component)]
pub(super) struct CorpseRoom {
    shape: Collider,
    pose: Transform,
}
impl CorpseRoom {
    fn contains(&self, position: Vec3) -> bool {
        self.shape
            .contains_point(self.pose.translation, self.pose.rotation, position)
    }

    fn touches(&self, pose: &Transform, shape: &Collider) -> bool {
        contact_query::intersection_test(
            shape,
            pose.translation,
            pose.rotation,
            &self.shape,
            self.pose.translation,
            self.pose.rotation,
        )
        .unwrap_or(false)
    }
}

pub(super) fn setup(mut commands: Commands, game: Res<GameDefinition>, assets: Res<AssetServer>) {
    for site in game.sites.named("sq_dragon_lion_ball") {
        let index = usize::from(site.get("script_noteworthy") == "m_drg_tail");
        let note = ["sq_sliquify_r", "sq_sliquify_m"][index];
        let ledge = game
            .sites
            .named("sq_sliquify_ball")
            .find(|s| s.get("script_noteworthy") == note)
            .expect("sliquifier ball perch")
            .pose;
        let entity = site.spawn(&mut commands, &game, &assets);
        commands.entity(entity).insert((
            target(Collider::sphere(8. * INCH)),
            Orb {
                index,
                home: site.pose,
                ledge,
                delay: 0.,
                ready: false,
            },
            UseSite::new("pick up the lion ball").disabled(),
        ));
    }
    let room = game.site("corpse_room_trigger");
    commands.spawn((
        SessionEntity,
        CorpseRoom {
            pose: room.pose,
            shape: room.collider.clone().expect("resurrection room volume"),
        },
    ));
}

pub(super) fn refresh(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut tower: ResMut<Tower>,
    mut balls: Query<(&mut Orb, &mut Transform, &mut Visibility, &mut UseSite)>,
) {
    let mut arrived = 0;
    for (mut ball, mut pose, mut visible, mut site) in &mut balls {
        let i = ball.index;
        if !tower.shot[i] {
            continue;
        }
        ball.delay = (ball.delay - time.delta_secs()).max(0.);
        if !ball.ready {
            if ball.delay > 0. {
                continue;
            }
            *pose = ball.ledge;
            *visible = Visibility::Inherited;
            flash(&mut commands, *pose);
            ball.ready = true;
        }
        arrived += 1;
        if tower.spun[i] == 20 {
            pose.rotate_y(std::f32::consts::TAU * time.delta_secs());
        }
        site.enabled = false;
        if ball.delay > 0.
            || !tower.permits(Side::Maxis)
            || tower.spun[i] == 20
            || !matches!(
                tower.stage,
                Stage::Lions | Stage::Spheres | Stage::Launchers
            )
        {
            continue;
        }
        if *visible == Visibility::Hidden {
            if tower.carrying == Some(i) {
                site.prompt("put back the lion ball", 0.);
            }
        } else if tower.carrying.is_none() {
            site.prompt("pick up the lion ball", 0.);
        }
    }
    if tower.stage == Stage::Lions && arrived == 2 {
        tower.stage = Stage::Spheres;
    }
}

pub(super) fn use_ball(
    mut commands: Commands,
    mut events: MessageReader<Activated>,
    mut tower: ResMut<Tower>,
    mut balls: Query<(&mut Orb, &mut Visibility, &UseSite)>,
) {
    for &Activated(e) in events.read() {
        let Ok((mut ball, mut visibility, site)) = balls.get_mut(e) else {
            continue;
        };
        if !site.enabled {
            continue;
        }
        if tower.carrying == Some(ball.index) {
            tower.carrying = None;
            *visibility = Visibility::Inherited;
            commands.entity(e).insert(ShootableEnvironment);
        } else if tower.carrying.is_none() {
            tower.taken = true;
            tower.carrying = Some(ball.index);
            *visibility = Visibility::Hidden;
            commands.entity(e).remove::<ShootableEnvironment>();
        }
        ball.delay = 1.;
    }
}

pub(super) fn impacts(
    mut commands: Commands,
    mut hits: MessageReader<EnvironmentalHit>,
    mut projectiles: MessageReader<ProjectileImpact>,
    mut tower: ResMut<Tower>,
    mut seq: ResMut<signals::Sequence>,
    mut balls: Query<(&mut Orb, &mut Visibility)>,
    rooms: Query<&CorpseRoom>,
    players: Query<(), With<Player>>,
) {
    for hit in hits.read() {
        if !players.contains(hit.attacker) {
            continue;
        }
        let Ok((mut ball, mut visible)) = balls.get_mut(hit.target) else {
            continue;
        };
        let i = ball.index;
        let weapon = hit.weapon.0.as_str();
        if tower.stage == Stage::Lions
            && !tower.shot[i]
            && ["svu", "barretm82", "dsr50"]
                .iter()
                .any(|id| weapon.contains(id))
        {
            tower.shot[i] = true;
            ball.delay = 0.5;
            *visible = Visibility::Hidden;
            flash(&mut commands, ball.home);
            sound(&mut commands, "zmb_sq_ball_ding", ball.home.translation);
            seq.tail(i);
            continue;
        }
        if tower.stage == Stage::Spheres
            && tower.permits(Side::Richtofen)
            && !tower.taken
            && ball.ready
            && sliquifier::slip(weapon)
            && tower.spun[i] < 20
        {
            tower.spun[i] += 1;
            if tower.spun[i] == 20 {
                seq.fireworks(Side::Richtofen, 2);
                audio::emit_loop(
                    &mut commands,
                    "zmb_sq_ball_rotate_loop",
                    SoundSource::attached(hit.target),
                );
                if tower.spun == [20, 20] {
                    tower.side = Some(Side::Richtofen);
                    tower.stage = Stage::Launchers;
                    seq.delay_pads = 15.;
                }
            }
        }
    }
    for hit in projectiles.read() {
        if tower.stage != Stage::Spheres
            || !tower.permits(Side::Maxis)
            || tower.corpses < 15
            || !players.contains(hit.owner)
            || !hit.weapon.0.contains("knife_ballistic_upgraded_zm")
        {
            continue;
        }
        if rooms.single().is_ok_and(|r| r.contains(hit.point)) {
            tower.stage = Stage::Launchers;
            tower.side = Some(Side::Maxis);
            seq.fireworks(Side::Maxis, 2);
            flash(&mut commands, Transform::from_translation(hit.point));
        }
    }
}

pub(super) fn count_dead(
    mut deaths: MessageReader<EnemyDeath>,
    mut tower: ResMut<Tower>,
    mut seq: ResMut<signals::Sequence>,
    zombies: Query<(&Transform, &Collider), With<Zombie>>,
    rooms: Query<&CorpseRoom>,
) {
    if tower.stage != Stage::Spheres || !tower.permits(Side::Maxis) || tower.corpses >= 15 {
        deaths.clear();
        return;
    }
    let Ok(room) = rooms.single() else { return };
    for death in deaths.read() {
        let Ok((pose, shape)) = zombies.get(death.0.impact.target) else {
            continue;
        };
        if room.touches(pose, shape) {
            tower.corpses += 1;
            if tower.corpses == 1 {
                seq.say("vox_maxi_sidequest_reincar_zombie_0");
            }
            if tower.corpses == 15 {
                seq.fireworks(Side::Maxis, 1);
                break;
            }
        } else {
            tower.corpses = 0;
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, data: &mut serde_json::Value) {
    data["balls"] = serde_json::json!(world.query::<(Entity, &Orb, &Transform, &Visibility)>().iter(world)
        .map(|(e,b,t,v)| serde_json::json!({"index":b.index,"entity":e.to_bits(),"position":t.translation,
            "perch":b.ledge.translation,"ready":b.ready,"visible":*v!=Visibility::Hidden}))
        .collect::<Vec<_>>());
    let mut zombies = world.query_filtered::<(Entity, &Transform, &Collider), With<Zombie>>();
    if let Ok(room) = world.query::<&CorpseRoom>().single(world) {
        data["room"] = serde_json::json!(room.pose.translation);
        data["in_room"] = serde_json::json!(
            zombies
                .iter(world)
                .filter(|(_, pose, shape)| room.touches(pose, shape))
                .map(|(e, _, _)| e.to_bits())
                .collect::<Vec<_>>()
        );
    }
}
