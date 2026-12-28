//! Clients only submit controls and loadout choices. The host owns movement,
//! weapon timing, health, score, objectives and all spawned devices.
use super::{
    Battle, CommandsForTick, Control, KillFeed, LocalPlayer, Soldier, Status,
    bots::Bot,
    equipment::{Device, Item, Projectile, Throw},
    health,
    players::{self, Pawn, Selection},
    presentation::{Effect, Prop, ReplicaProps},
};
use crate::{
    life::Vitality,
    movement::{MotionFeedback, SprintState},
    multiplayer::{
        MatchConfig,
        arsenal::{Gun, Loadout},
        network::{Client, Event, MAX_NAME, MAX_PLAYERS, Server},
        rules::{MatchRules, valid_streaks},
    },
    player::{Player, PreviousEye},
    weapons::{WeaponAction, WeaponInventory, WeaponSignal},
};
use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet {
    control: Option<Control>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selection: Option<Selection>,
}

#[derive(Default)]
pub(super) struct Peer {
    pub name: String,
    pub initial: Option<Selection>,
    pub entity: Option<Entity>,
    queue: VecDeque<Control>,
    silent: f32,
}

#[derive(Resource, Default)]
pub(super) struct Peers {
    pub changed: bool,
    pub slots: [Option<Peer>; MAX_PLAYERS as usize],
}

pub(super) fn send_commands(
    mut client: ResMut<Client>,
    config: Res<MatchConfig>,
    players: Query<&CommandsForTick, With<LocalPlayer>>,
    mut previous: Local<Option<Selection>>,
) {
    if client.slot().is_none() {
        return;
    }
    let selection = previous
        .as_ref()
        .is_none_or(|prior| prior.loadout != config.loadout || prior.streaks != config.streaks)
        .then(|| Selection::from(&*config));
    let control = players.single().ok().map(|input| input.current);
    if selection.is_none() && control.is_none() {
        return;
    }
    let packet = Packet { control, selection };
    if client.send(&packet) && packet.selection.is_some() {
        *previous = packet.selection;
    }
}

pub(super) fn receive_commands(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    server: Option<ResMut<Server>>,
    mut peers: ResMut<Peers>,
    mut rules: ResMut<MatchRules>,
    mut actors: Query<(&mut CommandsForTick, &mut Selection)>,
) {
    let Some(mut server) = server else { return };
    for event in server.drain::<Packet>() {
        match event {
            Event::Joined { slot, name } => {
                peers.slots[slot as usize] = Some(Peer { name, ..default() });
            }
            Event::Left { slot } => {
                if let Some(peer) = peers.slots[slot as usize].take()
                    && let Some(entity) = peer.entity
                {
                    commands.entity(entity).despawn();
                    rules.leave(slot as u32);
                }
                peers.changed = true;
            }
            Event::Input { slot, value } => {
                let Some(peer) = peers.slots[slot as usize].as_mut() else {
                    continue;
                };
                if let Some(control) = value.control.and_then(Control::normalized) {
                    // TCP preserves tap/release order. Bound queued work if a
                    // stalled connection delivers several simulation ticks at once.
                    if peer.queue.len() == 4 {
                        peer.queue.pop_front();
                    }
                    peer.queue.push_back(control);
                }
                if let Some(choice) = value.selection
                    && choice.loadout.validate().is_ok()
                    && valid_streaks(&choice.streaks)
                {
                    if let Some(entity) = peer.entity {
                        if let Ok((_, mut selection)) = actors.get_mut(entity) {
                            selection.set_if_neq(choice);
                        }
                    } else {
                        peer.initial = Some(choice);
                        peers.changed = true;
                    }
                }
            }
        }
    }
    for peer in peers.slots.iter_mut().flatten() {
        let Some(entity) = peer.entity else { continue };
        let Ok((mut input, _)) = actors.get_mut(entity) else {
            continue;
        };
        peer.silent += time.delta_secs();
        if let Some(control) = peer.queue.pop_front() {
            input.current = control;
            peer.silent = 0.;
        } else if peer.silent > 0.25 {
            input.current = Control::looking(input.current.yaw, input.current.pitch);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Frame {
    tick: u64,
    rules: MatchRules,
    feed: KillFeed,
    players: Vec<Actor>,
    effects: Vec<Effect>,
    props: Vec<Prop>,
}

#[derive(Serialize, Deserialize)]
struct Actor {
    id: u32,
    name: String,
    class: Loadout,
    position: Vec3,
    velocity: Vec3,
    angles: [f32; 2],
    height: [f32; 2],
    grounded: bool,
    sprinting: bool,
    hp: u32,
    equipment: [u8; 2],
    throwing: Option<(Item, bool)>,
    hit: f32,
    hurt: f32,
    status: Status,
    respawn: f32,
    killer: Option<u32>,
    gun: String,
    clip: u32,
    other: Option<u32>,
    reserve: u32,
    action: WeaponAction,
    signal: WeaponSignal,
    sequence: u64,
    ads: f32,
}

pub(super) fn send_frame(
    mut server: ResMut<Server>,
    battle: Res<Battle>,
    rules: Res<MatchRules>,
    feed: Res<KillFeed>,
    mut events: MessageReader<Effect>,
    mut pending: Local<Vec<Effect>>,
    players: Query<(
        &Player,
        &Transform,
        &Soldier,
        &Vitality,
        &WeaponInventory,
        &SprintState,
        &Throw,
    )>,
    devices: Query<(Entity, &Device)>,
    shots: Query<(Entity, &Projectile)>,
) {
    if !server.has_remote_players() {
        pending.clear();
        events.clear();
        return;
    }
    pending.extend(events.read().cloned());
    if !battle.tick.is_multiple_of(3) {
        return;
    }
    let mut frame = Frame {
        tick: battle.tick,
        rules: rules.clone(),
        feed: feed.clone(),
        players: Vec::with_capacity(players.iter().len()),
        effects: std::mem::take(&mut *pending),
        props: devices
            .iter()
            .map(|(id, device)| device.prop(id))
            .chain(shots.iter().map(|(id, shot)| shot.prop(id)))
            .collect(),
    };
    for (player, pose, soldier, life, inventory, sprint, hand) in &players {
        let Some(active) = inventory.active() else {
            continue;
        };
        let Some(weapon) = inventory.definition(&soldier.weapons) else {
            continue;
        };
        frame.players.push(Actor {
            id: soldier.id,
            name: soldier.name.clone(),
            class: soldier.loadout.clone(),
            position: pose.translation,
            velocity: player.velocity,
            angles: [player.yaw, player.pitch],
            height: [player.height, player.eye_height],
            grounded: player.grounded,
            sprinting: sprint.sprinting,
            hp: health(life),
            equipment: [soldier.grenades, soldier.tactical],
            throwing: hand.phase(),
            hit: soldier.hit_marker,
            hurt: soldier.damage_flash,
            status: soldier.status.clone(),
            respawn: soldier.respawn,
            killer: soldier.killer,
            gun: active.definition.0.clone(),
            clip: active.magazine,
            other: active.left_magazine,
            reserve: inventory.reserve(weapon),
            action: inventory.action,
            signal: inventory.signal,
            sequence: inventory.sequence,
            ads: inventory.ads,
        });
    }
    server.broadcast(&frame);
    frame.effects.clear();
    *pending = frame.effects;
}

#[derive(Component)]
struct RemotePose {
    goal: Vec3,
    remaining: u8,
}

impl Actor {
    fn valid(&self, rules: &MatchRules) -> bool {
        self.name.chars().count() <= MAX_NAME
            && self.position.is_finite()
            && self.velocity.is_finite()
            && self.height.iter().all(|&h| (0.1..=2.5).contains(&h))
            && self.angles.iter().all(|v| v.is_finite())
            && self.hp <= 100
            && (0. ..=1.).contains(&self.ads)
            && rules
                .player(self.id)
                .is_some_and(|player| player.team < rules.settings.team_count)
            && (rules.mode.party() || self.class.validate().is_ok())
    }

    fn apply(
        &self,
        battle: &Battle,
        rules: &MatchRules,
        local: bool,
        player: &mut Player,
        soldier: &mut Soldier,
        life: &mut Vitality,
        inventory: &mut WeaponInventory,
        sprint: &mut SprintState,
        feedback: &mut MotionFeedback,
    ) {
        let respawning = health(life) == 0 && self.hp > 0;
        if self.class != soldier.loadout || respawning {
            soldier.loadout = players::mode_class(rules, self.id, &self.class);
            *inventory = soldier.equip();
            *feedback = default();
        }
        if !local || battle.headless || respawning {
            [player.yaw, player.pitch] = self.angles;
        }
        player.velocity = self.velocity;
        [player.height, player.eye_height] = self.height;
        player.crouched = player.height < battle.tuning.standing_height;
        player.prone = player.height == battle.tuning.mobility.prone_height;
        player.grounded = self.grounded;
        sprint.sprinting = self.sprinting;
        *life = players::vitality(if rules.settings.hardcore { 30 } else { 100 }, self.hp);
        [soldier.grenades, soldier.tactical] = self.equipment;
        soldier.hit_marker = self.hit;
        soldier.damage_flash = self.hurt;
        soldier.status = self.status.clone();
        soldier.killer = self.killer;
        soldier.respawn = self.respawn;
        if !soldier.weapons.iter().any(|w| w.id.0 == self.gun)
            && let Some(def) = Gun::new(self.gun.trim_start_matches("weapon.")).definition()
        {
            soldier.weapons.push(def);
        }
        let Some(weapon) = soldier
            .weapons
            .iter()
            .find(|weapon| weapon.id.0 == self.gun)
        else {
            return;
        };
        inventory.equip_from_menu(weapon);
        if let Some(mut ammo) = inventory.ammo_snapshot(weapon) {
            ammo.weapon.magazine = self.clip;
            ammo.weapon.left_magazine = self.other;
            ammo.reserve = self.reserve;
            inventory.restore_received(weapon, &ammo);
        }
        if inventory.sequence != self.sequence && self.signal == WeaponSignal::Fire {
            feedback.fire(weapon, inventory, self.sequence as u32);
        }
        inventory.signal = self.signal;
        inventory.sequence = self.sequence;
        inventory.action = self.action;
        inventory.ads = self.ads;
    }
}

pub(super) fn receive_frame(
    mut commands: Commands,
    mut client: ResMut<Client>,
    battle: Res<Battle>,
    mut rules: ResMut<MatchRules>,
    mut feed: ResMut<KillFeed>,
    mut effects: MessageWriter<Effect>,
    mut props: ResMut<ReplicaProps>,
    mut last_tick: Local<u64>,
    mut actors: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &mut Soldier,
        &mut Vitality,
        &mut WeaponInventory,
        &mut SprintState,
        &mut MotionFeedback,
        &mut RemotePose,
        &mut PreviousEye,
        &mut Throw,
        Has<LocalPlayer>,
    )>,
) {
    let Some(slot) = client.slot() else { return };
    let incoming = client.snapshot::<Frame>().filter(|frame| {
        frame.tick > *last_tick
            && frame.rules.mode == rules.mode
            && frame.rules.round > 0
            && frame.rules.settings.validate(frame.rules.mode).is_ok()
            && frame.players.len() <= MAX_PLAYERS as usize
            && frame.players.iter().all(|actor| actor.valid(&frame.rules))
    });
    if let Some(frame) = incoming {
        *last_tick = frame.tick;
        *rules = frame.rules;
        *feed = frame.feed;
        props.0 = frame.props;
        effects.write_batch(frame.effects);
        for (entity, _, _, soldier, ..) in &actors {
            if !frame.players.iter().any(|actor| actor.id == soldier.id) {
                commands.entity(entity).despawn();
            }
        }
        for actor in frame.players {
            let local = actor.id == slot as u32;
            if let Some((
                entity,
                mut player,
                pose,
                mut soldier,
                mut life,
                mut inventory,
                mut sprint,
                mut feedback,
                mut remote,
                _,
                mut hand,
                _,
            )) = actors
                .iter_mut()
                .find(|(_, _, _, soldier, ..)| soldier.id == actor.id)
            {
                hand.replica = actor.throwing;
                remote.goal = actor.position;
                remote.remaining =
                    if actor.position.distance_squared(pose.translation) > 4. || battle.headless {
                        1
                    } else {
                        3
                    };
                if (health(&life) == 0) != (actor.hp == 0) {
                    commands.entity(entity).insert(if actor.hp == 0 {
                        Visibility::Hidden
                    } else {
                        Visibility::Inherited
                    });
                }
                actor.apply(
                    &battle,
                    &rules,
                    local,
                    &mut player,
                    &mut soldier,
                    &mut life,
                    &mut inventory,
                    &mut sprint,
                    &mut feedback,
                );
            } else {
                let class = players::mode_class(&rules, actor.id, &actor.class);
                let mut pawn = Pawn::new(
                    &battle,
                    actor.id,
                    actor.name.clone(),
                    rules.player(actor.id).unwrap().team,
                    actor.position - Vec3::Y * actor.height[0] * 0.5,
                    actor.angles[0],
                    class,
                    rules.settings.hardcore,
                );
                actor.apply(
                    &battle,
                    &rules,
                    false,
                    &mut pawn.player,
                    &mut pawn.soldier,
                    &mut pawn.vitality,
                    &mut pawn.inventory,
                    &mut pawn.sprint,
                    &mut pawn.feedback,
                );
                pawn.throwing.replica = actor.throwing;
                pawn.position.translation = actor.position;
                pawn.previous_eye.0 = pawn.player.eye(&pawn.position);
                if actor.hp == 0 {
                    pawn.visibility = Visibility::Hidden;
                }
                let mut entity = commands.spawn((
                    Name::new(actor.name),
                    pawn,
                    ColliderDisabled,
                    RemotePose {
                        goal: actor.position,
                        remaining: 0,
                    },
                ));
                if local {
                    entity.insert(LocalPlayer);
                }
                if actor.id >= 128 {
                    entity.insert(Bot::default());
                }
            }
        }
    }
    for (_, player, mut pose, _, _, _, _, _, mut remote, mut previous_eye, _, _) in &mut actors {
        previous_eye.0 = player.eye(&pose);
        if remote.remaining != 0 {
            pose.translation = pose
                .translation
                .lerp(remote.goal, 1. / remote.remaining as f32);
            remote.remaining -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_packets_never_accept_a_target_position_or_damage() {
        assert!(
            serde_json::from_str::<Packet>(r#"{"control":{"fire":true,"damage":100}}"#).is_err()
        );
        assert!(serde_json::from_str::<Packet>(r#"{"control":null,"position":[1,2,3]}"#).is_err());
        let packet = Packet {
            control: Some(Control {
                fire: true,
                ..default()
            }),
            selection: None,
        };
        let bytes = serde_json::to_vec(&packet).unwrap();
        assert!(bytes.len() < 512);
        assert!(
            serde_json::from_slice::<Packet>(&bytes)
                .unwrap()
                .control
                .unwrap()
                .fire
        );
    }
}
