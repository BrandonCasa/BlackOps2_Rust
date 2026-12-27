use super::*;
use crate::{
    actions::Rumble,
    life::{LifeState, Vitality},
    movement::MotionFeedback,
    native_fx::shooting::{Shot, ViewmodelSockets, viewmodel_fx},
    origins::WeaponId,
    player::TickActions,
    powerups::Pickup,
    presentation::{ContinuousFire, Rig},
    weapons::{WeaponAction, WeaponInventory},
};
use avian3d::prelude::SpatialQuery;

pub(super) fn install(app: &mut App) {
    app.init_resource::<Jet>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Jet>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            (
                (engine, pulse, drag)
                    .chain()
                    .after(GameStep::EnemyIntent)
                    .before(GameStep::Combat),
                loose_parts.in_set(GameStep::Movement),
                prepare_grind
                    .after(GameStep::Rewards)
                    .before(GameStep::Zombies),
                grind.after(GameStep::Zombies).before(GameStep::Rounds),
            )
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            PostUpdate,
            dials
                .in_set(crate::animation::AnimationPoseModifiers)
                .run_if(in_state(GameState::Playing)),
        );
}

const SPIN_UP: f32 = 3.;
const SPIN_DOWN: f32 = 5.;
const SPIN_DEGREES: f32 = 55.;
const OVERHEAT_RATE: f32 = 17.;
const COOLING_RATE: f32 = 1.;
const DRAG_RANGE: f32 = 2048. * INCH;
const GRIND_RANGE: f32 = 128. * INCH;

#[derive(Resource, Default)]
pub(crate) struct Jet {
    pub equipped: bool,
    pub heat: f32,
    pub exploded: bool,
    pub explosions: u32,
    pub firing: bool,
    spin: f32,
    peak_spin: f32,
    peak_heat: f32,
    barrel: f32,
    tick: f32,
    smoke: Option<(Entity, f32)>,
    engine: Option<Entity>,
    effect: Option<Entity>,
    muzzle: Vec3,
    direction: Vec3,
    targets: u32,
    grinds: u32,
    pulses: u32,
    pickups: u32,
    scattered: u32,
}

#[derive(Component)]
pub(super) struct Landed;

#[derive(Component)]
pub(super) struct Loose {
    velocity: Vec3,
    fire: Option<Entity>,
    age: f32,
    hits: u8,
    settled: bool,
    spin: Vec3,
    rest: Transform,
}

#[derive(Component)]
struct Drag {
    goal: Vec3,
    again: f32,
    track: Option<usize>,
    vertical: f32,
}

fn is_jet(name: &str) -> bool {
    matches!(name, "weapon.jetgun_zm" | "weapon.jetgun_upgraded_zm")
}

fn engine(
    mut commands: Commands,
    mut jet: ResMut<Jet>,
    mut assembly: ResMut<Assembly>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    time: Res<Time<Fixed>>,
    actions: Res<TickActions>,
    sockets: ViewmodelSockets,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &MotionFeedback,
        &mut WeaponInventory,
        &Vitality,
    )>,
    mut queue: ResMut<DamageQueue>,
) {
    let Ok((owner, player, pose, look, mut inventory, health)) = players.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    jet.exploded = false;
    jet.equipped = inventory
        .active()
        .is_some_and(|gun| is_jet(&gun.definition.0));
    let held = jet.equipped
        && matches!(inventory.action, WeaponAction::Ready)
        && !actions.suspended
        && !actions.sprint
        && !actions.melee
        && health.state() == LifeState::Standing
        && (actions.fire || actions.fire_held);
    if held
        && jet.engine.is_none()
        && let Some(gun) = inventory.active()
    {
        commands
            .entity(owner)
            .insert(ContinuousFire(gun.definition.clone()));
        audio::emit(
            &mut commands,
            "wpn_jetgun_fire_plr_start",
            SoundSource::attached(owner),
        );
        jet.engine = Some(audio::emit_loop(
            &mut commands,
            "wpn_jetgun_fire_plr_loop",
            SoundSource::attached(owner),
        ));
    }
    if !held && let Some(sound) = jet.engine.take() {
        commands.entity(owner).remove::<ContinuousFire>();
        audio::fade_out(&mut commands, sound, 0.5);
        audio::emit(
            &mut commands,
            "wpn_jetgun_fire_plr_end",
            SoundSource::attached(owner),
        );
    }
    jet.heat = (jet.heat
        + if held {
            OVERHEAT_RATE * dt
        } else {
            -COOLING_RATE * dt
        })
    .clamp(0., 100.);
    if let Some((smoke, until)) = jet.smoke
        && (!jet.equipped || jet.heat >= 100. || time.elapsed_secs() >= until)
    {
        native_fx::stop(&mut commands, smoke);
        jet.smoke = None;
    }
    if jet.equipped {
        let aim = look.aim_rotation(player);
        jet.direction = aim * Vec3::NEG_Z;
        jet.muzzle = player.eye(pose) + aim * Vec3::new(0., -4.309, -25.618) * INCH;
        jet.spin = (jet.spin + if held { dt / SPIN_UP } else { -dt / SPIN_DOWN }).clamp(0., 1.);
        jet.peak_spin = jet.peak_spin.max(jet.spin);
        jet.peak_heat = jet.peak_heat.max(jet.heat);
        // T6 00430df0 advances the rotor in degrees, with a five-degree
        // minimum above 1% spin. Integrate at the game's fixed 60 Hz.
        let turn = jet.spin * SPIN_DEGREES;
        let turn = if jet.spin > 0.01 { turn.max(5.) } else { turn };
        jet.barrel = (jet.barrel + turn * (60. * dt)) % 360.;
        if jet.heat > 75.
            && jet.heat < 100.
            && jet.smoke.is_none()
            && let Some(gun) = inventory.active()
            && let Some(tag) = sockets
                .get(owner, &gun.definition, false)
                .and_then(|s| s.flash)
        {
            let smoke = viewmodel_fx(
                &mut commands,
                "weapon/jet_gun/fx_jetgun_overheat",
                tag,
                [0.; 3],
                1.,
            );
            jet.smoke = Some((smoke, time.elapsed_secs() + 5.));
        }
    } else {
        jet.spin = 0.;
    }
    if jet.heat >= 100. && held && inventory.deposit_active().is_ok() {
        commands.entity(owner).remove::<ContinuousFire>();
        jet.exploded = true;
        jet.explosions += 1;
        jet.spin = 0.;
        jet.heat = 0.;
        let point = player.eye(pose) + jet.direction * (12. * INCH);
        native_fx::emit(
            &mut commands,
            "weapon/jet_gun/fx_jetgun_overheat_os",
            Transform::from_translation(point),
        );
        audio::emit(
            &mut commands,
            "wpn_jetgun_explo",
            SoundSource::attached(owner),
        );
        Rumble::explosion(&mut commands, point, [0.75, 1., 250. * INCH]);
        impact(
            &mut queue,
            owner,
            owner,
            point,
            ImpactSource::Environment("jetgun.overheat".into()),
            DamageCategory::Explosive,
            50,
        );
        assembly.taken.remove(&Recipe::JetGun);
        assembly.completed.remove(&Recipe::JetGun);
        let mut removed = Vec::new();
        assembly.attached.retain(|item| {
            if item.recipe != Recipe::JetGun {
                return true;
            }
            removed.push(item.clone());
            false
        });
        for part in removed {
            let radians = (session.random() as f32 / u32::MAX as f32) * std::f32::consts::TAU;
            let height = 0.25 + 0.5 * session.random() as f32 / u32::MAX as f32;
            let velocity = inches(radians.sin(), radians.cos(), height) * 250.;
            let rest = part.spawn_pose(&game).unwrap_or(*pose);
            let e = assembly::spawn_part(
                &mut commands,
                &server,
                &game,
                part,
                Transform::from_translation(point),
            );
            commands.entity(e).insert(Loose {
                velocity,
                fire: None,
                age: 0.,
                hits: 0,
                settled: false,
                spin: Vec3::new(radians, 5., 3.),
                rest,
            });
            jet.scattered += 1;
        }
    }
    jet.firing = jet.spin > 0.2;
    if jet.firing && jet.effect.is_none() {
        audio::emit(
            &mut commands,
            "wpn_jetgun_effect_plr_start",
            SoundSource::attached(owner),
        );
        jet.effect = Some(audio::emit_loop(
            &mut commands,
            "wpn_jetgun_effect_plr_loop",
            SoundSource::attached(owner),
        ));
        jet.tick = 0.;
    }
    if !jet.firing
        && let Some(sound) = jet.effect.take()
    {
        audio::fade_out(&mut commands, sound, 0.5);
        audio::emit(
            &mut commands,
            "wpn_jetgun_effect_plr_end",
            SoundSource::attached(owner),
        );
    }
}

fn line_of_sight(spatial: &SpatialQuery, from: Vec3, to: Vec3, ignore: &[Entity]) -> bool {
    let ray = to - from;
    let Ok(forward) = Dir3::new(ray) else {
        return true;
    };
    spatial
        .cast_ray(
            from,
            forward,
            ray.length(),
            true,
            &crate::environment::solids(ignore.iter().copied()),
        )
        .is_none()
}

fn pulse(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut jet: ResMut<Jet>,
    mut queue: ResMut<DamageQueue>,
    game: Res<GameDefinition>,
    spatial: SpatialQuery,
    players: Query<(Entity, &WeaponInventory), With<Player>>,
    mut shots: MessageWriter<Shot>,
    sockets: ViewmodelSockets,
    mut zombies: Query<
        (Entity, &Transform, &Vitality, &Zombie, Option<&mut Drag>),
        (Without<Pickup>, Without<BoardingBus>),
    >,
    mut pickups: Query<(Entity, &mut Transform), With<Pickup>>,
) {
    if !jet.firing {
        return;
    }
    jet.tick -= time.delta_secs();
    if jet.tick > 0. {
        return;
    }
    jet.tick += 0.25;
    jet.pulses += 1;
    let Ok((owner, inventory)) = players.single() else {
        return;
    };
    let muzzle = jet.muzzle;
    let forward = jet.direction;
    // The view effect is a pair of 125 ms pulses, not a persistent loop.
    let Some(held) = inventory.active() else {
        return;
    };
    shots.write(Shot::pulse(
        owner,
        &held.definition,
        muzzle,
        muzzle + forward * DRAG_RANGE,
    ));
    let rotation = Quat::from_rotation_arc(Vec3::X, -forward);
    native_fx::emit(
        &mut commands,
        "weapon/thunder_gun/fx_thundergun_smoke_cloud",
        Transform::from_translation(muzzle).with_rotation(rotation),
    );
    for (entity, mut pose) in &mut pickups {
        let delta = muzzle - pose.translation;
        if delta.length_squared() > (500. * INCH).powi(2)
            || delta.normalize_or_zero().dot(forward).abs() < 0.7
        {
            continue;
        }
        let target = pose.translation + delta.clamp_length_max(50. * INCH * jet.spin);
        if line_of_sight(&spatial, pose.translation, target, &[entity, owner]) {
            pose.translation = target;
            jet.pickups += 1;
        }
    }
    let mut selected: Vec<_> = zombies
        .iter()
        .filter_map(|(enemy, pose, health, zombie, _)| {
            let sq = pose.translation.distance_squared(muzzle);
            (health.state() == LifeState::ActorAlive
                && zombie.completed_emerging()
                && sq < DRAG_RANGE.powi(2))
            .then_some((enemy, sq))
        })
        .collect();
    selected.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
    for (enemy, _) in selected.into_iter().take(3) {
        let Ok((_, pose, health, zombie, drag)) = zombies.get_mut(enemy) else {
            continue;
        };
        let center = pose.translation;
        let delta = center - muzzle;
        let distance = delta.length();
        let alignment = forward.dot(delta.normalize_or_zero());
        let axis = muzzle + forward * delta.dot(forward).clamp(0., 256. * INCH);
        if distance >= DRAG_RANGE
            || alignment.abs() < 0.7
            || center.distance_squared(axis) > (1024. * INCH).powi(2)
            || !line_of_sight(&spatial, muzzle, center, &[owner, enemy])
        {
            continue;
        }
        if distance < GRIND_RANGE {
            jet.spin *= 0.5;
            jet.grinds += 1;
            sound(&mut commands, "evt_jetgun_zmb_suck", center);
            // The fling triggers weaponPlayEjectBrass before the death clip starts.
            if let Some(tag) = sockets
                .get(owner, &held.definition, false)
                .and_then(|s| s.brass)
                && let Some(effects) = game
                    .content
                    .weapons
                    .iter()
                    .find(|w| w.id == held.definition)
                    .map(|w| &w.effects)
                && let Some(effect) = &effects.shell
            {
                viewmodel_fx(&mut commands, effect, tag, effects.shell_offset, 1.);
            }
            let (state, variants) = if zombie.crawler() {
                ("crawl_death", 2)
            } else if zombie
                .tank_animation
                .as_deref()
                .is_some_and(|s| s.starts_with("ai_zombie_jetgun_sprint_"))
            {
                ("sprint_death", 3)
            } else {
                ("death", 3)
            };
            let clip = format!(
                "ai_zombie_jetgun_{state}_v{}",
                1 + enemy.to_bits() % variants
            );
            let skeleton = game
                .content
                .enemies
                .iter()
                .find(|e| e.id == zombie.definition)
                .and_then(|e| e.presentation.as_ref());
            if let Some(track) = game.content.animations.iter().position(|a| {
                Some(&a.skeleton) == skeleton
                    && a.id.0.rsplit('.').next() == Some(clip.as_str())
                    && a.root_motion.is_some()
            }) {
                let animation = &game.content.animations[track];
                let at = animation
                    .notifications
                    .iter()
                    .find(|n| n.event == "jetgunned")
                    .map_or(animation.seconds, |n| n.seconds);
                let mut start = *pose;
                start.rotation =
                    Quat::from_rotation_y((-delta.z).atan2(delta.x) + std::f32::consts::PI);
                commands.entity(enemy).insert(Grind {
                    clip,
                    track,
                    muzzle,
                    at,
                    start,
                });
            }
            impact(
                &mut queue,
                owner,
                enemy,
                center,
                ImpactSource::Weapon(WeaponId("weapon.jetgun_zm".into())),
                DamageCategory::Crush,
                health.current().unwrap_or(0).saturating_add(666),
            );
            commands.entity(enemy).remove::<Drag>();
        } else if alignment > 0. {
            if let Some(mut drag) = drag {
                drag.goal = muzzle;
            } else {
                commands.entity(enemy).insert(Drag {
                    goal: muzzle,
                    again: 0.,
                    track: None,
                    vertical: 0.,
                });
                jet.targets += 1;
            }
        }
    }
}

#[derive(Component)]
struct Grind {
    clip: String,
    muzzle: Vec3,
    track: usize,
    at: f32,
    start: Transform,
}

fn drag(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    jet: Res<Jet>,
    game: Res<GameDefinition>,
    slide: avian3d::prelude::MoveAndSlide,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    players: Query<Entity, With<Player>>,
    mut enemies: Query<(
        Entity,
        &mut Zombie,
        &mut Transform,
        &mut Drag,
        &Vitality,
        &Collider,
    )>,
) {
    let Ok(owner) = players.single() else { return };
    let dt = time.delta_secs();
    for (entity, mut zombie, mut pose, mut motion, life, shape) in &mut enemies {
        if !jet.firing || life.state() != LifeState::ActorAlive || zombie.scripted_motion() {
            if zombie
                .tank_animation
                .as_deref()
                .is_some_and(|s| s.starts_with("ai_zombie_jetgun_"))
            {
                zombie.tank_animation = None;
                zombie.elapsed = 0.;
            }
            commands.entity(entity).remove::<Drag>();
            continue;
        }
        let delta = motion.goal - pose.translation;
        let forward = delta.with_y(0.).normalize_or_zero();
        if forward == Vec3::ZERO {
            continue;
        }
        motion.again -= dt;
        if motion.again <= 0. {
            motion.again = 0.1;
            let distance = delta.length();
            let sprint = distance < 256. * INCH || zombie.gait == crate::rounds::Gait::Sprint;
            let (cycle, count) = if zombie.crawler() {
                if distance < 512. * INCH || sprint {
                    ("crawl_fast", 3)
                } else {
                    ("crawl_slow", 2)
                }
            } else if sprint {
                ("sprint", 3)
            } else if distance < 512. * INCH {
                ("walk_fast", 3)
            } else if distance < 1024. * INCH {
                ("walk", 3)
            } else {
                ("walk_slow", 3)
            };
            let clip = format!("ai_zombie_jetgun_{cycle}_v{}", 1 + entity.to_bits() % count);
            if zombie.tank_animation.as_deref() != Some(&clip) {
                let Some(skeleton) = game
                    .content
                    .enemies
                    .iter()
                    .find(|e| e.id == zombie.definition)
                    .and_then(|e| e.presentation.as_ref())
                else {
                    continue;
                };
                let Some(index) = game.content.animations.iter().position(|a| {
                    &a.skeleton == skeleton
                        && a.id.0.rsplit('.').next() == Some(clip.as_str())
                        && a.root_motion.is_some()
                }) else {
                    continue;
                };
                motion.track = Some(index);
                zombie.tank_animation = Some(clip);
                zombie.elapsed = 0.;
            }
        }
        let Some(track) = motion
            .track
            .and_then(|index| game.content.animations[index].root_motion.as_ref())
        else {
            continue;
        };
        let speed = track.loop_displacement(zombie.elapsed, zombie.elapsed + dt)[0].max(0.) / dt;
        let filter = crate::environment::actor_solids([owner, entity].into_iter().chain(&sensors));
        let grounded = spatial
            .cast_shape(
                shape,
                pose.translation,
                Quat::IDENTITY,
                Dir3::NEG_Y,
                &avian3d::prelude::ShapeCastConfig::from_max_distance(0.16),
                &filter,
            )
            .is_some_and(|hit| hit.normal1.y > 0.5);
        motion.vertical = if grounded {
            -0.4
        } else {
            motion.vertical - game.tuning.gravity * dt
        };
        let next = crate::player::slide_character(
            &slide,
            &spatial,
            crate::player::MotionShape {
                collider: shape,
                radius: 14. * INCH,
                step_height: game.tuning.step_height,
                grounded,
            },
            pose.translation,
            forward * speed + Vec3::Y * motion.vertical,
            time.delta(),
            &filter,
        );
        zombie.stunned = zombie.stunned.max(dt * 1.5);
        zombie.elapsed += dt;
        zombie.velocity = next.projected_velocity;
        motion.vertical = next.projected_velocity.y;
        pose.translation = next.position;
        pose.rotation = Quat::from_rotation_y((-forward.z).atan2(forward.x));
    }
}

// Keep the normal damage, scoring and drops. Suppress the ordinary ragdoll
// handoff during the short source clip, which ends at its "jetgunned" note.
fn prepare_grind(
    mut commands: Commands,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    mut victims: Query<(&Grind, &mut crate::combat_effects::Wounds)>,
    children: Query<&Children>,
    rigs: Query<&crate::enemies::ActorRig>,
    tags: Query<&GlobalTransform>,
) {
    for event in deaths.read() {
        let hit = &event.0.impact;
        if let Ok((grind, mut wounds)) = victims.get_mut(hit.target) {
            if is_jet(hit.source.id()) {
                wounds.disintegrated = true;
                let spine = children.get(hit.target).ok().and_then(|children| {
                    children.iter().find_map(|child| {
                        let tag = rigs.get(child).ok()?.socket(hit.target, "j_spinelower")?;
                        Some(tags.get(tag).ok()?.translation())
                    })
                });
                native_fx::emit(
                    &mut commands,
                    "maps/zombie/fx_zmb_tranzit_torso_explo",
                    Transform::from_translation(spine.unwrap_or(grind.start.translation)),
                );
            } else {
                commands.entity(hit.target).remove::<Grind>();
            }
        }
    }
}
fn grind(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut victims: Query<(
        Entity,
        &Grind,
        &mut Zombie,
        &mut Transform,
        &Vitality,
        &mut Visibility,
    )>,
) {
    for (id, effect, mut zombie, mut pose, health, mut visible) in &mut victims {
        if health.state() == LifeState::ActorAlive {
            commands.entity(id).remove::<Grind>();
            continue;
        }
        if zombie.tank_animation.as_deref() != Some(effect.clip.as_str()) {
            zombie.tank_animation = Some(effect.clip.clone());
        }
        let elapsed = zombie.elapsed;
        if elapsed >= effect.at + 0.1 {
            commands.entity(id).try_despawn();
        } else if elapsed >= effect.at {
            *visible = Visibility::Hidden;
            if elapsed - time.delta_secs() < effect.at {
                sound(&mut commands, "evt_jetgun_zmb_grind", effect.muzzle);
            }
        } else {
            *visible = Visibility::Inherited;
            let root = game.content.animations[effect.track]
                .root_motion
                .as_ref()
                .unwrap();
            let displacement = Vec3::from_array(root.translation_at(elapsed));
            let end = Vec3::from_array(root.translation_at(effect.at));
            let fraction = if end.x.abs() > 1e-4 {
                (displacement.x / end.x).clamp(0., 1.)
            } else {
                elapsed / effect.at
            };
            pose.translation = effect.start.translation.lerp(effect.muzzle, fraction)
                + effect.start.rotation * (displacement - end * fraction).with_x(0.);
            pose.rotation = effect.start.rotation;
        }
    }
}

fn loose_parts(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    players: Query<Entity, With<Player>>,
    ground: Query<&world::WorldState>,
    platforms: Query<(), With<crate::movement::platforms::MovingPlatform>>,
    mut pieces: Query<(
        Entity,
        &mut Loose,
        &mut Transform,
        &mut UseSite,
        &mut Visibility,
        &assembly::Part,
    )>,
) {
    let Ok(owner) = players.single() else { return };
    let dt = time.delta_secs();
    for (entity, mut loose, mut pose, mut prompt, mut visibility, part) in &mut pieces {
        loose.age += dt;
        if loose.age > 360.15 || !loose.settled && loose.age > 5. {
            *pose = loose.rest;
            prompt.enabled = true;
            *visibility = Visibility::Inherited;
            if let Some(fire) = loose.fire.take() {
                native_fx::stop(&mut commands, fire);
            }
            commands.entity(entity).remove::<(Loose, Landed)>();
            continue;
        }
        if loose.settled {
            // The six-minute return timer begins after the landing. Each
            // piece burns after 150 ms and flashes during the last six seconds.
            if loose.age >= 0.15 && loose.fire.is_none() {
                loose.fire = Some(native_fx::attach(
                    &mut commands,
                    "env/fire/fx_fire_lava_player_torso",
                    entity,
                    Transform::IDENTITY,
                ));
            }
            if loose.age >= 354.15 {
                let hidden = (loose.age - 354.15) as u32 % 2 == 0;
                visibility.set_if_neq(if hidden {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
            continue;
        }
        prompt.enabled = false;
        loose.velocity.y -= 800. * INCH * dt;
        let step = loose.velocity * dt;
        let Ok(direction) = Dir3::new(step) else {
            continue;
        };
        pose.rotate(Quat::from_scaled_axis(loose.spin * dt));
        if let Some(hit) = spatial.cast_ray(
            pose.translation,
            direction,
            step.length() + 2. * INCH,
            true,
            &crate::environment::solids([owner, entity]),
        ) {
            pose.translation += *direction * hit.distance + hit.normal * 2. * INCH;
            if hit.normal.y > 0.55 && (loose.hits > 0 || loose.velocity.y.abs() < 70. * INCH) {
                if ground.single().is_ok_and(|ground| {
                    !ground.safe_drop(
                        &part.model,
                        pose.translation,
                        platforms.contains(hit.entity),
                    )
                }) {
                    *pose = loose.rest;
                    commands.entity(entity).remove::<Loose>();
                } else {
                    loose.settled = true;
                    loose.age = 0.;
                    commands.entity(entity).insert(Landed);
                }
                prompt.enabled = true;
            } else {
                loose.velocity = loose.velocity.reflect(hit.normal) * 0.35;
                loose.hits += 1;
            }
        } else {
            pose.translation += step
        }
    }
}

fn dials(
    jet: Res<Jet>,
    rigs: Query<(Entity, &Rig)>,
    children: Query<&Children>,
    mut bones: Query<(&Name, &mut Transform)>,
) {
    if !jet.equipped {
        return;
    }
    for (id, rig) in &rigs {
        if !is_jet(&rig.weapon.0) || rig.arms || rig.knife || !rig.ready {
            continue;
        }
        for child in children.iter_descendants(id) {
            let Ok((name, mut pose)) = bones.get_mut(child) else {
                continue;
            };
            match name.as_str() {
                "j_barrel" => pose.rotation = Quat::from_rotation_x(jet.barrel.to_radians()),
                // The needles lie in each joint's YZ plane. Sweep their -Z
                // tips between the end marks painted on the two dial faces.
                "j_dial_left" => {
                    pose.rotation = Quat::from_xyzw(0.9116469, 0.05407868, -0.12738398, 0.38697386)
                        * Quat::from_rotation_x((-50. + 170. * jet.heat / 100.).to_radians())
                }
                "j_dial_right" => {
                    pose.rotation = Quat::from_xyzw(0.9115315, 0.05441478, -0.12814787, 0.38694623)
                        * Quat::from_rotation_x((-60. + 255. * jet.spin).to_radians())
                }
                _ => {}
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Some(jet) = world.get_resource::<Jet>() {
        result["jet"] = serde_json::json!({"equipped":jet.equipped,"heat":jet.heat,"spin":jet.spin,
            "peak_heat":jet.peak_heat,"peak_spin":jet.peak_spin,"barrel_degrees":jet.barrel,
            "firing":jet.firing,"explosions":jet.explosions,"scattered":jet.scattered,
            "pulses":jet.pulses,"dragged":jet.targets,"grinds":jet.grinds,"powerups":jet.pickups});
    }
}
