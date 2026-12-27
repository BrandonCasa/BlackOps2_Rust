pub use crate::enemies::Zombie;
pub(crate) use crate::navigation::Navigation;
use crate::{
    GameState,
    assets::GameDefinition,
    audio::{SoundSource, binding},
    environment::support,
    hit_regions as hits,
    native_fx::{self, shooting::Shot},
    origins::content::{DamageCategory, FirePattern, WeaponDelivery},
    perk_effects::ReloadEvent,
    player::{Player, TickActions},
    rounds, session,
    weapons::{self, WeaponEmission, WeaponIntent, WeaponInventory},
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

#[derive(Clone, Eq, PartialEq, Debug, Hash, SystemSet)]
pub enum GameStep {
    Movement,
    Interactions,
    EnemyIntent,
    Combat,
    Damage,
    PlayerLife,
    Rewards,
    Zombies,
    Rounds,
}

#[derive(Component)]
pub struct SessionEntity;
#[derive(Clone, Resource)]
pub struct Session {
    pub difficulty: crate::frontend::Difficulty,
    pub round: u32,
    pub pending: u32,
    pub points: u32,
    pub score: u32,
    pub spent: u64,
    pub headshots: u32,
    pub challenge_headshots: u32,
    pub downs: u32,
    pub spawn_timer: Timer,
    pub intermission: Option<Timer>,
    pub spawn_cursor: usize,
    pub seed: u64,
    pub character: usize,
    pub kills: u32,
    pub shots: u32,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            difficulty: default(),
            round: 1,
            pending: 6,
            points: 500,
            score: 500,
            spent: 0,
            headshots: 0,
            challenge_headshots: 0,
            downs: 0,
            spawn_timer: Timer::from_seconds(1., TimerMode::Once),
            intermission: None,
            spawn_cursor: 0,
            seed: 0xb02,
            character: 0,
            kills: 0,
            shots: 0,
        }
    }
}

impl Session {
    pub fn award(&mut self, points: u32) {
        for value in [&mut self.points, &mut self.score] {
            *value = value.saturating_add(points)
        }
    }
    pub fn random(&mut self) -> u32 {
        use std::num::Wrapping;
        self.seed = (Wrapping(self.seed) * Wrapping(6364136223846793005) + Wrapping(1)).0;
        (self.seed >> 32) as u32
    }
    pub fn spawn_index(&mut self, count: usize) -> Option<usize> {
        (count != 0).then(|| {
            self.spawn_cursor = self.spawn_cursor.wrapping_add(1);
            self.random() as usize % count
        })
    }
}

pub struct GameplayPlugin;
impl Plugin for GameplayPlugin {
    fn build(&self, app: &mut App) {
        use GameStep::*;
        app.add_systems(
            session::SessionTeardown,
            (
                session::clear::<rounds::RoundStarted>,
                session::clear::<rounds::RoundEnding>,
            ),
        )
        .add_systems(
            OnEnter(GameState::StartingSession),
            session::reset::<rounds::Population>.in_set(session::SessionSetup::Prepare),
        )
        .add_plugins(crate::projectiles::ProjectilePlugin)
        .init_resource::<Session>()
        .configure_sets(
            FixedUpdate,
            (
                Movement,
                Interactions,
                EnemyIntent,
                Combat,
                Damage,
                PlayerLife,
                Rewards,
                Zombies,
                Rounds,
            )
                .chain(),
        )
        .add_systems(
            FixedUpdate,
            (
                ApplyDeferred.before(Movement),
                ApplyDeferred.before(EnemyIntent).after(Interactions),
                ApplyDeferred.before(Combat).after(EnemyIntent),
                ApplyDeferred.before(PlayerLife).after(Damage),
                combat.run_if(crate::cheats::weapon_equipped).in_set(Combat),
            )
                .run_if(in_state(GameState::Playing)),
        );
    }
}

pub(crate) fn combat(
    mut cmd: Commands,
    clock: Res<Time<Fixed>>,
    a: Res<TickActions>,
    input: Res<crate::input::GameInput>,
    g: Res<GameDefinition>,
    mut stats: ResMut<Session>,
    mut players: Query<(
        Entity,
        &mut Player,
        &Transform,
        &mut WeaponInventory,
        &crate::equipment::GrenadeInventory,
        &crate::mines::MineInventory,
        &crate::equipment::TacticalInventory,
        Option<&crate::perks::PerkDrinking>,
        &crate::solo_revive::PerkInventory,
        Has<crate::actions::HandReservation>,
        &crate::crafting::BuildableInventory,
        &mut crate::movement::MotionFeedback,
        Has<crate::robots::StompReaction>,
        Has<crate::robots::RobotTransit>,
        Has<crate::tank::TankRescue>,
    )>,
    (targets, zombies, armor): (
        hits::RayTargets,
        Query<(), With<Zombie>>,
        Query<&crate::combat_effects::Armor>,
    ),
    (mut damage, mut fx, catalog): (
        ResMut<crate::damage::DamageQueue>,
        MessageWriter<Shot>,
        Res<native_fx::Catalog>,
    ),
    space: SpatialQuery,
    mut log: ResMut<hits::HitEvidence>,
    mut shots: ResMut<crate::perks::FiringEvidence>,
    mut reload: MessageWriter<ReloadEvent>,
    (objects, triggers): (support::ShootableTargets, support::DamageTriggerTargets),
    walls: hits::PenetrationSurfaces,
    (mut env, mut bodies): (
        MessageWriter<support::EnvironmentalHit>,
        MessageWriter<crate::enemies::RagdollBullet>,
    ),
) {
    let Ok((
        owner,
        mut p,
        pose,
        mut inv,
        grenades,
        mines,
        tactical,
        drink,
        perks,
        hands,
        gear,
        mut motion,
        stomp,
        robot,
        tank,
    )) = players.single_mut()
    else {
        return;
    };
    let dt = clock.delta_secs();
    let defs = &g.content.weapons;
    let blocked = hands
        || gear.shield_held
        || stomp
        || robot
        || tank
        || a.suspended
        || drink.is_some()
        || grenades.busy()
        || mines.busy()
        || tactical.busy();
    inv.set_reload_duration_scale(
        g.content
            .perks
            .iter()
            .filter(|v| perks.owned.contains(&v.id))
            .filter_map(|v| v.reload_duration_scale)
            .fold(1., f32::min),
    );
    inv.firing = crate::perks::firing_modifiers(perks, &g);
    let sound = |cmd: &mut Commands, id: &str, cue: &str| {
        binding(
            cmd,
            &g,
            &format!("{id}.{cue}"),
            SoundSource::attached(owner),
        );
    };
    if !blocked && input.staff_secondary {
        match inv.definition(defs) {
            Some(w)
                if inv.ads > 0.5
                    && w.attachments
                        .get(inv.attachment())
                        .is_some_and(|v| v.ads_fov.len() > 1) =>
            {
                inv.toggle_zoom(w);
                sound(&mut cmd, &w.id.0, "zoom");
            }
            _ => {
                inv.toggle_staff_mode(defs);
            }
        }
    }
    let normal = !inv.active().is_some_and(|w| {
        matches!(
            w.definition.0.as_str(),
            "weapon.jetgun_zm"
                | "weapon.jetgun_upgraded_zm"
                | "weapon.slowgun_zm"
                | "weapon.slowgun_upgraded_zm"
        )
    });
    let events = inv.tick(
        dt,
        WeaponIntent {
            suspended: blocked,
            sprint: a.sprint,
            pressed: a.fire && normal,
            held: a.fire_held && normal,
            secondary_pressed: a.secondary_fire && normal,
            secondary_held: a.secondary_fire_held && normal,
            reload: a.reload && normal,
            melee: a.melee,
            cycle: a.cycle_weapon,
            slot: a.weapon_slot,
            ads: a.ads,
        },
        defs,
    );
    inv.update_spread(
        &p,
        input.movement != Vec2::ZERO,
        g.tuning.walk_speed,
        dt,
        defs,
    );
    let origin = p.eye(pose);
    let aim = motion.aim_rotation(&p);
    let forward = aim * Vec3::NEG_Z;
    for event in events {
        let melee = matches!(event, WeaponEmission::Melee);
        let id = match event {
            WeaponEmission::Shot(id) => id,
            WeaponEmission::Melee => inv
                .melee_definition(defs)
                .map(|w| w.id.clone())
                .unwrap_or_else(|| crate::origins::WeaponId("weapon.knife_zm".into())),
            WeaponEmission::Ads { weapon, aiming } => {
                sound(
                    &mut cmd,
                    &weapon.0,
                    if aiming { "ads_enter" } else { "ads_leave" },
                );
                continue;
            }
            WeaponEmission::DryFire(w) => {
                sound(&mut cmd, &w.0, "dry_fire");
                continue;
            }
            WeaponEmission::Eject(weapon) => {
                fx.write(Shot {
                    view_weapon: weapon.clone(),
                    owner,
                    weapon,
                    origin,
                    end: None,
                    left: false,
                    last: false,
                    eject: true,
                    muzzle: false,
                });
                continue;
            }
            WeaponEmission::ReloadStarted {
                weapon,
                magazine,
                capacity,
                seconds,
            } => {
                sound(
                    &mut cmd,
                    &weapon.0,
                    if magazine > 0 {
                        "reload"
                    } else {
                        "reload_empty"
                    },
                );
                reload.write(ReloadEvent {
                    owner,
                    weapon,
                    start: Some((magazine, capacity, seconds)),
                });
                continue;
            }
            WeaponEmission::ReloadCompleted(weapon) => {
                reload.write(ReloadEvent {
                    owner,
                    weapon,
                    start: None,
                });
                continue;
            }
        };
        let index = defs.iter().position(|w| w.id == id);
        let def = index.map(|i| &defs[i]);
        if melee && id.0.contains("one_inch_punch") {
            let begin = damage.0.len();
            crate::rituals::punch(
                &targets,
                &zombies,
                &space,
                &mut damage,
                owner,
                pose.translation,
                p.yaw,
                &id,
            );
            if let Some(w) = def {
                if let Some(f) = &w.effects.melee_swipe {
                    native_fx::emit(
                        &mut cmd,
                        f,
                        catalog
                            .explosion_pose(origin + aim * Vec3::new(0.12, -0.18, -0.48), forward),
                    );
                }
                crate::actions::Rumble::explosion(
                    &mut cmd,
                    pose.translation - Vec3::Y * p.height * 0.5,
                    [0.5, 0.5, 300. * 0.0254],
                );
                if let Some(f) = &w.effects.melee {
                    for pos in damage.0[begin..].iter().filter_map(|h| h.point) {
                        native_fx::emit(&mut cmd, f, catalog.explosion_pose(pos, -forward));
                    }
                }
            }
            continue;
        }
        let base = def.map_or(g.tuning.melee_damage, |w| w.damage);
        let range = def.map_or(55. * 0.0254, |w| w.mechanics.range);
        let straight = Dir3::new(forward).unwrap_or(Dir3::NEG_Z);
        let spread = def.map_or(0., |w| inv.spread_angle(w, p.eye_height));
        let (pellets, copies, category) = if melee {
            (1, 1, DamageCategory::Melee)
        } else {
            let w = def.expect("emitted shot owns a weapon definition");
            stats.shots += 1;
            let left = inv.active().is_some_and(|v| v.fires_left(&id));
            let mut report = |cue: &str| {
                binding(
                    &mut cmd,
                    &g,
                    &format!("{}.{cue}", id.0),
                    SoundSource::Entity {
                        entity: owner,
                        offset: Vec3::Y * (p.eye_height - p.height * 0.5),
                    },
                );
            };
            if matches!(w.mechanics.fire, FirePattern::Burst { .. }) && inv.shots_in_run == 1 {
                report("start_fire")
            }
            report(if inv.hand_last_shot(left) {
                "last_shot"
            } else {
                "shot"
            });
            inv.shot_spread(w);
            motion.fire(
                w,
                &inv,
                (weapons::sample(stats.shots as u64) * u32::MAX as f32) as u32,
            );
            let pellets = w.mechanics.pellets;
            let copies = inv.firing.copies(w);
            if shots.shots.len() < 128 {
                shots.shots.push(serde_json::json!({
                    "weapon": id.0, "seconds": clock.elapsed_secs_f64(), "pellets": pellets, "copies": copies,
                    "rays": pellets * copies, "spread": spread, "ads": inv.ads, "prone": p.prone,
                        "crouched": p.crouched,
                    "speed": p.velocity.xz().length(), "interval_scale": inv.firing.interval_scale,
                    "hip_spread_scale": inv.firing.hip_spread_scale
                }));
            }
            if w.mechanics.delivery == WeaponDelivery::Projectile
                && w.mechanics.weapon_class.as_deref() != Some("grenade")
                && !matches!(w.mechanics.fire, FirePattern::Automatic)
                && inv.active().is_some_and(|v| v.definition == id)
            {
                let push = -*straight * (64. * 0.0254);
                p.velocity += push.with_y(push.y.min(0.));
            }
            (pellets, copies, w.category)
        };
        let visual = |end: Option<Vec3>, muzzle: bool| {
            let gun = inv.active().expect("emitted shot has an active weapon");
            let left = gun.fires_left(&id);
            let last = inv.hand_last_shot(left);
            Shot {
                owner,
                origin,
                left,
                last,
                end,
                muzzle,
                view_weapon: gun.definition.clone(),
                weapon: id.clone(),
                eject: muzzle && (last || def.is_none_or(|w| w.mechanics.rechamber.is_none())),
            }
        };
        let native_mod = support::weapon_damage_mod(def, melee);
        for ray in 0..pellets * copies {
            let dir = if melee {
                straight
            } else {
                weapons::spread_direction(
                    aim,
                    spread,
                    137 * stats.shots as u64 + 19 * (ray / copies) as u64,
                )
            };
            if !melee && def.is_some_and(|w| w.mechanics.delivery == WeaponDelivery::Projectile) {
                if ray == 0 {
                    fx.write(visual(None, true));
                }
                crate::projectiles::spawn(&mut cmd, owner, &g, index.unwrap(), origin, dir);
                continue;
            }
            let obj = support::cast(&objects, &space, owner, origin, dir, range);
            let stop = obj.map_or(range, |v| v.1);
            let actors = if melee {
                let extent = def.map_or([10. * 0.0254; 2], |w| w.mechanics.melee_extent);
                hits::melee(&targets, &space, owner, origin, aim, range, extent)
                    .into_iter()
                    .map(|v| (v, 1.))
                    .collect::<Vec<_>>()
            } else {
                let trace = hits::penetrating(
                    &targets,
                    &walls,
                    &space,
                    owner,
                    origin,
                    dir,
                    range,
                    def.and_then(|w| w.mechanics.penetration.as_ref()),
                );
                let length = trace.distance.min(stop);
                for v in trace.impacts {
                    if origin.distance(v.point) > length + 0.001 {
                        continue;
                    }
                    let head = v.region.head();
                    let metal = v
                        .target
                        .is_some_and(|e| armor.get(e).is_ok_and(|a| !head || !a.broken));
                    let surface = if metal { 13 } else { v.surface };
                    let flags = (v.exit as u32) * 4 | head as u32 | ((surface == 20) as u32) * 8;
                    if let Some(f) =
                        catalog.impact(def.unwrap().mechanics.impact_type, surface, flags)
                    {
                        native_fx::emit(&mut cmd, f, catalog.explosion_pose(v.point, v.normal));
                    }
                }
                fx.write(visual(Some(origin + *dir * length), ray == 0));
                trace.hits
            };
            let limit = actors.first().map_or(range, |v| v.0.hit.distance);
            let mut confirmed = None;
            if !melee && matches!(category, DamageCategory::Bullet) {
                let mut len =
                    support::clip_shot(&space, owner, origin, dir, limit, |e| targets.contains(e));
                if obj.is_some() && stop <= len {
                    len = len.min(stop)
                }
                if g.map != crate::maps::MapId::Origins {
                    confirmed = Some(len)
                }
                bodies.write(crate::enemies::RagdollBullet {
                    origin,
                    weapon: id.clone(),
                    end: origin + *dir * len,
                });
            }
            support::trace_damage(
                &triggers,
                confirmed.is_none().then_some(&space),
                &mut env,
                owner,
                &id,
                category,
                native_mod,
                base,
                origin,
                dir,
                confirmed.unwrap_or(limit),
            );
            if let Some((target, d)) = obj
                && (actors.is_empty() || d < limit)
            {
                let amount = if melee {
                    base
                } else {
                    weapons::damage_at(def.unwrap(), d, weapons::HitRegion::Torso)
                };
                env.write(support::EnvironmentalHit {
                    target,
                    attacker: owner,
                    weapon: id.clone(),
                    category,
                    native_mod,
                    amount,
                    point: origin + *dir * d,
                    direction: *dir,
                });
                continue;
            }
            for (v, scale) in actors {
                let h = v.hit;
                let region = h.region;
                let target = v.target;
                if melee && let Some(w) = def {
                    let effect = if armor.contains(target) {
                        &w.effects.melee_no_blood
                    } else {
                        &w.effects.melee
                    };
                    if let Some(f) = effect {
                        native_fx::emit(&mut cmd, f, catalog.explosion_pose(h.point, -*dir));
                    }
                }
                if log.hits.len() < 128 {
                    log.hits.push(serde_json::json!({
                        "target": target.to_bits(),
                        "region": format!("{region:?}"),
                        "distance": h.distance,
                        "point": h.point.to_array(),
                        "melee": melee
                    }));
                }
                let raw = if melee {
                    base
                } else {
                    weapons::damage_at(def.unwrap(), h.distance / inv.attachment_range(), region)
                };
                damage.0.push(crate::damage::Impact {
                    target,
                    attacker: owner,
                    point: Some(h.point),
                    category,
                    region,
                    source: crate::damage::ImpactSource::Weapon(id.clone()),
                    amount: (raw as f32 * scale).max(1.) as u32,
                });
            }
        }
    }
}
