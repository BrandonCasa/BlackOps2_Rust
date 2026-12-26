use super::*;

const RESET: &str = "o_zombie_buildable_tramplesteam_reset";
const QUICK_RESET: &str = "o_zombie_buildable_tramplesteam_reset_zombie";

pub(super) fn release(
    mut commands: Commands,
    mut launched: MessageReader<Launched>,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
) {
    let actors = deaths
        .read()
        .filter_map(|d| {
            (d.0.impact.source.id() == "weapon.equip_springpad_zm").then_some(d.0.impact.target)
        })
        .collect::<Vec<_>>();
    for action in launched.read() {
        if actors.contains(&action.actor) {
            commands.entity(action.actor).insert((
                crate::enemies::ClientRagdollRequested,
                crate::enemies::ragdoll::LaunchVelocity(action.velocity),
            ));
        }
    }
}

pub(super) fn operate(
    mut commands: Commands,
    mut devices: Query<(Entity, &mut Device, &Transform, &mut ScriptAnimation), Without<Player>>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &mut Mobility,
        &Vitality,
        &Collider,
    )>,
    zombies: Query<(Entity, &Transform, &Vitality, &Collider), (With<Zombie>, Without<Player>)>,
    mut trigger: Local<Option<Collider>>,
    mut damage: ResMut<DamageQueue>,
    mut launched: MessageWriter<Launched>,
    spatial: SpatialQuery,
) {
    for (id, mut d, t, mut animation) in &mut devices {
        if d.recipe != Recipe::Trample || !d.active || d.cooldown > 0. {
            continue;
        }
        let origin = t.translation;
        match d.anim {
            Phase::Launching { fast } => {
                d.anim = Phase::Compressing;
                d.cooldown = motion::wait(if fast { 7. / 30. } else { 239. / 30. });
                animation.play(if fast { QUICK_RESET } else { RESET }, false);
                d.play(&mut commands, "zmb_highrise_launcher_reset_loop", id);
                continue;
            }
            Phase::Compressing => {
                d.anim = Phase::Ready;
                animation.play("o_zombie_buildable_tramplesteam_compressed_idle", true);
                sound(&mut commands, "zmb_highrise_launcher_reset_stop", origin);
                d.play(&mut commands, "zmb_highrise_launcher_loop", id);
            }
            Phase::Ready => {}
            _ => continue,
        }
        if d.paired {
            continue;
        }
        let shape =
            trigger.get_or_insert_with(|| Collider::cuboid(48. * INCH, 32. * INCH, 48. * INCH));
        let center = t.transform_point(Vec3::new(-15., 16., 0.) * INCH);
        let touching = |pose: &Transform, actor: &Collider| {
            avian3d::collision::collider::contact_query::intersection_test(
                shape,
                center,
                t.rotation,
                actor,
                pose.translation,
                pose.rotation,
            )
            .unwrap_or(false)
        };
        let forward = t.rotation * Vec3::X;
        let velocity = (forward * 0.5 + Vec3::Y * 60f32.to_radians().sin()) * 1024. * INCH;
        let mut passenger = false;
        let mut triggered = false;
        for (actor, mut player, mut body, mut mobility, hp, collider) in &mut players {
            let feet = body.translation - Vec3::Y * player.height * 0.5;
            if !touching(&body, collider)
                || hp.state() != LifeState::Standing
                || player.velocity.y > 0.5
            {
                continue;
            }
            let start = origin + Vec3::Y * 30. * INCH;
            let end = feet.with_y(start.y);
            let ray = end - start;
            if let Ok(dir) = Dir3::new(ray)
                && spatial
                    .cast_ray(start, dir, ray.length(), true, &player_solids([actor, id]))
                    .is_some()
            {
                d.remaining -= 5.;
                triggered = true;
                continue;
            }
            let next = start.midpoint(end);
            body.translation = next + Vec3::Y * player.height * 0.5;
            player.grounded = false;
            player.velocity = velocity;
            #[cfg(feature = "dev-tools")]
            {
                d.passenger_launch = Some(player.velocity);
            }
            mobility.airborne = true;
            mobility.fall_origin = next.y;
            mobility.peak = next.y;
            mobility.fall_speed = 0.;
            mobility.fall_velocity = velocity.y;
            passenger = true;
            triggered = true;
            launched.write(Launched {
                device: id,
                actor,
                velocity,
            });
        }
        for (actor, pose, hp, collider) in &zombies {
            if !touching(pose, collider) || hp.state() != LifeState::ActorAlive {
                continue;
            }
            let amount = hp.current().unwrap_or_default().saturating_add(666);
            d.hit(&mut damage, actor, pose.translation, amount);
            launched.write(Launched {
                device: id,
                actor,
                velocity: d.fling_velocity.unwrap_or(velocity * 0.25),
            });
            d.kills += 1;
            d.remaining -= 1.;
            triggered = true;
        }
        if triggered {
            d.fling_ball(&mut commands, &mut animation, *t);
            d.anim = Phase::Launching { fast: !passenger };
        }
    }
}
