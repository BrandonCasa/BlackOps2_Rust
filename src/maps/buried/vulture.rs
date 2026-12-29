//! Vulture Aid. Stink carriers are chosen when they emerge, even before
//! anyone owns the perk. Ammo and money roll on qualifying kills instead.
use super::*;
use crate::{
    access::{ZONE_SENSOR_LAYER, ZoneSensor},
    audio::{self, SoundSource},
    damage::EnemyDeath,
    enemies::{ActorRig, EnemyGoal},
    gameplay::Zombie,
    interactions::Usable,
    life::{LifeState, Vitality},
    origins::InteractionAction,
    perks::PerkInventory,
    powerups::{Pickup, PowerupEffects},
    stations::{Station, Stations},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use std::collections::VecDeque;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Aid>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (emerge, drops, collect, fumes, evade, highlights)
                    .chain()
                    .after(GameStep::Rewards)
                    .before(GameStep::Zombies)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Resource, Default)]
pub(super) struct Aid {
    exits: Vec<(String, Vec3)>,
    cooldown: f32,
    next_scan: f32,
    next_meter: f32,
    next_highlights: f32,
    disease: u8,
    inside: bool,
    pub(super) active: bool,
    effect: Option<Entity>,
    network: VecDeque<f32>,
    money: u32,
    ammo: u32,
    escapes: u32,
    spawned: u32,
}

#[derive(Component, Default)]
struct Carrier {
    stink: bool,
    trail: f32,
    sound: Option<Entity>,
    eye: Option<Entity>,
}

#[derive(Component)]
pub(super) struct Cloud {
    pub(super) left: f32,
    particles: f32,
    sound: Option<Entity>,
}

#[derive(Component)]
struct Bonus {
    ammo: bool,
    left: f32,
    check: f32,
    effect: Entity,
    sound: Entity,
}

#[derive(Component)]
struct Flee;

#[derive(Component)]
struct Glow {
    effect: Entity,
    name: &'static str,
}

fn setup(game: Res<GameDefinition>, mut aid: ResMut<Aid>) {
    *aid = Aid {
        cooldown: 12.,
        exits: game
            .sites
            .iter()
            .filter(|s| s.get("script_noteworthy") == "dog_location")
            .map(|s| {
                let zone = s.get("targetname").trim_end_matches("_spawners");
                (zone.replacen("zone_", "zone.", 1), s.pose.translation)
            })
            .collect(),
        ..default()
    }
}

fn emerge(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    mut aid: ResMut<Aid>,
    players: Query<(&PerkInventory, &Vitality), With<Player>>,
    newcomers: Query<
        (Entity, &Zombie, &Vitality),
        (
            Without<ghosts::Ghost>,
            Without<Carrier>,
            Without<ColliderDisabled>,
        ),
    >,
    carriers: Query<&Carrier>,
    clouds: Query<&Cloud>,
) {
    aid.active = players.single().is_ok_and(|(perks, life)| {
        life.state() == LifeState::Standing && perks.owned.iter().any(|p| p.0 == "perk.vulture_aid")
    });
    aid.cooldown -= time.delta_secs();
    for (e, zombie, life) in &newcomers {
        if life.state() != LifeState::ActorAlive || !zombie.completed_emerging() {
            continue;
        }
        let stink = aid.cooldown < 0.
            && session.random() % 100 < 50
            && carriers.iter().filter(|c| c.stink).count() + clouds.iter().count() < 4;
        if stink {
            aid.cooldown = 12.;
        }
        commands.entity(e).insert(Carrier { stink, ..default() });
    }
}

fn drops(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut aid: ResMut<Aid>,
    mut deaths: MessageReader<EnemyDeath>,
    spatial: SpatialQuery,
    access: Res<ZoneAccess>,
    zones: Query<&ZoneSensor>,
    players: Query<(), With<Player>>,
    actors: Query<
        (&Transform, &Collider, Option<&Carrier>),
        (With<Zombie>, Without<ghosts::Ghost>),
    >,
    bonuses: Query<&Bonus>,
) {
    let now = time.elapsed_secs();
    while aid.network.front().is_some_and(|expiry| *expiry <= now) {
        aid.network.pop_front();
    }
    let mut available = 20usize.saturating_sub(bonuses.iter().count());
    let filter = SpatialQueryFilter::from_mask(ZONE_SENSOR_LAYER);
    for death in deaths.read() {
        let hit = &death.0.impact;
        let Ok((pose, collider, carrier)) = actors.get(hit.target) else {
            continue;
        };
        let point = pose.translation - Vec3::Y * 36. * INCH;
        let transform = Transform::from_translation(point);
        if let Some(carrier) = carrier {
            if let Some(sound) = carrier.sound {
                audio::fade_out(&mut commands, sound, 0.1);
            }
            if let Some(eye) = carrier.eye {
                native_fx::stop(&mut commands, eye);
            }
            commands.entity(hit.target).remove::<Carrier>();
            if carrier.stink {
                commands.spawn((
                    SessionEntity,
                    transform,
                    Cloud {
                        left: 16.,
                        particles: 0.,
                        sound: None,
                    },
                ));
                if aid.active {
                    aid.network.push_back(now + 0.25);
                }
                continue;
            }
        }
        if !aid.active
            || !players.contains(hit.attacker)
            || available == 0
            || aid.network.len() >= 5
            || session.random() % 100 <= 35
            || !crate::environment::any_overlap(
                &spatial,
                collider,
                pose.translation,
                pose.rotation,
                &filter,
                |e| {
                    zones
                        .get(e)
                        .is_ok_and(|zone| access.reachable.contains(&zone.zone))
                },
            )
        {
            continue;
        }
        aid.network.push_back(now + 0.25);
        available -= 1;
        aid.spawned += 1;
        let ammo = session.random() % 66 < 33;
        let model = if ammo {
            "p6_zm_perk_vulture_ammo"
        } else {
            "p6_zm_perk_vulture_points"
        };
        let pose = Transform::from_translation(point + Vec3::Y * 15. * INCH);
        let entity = prop(&mut commands, &game, &server, model, pose);
        let effect = native_fx::attach(
            &mut commands,
            "misc/fx_zombie_powerup_vulture",
            entity,
            Transform::IDENTITY,
        );
        sound(&mut commands, "zmb_vulture_drop_spawn", pose.translation);
        let sound = audio::emit_loop(
            &mut commands,
            "zmb_vulture_drop_loop",
            SoundSource::World(pose.translation),
        );
        commands.entity(entity).insert(Bonus {
            ammo,
            left: 12.,
            check: 0.05,
            effect,
            sound,
        });
    }
}

fn collect(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    effects: Res<PowerupEffects>,
    mut aid: ResMut<Aid>,
    mut gun: ResMut<paralyzer::Gun>,
    mut players: Query<(Entity, &Player, &Transform, &mut WeaponInventory)>,
    mut drops: Query<(Entity, &Transform, &mut Bonus, &mut Visibility)>,
) {
    let Ok((owner, player, pose, mut inventory)) = players.single_mut() else {
        return;
    };
    let point = feet(player, pose);
    let dt = time.delta_secs();
    for (entity, pose, mut bonus, mut visible) in &mut drops {
        bonus.left -= dt;
        bonus.check -= dt;
        let pickup = aid.active
            && bonus.check <= 0.
            && point.distance_squared(pose.translation) < (32. * INCH).powi(2);
        if !pickup && aid.active && bonus.left > 0. {
            if bonus.check <= 0. {
                bonus.check += 0.15;
            }
            // Blink schedule at the original 20 Hz script cadence.
            let tick = ((12. - bonus.left) * 20.) as u32;
            let show = match tick {
                0..120 => true,
                120..160 => !(tick / 10).is_multiple_of(2),
                160..200 => !(tick / 5).is_multiple_of(2),
                _ => !(tick / 2).is_multiple_of(2),
            };
            visible.set_if_neq(if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            continue;
        }
        native_fx::stop(&mut commands, bonus.effect);
        audio::fade_out(&mut commands, bonus.sound, 0.1);
        commands.entity(entity).despawn();
        if !pickup {
            continue;
        }
        native_fx::emit(&mut commands, "misc/fx_zombie_powerup_grab", *pose);
        sound(&mut commands, "zmb_vulture_drop_pickup", pose.translation);
        let alias = if bonus.ammo {
            if let Some(def) = inventory.definition(&game.content.weapons) {
                if def.id.0.starts_with("weapon.slowgun_") {
                    aid.ammo += gun.refund(1 + session.random() % 2);
                } else if def.reserve > 0
                    && !def.id.0.starts_with("weapon.time_bomb_")
                    && !def.id.0.starts_with("weapon.equip_")
                    && let Some(mut stock) = inventory.ammo_snapshot(def)
                {
                    let add = (def.reserve as f32 * 0.025 * session.fraction()) as u32;
                    let amount = add.max(1).min(def.reserve.saturating_sub(stock.reserve));
                    stock.reserve += amount;
                    aid.ammo += amount;
                    inventory.restore_received(def, &stock);
                }
            }
            "zmb_vulture_drop_pickup_ammo"
        } else {
            let amount = 5 * (1 + session.random() % 4) * effects.multiplier();
            session.award(amount);
            aid.money += amount;
            "zmb_vulture_drop_pickup_money"
        };
        audio::emit(&mut commands, alias, SoundSource::attached(owner));
    }
}

fn fumes(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut aid: ResMut<Aid>,
    mut session: ResMut<Session>,
    mut vision: ResMut<BuriedVision>,
    players: Query<(Entity, &Player, &Transform)>,
    rigs: Query<&ActorRig>,
    mut actors: Query<(Entity, &Transform, &Vitality, &mut Carrier)>,
    mut clouds: Query<(Entity, &Transform, &mut Cloud)>,
) {
    let Ok((owner, player, pose)) = players.single() else {
        return;
    };
    let foot = feet(player, pose);
    let dt = time.delta_secs();
    for (entity, pose, life, mut carrier) in &mut actors {
        if !aid.active || life.state() != LifeState::ActorAlive {
            if let Some(sound) = carrier.sound.take() {
                audio::fade_out(&mut commands, sound, 0.1);
            }
            if let Some(eye) = carrier.eye.take() {
                native_fx::stop(&mut commands, eye);
            }
            if life.state() != LifeState::ActorAlive {
                commands.entity(entity).remove::<Carrier>();
            }
            continue;
        }
        if carrier.eye.is_none()
            && let Some(eye) = rigs.iter().find_map(|r| r.joint(entity, "j_eyeball_le"))
        {
            carrier.eye = Some(native_fx::attach(
                &mut commands,
                "misc/fx_zombie_eye_vulture",
                eye,
                Transform::IDENTITY,
            ));
        }
        if !carrier.stink {
            continue;
        }
        if carrier.sound.is_none() {
            carrier.sound = Some(audio::emit_loop(
                &mut commands,
                "zmb_vulture_stink_loop",
                SoundSource::attached(entity),
            ));
        }
        carrier.trail -= dt;
        if carrier.trail <= 0. {
            carrier.trail += 0.1;
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zm_vulture_perk_stink_trail",
                Transform::from_translation(pose.translation - Vec3::Y * 36. * INCH),
            );
        }
    }
    let mut inside = false;
    for (e, t, mut cloud) in &mut clouds {
        cloud.left -= dt;
        if cloud.left < -4. {
            commands.entity(e).despawn();
            continue;
        }
        if cloud.left <= 0. || !aid.active {
            if let Some(sound) = cloud.sound.take() {
                audio::fade_out(&mut commands, sound, 0.1);
            }
            continue;
        }
        if cloud.sound.is_none() {
            cloud.sound = Some(audio::emit_loop(
                &mut commands,
                "zmb_vulture_stink_loop",
                SoundSource::World(t.translation),
            ));
        }
        cloud.particles -= dt;
        if cloud.particles <= 0. {
            cloud.particles += 0.125;
            native_fx::emit(&mut commands, "maps/zombie/fx_zm_vulture_perk_stink", *t);
        }
        inside |= foot.distance_squared(t.translation) < (70. * INCH).powi(2);
    }
    aid.next_scan -= dt;
    aid.next_meter -= dt;
    if aid.next_scan <= 0. || !aid.active {
        aid.next_scan = if aid.active {
            0.05 * (5 + session.random() % 6) as f32
        } else {
            0.
        };
        if inside != aid.inside {
            aid.inside = inside;
            aid.next_meter = 0.;
            if inside {
                aid.escapes += 1;
                audio::emit(
                    &mut commands,
                    "zmb_vulture_stink_player_start",
                    SoundSource::attached(owner),
                );
                aid.effect = Some(audio::emit_loop(
                    &mut commands,
                    "zmb_vulture_stink_player_loop",
                    SoundSource::attached(owner),
                ));
            } else {
                if let Some(sound) = aid.effect.take() {
                    audio::fade_out(&mut commands, sound, 0.1);
                }
                audio::emit(
                    &mut commands,
                    "zmb_vulture_stink_player_stop",
                    SoundSource::attached(owner),
                );
            }
        }
    }
    if !aid.active {
        aid.disease = 0;
    } else if aid.next_meter <= 0. {
        aid.next_meter = 0.25;
        aid.disease = if aid.inside {
            (aid.disease + 1).min(31)
        } else {
            aid.disease.saturating_sub(2)
        };
    }
    vision.stink = aid.disease as f32 / 31.;
}

fn evade(
    mut commands: Commands,
    aid: Res<Aid>,
    access: Res<ZoneAccess>,
    players: Query<&Transform, With<Player>>,
    actors: Query<(Entity, &Transform, &Vitality, Has<Flee>, Has<EnemyGoal>), With<Carrier>>,
    strays: Query<Entity, (With<Flee>, Without<Carrier>)>,
) {
    for e in &strays {
        commands.entity(e).remove::<(EnemyGoal, Flee)>();
    }
    let Ok(player) = players.single() else { return };
    for (e, pose, h, fleeing, other) in &actors {
        if fleeing {
            if aid.disease == 0 {
                commands.entity(e).remove::<(EnemyGoal, Flee)>();
            }
            continue;
        }
        if aid.disease == 0 || other || h.state() != LifeState::ActorAlive {
            continue;
        }
        let towards = (player.translation - pose.translation).normalize_or_zero();
        let score = |point: Vec3| towards.dot(point - pose.translation);
        let target = aid
            .exits
            .iter()
            .filter(|(_, p)| p.distance_squared(player.translation) > (600. * INCH).powi(2))
            .filter(|(zone, _)| access.active.iter().any(|z| z.0 == *zone))
            .min_by(|a, b| score(a.1).total_cmp(&score(b.1)))
            .map(|p| p.1)
            .unwrap_or(pose.translation - towards * 600. * INCH);
        commands.entity(e).insert((
            Flee,
            EnemyGoal {
                position: target,
                face: target - towards,
                radius: 0.55,
            },
        ));
    }
}

fn highlights(
    mut commands: Commands,
    mut aid: ResMut<Aid>,
    time: Res<Time<Fixed>>,
    stations: Res<Stations>,
    effects: Res<PowerupEffects>,
    objects: Query<
        (
            Entity,
            Option<&Usable>,
            Option<&Station>,
            Has<town::Wall>,
            Has<Pickup>,
            Option<&Glow>,
        ),
        Or<(
            With<Usable>,
            With<Station>,
            With<town::Wall>,
            With<Pickup>,
            With<Glow>,
        )>,
    >,
) {
    aid.next_highlights -= time.delta_secs();
    if aid.next_highlights > 0. {
        return;
    }
    aid.next_highlights = 0.1;
    for (e, usable, station, question, pickup, glow) in &objects {
        let desired = if !aid.active {
            None
        } else if question {
            Some("maps/zombie/fx_zm_vulture_glow_question")
        } else if pickup {
            Some("maps/zombie/fx_zm_vulture_glow_powerup")
        } else if let Some(station) = station {
            match station {
                Station::PackAPunch => Some("maps/zombie/fx_zm_vulture_glow_pap"),
                Station::Box(index) if *index == stations.normal_box || effects.fire_sale > 0. => {
                    Some("maps/zombie/fx_zm_vulture_glow_mystery_box")
                }
                _ => None,
            }
        } else {
            match usable.map(|u| &u.source.action) {
                Some(InteractionAction::Weapon { .. }) => {
                    Some("maps/zombie/fx_zm_vulture_wallbuy_rifle")
                }
                Some(InteractionAction::Perk { perk }) => match perk.0.as_str() {
                    "perk.speed_cola" => Some("maps/zombie/fx_zm_vulture_glow_speed"),
                    "perk.double_tap" => Some("maps/zombie/fx_zm_vulture_glow_dbltap"),
                    "perk.juggernog" => Some("maps/zombie/fx_zm_vulture_glow_jugg"),
                    "perk.mule_kick" => Some("maps/zombie/fx_zm_vulture_glow_mule"),
                    "perk.quick_revive" => Some("maps/zombie/fx_zm_vulture_glow_revive"),
                    "perk.stamin_up" => Some("maps/zombie/fx_zm_vulture_glow_marathon"),
                    "perk.vulture_aid" => Some("maps/zombie/fx_zm_vulture_glow_vulture"),
                    _ => None,
                },
                _ => None,
            }
        };
        if desired == glow.map(|g| g.name) {
            continue;
        }
        if let Some(old) = glow {
            native_fx::stop(&mut commands, old.effect);
            commands.entity(e).remove::<Glow>();
        }
        if let Some(name) = desired {
            let effect = native_fx::attach(&mut commands, name, e, Transform::IDENTITY);
            commands.entity(e).insert(Glow { effect, name });
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let drops: Vec<_> = world
        .query::<(&Transform, &Bonus)>()
        .iter(world)
        .map(|(pose, bonus)| {
            serde_json::json!({
        "position":pose.translation,"ammo":bonus.ammo,"left":bonus.left})
        })
        .collect();
    let clouds: Vec<_> = world
        .query::<(&Transform, &Cloud)>()
        .iter(world)
        .filter(|(_, c)| c.left > 0.)
        .map(|(pose, c)| serde_json::json!({"position":pose.translation,"left":c.left}))
        .collect();
    let marked: Vec<_> = world
        .query::<(Entity, &Carrier)>()
        .iter(world)
        .filter_map(|(e, c)| c.stink.then_some(e.to_bits()))
        .collect();
    let glows = world.query::<&Glow>().iter(world).count();
    if let Some(aid) = world.get_resource::<Aid>() {
        result["vulture"] = serde_json::json!({"active":aid.active,"money":aid.money,"ammo":aid.ammo,
            "disease":aid.disease,"escapes":aid.escapes,"spawned":aid.spawned,"drops":drops,
            "stink":clouds,"marked":marked,"glows":glows});
    }
}
