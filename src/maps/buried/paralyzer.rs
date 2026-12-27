//! The Paralyzer fires pulses into a finite cylinder. Its victims have
//! independent script clocks for the slow ramp, damage and recovery.
use super::*;
use crate::{
    audio::{self, SoundSource},
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    enemies::{ActorRig, ScriptRate},
    gameplay::Zombie,
    life::{LifeState, Vitality},
    movement::{Mobility, MotionFeedback},
    native_fx::shooting::{Shot, viewmodel_fx},
    origins::DamageCategory,
    player::TickActions,
    powerups::PowerupEffects,
    presentation::{ContinuousFire, Rig},
    weapons::HitRegion,
};
use avian3d::prelude::SpatialQuery;
use std::collections::VecDeque;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gun>()
            .add_message::<Amplified>()
            .add_systems(
                crate::session::SessionTeardown,
                crate::session::clear::<Amplified>,
            )
            .add_systems(
                OnEnter(GameState::StartingSession),
                crate::session::reset::<Gun>.in_set(SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                (
                    flight
                        .in_set(GameStep::Movement)
                        .before(crate::player::move_player),
                    (fire, ramp, extra_damage)
                        .chain()
                        .after(GameStep::Combat)
                        .before(GameStep::Damage),
                    disintegrate.in_set(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

const RANGE: f32 = 660. * INCH;
const RADIUS: f32 = 48. * INCH;
const NORMAL: &str = "weapon.slowgun_zm";
const UPGRADED: &str = "weapon.slowgun_upgraded_zm";

#[derive(Component)]
pub(super) struct Amplifier;
#[derive(Message)]
pub(super) struct Amplified(pub Entity);

#[derive(Resource, Default)]
pub(super) struct Gun {
    heat: f32,
    blocked: bool,
    next: f32,
    cache: f32,
    beam: Option<Entity>,
    counter: Option<Counter>,
    targets: Vec<Entity>,
    bursts: VecDeque<(Transform, Option<Transform>, bool)>,
    burst_delay: f32,
    descent: f32,
    view_sizzle: f32,
    flying: bool,
    pulses: u32,
    kills: u32,
}

struct Counter {
    sound: Entity,
    digit: u8,
    wait: f32,
}

impl Gun {
    fn update_counter(&mut self, commands: &mut Commands, owner: Option<Entity>, dt: f32) {
        let Some(owner) = owner else {
            if let Some(counter) = self.counter.take() {
                audio::fade_out(commands, counter.sound, 0.05);
            }
            return;
        };
        let counter = self.counter.get_or_insert_with(|| Counter {
            sound: audio::emit_loop(commands, "fly_paralyzer_loop", SoundSource::attached(owner)),
            digit: 0,
            wait: 0.,
        });
        counter.wait -= dt;
        if counter.wait <= 0. {
            counter.wait += 0.05;
            let digit = self.heat as u8 % 10;
            if digit != counter.digit {
                audio::emit(
                    commands,
                    "wpn_paralyzer_counter_tick",
                    SoundSource::attached(owner),
                );
                counter.digit = digit;
            }
        }
    }

    pub(super) fn snapshot_heat(&self) -> (f32, bool) {
        (self.heat, self.blocked)
    }

    pub(super) fn restore_heat(&mut self, snapshot: (f32, bool)) {
        (self.heat, self.blocked) = snapshot;
    }

    pub(super) fn refund(&mut self, amount: u32) -> u32 {
        let before = self.heat;
        self.heat = (before - amount as f32).max(0.);
        (before - self.heat).ceil() as u32
    }
}

#[derive(Component)]
struct Slowing {
    left: f32,
    desired: f32,
    rate: f32,
    wait: f32,
    multiplier: f32,
    damage: f32,
    score: f32,
    upgraded: bool,
    sizzle_wait: f32,
    sizzle_bone: &'static str,
    sound: Entity,
}

impl Slowing {
    fn begin(commands: &mut Commands, owner: Entity, upgraded: bool) -> Self {
        Self {
            left: 0.,
            desired: 1.,
            rate: 1.,
            wait: 0.,
            multiplier: 1.,
            damage: 0.,
            score: 0.,
            upgraded,
            sizzle_wait: 0.,
            sizzle_bone: "",
            sound: audio::emit_loop(
                commands,
                "wpn_paralyzer_slowed_loop",
                SoundSource::attached(owner),
            ),
        }
    }
    fn pulse(&mut self, ghost: bool) {
        self.left = if ghost {
            self.left.max(0.3) + 0.1
        } else {
            self.left.max(0.2) + 0.3
        };
        self.desired = if self.desired > 0.3 {
            self.desired - 0.2
        } else {
            0.05
        };
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.score = (self.score - dt).max(0.);
        self.wait -= dt;
        if self.wait > 0.00001 {
            return true;
        }
        if self.left <= 0.00001 {
            return false;
        }
        let recovering = (1. - (self.left * 10. + 0.0001).floor() * 0.2).max(0.);
        self.desired = self.desired.max(recovering);
        let change = (self.desired - self.rate).clamp(-0.2, 0.2);
        self.rate = (self.rate + change).clamp(0.05, 1.);
        if change > 0. {
            self.multiplier = 1.;
        }
        let delay = if change < 0. { 0.25 } else { 0.1 };
        self.wait += delay;
        self.left -= delay;
        true
    }
    fn stop(&self, commands: &mut Commands) {
        audio::fade_out(commands, self.sound, 0.1);
    }
}

// Both hit effects are one-shot bursts on a client script clock, independent
// of the variable-speed movement and animation ramp.
fn sizzle_due(wait: &mut f32, dt: f32) -> bool {
    let due = *wait <= 0.00001;
    if due {
        *wait += 0.1;
    }
    *wait -= dt;
    due
}

#[test]
fn paralyzer_sizzle_repeats_through_the_quarter_second_flight_window() {
    let mut wait = 0.;
    let frames: Vec<_> = (0..15)
        .filter(|_| sizzle_due(&mut wait, 1. / 60.))
        .collect();
    assert_eq!(frames, [0, 6, 12]);
}

fn joint(
    owner: Entity,
    children: Option<&Children>,
    rigs: &Query<&ActorRig>,
    name: &str,
) -> Option<Entity> {
    children?
        .iter()
        .find_map(|child| rigs.get(child).ok()?.socket(owner, name))
}

fn in_beam(origin: Vec3, direction: Vec3, target: Vec3) -> bool {
    let delta = target - origin;
    let distance = delta.dot(direction);
    distance >= 0.
        && delta.length_squared() <= RANGE * RANGE
        && (delta - direction * distance).length_squared() <= RADIUS * RADIUS
}

fn flight(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut gun: ResMut<Gun>,
    mut players: Query<(Entity, &mut Player, &Transform, &mut Mobility, &Vitality)>,
    rigs: Query<(&Rig, &InheritedVisibility)>,
) {
    let Ok((owner, mut player, pose, mut mobility, hp)) = players.single_mut() else {
        return;
    };
    if gun.descent > 0. {
        if sizzle_due(&mut gun.view_sizzle, time.delta_secs())
            && hp.state() == LifeState::Standing
            && let Some(camera) = rigs.iter().find_map(|(rig, visible)| {
                if visible.get() && matches!(rig.weapon.0.as_str(), NORMAL | UPGRADED) {
                    rig.camera_socket(owner)
                } else {
                    None
                }
            })
        {
            viewmodel_fx(
                &mut commands,
                "weapon/paralyzer/fx_paralyzer_hit_noharm_view",
                camera,
                [0.; 3],
                1.,
            );
        }
        gun.descent = (gun.descent - time.delta_secs()).max(0.);
        if !player.grounded {
            gun.flying = true;
            player.velocity.y += game.tuning.gravity * time.delta_secs() * 0.95;
            mobility.fall_speed = 0.;
            mobility.fall_origin = feet(&player, pose).y;
            mobility.peak = mobility.fall_origin;
        }
    } else if gun.flying && player.grounded {
        gun.flying = false;
        commands.write_message(crate::actions::Rumble {
            origin: pose.translation,
            radius: 1000. * INCH,
            seconds: 0.15,
            strength: 0.5,
        });
    }
}

fn fire(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    access: Res<ZoneAccess>,
    actions: Res<TickActions>,
    mut gun: ResMut<Gun>,
    mut session: ResMut<Session>,
    mut impacts: ResMut<DamageQueue>,
    effects: Res<PowerupEffects>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    mut shots: MessageWriter<Shot>,
    mut crystal: MessageWriter<Amplified>,
    mut vision: ResMut<BuriedVision>,
    players: Query<(
        Entity,
        &Player,
        &Transform,
        &WeaponInventory,
        &Vitality,
        &MotionFeedback,
    )>,
    mut targets: Query<
        (
            Entity,
            &Transform,
            Option<&Zombie>,
            Option<&Vitality>,
            Option<&mut Slowing>,
            Option<&mut sloth::Sloth>,
            Has<Amplifier>,
        ),
        Or<(With<Zombie>, With<sloth::Sloth>, With<Amplifier>)>,
    >,
) {
    let Ok((owner, player, pose, inventory, hp, feedback)) = players.single() else {
        return;
    };
    let dt = time.delta_secs();
    let weapon = inventory
        .definition(&game.content.weapons)
        .filter(|w| matches!(w.id.0.as_str(), NORMAL | UPGRADED));
    let equipped = weapon.is_some() && hp.state() == LifeState::Standing;
    gun.update_counter(&mut commands, equipped.then_some(owner), dt);
    let firing = equipped
        && !gun.blocked
        && inventory.fire_ready()
        && !actions.suspended
        && !actions.sprint
        && (actions.fire_held || actions.fire);
    gun.next = (gun.next - dt).max(0.);
    gun.cache -= dt;
    if !firing {
        if let Some(looping) = gun.beam.take() {
            commands.entity(owner).remove::<ContinuousFire>();
            audio::fade_out(&mut commands, looping, 0.1);
            audio::emit(
                &mut commands,
                "wpn_paralyzer_fire_stop_plr",
                SoundSource::attached(owner),
            );
        }
        if equipped && gun.blocked && actions.fire {
            audio::emit(
                &mut commands,
                "wpn_paralyzer_dryfire_plr",
                SoundSource::attached(owner),
            );
        }
        gun.heat = (gun.heat - 3. * dt).max(0.);
        if gun.heat <= 87. {
            gun.blocked = false;
        }
        vision.heat = gun.heat;
        vision.overheated = gun.blocked;
        return;
    }
    let weapon = weapon.unwrap();
    let upgraded = weapon.id.0 == UPGRADED;
    if gun.beam.is_none() {
        commands
            .entity(owner)
            .insert(ContinuousFire(weapon.id.clone()));
        audio::emit(
            &mut commands,
            "wpn_paralyzer_fire_start_plr",
            SoundSource::attached(owner),
        );
        gun.beam = Some(audio::emit_loop(
            &mut commands,
            "wpn_paralyzer_fire_loop_plr",
            SoundSource::attached(owner),
        ));
    }
    // Native heat integrates elapsed milliseconds and latches until 87.
    gun.heat = (gun.heat + 10. * dt).min(100.);
    if gun.heat >= 100. {
        gun.blocked = true;
    }
    vision.heat = gun.heat;
    vision.overheated = gun.blocked;
    if gun.next > 0.00001 {
        return;
    }
    gun.next += weapon.fire_interval;
    gun.pulses += 1;
    let origin = player.eye(pose);
    let direction = feedback.aim_rotation(player) * Vec3::NEG_Z;
    shots.write(Shot::pulse(
        owner,
        &weapon.id,
        origin,
        origin + direction * RANGE,
    ));
    if -direction.y > 0.8
        && !access.occupied.iter().any(|z| {
            z.0 == "zone.mansion" || z.0 == "zone.start" && feet(player, pose).y < 1222. * INCH
        })
    {
        if gun.descent <= 0. {
            gun.view_sizzle = 0.;
        }
        gun.descent = 0.25;
    }
    if gun.cache <= 0. {
        gun.cache = 0.15;
        gun.targets.clear();
        for (e, t, z, v, _, sloth, crystal) in &mut targets {
            if z.is_some() && !v.is_some_and(|v| v.state() == LifeState::ActorAlive) {
                continue;
            }
            let target = t.translation
                + Vec3::Y
                    * if crystal {
                        30. * INCH
                    } else if sloth.is_some() {
                        36.5 * INCH
                    } else {
                        0.
                    };
            if !in_beam(origin, direction, target) {
                continue;
            }
            let diff = target - origin;
            if let Ok(dir) = Dir3::new(diff)
                && spatial
                    .cast_ray_predicate(
                        origin,
                        dir,
                        diff.length(),
                        true,
                        &crate::environment::solids([owner, e]),
                        &|hit| !sensors.contains(hit),
                    )
                    .is_some()
            {
                continue;
            }
            gun.targets.push(e);
        }
    }
    for &e in &gun.targets {
        let Ok((_, t, z, v, slow, sloth, is_crystal)) = targets.get_mut(e) else {
            continue;
        };
        if is_crystal {
            crystal.write(Amplified(e));
            continue;
        }
        if let Some(mut sloth) = sloth {
            sloth.slowed = sloth.slowed.max(0.3) + 0.3;
            continue;
        }
        let (Some(zombie), Some(h)) = (z, v) else {
            continue;
        };
        if h.state() != LifeState::ActorAlive {
            continue;
        }
        let ghost = zombie.definition.0 == "enemy.ghost";
        let Some(mut slow) = slow else {
            let mut slow = Slowing::begin(&mut commands, e, upgraded);
            slow.pulse(ghost);
            commands.entity(e).insert(slow);
            continue;
        };
        slow.upgraded = upgraded;
        slow.pulse(ghost);
        if ghost {
            continue;
        }
        let insta = effects.insta_kill > 0.;
        if slow.rate > 0.1 && !(insta && slow.rate <= 0.5) {
            slow.multiplier = 1.;
            continue;
        }
        let random = session.random() as f32 / u32::MAX as f32;
        let mut damage =
            if upgraded { 60. } else { 40. } * (0.667 + random * (1.5 - 0.667)) * slow.multiplier;
        if slow.damage > 47073. {
            damage *= 47073. / slow.damage;
        }
        slow.damage += damage;
        slow.multiplier = (slow.multiplier * 1.15).min(50.);
        let health = h.current().unwrap_or_default();
        let amount = if insta {
            health.saturating_add(666)
        } else {
            damage as u32
        };
        let can_score = slow.score <= 0. && slow.damage < 47073.;
        if can_score {
            slow.score = 0.5;
        }
        let source = if can_score || amount >= health {
            ImpactSource::Status(weapon.id.clone())
        } else {
            ImpactSource::Environment(weapon.id.0.clone())
        };
        impacts.0.push(Impact {
            point: Some(t.translation),
            attacker: owner,
            target: e,
            source,
            category: DamageCategory::Environmental,
            region: HitRegion::None,
            amount,
        });
    }
}

fn ramp(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut victims: Query<(
        Entity,
        &mut Slowing,
        &Vitality,
        Option<&mut ScriptRate>,
        Option<&Children>,
    )>,
    rigs: Query<&ActorRig>,
) {
    for (e, mut slow, h, rate, children) in &mut victims {
        if h.state() != LifeState::ActorAlive || !slow.advance(time.delta_secs()) {
            slow.stop(&mut commands);
            commands.entity(e).remove::<(Slowing, ScriptRate)>();
            continue;
        }
        if sizzle_due(&mut slow.sizzle_wait, time.delta_secs()) {
            let roll = bevy::platform::hash::fixed_hash_one((e, time.elapsed()));
            if slow.sizzle_bone.is_empty() || roll & 3 == 0 {
                slow.sizzle_bone =
                    ["j_spinelower", "j_spineupper", "j_spine4"][((roll >> 2) % 3) as usize];
            }
            if let Some(tag) = joint(e, children, &rigs, slow.sizzle_bone) {
                let effect = if slow.upgraded {
                    "weapon/paralyzer/fx_paralyzer_hit_dmg_ug"
                } else {
                    "weapon/paralyzer/fx_paralyzer_hit_dmg"
                };
                native_fx::attach(&mut commands, effect, tag, Transform::IDENTITY);
            }
        }
        if let Some(mut rate) = rate {
            if rate.0 != slow.rate {
                rate.0 = slow.rate;
            }
        } else {
            commands.entity(e).insert(ScriptRate(slow.rate));
        }
    }
}

fn extra_damage(mut queue: ResMut<DamageQueue>, victims: Query<&Slowing>) {
    if victims.is_empty() {
        return;
    }
    for impact in &mut queue.0 {
        if !impact.source.player_attributed() || matches!(impact.source.id(), NORMAL | UPGRADED) {
            continue;
        }
        if let Ok(s) = victims.get(impact.target)
            && s.rate < 1.
        {
            impact.amount = impact
                .amount
                .saturating_add((impact.amount as f32 * s.rate) as u32);
        }
    }
}

fn disintegrate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut gun: ResMut<Gun>,
    mut deaths: MessageReader<EnemyDeath>,
    mut bodies: Query<(
        &Transform,
        Option<&Slowing>,
        Option<&Children>,
        Option<&mut crate::combat_effects::Wounds>,
    )>,
    rigs: Query<&ActorRig>,
    tags: Query<&GlobalTransform>,
) {
    for d in deaths.read() {
        let hit = &d.0.impact;
        if !matches!(hit.source.id(), NORMAL | UPGRADED) {
            continue;
        }
        if let Ok((pose, slow, children, wounds)) = bodies.get_mut(hit.target) {
            if let Some(mut wounds) = wounds {
                wounds.disintegrate();
            }
            let upgraded = slow.is_some_and(|s| s.upgraded) || hit.source.id() == UPGRADED;
            // Capture both anchors now, before death removes the skeleton.
            let at = |name| {
                let tag = joint(hit.target, children, &rigs, name)?;
                Some(tags.get(tag).ok()?.translation())
            };
            let forward = pose.rotation;
            let backward = forward * Quat::from_rotation_y(std::f32::consts::PI);
            let torso = Transform::from_translation(at("j_spinelower").unwrap_or(pose.translation))
                .with_rotation(backward);
            let (bone, facing) = match bevy::platform::hash::fixed_hash_one(hit.target) % 3 {
                0 => ("j_head", forward),
                1 => ("j_elbow_le", backward),
                _ => ("j_elbow_ri", forward),
            };
            let extra = at(bone).map(|p| Transform::from_translation(p).with_rotation(facing));
            gun.bursts.push_back((torso, extra, upgraded));
            gun.kills += 1;
            commands.entity(hit.target).try_insert(Visibility::Hidden);
        }
    }
    gun.burst_delay = (gun.burst_delay - time.delta_secs()).max(0.);
    if gun.burst_delay > 0. || gun.bursts.is_empty() {
        return;
    }
    for _ in 0..5 {
        let Some((pose, extra, upgrade)) = gun.bursts.pop_front() else {
            break;
        };
        let effect = if upgrade {
            "weapon/paralyzer/fx_paralyzer_body_disintegrate_ug"
        } else {
            "weapon/paralyzer/fx_paralyzer_body_disintegrate"
        };
        native_fx::emit(&mut commands, effect, pose);
        if let Some(pose) = extra {
            native_fx::emit(&mut commands, effect, pose);
        }
        sound(&mut commands, "wpn_paralyzer_dsintegrate", pose.translation);
    }
    gun.burst_delay = 0.05;
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Some(g) = world.get_resource::<Gun>() {
        result["paralyzer"] = serde_json::json!({"heat":g.heat,"overheated":g.blocked,"active":g.beam.is_some(),
            "pulses":g.pulses,"victims":g.targets.len(),"kills":g.kills,"airborne":g.flying});
    }
}
