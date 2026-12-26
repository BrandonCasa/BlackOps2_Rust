use super::*;
use crate::{
    actions::Rumble,
    life::{LifeState, Vitality},
    movement::MotionFeedback,
    origins::WeaponId,
    player::TickActions,
    powerups::Pickup,
    presentation::Rig,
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
const SPIN_RATE: f32 = 55.;
const OVERHEAT_RATE: f32 = 17.;
const COOLING_RATE: f32 = 1.;
const DRAG_RANGE: f32 = 2048. * INCH;
const GRIND_RANGE: f32 = 128. * INCH;

#[derive(Resource, Default)]
pub(super) struct Jet {
    pub equipped: bool,
    pub heat: f32,
    pub exploded: bool,
    pub explosions: u32,
    pub firing: bool,
    spin: f32,
    barrel: f32,
    tick: f32,
    smoke: f32,
    engine: Option<Entity>,
    effect: Option<Entity>,
    vortex: Option<Entity>,
    muzzle: Vec3,
    direction: Vec3,
    targets: u32,
    grinds: u32,
    pulses: u32,
    pickups: u32,
    scattered: u32,
}

#[derive(Component)]
struct Loose {
    velocity: Vec3,
    age: f32,
    hits: u8,
    settled: bool,
    spin: Vec3,
    rest: Transform,
}

#[derive(Component)]
struct Drag {
    goal: Vec3,
    speed: f32,
    left: f32,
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
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &MotionFeedback,
        &mut WeaponInventory,
        &Vitality,
    )>,
    mut queue: ResMut<DamageQueue>,
    mut vortices: Query<&mut Transform, (With<Vortex>, Without<Player>)>,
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
    if held && jet.engine.is_none() {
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
    jet.smoke = (jet.smoke - dt).max(0.);
    if jet.equipped {
        let aim = look.aim_rotation(player);
        jet.direction = aim * Vec3::NEG_Z;
        jet.muzzle = player.eye(pose) + aim * Vec3::new(0., -4.309, -25.618) * INCH;
        jet.spin = (jet.spin + if held { dt / SPIN_UP } else { -dt / SPIN_DOWN }).clamp(0., 1.);
        jet.barrel = (jet.barrel + jet.spin * SPIN_RATE * dt) % std::f32::consts::TAU;
        if jet.heat > 75. && jet.smoke <= 0. {
            native_fx::emit(
                &mut commands,
                "weapon/jet_gun/fx_jetgun_overheat",
                Transform::from_translation(jet.muzzle),
            );
            jet.smoke = 5.;
        }
    } else {
        jet.spin = 0.;
    }
    if jet.heat >= 100. && held && inventory.deposit_active().is_ok() {
        jet.exploded = true;
        jet.explosions += 1;
        jet.spin = 0.;
        jet.heat = 0.;
        jet.smoke = 0.;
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
            let rest = game
                .sites
                .iter()
                .find(|s| s.id == part.source)
                .map_or(*pose, |s| s.pose);
            let e = assembly::spawn_part(
                &mut commands,
                &server,
                &game,
                part,
                Transform::from_translation(point),
            );
            commands.entity(e).insert(Loose {
                velocity,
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
        let effect = native_fx::emit(
            &mut commands,
            "weapon/jet_gun/fx_jetgun_on_view",
            Transform::from_translation(jet.muzzle)
                .with_rotation(Quat::from_rotation_arc(Vec3::X, jet.direction)),
        );
        commands.entity(effect).insert(Vortex);
        jet.vortex = Some(effect);
        jet.tick = 0.;
    }
    if jet.firing
        && let Some(vortex) = jet.vortex
        && let Ok(mut target) = vortices.get_mut(vortex)
    {
        target.translation = jet.muzzle;
        target.rotation = Quat::from_rotation_arc(Vec3::X, jet.direction);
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
        if let Some(vortex) = jet.vortex.take() {
            native_fx::stop(&mut commands, vortex)
        }
    }
}
#[derive(Component)]
struct Vortex;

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
    spatial: SpatialQuery,
    players: Query<Entity, With<Player>>,
    mut zombies: Query<
        (
            Entity,
            &Transform,
            &Vitality,
            &mut Zombie,
            Option<&mut Drag>,
        ),
        Without<Pickup>,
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
    let Ok(owner) = players.single() else { return };
    let muzzle = jet.muzzle;
    let forward = jet.direction;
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
        .filter_map(|(enemy, pose, health, _, _)| {
            let sq = pose.translation.distance_squared(muzzle);
            (health.state() == LifeState::ActorAlive && sq < DRAG_RANGE.powi(2))
                .then_some((enemy, sq))
        })
        .collect();
    selected.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
    for (enemy, _) in selected.into_iter().take(3) {
        let Ok((_, pose, health, mut zombie, drag)) = zombies.get_mut(enemy) else {
            continue;
        };
        let center = pose.translation + Vec3::Y * 34. * INCH;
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
            sound(&mut commands, "evt_jetgun_zmb_grind", muzzle);
            native_fx::emit(
                &mut commands,
                "weapon/jet_gun/fx_jetgun_kill",
                Transform::from_translation(center).with_rotation(rotation),
            );
            native_fx::emit(
                &mut commands,
                "weapon/jet_gun/fx_jetgun_kill_view",
                Transform::from_translation(muzzle).with_rotation(rotation),
            );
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
            let (motion, speed) =
                if distance < 256. * INCH || zombie.gait == crate::rounds::Gait::Sprint {
                    ("sprint", 245.)
                } else if distance < 512. * INCH {
                    ("walk_fast", 185.)
                } else if distance < 1024. * INCH {
                    ("walk", 125.)
                } else {
                    ("walk_slow", 80.)
                };
            let clip = format!("ai_zombie_jetgun_{motion}_v{}", 1 + enemy.to_bits() % 3);
            if zombie.tank_animation.as_deref() != Some(&clip) {
                zombie.tank_animation = Some(clip);
                zombie.elapsed = 0.;
            }
            let next = Drag {
                goal: muzzle,
                speed: speed * INCH,
                left: 0.3,
            };
            if let Some(mut drag) = drag {
                *drag = next;
            } else {
                commands.entity(enemy).insert(next);
                jet.targets += 1;
            }
        }
    }
}

fn drag(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    jet: Res<Jet>,
    spatial: SpatialQuery,
    players: Query<Entity, With<Player>>,
    mut enemies: Query<(Entity, &mut Zombie, &mut Transform, &mut Drag, &Vitality)>,
) {
    let Ok(owner) = players.single() else { return };
    let dt = time.delta_secs();
    for (entity, mut zombie, mut pose, mut motion, life) in &mut enemies {
        motion.left -= dt;
        if motion.left <= 0. || !jet.firing || life.state() != LifeState::ActorAlive {
            if zombie
                .tank_animation
                .as_deref()
                .is_some_and(|s| s.starts_with("ai_zombie_jetgun_"))
            {
                zombie.tank_animation = None;
            }
            commands.entity(entity).remove::<Drag>();
            continue;
        }
        let delta = motion.goal - (pose.translation + Vec3::Y * 34. * INCH);
        let forward = delta.with_y(0.).normalize_or_zero();
        let step = forward * motion.speed * dt;
        if line_of_sight(
            &spatial,
            pose.translation + Vec3::Y * 0.8,
            pose.translation + step + Vec3::Y * 0.8,
            &[owner, entity],
        ) {
            zombie.stunned = zombie.stunned.max(dt * 1.5);
            zombie.velocity = step / dt;
            pose.translation += step;
            pose.rotation = Quat::from_rotation_y((-forward.z).atan2(forward.x));
        }
    }
}

fn loose_parts(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    players: Query<Entity, With<Player>>,
    mut pieces: Query<(Entity, &mut Loose, &mut Transform, &mut UseSite)>,
) {
    let Ok(owner) = players.single() else { return };
    let dt = time.delta_secs();
    for (entity, mut loose, mut pose, mut prompt) in &mut pieces {
        loose.age += dt;
        if loose.age > 360. || !loose.settled && loose.age > 5. {
            *pose = loose.rest;
            prompt.enabled = true;
            commands.entity(entity).remove::<Loose>();
            continue;
        }
        if loose.settled {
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
                loose.settled = true;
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
                "j_barrel" => pose.rotation = Quat::from_rotation_x(jet.barrel),
                "j_dial_left" => {
                    pose.rotation = Quat::from_xyzw(0.9116469, 0.05407868, -0.12738398, 0.38697386)
                        * Quat::from_rotation_z(4.7 * jet.heat / 100.)
                }
                "j_dial_right" => {
                    pose.rotation = Quat::from_xyzw(0.9115315, 0.05441478, -0.12814787, 0.38694623)
                        * Quat::from_rotation_z(4.7 * jet.spin)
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
            "firing":jet.firing,"explosions":jet.explosions,"scattered":jet.scattered,
            "pulses":jet.pulses,"dragged":jet.targets,"grinds":jet.grinds,"powerups":jet.pickups});
    }
}
