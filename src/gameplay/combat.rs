//! Local weapon controls, emission handling and hit resolution.
use super::Session;
use crate::{
    assets::GameDefinition,
    audio::SoundSource,
    damage::{DamageQueue, Impact, ImpactSource},
    environment::support::{self, EnvironmentalHit},
    hit_regions::{self, ActorHit, BulletTrace},
    native_fx::{
        self,
        shooting::{Shot, ShotPlatforms},
    },
    origins::{DamageCategory, WeaponDefinition, WeaponDelivery, WeaponId},
    player::{Player, TickActions},
    weapons::{self, HitRegion, WeaponEmission, WeaponIntent, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

#[derive(SystemParam)]
pub(crate) struct Traces<'w, 's> {
    query: SpatialQuery<'w, 's>,
    enemies: hit_regions::RayTargets<'w, 's>,
    surfaces: hit_regions::PenetrationSurfaces<'w, 's>,
    armor: Query<'w, 's, &'static crate::combat_effects::Armor>,
    environmental: support::ShootableTargets<'w, 's>,
    triggers: support::DamageTriggerTargets<'w, 's>,
    platforms: ShotPlatforms<'w, 's>,
    effects: Res<'w, native_fx::Catalog>,
    impacts: ResMut<'w, DamageQueue>,
    shots: MessageWriter<'w, Shot>,
    environment_hits: MessageWriter<'w, EnvironmentalHit>,
    ragdoll_hits: MessageWriter<'w, crate::enemies::RagdollBullet>,
}

pub(crate) fn combat(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    actions: Res<TickActions>,
    input: Res<crate::input::GameInput>,
    definition: Res<GameDefinition>,
    mut session: ResMut<Session>,
    mut players: Query<(
        Entity,
        &mut Player,
        &Transform,
        &mut WeaponInventory,
        &crate::equipment::GrenadeInventory,
        &crate::mines::MineInventory,
        &crate::equipment::TacticalInventory,
        Option<&crate::perks::PerkDrinking>,
        &crate::perks::PerkInventory,
        Has<crate::actions::HandReservation>,
        &crate::crafting::BuildableInventory,
        &mut crate::movement::MotionFeedback,
        Has<crate::robots::StompReaction>,
        Has<crate::robots::RobotTransit>,
        Has<crate::tank::TankRescue>,
    )>,
    mut traces: Traces,
    zombies: Query<(), With<crate::enemies::Zombie>>,
    mut denizens: Query<&mut crate::maps::DenizenAttack>,
    mut reloads: MessageWriter<crate::perk_effects::ReloadEvent>,
) {
    let dt = time.delta_secs();
    let Ok((
        entity,
        mut player,
        transform,
        mut inventory,
        grenades,
        mines,
        tactical,
        drinking,
        perks,
        reserved,
        buildables,
        mut feedback,
        stomp,
        robot_transit,
        tank_rescue,
    )) = players.single_mut()
    else {
        return;
    };
    perks.apply_to_weapons(&definition, &mut inventory);
    let suspended = reserved
        || buildables.shield_held
        || stomp
        || robot_transit
        || tank_rescue
        || actions.suspended
        || grenades.busy()
        || mines.busy()
        || tactical.busy()
        || drinking.is_some();
    let sound = |commands: &mut Commands, id: &WeaponId, cue: &str| {
        crate::audio::binding(
            commands,
            &definition,
            &format!("{}.{cue}", id.0),
            SoundSource::attached(entity),
        );
    };
    if input.staff_secondary && !suspended {
        if let Some(weapon) = inventory.definition(&definition.content.weapons)
            && inventory.ads > 0.5
            && weapon
                .attachments
                .get(inventory.attachment())
                .is_some_and(|a| a.ads_fov.len() > 1)
        {
            inventory.toggle_zoom(weapon);
            sound(&mut commands, &weapon.id, "zoom");
        } else {
            inventory.toggle_staff_mode(&definition.content.weapons);
        }
    }
    let scripted_fire = inventory.active().is_some_and(|gun| {
        matches!(
            gun.definition.0.as_str(),
            "weapon.slowgun_zm"
                | "weapon.slowgun_upgraded_zm"
                | "weapon.jetgun_zm"
                | "weapon.jetgun_upgraded_zm"
        )
    });
    // Dual-wield fire reads the raw aim binding even with a Denizen latched.
    let block_fire = scripted_fire || denizens.contains(entity);
    let emissions = inventory.tick(
        dt,
        WeaponIntent {
            suspended,
            sprint: actions.sprint,
            pressed: !block_fire && actions.fire,
            held: !block_fire && actions.fire_held,
            secondary_pressed: !block_fire && actions.secondary_fire,
            secondary_held: !block_fire && actions.secondary_fire_held,
            reload: !block_fire && actions.reload,
            melee: actions.melee,
            cycle: actions.cycle_weapon,
            slot: actions.weapon_slot,
            ads: actions.ads,
        },
        &definition.content.weapons,
    );
    inventory.update_spread(
        &player,
        input.movement != Vec2::ZERO,
        definition.tuning.walk_speed,
        dt,
        &definition.content.weapons,
    );
    let origin = player.eye(transform);
    let rotation = feedback.aim_rotation(&player);
    for emission in emissions {
        let melee = matches!(emission, WeaponEmission::Melee);
        let (weapon_id, weapon, projectile) = match emission {
            WeaponEmission::Ads { weapon, aiming } => {
                sound(
                    &mut commands,
                    &weapon,
                    if aiming { "ads_enter" } else { "ads_leave" },
                );
                continue;
            }
            WeaponEmission::Eject(id) => {
                traces.shots.write(Shot {
                    owner: entity,
                    view_weapon: id.clone(),
                    weapon: id,
                    left: false,
                    origin,
                    end: None,
                    trail: None,
                    muzzle: false,
                    eject: true,
                    last: false,
                });
                continue;
            }
            WeaponEmission::DryFire(id) => {
                sound(&mut commands, &id, "dry_fire");
                continue;
            }
            WeaponEmission::ReloadStarted {
                weapon,
                magazine,
                capacity,
                seconds,
            } => {
                sound(
                    &mut commands,
                    &weapon,
                    if magazine == 0 {
                        "reload_empty"
                    } else {
                        "reload"
                    },
                );
                reloads.write(crate::perk_effects::ReloadEvent {
                    owner: entity,
                    weapon,
                    start: Some((magazine, capacity, seconds)),
                });
                continue;
            }
            WeaponEmission::ReloadCompleted(weapon) => {
                reloads.write(crate::perk_effects::ReloadEvent {
                    owner: entity,
                    weapon,
                    start: None,
                });
                continue;
            }
            WeaponEmission::Shot(id) => {
                let held = inventory
                    .active()
                    .expect("emitted shot has an active weapon");
                let left = held.fires_left(&id);
                // Sally's offhand definition supplies the hand animation with a dummy round.
                let payload = if left && id.0 == "weapon.m1911lh_upgraded_zm" {
                    &held.definition
                } else {
                    &id
                };
                let (index, weapon) = definition
                    .content
                    .weapons
                    .iter()
                    .enumerate()
                    .find(|(_, w)| &w.id == payload)
                    .expect("emitted shot owns a weapon definition");
                session.shots += 1;
                let source = SoundSource::Entity {
                    entity,
                    offset: Vec3::Y * (player.eye_height - player.height * 0.5),
                };
                if inventory.shots_in_run == 1
                    && matches!(
                        weapon.mechanics.fire,
                        crate::origins::content::FirePattern::Burst { .. }
                    )
                {
                    crate::audio::binding(
                        &mut commands,
                        &definition,
                        &format!("{}.start_fire", id.0),
                        source,
                    );
                }
                crate::audio::binding(
                    &mut commands,
                    &definition,
                    &format!(
                        "{}.{}",
                        id.0,
                        if inventory.hand_last_shot(left) {
                            "last_shot"
                        } else {
                            "shot"
                        }
                    ),
                    source,
                );
                let projectile =
                    (weapon.mechanics.delivery == WeaponDelivery::Projectile).then_some(index);
                (id, Some(weapon), projectile)
            }
            WeaponEmission::Melee => {
                if let Ok(mut denizen) = denizens.get_mut(entity) {
                    denizen.struck = true;
                    continue;
                }
                let staff = inventory.melee_definition(&definition.content.weapons);
                let id = staff.map_or_else(|| WeaponId("weapon.knife_zm".into()), |w| w.id.clone());
                if id.0.contains("one_inch_punch") {
                    let start = traces.impacts.0.len();
                    crate::rituals::punch(
                        &traces.enemies,
                        &zombies,
                        &traces.query,
                        &mut traces.impacts,
                        entity,
                        transform.translation,
                        player.yaw,
                        &id,
                    );
                    if let Some(weapon) = staff {
                        let forward = rotation * Vec3::NEG_Z;
                        if let Some(swipe) = &weapon.effects.melee_swipe {
                            let hand = origin + rotation * Vec3::new(0.12, -0.18, -0.48);
                            native_fx::emit(
                                &mut commands,
                                swipe,
                                traces.effects.explosion_pose(hand, forward),
                            );
                        }
                        commands.write_message(crate::actions::Rumble {
                            origin: transform.translation - Vec3::Y * player.height * 0.5,
                            radius: 300. * 0.0254,
                            seconds: 0.5,
                            strength: 0.5,
                        });
                        for hit in &traces.impacts.0[start..] {
                            if let (Some(point), Some(effect)) = (hit.point, &weapon.effects.melee)
                            {
                                native_fx::emit(
                                    &mut commands,
                                    effect,
                                    traces.effects.explosion_pose(point, -forward),
                                );
                            }
                        }
                    }
                    continue;
                }
                let weapon = definition.content.weapon(&id);
                (id, weapon, None)
            }
        };
        let damage = weapon.map_or(definition.tuning.melee_damage, |w| w.damage);
        let pellets = if melee {
            1
        } else {
            weapon.map_or(1, |w| w.mechanics.pellets)
        };
        let direction = Dir3::new(rotation * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z);
        let spread = weapon.map_or(0., |w| inventory.spread_angle(w, player.eye_height));
        if !melee && let Some(weapon) = weapon {
            inventory.shot_spread(weapon);
            let seed = weapons::sample(session.shots as u64);
            feedback.fire(weapon, &inventory, (seed * u32::MAX as f32) as u32);
        }
        let range = weapon.map_or(if melee { 55. * 0.0254 } else { 8192. * 0.0254 }, |w| {
            w.mechanics.range
        });
        if projectile.is_some()
            && let Some(weapon) = weapon
            && weapon.mechanics.weapon_class.as_deref() != Some("grenade")
            && !matches!(
                weapon.mechanics.fire,
                crate::origins::content::FirePattern::Automatic
            )
            && inventory
                .active()
                .is_some_and(|held| held.definition == weapon.id)
        {
            let recoil = -*direction * (64. * 0.0254);
            player.velocity += recoil.with_y(recoil.y.min(0.));
        }
        for pellet in 0..pellets {
            let direction = if melee {
                direction
            } else {
                weapons::spread_direction(
                    rotation,
                    spread,
                    session.shots as u64 * 137 + pellet as u64 * 19,
                )
            };
            let ray = Ray {
                owner: entity,
                origin,
                direction,
                id: &weapon_id,
                weapon,
                inventory: &inventory,
                melee,
                range,
                damage,
            };
            if let Some(index) = projectile {
                let trail = crate::projectiles::spawn(
                    &mut commands,
                    entity,
                    &definition,
                    index,
                    origin,
                    direction,
                );
                if pellet == 0 || trail.is_some() {
                    traces.shots.write(ray.shot(None, trail, pellet == 0));
                }
            } else {
                traces.resolve(&mut commands, &ray, rotation, definition.map, pellet == 0);
            }
        }
    }
}

struct Ray<'a> {
    owner: Entity,
    origin: Vec3,
    direction: Dir3,
    id: &'a WeaponId,
    weapon: Option<&'a WeaponDefinition>,
    inventory: &'a WeaponInventory,
    melee: bool,
    range: f32,
    damage: u32,
}

impl Ray<'_> {
    fn shot(
        &self,
        end: Option<(Vec3, Option<native_fx::shooting::MountedShot>)>,
        trail: Option<Entity>,
        muzzle: bool,
    ) -> Shot {
        let held = self.inventory.active().expect("shot has an active weapon");
        let weapon = self.weapon.expect("shot has a weapon definition");
        let left = held.fires_left(self.id);
        let last = self.inventory.hand_last_shot(left);
        Shot {
            owner: self.owner,
            weapon: weapon.id.clone(),
            view_weapon: held.definition.clone(),
            left,
            origin: self.origin,
            end,
            trail,
            muzzle,
            eject: muzzle && (last || weapon.mechanics.rechamber.is_none()),
            last,
        }
    }

    fn category(&self) -> DamageCategory {
        if self.melee {
            DamageCategory::Melee
        } else {
            self.weapon.map_or(DamageCategory::Bullet, |w| w.category)
        }
    }

    fn environment_hit(&self, target: Entity, point: Vec3, amount: u32) -> EnvironmentalHit {
        EnvironmentalHit {
            target,
            attacker: self.owner,
            weapon: self.id.clone(),
            category: self.category(),
            native_mod: support::weapon_damage_mod(self.weapon, self.melee),
            amount,
            point,
            direction: *self.direction,
        }
    }

    fn damage_at(&self, distance: f32, region: HitRegion) -> u32 {
        if !self.melee
            && let Some(weapon) = self.weapon
        {
            weapons::damage_at(weapon, distance, region)
        } else {
            self.damage
        }
    }
}

impl Traces<'_, '_> {
    fn resolve(
        &mut self,
        commands: &mut Commands,
        ray: &Ray,
        rotation: Quat,
        map: crate::maps::MapId,
        first: bool,
    ) {
        let Ray {
            owner,
            origin,
            direction,
            range,
            weapon,
            ..
        } = *ray;
        let melee_hit;
        let bullet;
        let (hits, trace, copies) = if ray.melee {
            melee_hit = hit_regions::melee(
                &self.enemies,
                &self.query,
                owner,
                origin,
                rotation,
                range,
                weapon.map_or([10. * 0.0254; 2], |w| w.mechanics.melee_extent),
            )
            .map(|hit| (hit, 1.));
            (melee_hit.as_slice(), None, 1)
        } else {
            bullet = hit_regions::penetrating(
                &self.enemies,
                &self.surfaces,
                &self.query,
                owner,
                origin,
                direction,
                range,
                weapon.and_then(|w| w.mechanics.penetration.as_ref()),
            );
            let copies = weapon.map_or(1, |w| ray.inventory.firing.copies(w));
            (bullet.hits.as_slice(), Some(&bullet), copies)
        };
        let environment = support::cast(
            &self.environmental,
            &self.query,
            owner,
            origin,
            direction,
            range,
        );
        let limit = environment.map_or(range, |(_, distance)| distance);
        let contact = trace
            .filter(|_| ray.category() == DamageCategory::Bullet)
            .map(|t| t.first_contact.min(limit));
        let confirmed = contact.filter(|_| map != crate::maps::MapId::Origins);
        let actor_limit = hits.first().map_or(range, |(hit, _)| hit.hit.distance);
        let triggers: Vec<_> = support::trigger_hits(
            &self.triggers,
            confirmed.is_none().then_some(&self.query),
            owner,
            origin,
            direction,
            confirmed.unwrap_or(actor_limit),
        )
        .collect();

        // Double Tap copies the same pellet. All changes to the world are
        // deferred, so reuse its geometry and replay each bullet's events in order.
        for copy in 0..copies {
            if let Some(trace) = trace {
                self.bullet_effects(commands, ray, trace, limit, first && copy == 0);
            }
            if let Some(distance) = contact {
                self.ragdoll_hits.write(crate::enemies::RagdollBullet {
                    weapon: ray.id.clone(),
                    origin,
                    end: origin + *direction * distance,
                });
            }
            for &(target, point) in &triggers {
                self.environment_hits
                    .write(ray.environment_hit(target, point, ray.damage));
            }
            if let Some((target, distance)) = environment
                && (hits.is_empty() || distance < actor_limit)
            {
                self.environment_hits.write(ray.environment_hit(
                    target,
                    origin + *direction * distance,
                    ray.damage_at(distance, HitRegion::Torso),
                ));
                continue;
            }
            for &(hit, attenuation) in hits {
                self.hit_actor(commands, ray, hit, attenuation);
            }
        }
    }

    fn bullet_effects(
        &mut self,
        commands: &mut Commands,
        ray: &Ray,
        trace: &BulletTrace,
        limit: f32,
        muzzle: bool,
    ) {
        let distance = trace.distance.min(limit);
        let mut frame = None;
        for impact in &trace.impacts {
            let travel = ray.origin.distance(impact.point);
            if travel > distance + 0.001 {
                continue;
            }
            let carrier = self.platforms.shared(ray.owner, impact.target);
            if !impact.exit && travel >= distance - 0.001 {
                frame = carrier;
            }
            let surface = if impact.region != HitRegion::None
                && self
                    .armor
                    .get(impact.target)
                    .is_ok_and(|armor| !impact.region.head() || !armor.broken)
            {
                13
            } else {
                impact.surface
            };
            let flags = (u32::from(impact.exit) * 4)
                | u32::from(impact.region.head())
                | (u32::from(surface == 20) * 8);
            if let Some(effect) = ray
                .weapon
                .and_then(|w| self.effects.impact(w.mechanics.impact_type, surface, flags))
            {
                let emitter = native_fx::emit(
                    commands,
                    effect,
                    self.effects.explosion_pose(impact.point, impact.normal),
                );
                if let Some(carrier) = carrier {
                    commands.entity(emitter).insert(carrier);
                }
            }
        }
        let end = ray.origin + *ray.direction * distance;
        self.shots.write(ray.shot(Some((end, frame)), None, muzzle));
    }

    fn hit_actor(&mut self, commands: &mut Commands, ray: &Ray, hit: ActorHit, attenuation: f32) {
        if ray.melee
            && let Some(weapon) = ray.weapon
        {
            let effect = if self.armor.contains(hit.target) {
                &weapon.effects.melee_no_blood
            } else {
                &weapon.effects.melee
            };
            if let Some(effect) = effect {
                native_fx::emit(
                    commands,
                    effect,
                    self.effects.explosion_pose(hit.hit.point, -*ray.direction),
                );
            }
        }
        let damage = ray.damage_at(
            hit.hit.distance / ray.inventory.attachment_range(),
            hit.hit.region,
        );
        self.impacts.0.push(Impact {
            point: Some(hit.hit.point),
            attacker: ray.owner,
            target: hit.target,
            source: ImpactSource::Weapon(ray.id.clone()),
            category: ray.category(),
            region: hit.hit.region,
            amount: (damage as f32 * attenuation).max(1.) as u32,
        });
    }
}

#[test]
fn double_tap_replays_hits_and_trigger_order_but_spends_one_round() {
    use crate::{
        environment::triggers::TriggerShape, equipment::GrenadeInventory, life::Vitality,
        origins::PerkId, perks::PerkInventory, test_support,
    };
    use bevy::ecs::system::RunSystemOnce;

    let mut app = test_support::fixed_physics_app();
    app.update();
    let game = test_support::armed_game();
    let gun = test_support::weapon("weapon.mp40_zm");
    let grenade = test_support::weapon("weapon.frag_grenade_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(gun).unwrap();
    let world = app.world_mut();
    let player = test_support::standing_player(1.8, 1.62);
    let eye = player.eye(&Transform::IDENTITY);
    let shooter = world
        .spawn((
            player,
            Transform::IDENTITY,
            inventory,
            GrenadeInventory::new(grenade.id.clone(), grenade.throwable.as_ref().unwrap()),
            PerkInventory {
                owned: [PerkId("perk.double_tap".into())].into(),
                ..default()
            },
        ))
        .id();
    let target = world
        .spawn((
            Vitality::ordinary_actor(1000, 1000).unwrap(),
            hit_regions::Hitboxes::humanoid(1.8, 0.5),
            Transform::from_translation(eye + Vec3::NEG_Z * 2.),
        ))
        .id();
    let trigger = game
        .environment
        .triggers
        .iter()
        .find(|t| {
            t.source
                .get("classname")
                .is_some_and(|s| s == "trigger_damage")
        })
        .unwrap();
    let mut trigger = trigger.clone();
    trigger.shape = TriggerShape::Cylinder {
        radius: 0.2,
        height: 1.,
    };
    let switches = [0.5, 1.].map(|distance| {
        trigger.position = (eye - Vec3::Y * 0.5 + Vec3::NEG_Z * distance).to_array();
        trigger.spawn(&mut world.commands()).unwrap().id()
    });
    world.flush();
    app.insert_resource(game)
        .insert_resource(test_support::FX.clone())
        .insert_resource(TickActions {
            fire: true,
            fire_held: true,
            ..default()
        })
        .init_resource::<crate::input::GameInput>()
        .init_resource::<Session>()
        .init_resource::<DamageQueue>()
        .add_message::<Shot>()
        .add_message::<crate::enemies::RagdollBullet>()
        .add_message::<EnvironmentalHit>()
        .add_message::<crate::perk_effects::ReloadEvent>();
    let world = app.world_mut();
    world.run_system_once(combat).unwrap();
    let held = world
        .get::<WeaponInventory>(shooter)
        .unwrap()
        .active()
        .unwrap();
    assert_eq!(world.resource::<Session>().shots, 1);
    assert_eq!(held.magazine, gun.magazine - 1);
    let impacts = &world.resource::<DamageQueue>().0;
    assert_eq!(impacts.len(), 2, "bullets must cross the trigger layer");
    assert!(
        impacts
            .iter()
            .all(|hit| hit.attacker == shooter && hit.target == target)
    );
    assert_eq!(impacts[0].amount, impacts[1].amount);
    assert_eq!(impacts[0].point, impacts[1].point);
    let messages = world.resource::<Messages<Shot>>();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        messages
            .iter_current_update_messages()
            .map(|shot| shot.muzzle)
            .collect::<Vec<_>>(),
        [true, false]
    );
    assert_eq!(
        world
            .resource::<Messages<crate::enemies::RagdollBullet>>()
            .len(),
        2
    );
    let triggers = world
        .resource::<Messages<EnvironmentalHit>>()
        .iter_current_update_messages()
        .map(|event| event.target)
        .collect::<Vec<_>>();
    assert_eq!(triggers, switches.repeat(2));
}
