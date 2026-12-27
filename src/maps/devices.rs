//! Deployed buildables. The item that is picked back up retains its remaining life.
use super::{movers::ScriptAnimation, *};
use crate::{
    audio::{self, SoundSource},
    crafting::BuildableInventory,
    damage::{DamageQueue, Impact, ImpactSource},
    environment::player_solids,
    gameplay::{Session, Zombie},
    input::GameInput,
    life::{LifeState, Vitality},
    movement::{Mobility, platforms::MovingPlatform},
    native_fx,
    origins::{DamageCategory, WeaponId},
    player::Player,
    weapons::HitRegion,
};
use avian3d::prelude::{Collider, RigidBody, SpatialQuery};

mod attacks;
mod spring;

pub(super) struct Plugin;

impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Launched>()
            .add_message::<Resonated>()
            .add_systems(
                crate::session::SessionTeardown,
                (
                    crate::session::clear::<Launched>,
                    crate::session::clear::<Resonated>,
                ),
            )
            .add_systems(
                FixedUpdate,
                (
                    follow_platforms
                        .in_set(GameStep::Movement)
                        .after(crate::movement::platforms::SyncPlatforms),
                    (recover, deploy, update_power, advance)
                        .chain()
                        .after(power::outages)
                        .in_set(UseMap),
                    crate::buildables::shield_targets.in_set(GameStep::EnemyIntent),
                    spring::release
                        .after(GameStep::Rewards)
                        .before(GameStep::Zombies),
                    (spring::operate, attacks::operate, attacks::bash)
                        .chain()
                        .in_set(GameStep::Combat),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

const SHIELD_HP: u32 = 2250;

#[derive(Component)]
pub(super) struct Device {
    pub owner: Entity,
    pub recipe: Recipe,
    pub active: bool,
    pub remaining: f32,
    pub activations: u32,
    #[cfg(feature = "dev-tools")]
    passenger_launch: Option<Vec3>,
    pub kills: u32,
    pub paired: bool,
    pub fling_velocity: Option<Vec3>,
    age: f32,
    active_time: f32,
    anim: Phase,
    cooldown: f32,
    sound: Option<Entity>,
    power_level: u8,
    mount: Option<(Entity, Transform)>,
    burst: f32,
    target: Option<Entity>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    Compressing,
    Ready,
    Launching { fast: bool },
    Firing,
    Dying,
}

#[derive(Message)]
pub(super) struct Resonated {
    pub device: Entity,
    pub target: u32,
}

#[derive(Message)]
pub(super) struct Launched {
    pub device: Entity,
    pub actor: Entity,
    pub velocity: Vec3,
}

impl Recipe {
    pub(super) fn model(self) -> &'static str {
        match self {
            Self::Trample => "p6_anim_zm_buildable_tramplesteam",
            Self::Turbine => "p6_anim_zm_buildable_turbine",
            Self::Turret => "p6_anim_zm_buildable_turret",
            Self::Trap => "p6_anim_zm_buildable_etrap",
            Self::Shield => "t6_wpn_zmb_shield_world",
            Self::Resonator => "t6_wpn_zmb_subwoofer",
            Self::Chopper => "t6_wpn_zmb_chopper",
            _ => unreachable!("only deployable recipes have a placed model"),
        }
    }

    pub(super) fn lifetime(self) -> f32 {
        match self {
            Self::Trample => 28.,
            Self::Turbine => 1200.,
            Self::Shield => SHIELD_HP as f32,
            Self::Chopper => 42.,
            Self::Resonator => 45.,
            Self::Trap | Self::Turret => 60.,
            _ => unreachable!(),
        }
    }

    fn powered(self) -> bool {
        matches!(self, Self::Trap | Self::Turret | Self::Resonator)
    }

    pub(super) fn limit(self) -> usize {
        // Solo players can operate the same four stations as a crew.
        if matches!(self, Self::Turbine | Self::Trample) {
            4
        } else {
            1
        }
    }
}

impl Device {
    pub fn fling_ball(
        &mut self,
        commands: &mut Commands,
        animation: &mut ScriptAnimation,
        pose: Transform,
    ) {
        self.stop(commands);
        self.activations += 1;
        self.anim = Phase::Launching { fast: true };
        self.cooldown = motion::wait(14. / 30.);
        animation.play("o_zombie_buildable_tramplesteam_launch", false);
        sound(commands, "zmb_highrise_launcher_launch", pose.translation);
        native_fx::emit(
            commands,
            "maps/zombie_highrise/fx_highrise_trmpl_steam_os",
            pose,
        );
    }

    fn stop(&mut self, commands: &mut Commands) {
        if let Some(entity) = self.sound.take() {
            audio::fade_out(commands, entity, 0.12);
        }
    }

    fn play(&mut self, commands: &mut Commands, alias: &str, entity: Entity) {
        self.stop(commands);
        self.sound = Some(audio::emit_loop(
            commands,
            alias,
            SoundSource::attached(entity),
        ));
    }

    fn hit(&self, queue: &mut DamageQueue, target: Entity, point: Vec3, amount: u32) {
        let (weapon, category, region) = match self.recipe {
            Recipe::Turret => (
                "zombie_bullet_crouch_zm",
                DamageCategory::Bullet,
                HitRegion::Torso,
            ),
            Recipe::Trap => (
                "equip_electrictrap_zm",
                DamageCategory::Lightning,
                HitRegion::None,
            ),
            Recipe::Chopper => (
                "equip_headchopper_zm",
                DamageCategory::Melee,
                HitRegion::Head,
            ),
            Recipe::Resonator => ("equip_subwoofer_zm", DamageCategory::Wind, HitRegion::None),
            Recipe::Trample => ("equip_springpad_zm", DamageCategory::Crush, HitRegion::None),
            _ => return,
        };
        queue.0.push(Impact {
            point: Some(point),
            attacker: self.owner,
            target,
            amount,
            source: ImpactSource::Weapon(WeaponId(format!("weapon.{weapon}"))),
            category,
            region,
        });
    }
}

fn recover(
    mut commands: Commands,
    mut events: MessageReader<Activated>,
    mut devices: Query<(&mut Device, &Transform, Option<&Vitality>)>,
    mut assembly: ResMut<Assembly>,
) {
    for &Activated(entity) in events.read() {
        let Ok((mut device, pose, hp)) = devices.get_mut(entity) else {
            continue;
        };
        if device.anim == Phase::Dying || assembly.equipment.is_some() {
            continue;
        }
        assembly.equipment = Some(device.recipe);
        let life = hp
            .and_then(|v| v.current())
            .map_or(device.remaining, |hp| hp as f32);
        assembly.durability = (life / device.recipe.lifetime()).clamp(0., 1.);
        device.stop(&mut commands);
        sound(&mut commands, "zmb_buildable_pickup", pose.translation);
        commands.entity(entity).despawn();
    }
}

fn deploy(
    mut commands: Commands,
    input: Res<GameInput>,
    game: Res<GameDefinition>,
    assets: Res<AssetServer>,
    spatial: SpatialQuery,
    mut assembly: ResMut<Assembly>,
    mut players: Query<(
        Entity,
        &Transform,
        &Player,
        &Vitality,
        &mut BuildableInventory,
    )>,
    devices: Query<(Entity, &Device, &Transform)>,
    platforms: Query<&Transform, With<MovingPlatform>>,
    lava: Query<&Lava>,
) {
    let Ok((owner, body, player, life, mut inventory)) = players.single_mut() else {
        return;
    };
    let has_shield = assembly.equipment == Some(Recipe::Shield);
    if has_shield && !inventory.owned.contains("riotshield_zm") {
        inventory.shield_health = (assembly.durability * SHIELD_HP as f32).round() as u32;
        inventory.owned.insert("riotshield_zm".into());
        inventory.equipped = Some("riotshield_zm".into());
    }
    if !has_shield || inventory.shield_health == 0 {
        if inventory.owned.remove("riotshield_zm") {
            inventory.shield_held = false;
            inventory.shield_health = 0;
            inventory.equipped = None;
            if has_shield {
                assembly.equipment = None;
                assembly.durability = 0.;
                sound(&mut commands, "wpn_riotshield_zm_destroy", body.translation);
            }
        }
    }
    if !input.buildable || life.state() != LifeState::Standing {
        return;
    }
    let Some(recipe) = assembly.equipment else {
        return;
    };
    if recipe == Recipe::Shield && !(inventory.shield_held && input.use_held) {
        inventory.shield_held = !inventory.shield_held;
        return;
    }
    if !player.grounded {
        return;
    }
    let mut prior = devices
        .iter()
        .filter(|(_, d, _)| d.recipe == recipe && d.owner == owner && d.anim != Phase::Dying);
    if prior.by_ref().count() >= recipe.limit() {
        return;
    }
    let feet = body.translation - Vec3::Y * player.height * 0.5;
    let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
    let aim = Quat::from_rotation_y(player.yaw) * Quat::from_rotation_x(player.pitch) * Vec3::NEG_Z;
    let (surface, point, direction) = if recipe == Recipe::Chopper {
        let eye = player.eye(body);
        let Some(hit) = spatial.cast_ray(
            eye,
            Dir3::new(aim).unwrap(),
            128. * INCH,
            false,
            &player_solids([owner]),
        ) else {
            return;
        };
        if hit.normal.y.abs() > 0.35 {
            return;
        }
        (
            hit.entity,
            eye + aim * hit.distance + hit.normal * 0.02,
            hit.normal.with_y(0.).normalize(),
        )
    } else {
        let start = feet + forward * 48. * INCH + Vec3::Y * 44. * INCH;
        let Some(hit) = spatial.cast_ray(
            start,
            Dir3::NEG_Y,
            72. * INCH,
            false,
            &player_solids([owner]),
        ) else {
            return;
        };
        if hit.normal.y < 0.7 {
            return;
        }
        let ground = start - Vec3::Y * hit.distance;
        let ray = ground + Vec3::Y * 0.25 - player.eye(body);
        if let Ok(dir) = Dir3::new(ray)
            && spatial
                .cast_ray(
                    player.eye(body),
                    dir,
                    ray.length(),
                    false,
                    &player_solids([owner]),
                )
                .is_some()
        {
            return;
        }
        let height = if recipe == Recipe::Shield {
            26. * INCH
        } else {
            0.01
        };
        (hit.entity, ground + Vec3::Y * height, forward)
    };
    if devices
        .iter()
        .any(|(_, _, t)| t.translation.distance_squared(point) < (30. * INCH).powi(2))
    {
        return;
    }
    let pose = Transform::from_translation(point)
        .with_rotation(Quat::from_rotation_y((-direction.z).atan2(direction.x)));
    let mount = platforms.get(surface).ok().map(|platform| {
        (
            surface,
            Transform::from_matrix(platform.to_matrix().inverse() * pose.to_matrix()),
        )
    });
    if lava
        .single()
        .is_ok_and(|lava| !lava.safe_drop(recipe.model(), point, mount.is_some()))
    {
        return;
    }
    let remaining = match recipe {
        Recipe::Shield => inventory.shield_health as f32,
        _ => (recipe.lifetime() * assembly.durability).round(),
    };
    let entity = place(
        &mut commands,
        &game,
        &assets,
        owner,
        recipe,
        pose,
        remaining,
        mount,
    );
    if recipe == Recipe::Shield {
        let collider = game
            .mover_shapes
            .collider(recipe.model(), |_| true)
            .unwrap_or_else(|| Collider::cuboid(0.2, 1.4, 0.8));
        commands.entity(entity).insert((
            crate::buildables::DeployedShield { owner },
            RigidBody::Kinematic,
            collider,
            Vitality::ordinary_actor(inventory.shield_health, SHIELD_HP)
                .expect("shield durability"),
        ));
        inventory.shield_held = false;
        inventory.shield_health = 0;
        inventory.deployed_shield = Some(entity);
    }
    assembly.equipment = None;
    assembly.durability = 0.;
}

pub(super) fn place(
    commands: &mut Commands,
    game: &GameDefinition,
    assets: &AssetServer,
    owner: Entity,
    recipe: Recipe,
    pose: Transform,
    remaining: f32,
    mount: Option<(Entity, Transform)>,
) -> Entity {
    let entity = prop(commands, game, assets, recipe.model(), pose);
    let mut site = UseSite::new(format!("recover {}", recipe.title()));
    site.offset.y = match recipe {
        Recipe::Shield | Recipe::Chopper => 0.,
        Recipe::Trample => 10. * INCH,
        _ => 24. * INCH,
    };
    let mut animation = ScriptAnimation::default();
    let (anim, cooldown) = if recipe == Recipe::Trample {
        animation.play("o_zombie_buildable_tramplesteam_reset", false);
        (Phase::Compressing, motion::wait(239. / 30.))
    } else {
        (Phase::Idle, 0.)
    };
    let mut device = Device {
        owner,
        recipe,
        active: false,
        remaining,
        activations: 0,
        #[cfg(feature = "dev-tools")]
        passenger_launch: None,
        kills: 0,
        paired: false,
        fling_velocity: None,
        age: 0.,
        active_time: 0.,
        anim,
        cooldown,
        sound: None,
        power_level: 0,
        mount,
        burst: 0.,
        target: None,
    };
    if recipe == Recipe::Trample {
        device.play(commands, "zmb_highrise_launcher_reset_loop", entity);
    }
    commands.entity(entity).insert((device, site, animation));
    entity
}

fn follow_platforms(
    mut devices: Query<(&Device, &mut Transform), Without<MovingPlatform>>,
    platforms: Query<&Transform, With<MovingPlatform>>,
) {
    for (d, mut pose) in &mut devices {
        if let Some((id, mount)) = d.mount
            && let Ok(platform) = platforms.get(id)
        {
            *pose = platform.mul_transform(mount);
        }
    }
}

fn update_power(
    time: Res<Time<Fixed>>,
    mut power: ResMut<Power>,
    mut devices: Query<(&mut Device, &Transform)>,
    perks: Query<&Transform, With<crate::perks::PerkMachine>>,
) {
    let mut turbines = Vec::new();
    let mut loads = Vec::new();
    for (device, t) in &devices {
        if device.anim == Phase::Dying || power.disabled(t.translation) {
            continue;
        }
        if device.recipe == Recipe::Turbine && device.remaining > 0. {
            turbines.push(t.translation);
        } else if device.recipe.powered() {
            loads.push((t.translation, 10.));
        }
    }
    if !power.on {
        loads.extend(perks.iter().map(|p| (p.translation, 1.)));
    }
    if power.turbines != turbines {
        power.turbines = turbines;
    }
    let radius = (335. * INCH).powi(2);
    for (mut device, t) in &mut devices {
        if device.recipe != Recipe::Turbine
            || device.anim == Phase::Dying
            || power.disabled(t.translation)
        {
            continue;
        }
        let mut load = 1.;
        for &(point, cost) in &loads {
            if point.distance_squared(t.translation) <= radius {
                let count = power
                    .turbines
                    .iter()
                    .filter(|a| a.distance_squared(point) <= radius)
                    .count();
                load += cost / count.max(1) as f32;
            }
        }
        device.remaining -= time.delta_secs() * load;
    }
}

fn advance(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    power: Res<Power>,
    assembly: Res<Assembly>,
    mut devices: Query<(
        Entity,
        &Transform,
        &mut Device,
        &mut UseSite,
        &mut ScriptAnimation,
        Option<&Vitality>,
    )>,
) {
    let dt = time.delta_secs();
    for (e, t, mut d, mut site, mut animation, hp) in &mut devices {
        let p = t.translation;
        d.age += dt;
        d.cooldown -= dt;
        if d.anim == Phase::Dying {
            if d.cooldown <= 0. {
                commands.entity(e).despawn();
            }
            continue;
        }
        if let Some(hp) = hp {
            d.remaining = hp.current().unwrap_or_default() as f32;
        }
        if d.remaining <= 0. {
            d.stop(&mut commands);
            d.anim = Phase::Dying;
            d.cooldown = 0.;
            d.active = false;
            site.enabled = false;
            if d.recipe == Recipe::Turbine {
                animation.play("o_zombie_buildable_turbine_death", false);
                d.cooldown = motion::wait(80. / 30.);
                sound(&mut commands, "zmb_turbine_explo", p);
            }
            if matches!(d.recipe, Recipe::Turbine | Recipe::Resonator) {
                native_fx::emit(
                    &mut commands,
                    "maps/zombie/fx_zmb_tranzit_turbine_explo",
                    *t,
                );
            }
            continue;
        }
        site.enabled = !d.paired && assembly.equipment.is_none();
        let active = !power.disabled(p) && (!d.recipe.powered() || power.supplied(p));
        if active != d.active {
            d.active = active;
            d.active_time = 0.;
            if !active {
                d.stop(&mut commands);
            }
            match (d.recipe, active) {
                (Recipe::Turbine, true) => d.play(&mut commands, "zmb_turbine_loop", e),
                (Recipe::Turbine, false) => {
                    d.power_level = 0;
                    animation.play("o_zombie_buildable_turbine_death", false);
                }
                (Recipe::Trap, true) => {
                    sound(&mut commands, "wpn_zmb_electrap_start", p);
                    d.play(&mut commands, "wpn_zmb_electrap_loop", e);
                    native_fx::attach(
                        &mut commands,
                        "maps/zombie/fx_zmb_tranzit_electric_trap_on",
                        e,
                        Transform::IDENTITY,
                    );
                }
                (Recipe::Trap, false) => sound(&mut commands, "wpn_zmb_electrap_stop", p),
                (Recipe::Turret, true) => {
                    sound(&mut commands, "wpn_zmb_turret_start", p);
                    d.play(&mut commands, "wpn_zmb_turret_loop", e);
                }
                (Recipe::Turret, false) => sound(&mut commands, "wpn_zmb_turret_stop", p),
                (Recipe::Resonator, true) => d.cooldown = 2.,
                _ => {}
            }
        }
        if d.active {
            d.active_time += dt;
            if d.recipe == Recipe::Turbine {
                let (level, clip, effect) = if d.remaining < 200. {
                    (
                        1,
                        "o_zombie_buildable_turbine_neardeath",
                        "maps/zombie/fx_zmb_tranzit_wind_turbine_low",
                    )
                } else if d.remaining < 600. {
                    (
                        2,
                        "o_zombie_buildable_turbine_halfpower",
                        "maps/zombie/fx_zmb_tranzit_wind_turbine_med",
                    )
                } else {
                    (
                        4,
                        "o_zombie_buildable_turbine_fullpower",
                        "maps/zombie/fx_zmb_tranzit_wind_turbine_on",
                    )
                };
                if d.power_level != level {
                    d.power_level = level;
                    animation.play(clip, true);
                    native_fx::attach(&mut commands, effect, e, Transform::IDENTITY);
                }
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let devices=world.query::<(Entity,&Device,&Transform,&UseSite)>().iter(world).map(|(e,d,t,s)|json!({
        "entity":e.to_bits(),"recipe":d.recipe,"position":t.translation,"direction":t.rotation*Vec3::X,
        "active":d.active,"remaining":d.remaining,"phase":format!("{:?}",d.anim),"cooldown":d.cooldown,
        "activations":d.activations,"kills":d.kills,"recoverable":s.enabled,
        "passenger_launch":d.passenger_launch,
        "mounted":d.mount.map(|(id,_)|id.to_bits())})).collect::<Vec<_>>();
    result["devices"] = json!(devices);
}
