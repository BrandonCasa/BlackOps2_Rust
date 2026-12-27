use crate::{
    GameState,
    assets::GameDefinition,
    audio::{SoundSource, emit},
    damage::{DamageQueue, Impact, ImpactSource},
    enemies::Zombie,
    gameplay::{GameStep, SessionEntity},
    life::{LifeState, Vitality},
    native_fx,
    origins::{DamageCategory, PerkId, WeaponId},
    player::Player,
    solo_revive::PerkInventory,
    weapons::{HitRegion, WeaponInventory},
};
use bevy::prelude::*;
use serde_json::json;

#[derive(serde::Deserialize, Clone)]
pub struct DiveDefinition {
    pub radius: f32,
    pub damage: [u32; 2],
    pub minimum_drop: f32,
}

#[derive(serde::Deserialize, Clone)]
pub struct CherryDefinition {
    pub radius: [f32; 2],
    pub damage: [u32; 2],
    pub cooldown_extra: f32,
    pub stun_seconds: f32,
}

#[derive(Default, Component)]
pub struct CherryState {
    pub consecutive: u32,
    pub cooldown: f32,
    locks: std::collections::BTreeSet<WeaponId>,
    fx: Option<(Entity, f32)>,
}

#[derive(Clone, Message)]
pub struct ReloadEvent {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub start: Option<(u32, u32, f32)>,
}

#[derive(Default, Resource)]
pub struct EffectEvidence {
    pub events: Vec<serde_json::Value>,
}

impl EffectEvidence {
    pub fn record(&mut self, event: serde_json::Value) {
        if self.events.len() < 128 {
            self.events.push(event)
        }
    }
}

#[derive(Component)]
struct ArcHit {
    hit: Impact,
    delay: f32,
    duration: f32,
}
pub struct PerkEffectsPlugin;

impl Plugin for PerkEffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EffectEvidence>()
            .add_message::<ReloadEvent>()
            .add_systems(
                crate::session::SessionTeardown,
                crate::session::clear::<ReloadEvent>,
            )
            .add_systems(
                FixedUpdate,
                (
                    landing.before(crate::equipment::resolve_blasts),
                    (decay, discharge, arcs)
                        .chain()
                        .after(crate::gameplay::combat),
                )
                    .in_set(GameStep::Combat)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

impl CherryState {
    fn stop(&mut self, cmd: &mut Commands) {
        if let Some((e, _)) = self.fx.take() {
            native_fx::stop(cmd, e);
        }
    }
}

fn decay(
    mut cmd: Commands,
    clock: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut log: ResMut<EffectEvidence>,
    mut q: Query<(
        Entity,
        &Vitality,
        &WeaponInventory,
        &PerkInventory,
        &mut CherryState,
    )>,
) {
    let dt = clock.delta_secs();
    for (id, h, w, p, mut s) in &mut q {
        if h.state() != LifeState::Standing
            || !game
                .content
                .perks
                .iter()
                .any(|v| p.owned.contains(&v.id) && v.cherry.is_some())
        {
            s.stop(&mut cmd);
            *s = default();
            continue;
        }
        if let Some((_, t)) = &mut s.fx {
            *t -= dt;
            if *t <= 0. {
                s.stop(&mut cmd)
            }
        }
        s.locks
            .retain(|g| w.owned().any(|(_, slot)| slot.definition == *g));
        if s.cooldown <= 0. {
            continue;
        }
        s.cooldown = (s.cooldown - dt).max(0.);
        if s.cooldown == 0. {
            s.consecutive = 0;
            log.record(json!({"owner":id.to_bits(),"event":"cherry_cooldown_reset"}))
        }
    }
}

fn discharge(
    mut cmd: Commands,
    clock: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut log: ResMut<EffectEvidence>,
    mut reloads: MessageReader<ReloadEvent>,
    mut q: Query<(
        &Vitality,
        &WeaponInventory,
        &PerkInventory,
        &mut CherryState,
        &Player,
        &Transform,
    )>,
    actors: Query<(Entity, &Vitality, &Transform), With<Zombie>>,
) {
    for r in reloads.read() {
        let Ok((h, w, p, mut s, player, pose)) = q.get_mut(r.owner) else {
            continue;
        };
        let gun = game
            .content
            .weapons
            .iter()
            .find(|g| g.dual_weapon.as_ref() == Some(&r.weapon))
            .map(|g| &g.id)
            .unwrap_or(&r.weapon);
        let Some((loaded, size, seconds)) = r.start else {
            if [false, true]
                .into_iter()
                .all(|side| w.hand_reload_timing(side).is_none())
            {
                s.locks.remove(gun);
            }
            continue;
        };
        if h.state() != LifeState::Standing {
            continue;
        }
        let Some((id, c)) = game
            .content
            .perks
            .iter()
            .filter(|v| p.owned.contains(&v.id))
            .find_map(|v| Some((&v.id, v.cherry.as_ref()?)))
        else {
            continue;
        };
        if !s.locks.insert(gun.clone()) {
            log.record(json!({"weapon":gun.0,"event":"cherry_reload_blocked"}));
            continue;
        }
        let f = (loaded as f32 / size.max(1) as f32).min(1.);
        let scale = |[lo, hi]: [f32; 2]| hi + f * (lo - hi);
        let radius = scale(c.radius);
        let amount = scale(c.damage.map(|n| n as f32)).round() as u32;
        s.cooldown = c.cooldown_extra + seconds;
        s.consecutive = s.consecutive.saturating_add(1);
        let cap = match s.consecutive {
            1 => None,
            2..=4 => Some(32usize >> s.consecutive),
            _ => Some(0),
        };
        let offset = Vec3::NEG_Y * (player.height * 0.5);
        let origin = pose.translation + offset;
        let mut hits = Vec::new();
        for (e, v, t) in &actors {
            if v.state() != LifeState::ActorAlive {
                continue;
            }
            let d = (t.translation - Vec3::Y * 0.85).distance_squared(origin);
            if d <= radius * radius {
                hits.push((d, e))
            }
        }
        hits.sort_unstable_by(|(x, a), (y, b)| x.total_cmp(y).then(a.to_bits().cmp(&b.to_bits())));
        hits.truncate(cap.unwrap_or(usize::MAX));
        log.record(json!({
            "event": "cherry_discharge",
            "damage": amount,
            "radius": radius,
            "fraction": f,
            "weapon": gun.0,
            "targets": hits.len(),
            "limit": cap,
            "cooldown": s.cooldown,
            "consecutive": s.consecutive
        }));
        for (i, (_, target)) in hits.into_iter().enumerate() {
            cmd.spawn((
                SessionEntity,
                ArcHit {
                    delay: clock.delta_secs() + 0.1 * (i + 1) as f32,
                    duration: c.stun_seconds,
                    hit: Impact {
                        attacker: r.owner,
                        target,
                        amount,
                        point: None,
                        region: HitRegion::Torso,
                        category: DamageCategory::Lightning,
                        source: ImpactSource::Perk(id.clone()),
                    },
                },
            ));
        }
        if cap == Some(0) {
            continue;
        }
        emit(
            &mut cmd,
            "zmb_cherry_explode",
            SoundSource::World(pose.translation),
        );
        s.stop(&mut cmd);
        let path = match f {
            x if x < 0.33 => "maps/zombie_alcatraz/fx_alcatraz_electric_cherry_lg",
            x if x < 0.67 => "maps/zombie_alcatraz/fx_alcatraz_electric_cherry_player",
            _ => "maps/zombie_alcatraz/fx_alcatraz_electric_cherry_sm",
        };
        s.fx = Some((
            native_fx::attach(&mut cmd, path, r.owner, Transform::from_translation(offset)),
            1.,
        ));
    }
}

fn arcs(
    mut cmd: Commands,
    clock: Res<Time<Fixed>>,
    mut q: Query<(Entity, &mut ArcHit)>,
    owners: Query<(&PerkInventory, &Vitality)>,
    mut actors: Query<(&mut Zombie, &Vitality)>,
    mut damage: ResMut<DamageQueue>,
    mut log: ResMut<EffectEvidence>,
) {
    for (e, mut a) in &mut q {
        a.delay -= clock.delta_secs();
        let hit = &a.hit;
        let valid = owners.get(hit.attacker).is_ok_and(|(p, v)| {
            v.state() == LifeState::Standing
                && matches!(&hit.source,ImpactSource::Perk(id) if
                            p.owned.contains(id))
        });
        if valid && a.delay > 1e-5 {
            continue;
        }
        cmd.entity(e).despawn();
        if !valid {
            continue;
        }
        let Ok((mut z, h)) = actors.get_mut(hit.target) else {
            continue;
        };
        if h.state() != LifeState::ActorAlive {
            continue;
        }
        if h.current().unwrap_or_default() > hit.amount {
            z.stunned = a.duration.max(z.stunned);
            damage.0.retain(|i| {
                i.attacker != hit.target || !matches!(i.source, ImpactSource::Enemy(_))
            });
        }
        damage.0.push(hit.clone());
        log.record(json!({
            "event": "cherry_impact",
            "amount": hit.amount,
            "target": hit.target.to_bits(),
            "stunned": z.stunned
        }));
    }
}

fn landing(
    mut cmd: Commands,
    game: Res<GameDefinition>,
    session: Res<crate::session::SessionId>,
    mut events: MessageReader<crate::movement::Landing>,
    players: Query<(&PerkInventory, &Vitality), With<Player>>,
    mut log: ResMut<EffectEvidence>,
    mut damage: ResMut<DamageQueue>,
    mut blasts: ResMut<crate::equipment::BlastQueue>,
) {
    for l in events.read() {
        let owner = l.owner;
        let Ok((p, h)) = players.get(owner) else {
            continue;
        };
        if h.state() != LifeState::Standing {
            continue;
        }
        let pct = l.damage_percent;
        if pct != 0 {
            let amount = fall_damage(h.maximum(), pct);
            emit(
                &mut cmd,
                "fly_land_damage_plr",
                SoundSource::attached(owner),
            );
            damage.0.push(Impact {
                attacker: owner,
                target: owner,
                point: None,
                amount,
                region: HitRegion::Torso,
                category: DamageCategory::Environmental,
                source: ImpactSource::Fall,
            });
            log.record(json!({
                "event": "fall_impact",
                "amount": amount,
                "percent": pct,
                "speed": l.speed,
                "diving": l.diving,
                "height": l.height,
                "impact_height": l.impact_height
            }));
        }
        if !l.diving {
            continue;
        }
        for v in &game.content.perks {
            let (Some(d), Some(b)) = (&v.dive, &v.drink) else {
                continue;
            };
            if !p.owned.contains(&v.id) || l.height < d.minimum_drop {
                continue;
            }
            emit(
                &mut cmd,
                "zmb_phdflop_explo",
                SoundSource::World(l.position),
            );
            native_fx::emit(
                &mut cmd,
                "maps/zombie/fx_zmb_phdflopper_exp",
                Transform::from_translation(l.position),
            );
            blasts.0.push(crate::equipment::BlastRequest {
                owner,
                session: *session,
                definition: b.bottle.clone(),
                center: l.position + 0.15 * Vec3::Y,
                radius: d.radius,
                inner_radius: 0.,
                outer_damage: d.damage[0],
                inner_damage: d.damage[1],
                source: None,
                player_damage: None,
                category: None,
                direction: None,
            });
            log.record(json!({
                "event": "dive_explosion",
                "damage": d.damage,
                "radius": d.radius,
                "height": l.height
            }));
        }
    }
}

fn fall_damage(maximum: u32, percent: u32) -> u32 {
    let percent = if percent == 100 { 110 } else { percent };
    (u64::from(maximum) * u64::from(percent) / 100) as u32
}

#[test]
fn electric_cherry_uses_the_reloading_hands_magazine_but_blocks_both_hands() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let root = std::path::Path::new("gameplay/origins");
    let mut game: GameDefinition = crate::origins::read(&root.join("game.json"));
    let Catalog { weapons } = crate::origins::read(&root.join("weapons.json"));
    game.content.weapons = weapons;
    let right = game
        .content
        .weapons
        .iter()
        .find(|w| w.id.0 == "weapon.fivesevendw_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(right).unwrap();
    let mut app = App::new();
    app.add_message::<ReloadEvent>()
        .init_resource::<Time<Fixed>>()
        .init_resource::<EffectEvidence>()
        .add_systems(Update, discharge);
    let owner = app
        .world_mut()
        .spawn((
            Player {
                yaw: 0.,
                pitch: 0.,
                velocity: Vec3::ZERO,
                height: 1.8,
                grounded: true,
                crouched: false,
                prone: false,
                eye_height: 1.6,
            },
            Transform::default(),
            Vitality::human(
                100,
                100,
                1,
                crate::life::PlayerLethalPolicy::SoloOrLastEligiblePlayer,
            )
            .unwrap(),
            PerkInventory {
                owned: [PerkId("perk.electric_cherry".into())].into(),
                ..default()
            },
            inventory,
        ))
        .id();
    for weapon in [right.dual_weapon.clone().unwrap(), right.id.clone()] {
        app.world_mut().write_message(ReloadEvent {
            owner,
            weapon,
            start: Some((0, right.magazine, 1.)),
        });
    }
    app.insert_resource(game).update();
    let events = &app.world().resource::<EffectEvidence>().events;
    assert_eq!(events[0]["fraction"], 0.);
    assert_eq!(events[0]["damage"], 1045);
    assert_eq!(events[1]["event"], "cherry_reload_blocked");
}

#[test]
fn landing_damage_truncates_only_after_scaling_maximum_health() {
    for percent in 1..100 {
        assert_eq!(fall_damage(100, percent), percent);
        assert_eq!(fall_damage(250, percent), 5 * percent / 2);
    }
    assert_eq!(fall_damage(100, 100), 110);
    assert_eq!(fall_damage(250, 100), 275);
}
