use super::*;

pub(super) fn operate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    spatial: SpatialQuery,
    mut devices: Query<(Entity, &Transform, &mut Device, &mut ScriptAnimation)>,
    mut actors: Query<(Entity, &Transform, &Vitality, &mut Zombie)>,
    players: Query<(Entity, &Transform, &Player, &Vitality)>,
    hitboxes: Query<&crate::hit_regions::Hitboxes>,
    mut damage: ResMut<DamageQueue>,
    mut resonated: MessageWriter<Resonated>,
) {
    let dt = time.delta_secs();
    for (id, pose, mut d, mut animation) in &mut devices {
        if !d.active {
            continue;
        }
        let forward = pose.rotation * Vec3::X;
        let origin = pose.translation;
        match d.recipe {
            Recipe::Trap if d.cooldown <= 0. && d.active_time >= 2. => {
                for (target, t, hp, _) in &actors {
                    if hp.state() == LifeState::ActorAlive
                        && t.translation.distance_squared(origin) < (45. * INCH).powi(2)
                    {
                        d.hit(&mut damage, target, t.translation, game.rounds.health(50));
                        sound(&mut commands, "wpn_zmb_electrap_zap", origin);
                        d.activations += 1;
                        d.cooldown = 0.15;
                        break;
                    }
                }
            }
            Recipe::Turret => {
                let muzzle = origin + Vec3::Y * 42. * INCH;
                let closest = actors
                    .iter()
                    .filter_map(|(target, t, hp, _)| {
                        if hp.state() != LifeState::ActorAlive {
                            return None;
                        }
                        let p = t.translation + Vec3::Y * 30. * INCH;
                        let delta = p - muzzle;
                        let range = delta.length();
                        let ray = Dir3::new(delta).ok()?;
                        if range > 8000. * INCH
                            || forward.dot(*ray) < 0.
                            || spatial
                                .cast_ray(
                                    muzzle,
                                    ray,
                                    range,
                                    false,
                                    &crate::environment::solids([id, target]),
                                )
                                .is_some()
                        {
                            return None;
                        }
                        Some((target, p, range))
                    })
                    .min_by(|a, b| a.2.total_cmp(&b.2));
                let Some((target, point, range)) = closest else {
                    if d.anim == Phase::Firing {
                        stop_burst(&mut commands, id, &mut d, origin);
                    }
                    d.target = None;
                    continue;
                };
                if d.target != Some(target) {
                    d.target = Some(target);
                    d.cooldown = 0.3;
                }
                if d.anim == Phase::Firing {
                    d.burst -= dt;
                    if d.burst <= 0. {
                        stop_burst(&mut commands, id, &mut d, origin);
                        d.cooldown = motion::wait(0.2 + random(&mut session) * 0.5);
                        continue;
                    }
                }
                if d.cooldown > 0. {
                    continue;
                }
                if d.anim != Phase::Firing {
                    d.burst = motion::wait(0.5 + random(&mut session) * 4.);
                    d.anim = Phase::Firing;
                    d.play(&mut commands, "wpn_zmb_turret_fire_loop_npc", id);
                }
                let fraction = ((range / INCH - 1800.) / 1200.).clamp(0., 1.);
                d.hit(&mut damage, target, point, (300. - 50. * fraction) as u32);
                d.cooldown = 0.1;
                d.activations += 1;
                native_fx::emit(
                    &mut commands,
                    "weapon/muzzleflashes/fx_zombie_turret",
                    Transform::from_translation(muzzle).with_rotation(Quat::from_rotation_arc(
                        Vec3::X,
                        (point - muzzle).normalize(),
                    )),
                );
            }
            Recipe::Resonator if d.cooldown <= 0. => {
                d.cooldown = 2.;
                d.activations += 1;
                let start = origin + Vec3::Y * 18. * INCH;
                // The cone is measured at the actor's feet. Only the sight
                // trace uses the eyes (or the 48-inch amplifier target).
                let reached = |target: Option<Entity>, base: Vec3, point: Vec3| {
                    let to_base = base - origin;
                    if to_base.length_squared() > (1200. * INCH).powi(2)
                        || to_base.normalize_or_zero().dot(forward)
                            < std::f32::consts::FRAC_1_SQRT_2
                    {
                        return false;
                    }
                    let delta = point - start;
                    let Ok(dir) = Dir3::new(delta) else {
                        return true;
                    };
                    spatial
                        .cast_ray(
                            start,
                            dir,
                            delta.length(),
                            false,
                            &crate::environment::solids([id].into_iter().chain(target)),
                        )
                        .is_none()
                };
                for (target, t, hp, mut zombie) in &mut actors {
                    if hp.state() != LifeState::ActorAlive {
                        continue;
                    }
                    let Some(enemy) = game
                        .content
                        .enemies
                        .iter()
                        .find(|e| e.id == zombie.definition)
                    else {
                        continue;
                    };
                    let center = crate::enemies::body_center(enemy, zombie.crawler());
                    let eyes = hitboxes
                        .get(target)
                        .ok()
                        .and_then(|h| h.volumes.iter().find(|v| v.region.head()))
                        .map_or(t.translation + center * 0.75, |v| {
                            t.transform_point((v.start + v.end) * 0.5)
                        });
                    if !reached(Some(target), t.translation - center, eyes) {
                        continue;
                    }
                    let range = t.translation.xz().distance(origin.xz()) / INCH;
                    if range <= 480. {
                        let lethal = hp.current().unwrap_or_default().saturating_add(666);
                        d.hit(&mut damage, target, t.translation, lethal);
                        d.remaining -= 1.;
                        d.kills += 1;
                        if range > 180. && zombie.completed_emerging() {
                            zombie.velocity =
                                (forward * 30f32.to_radians().cos() + Vec3::Y * 0.5) * 128. * INCH;
                        }
                    } else {
                        if zombie.completed_emerging() {
                            zombie.knockdown(1.5);
                        }
                        if hp.current().is_some_and(|life| life <= 15) {
                            d.remaining -= 1.;
                            d.kills += 1;
                        }
                        d.hit(&mut damage, target, t.translation, 15);
                    }
                }
                for (target, t, owner, hp) in &players {
                    if hp.state() != LifeState::Standing {
                        continue;
                    }
                    let feet = t.translation - Vec3::Y * owner.height * 0.5;
                    let distance = feet.xz().distance(origin.xz()) / INCH;
                    if distance > 1200. {
                        continue;
                    }
                    let (level, duration) = if distance <= 180. {
                        (3, 1500)
                    } else if distance <= 480. {
                        (2, 500)
                    } else {
                        (1, 130)
                    };
                    let hit = reached(Some(target), feet, feet + Vec3::Y * owner.eye_height);
                    if hit || level > 1 {
                        commands
                            .write_message(crate::actions::Rumble::player(t.translation, level));
                    }
                    if hit {
                        commands
                            .entity(target)
                            .insert(crate::actions::ShellShock::explosion(&time, duration));
                    }
                }
                for site in &game.sites {
                    if site.get("script_noteworthy") == "subwoofer_target"
                        && reached(
                            None,
                            site.pose.translation,
                            site.pose.translation + Vec3::Y * 48. * INCH,
                        )
                    {
                        resonated.write(Resonated {
                            device: id,
                            target: site.id,
                        });
                    }
                }
                native_fx::emit(
                    &mut commands,
                    "maps/zombie_buried/fx_buried_subwoofer_blast",
                    Transform::from_translation(start).with_rotation(pose.rotation),
                );
            }
            Recipe::Chopper => {
                let near = |p: Vec3| {
                    let local = pose.rotation.inverse() * (p - origin) / INCH;
                    local.x.abs() < 19. && local.z.abs() < 79. && (-72.0..=0.).contains(&local.y)
                };
                if d.anim == Phase::Firing {
                    if d.cooldown <= 0. {
                        d.anim = Phase::Idle;
                        d.cooldown = 0.10;
                        animation.play("", false);
                    }
                    if d.burst < 2. {
                        continue;
                    }
                    let frame = (d.burst - d.cooldown) * 30.;
                    if ![3., 18., 34., 53., 71., 96., 113.]
                        .iter()
                        .any(|&n| frame >= n && frame - 30. * dt < n)
                    {
                        continue;
                    }
                } else {
                    if d.cooldown > 0. || d.age < 0.1 {
                        continue;
                    }
                    let zombie = actors.iter().any(|(_, t, h, _)| {
                        h.state() == LifeState::ActorAlive && near(t.translation)
                    });
                    let player = players.iter().any(|(_, t, p, h)| {
                        h.state() == LifeState::Standing
                            && near(t.translation - Vec3::Y * p.height * 0.5)
                    });
                    if !zombie && !player {
                        continue;
                    }
                    d.anim = Phase::Firing;
                    d.burst = if zombie { 197. / 30. } else { 39. / 30. };
                    d.cooldown = d.burst;
                    animation.play(
                        if zombie {
                            "o_zmb_chopper_slice_slow"
                        } else {
                            "o_zmb_chopper_slice_fast"
                        },
                        false,
                    );
                    if zombie {
                        continue;
                    }
                }
                d.activations += 1;
                sound(&mut commands, "zmb_headchopper_swing", origin);
                native_fx::emit(
                    &mut commands,
                    "maps/zombie_buried/fx_buried_headchopper_os",
                    *pose,
                );
                for (target, t, hp, _) in &actors {
                    if hp.state() != LifeState::ActorAlive || !near(t.translation) {
                        continue;
                    }
                    d.hit(&mut damage, target, t.translation, game.rounds.health(50));
                    d.kills += 1;
                    d.remaining -= 1.;
                }
                if d.age > 2. {
                    for (player, t, body, h) in &players {
                        let feet = t.translation - Vec3::Y * body.height * 0.5;
                        if !near(feet) || h.state() != LifeState::Standing {
                            continue;
                        }
                        let height = (origin.y - feet.y) / INCH;
                        let amount = if height < 25. {
                            25
                        } else if height < 55. {
                            50
                        } else {
                            10
                        };
                        d.hit(&mut damage, player, t.translation, amount);
                    }
                }
            }
            _ => {}
        }
    }
}

fn random(session: &mut Session) -> f32 {
    session.random() as f32 / u32::MAX as f32
}

fn stop_burst(commands: &mut Commands, id: Entity, d: &mut Device, origin: Vec3) {
    d.anim = Phase::Idle;
    sound(commands, "wpn_z_turret_fire_loop_ring_npc", origin);
    d.play(commands, "wpn_zmb_turret_loop", id);
}

pub(super) fn bash(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    actions: Res<crate::player::TickActions>,
    mut players: Query<(
        Entity,
        &Transform,
        &Player,
        &Vitality,
        &mut BuildableInventory,
    )>,
    actors: Query<(Entity, &Transform, &Vitality), With<Zombie>>,
    mut damage: ResMut<DamageQueue>,
    spatial: SpatialQuery,
) {
    for (owner, t, body, hp, mut shield) in &mut players {
        shield.shield_attack = (shield.shield_attack - time.delta_secs()).max(0.);
        if hp.state() != LifeState::Standing
            || !shield.shield_held
            || shield.shield_attack > 0.
            || !(actions.fire || actions.melee)
        {
            continue;
        }
        shield.shield_attack = 0.8;
        let facing = Quat::from_rotation_y(body.yaw) * Vec3::NEG_Z;
        for (target, pose, v) in &actors {
            if v.state() != LifeState::ActorAlive {
                continue;
            }
            let point = pose.translation + Vec3::Y * 32. * INCH;
            let delta = point - t.translation;
            if delta.length_squared() > (90. * INCH).powi(2)
                || delta.normalize_or_zero().dot(facing) < 0.5
            {
                continue;
            }
            if let Ok(ray) = Dir3::new(delta)
                && spatial
                    .cast_ray(
                        t.translation,
                        ray,
                        delta.length(),
                        false,
                        &crate::environment::solids([owner, target]),
                    )
                    .is_some()
            {
                continue;
            }
            damage.0.push(Impact {
                attacker: owner,
                target,
                point: Some(point),
                amount: 2500,
                region: HitRegion::Torso,
                source: ImpactSource::Weapon(WeaponId("weapon.riotshield_zm".into())),
                category: DamageCategory::Melee,
            });
            shield.shield_health = shield.shield_health.saturating_sub(100);
            crate::actions::Rumble::shield(&mut commands, t.translation, shield.shield_health == 0);
            if shield.shield_health == 0 {
                break;
            }
        }
    }
}
