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
    movement::{Dive, Mantle, Mobility, MotionFeedback, SprintState},
    multiplayer::{
        MatchConfig,
        arsenal::Loadout,
        network::{Client, Event, InputBuffer, MAX_PLAYERS, Server, valid_pose},
        rules::{MatchRules, Phase, valid_streaks},
    },
    player::{Player, PreviousEye},
    weapons::{WeaponInventory, WeaponPlayback, WeaponSignal},
};
use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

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
    queue: InputBuffer<Control>,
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
    time: Res<Time<Fixed>>,
    server: Option<ResMut<Server>>,
    mut peers: ResMut<Peers>,
    mut actors: Query<(&mut CommandsForTick, &mut Selection)>,
) {
    let Some(mut server) = server else { return };
    for event in server.drain::<Packet>() {
        match event {
            Event::Joined { slot, name } => {
                peers.slots[slot as usize] = Some(Peer { name, ..default() });
            }
            Event::Left { slot } => {
                if peers.slots[slot as usize]
                    .take()
                    .is_some_and(|p| p.entity.is_some())
                {
                    peers.changed = true;
                }
            }
            Event::Input { slot, value } => {
                let Some(peer) = peers.slots[slot as usize].as_mut() else {
                    continue;
                };
                if let Some(control) = value.control.and_then(Control::normalized) {
                    peer.queue.push(control);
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
        if let Some(control) = peer.queue.sample(time.delta_secs()) {
            input.current = control;
        } else if peer.queue.stale() {
            input.current = Control::looking(input.current.yaw, input.current.pitch);
        } else {
            input.current.sprint_pressed = false;
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Frame<'a> {
    tick: u64,
    rules: Cow<'a, MatchRules>,
    feed: Cow<'a, KillFeed>,
    players: Vec<Actor<'a>>,
    effects: Vec<Effect>,
    props: Vec<Prop>,
}

#[derive(Serialize, Deserialize)]
struct Actor<'a> {
    id: u32,
    name: Cow<'a, str>,
    class: Cow<'a, Loadout>,
    position: Vec3,
    velocity: Vec3,
    angles: [f32; 2],
    height: [f32; 2],
    grounded: bool,
    sprinting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dive: Option<Dive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mantle: Option<Mantle>,
    #[serde(default)]
    recovery: f32,
    hp: u32,
    equipment: [u8; 2],
    throwing: Option<(Item, bool)>,
    hit: f32,
    hurt: f32,
    status: Status,
    respawn: f32,
    killer: Option<u32>,
    gun: Cow<'a, str>,
    clip: u32,
    other: Option<u32>,
    reserve: u32,
    playback: WeaponPlayback,
}

pub(super) fn send_frame(
    mut server: ResMut<Server>,
    battle: Res<Battle>,
    peers: Res<Peers>,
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
        &Mobility,
        &Throw,
    )>,
    devices: Query<(Entity, &Device)>,
    shots: Query<(Entity, &Projectile)>,
) {
    let just_finished = rules.phase == Phase::Finished && server.close_admission();
    if just_finished {
        for (slot, peer) in peers.slots.iter().enumerate() {
            if peer.as_ref().is_some_and(|peer| peer.entity.is_none()) {
                server.reject_unspawned(slot as u8);
            }
        }
    }
    if !server.has_remote_players() {
        pending.clear();
        events.clear();
        return;
    }
    pending.extend(events.read().cloned());
    // The host can leave from the scoreboard before the next regular snapshot.
    if !just_finished && !battle.tick.is_multiple_of(3) {
        return;
    }
    let mut frame = Frame {
        tick: battle.tick,
        rules: Cow::Borrowed(&rules),
        feed: Cow::Borrowed(&feed),
        players: Vec::with_capacity(players.iter().len()),
        effects: std::mem::take(&mut *pending),
        props: devices
            .iter()
            .map(|(id, device)| device.prop(id))
            .chain(shots.iter().map(|(id, shot)| shot.prop(id)))
            .collect(),
    };
    for (player, pose, soldier, life, inventory, sprint, mobility, hand) in &players {
        let Some(active) = inventory.active() else {
            continue;
        };
        let Some(weapon) = inventory.definition(&soldier.weapons) else {
            continue;
        };
        frame.players.push(Actor {
            id: soldier.id,
            name: Cow::Borrowed(&soldier.name),
            class: Cow::Borrowed(&soldier.loadout),
            position: pose.translation,
            velocity: player.velocity,
            angles: [player.yaw, player.pitch],
            height: [player.height, player.eye_height],
            grounded: player.grounded,
            sprinting: sprint.sprinting,
            dive: mobility.dive,
            mantle: mobility.mantle,
            recovery: mobility.recovery,
            hp: health(life),
            equipment: [soldier.grenades, soldier.tactical],
            throwing: hand.phase(),
            hit: soldier.hit_marker,
            hurt: soldier.damage_flash,
            status: soldier.status.clone(),
            respawn: soldier.respawn,
            killer: soldier.killer,
            gun: Cow::Borrowed(&active.definition.0),
            clip: active.magazine,
            other: active.left_magazine,
            reserve: inventory.reserve(weapon),
            playback: inventory.playback(),
        });
    }
    server.broadcast(&frame);
    frame.effects.clear();
    *pending = frame.effects;
}

#[derive(Component)]
pub(super) struct RemotePose {
    goal: Vec3,
    eye_height: f32,
    remaining: u8,
}

impl RemotePose {
    fn target(
        &mut self,
        player: &mut Player,
        pose: &mut Transform,
        center: Vec3,
        [height, eye_height]: [f32; 2],
        snap: bool,
    ) {
        // A change of stance moves the collider center, even on level ground.
        // Preserve the current feet and interpolate only the actual movement.
        pose.translation.y += (height - player.height) * 0.5;
        player.height = height;
        self.goal = center;
        self.eye_height = eye_height;
        if snap || center.distance_squared(pose.translation) > 4. {
            pose.translation = center;
            player.eye_height = eye_height;
            self.remaining = 0;
        } else {
            self.remaining = 3;
        }
    }

    fn advance(&mut self, player: &mut Player, pose: &mut Transform) {
        if self.remaining > 0 {
            let fraction = 1. / f32::from(self.remaining);
            pose.translation = pose.translation.lerp(self.goal, fraction);
            player.eye_height = player.eye_height.lerp(self.eye_height, fraction);
            self.remaining -= 1;
        }
    }
}

// Human and bot IDs occupy separate ranges. Validate the whole roster before
// applying any part of a snapshot, then consume one entry per existing pawn.
const ACTOR_SLOTS: usize = players::FIRST_BOT as usize + MAX_PLAYERS as usize;

fn index_actors<'a>(
    actors: &'a [Actor<'a>],
    rules: &MatchRules,
) -> Option<[Option<&'a Actor<'a>>; ACTOR_SLOTS]> {
    if actors.len() > MAX_PLAYERS as usize || rules.players.len() > MAX_PLAYERS as usize {
        return None;
    }
    let mut slots = [None; ACTOR_SLOTS];
    for actor in actors {
        let slot = slots.get_mut(actor.id as usize)?;
        if (u32::from(MAX_PLAYERS)..players::FIRST_BOT).contains(&actor.id)
            || slot.is_some()
            || !actor.valid(rules)
        {
            return None;
        }
        *slot = Some(actor);
    }
    Some(slots)
}

impl Actor<'_> {
    fn valid(&self, rules: &MatchRules) -> bool {
        valid_pose(
            &self.name,
            self.position,
            self.velocity,
            self.angles,
            self.height,
        ) && self.hp <= 100
            && self.mantle.is_none_or(|m| m.valid() && self.dive.is_none())
            && self.recovery.is_finite()
            && self.recovery >= 0.
            && self.dive.is_none_or(|d| {
                d.launch_height.is_finite()
                    && d.elapsed.is_finite()
                    && d.elapsed >= 0.
                    && d.slide_remaining.is_none_or(|t| t.is_finite() && t >= 0.)
            })
            && self.playback.valid()
            && rules
                .player(self.id)
                .is_some_and(|player| player.team < rules.settings.team_count)
            && (rules.mode.party() || self.class.valid_after_pickups())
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
        mobility: &mut Mobility,
        feedback: &mut MotionFeedback,
    ) {
        let respawning = health(life) == 0 && self.hp > 0;
        if soldier.name != self.name {
            soldier.name = self.name.to_string();
        }
        soldier.team = rules.player(self.id).unwrap().team;
        if *self.class != soldier.loadout || respawning {
            soldier.loadout = players::mode_class(rules, self.id, &self.class);
            *inventory = soldier.equip();
            *feedback = default();
        }
        if !local || battle.headless || respawning {
            [player.yaw, player.pitch] = self.angles;
        }
        player.velocity = self.velocity;
        mobility.dive = self.dive;
        mobility.mantle = self.mantle;
        // A guest can receive a new climb after sampling its local look.
        player.yaw = mobility.view_yaw(player.yaw);
        mobility.recovery = self.recovery;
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
        let Some(weapon) = soldier.replica_weapon(inventory, &self.gun) else {
            return;
        };
        inventory.set_ammo(weapon, self.clip, self.other, self.reserve);
        let fired = inventory.sequence != self.playback.sequence
            && self.playback.signal == WeaponSignal::Fire;
        inventory.apply_playback(self.playback);
        if fired {
            feedback.fire(weapon, inventory, self.playback.sequence as u32);
        }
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
        &mut Mobility,
        &mut MotionFeedback,
        &mut RemotePose,
        &mut PreviousEye,
        &mut Throw,
        Has<LocalPlayer>,
    )>,
) {
    let (slot, incoming) = if let Some(slot) = client.slot() {
        (slot, client.snapshot::<Frame>())
    } else if let Some((slot, frame)) = client.take_disconnected_snapshot::<Frame>()
        && frame.rules.phase == Phase::Finished
    {
        (slot, Some(frame))
    } else {
        return;
    };
    let incoming = incoming.filter(|frame| {
        frame.tick > *last_tick
            && frame.rules.mode == rules.mode
            && frame.rules.round > 0
            && frame.rules.settings.validate(frame.rules.mode).is_ok()
    });
    if let Some(frame) = incoming
        && let Some(mut roster) = index_actors(&frame.players, &frame.rules)
    {
        *last_tick = frame.tick;
        *rules = frame.rules.into_owned();
        *feed = frame.feed.into_owned();
        props.0 = frame.props;
        effects.write_batch(frame.effects);
        for (
            entity,
            mut player,
            mut pose,
            mut soldier,
            mut life,
            mut inventory,
            mut sprint,
            mut mobility,
            mut feedback,
            mut remote,
            _,
            mut hand,
            local,
        ) in &mut actors
        {
            let Some(actor) = roster[soldier.id as usize].take() else {
                commands.entity(entity).despawn();
                continue;
            };
            hand.replica = actor.throwing;
            remote.target(
                &mut player,
                &mut pose,
                actor.position,
                actor.height,
                battle.headless || health(&life) == 0,
            );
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
                &mut mobility,
                &mut feedback,
            );
        }
        for actor in roster.into_iter().flatten() {
            let local = actor.id == u32::from(slot);
            let class = players::mode_class(&rules, actor.id, &actor.class);
            let mut pawn = Pawn::new(
                &battle,
                actor.id,
                actor.name.to_string(),
                rules.player(actor.id).unwrap().team,
                actor.position - Vec3::Y * actor.height[0] * 0.5,
                actor.angles[0],
                class,
                rules.settings.hardcore,
            );
            [pawn.player.height, pawn.player.eye_height] = actor.height;
            actor.apply(
                &battle,
                &rules,
                false,
                &mut pawn.player,
                &mut pawn.soldier,
                &mut pawn.vitality,
                &mut pawn.inventory,
                &mut pawn.sprint,
                &mut pawn.mobility,
                &mut pawn.feedback,
            );
            pawn.throwing.replica = actor.throwing;
            pawn.position.translation = actor.position;
            pawn.previous_eye.0 = pawn.player.eye(&pawn.position);
            if actor.hp == 0 {
                pawn.visibility = Visibility::Hidden;
            }
            let mut entity = commands.spawn((
                Name::new(actor.name.to_string()),
                pawn,
                ColliderDisabled,
                RemotePose {
                    goal: actor.position,
                    eye_height: actor.height[1],
                    remaining: 0,
                },
            ));
            if local {
                entity.insert(LocalPlayer);
            }
            if actor.id >= players::FIRST_BOT {
                entity.insert(Bot::default());
            }
        }
    }
    for (_, mut player, mut pose, _, _, _, _, _, _, mut remote, mut previous_eye, _, _) in
        &mut actors
    {
        previous_eye.0 = player.eye(&pose);
        remote.advance(&mut player, &mut pose);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stance_snapshots_preserve_feet_and_interpolate_the_eye_without_a_reverse_pop() {
        let mut player = Player::standing(&default(), 0.);
        let mut pose = Transform::from_xyz(1., player.height * 0.5, 2.);
        let mut remote = RemotePose {
            goal: pose.translation,
            eye_height: player.eye_height,
            remaining: 0,
        };
        for [height, eye] in [[0.75, 1.47], [0.75, 1.30], [1.8, 1.45], [1.8, 1.6]] {
            let from = player.eye(&pose).y;
            let center = Vec3::new(1., height * 0.5, 2.);
            remote.target(&mut player, &mut pose, center, [height, eye], false);
            assert!((player.eye(&pose).y - from).abs() < 1e-5);
            for i in 1..=3 {
                remote.advance(&mut player, &mut pose);
                assert!((pose.translation.y - height * 0.5).abs() < 1e-5);
                assert!((player.eye(&pose).y - from.lerp(eye, i as f32 / 3.)).abs() < 1e-5);
            }
        }
        let center = Vec3::new(15., 6., 4.);
        remote.target(&mut player, &mut pose, center, [0.75, 0.35], false);
        assert_eq!(
            (pose.translation, player.eye_height, remote.remaining),
            (center, 0.35, 0)
        );
    }

    #[test]
    fn closing_on_the_winning_tick_delivers_the_guest_result_once() {
        use crate::multiplayer::{
            network::tests::{listen_with_guest, wait_until},
            rules::{KillCause, Mode},
        };
        use bevy::ecs::system::RunSystemOnce;

        let (server, mut client) = listen_with_guest();
        let mut host = World::new();
        host.insert_resource(server);
        host.init_resource::<Peers>();
        host.init_resource::<KillFeed>();
        host.init_resource::<Messages<Effect>>();
        let battle = Battle {
            tuning: default(),
            headless: false,
            tick: 1,
        };
        let mut rules = MatchRules::new(Mode::TeamDeathmatch, &[]);
        rules.settings.score_limit = 1;
        for (id, name) in [(0, "Host"), (1, "Guest")] {
            assert!(rules.join(id, id as u8));
            let entity = host
                .spawn(Pawn::new(
                    &battle,
                    id,
                    name.into(),
                    id as u8,
                    Vec3::ZERO,
                    0.,
                    Loadout::default(),
                    false,
                ))
                .id();
            if id == 1 {
                host.resource_mut::<Peers>().slots[id as usize] = Some(Peer {
                    name: name.into(),
                    entity: Some(entity),
                    ..default()
                });
            }
        }
        host.insert_resource(battle);
        host.insert_resource(rules);
        let mut publish = Schedule::default();
        publish.add_systems(send_frame);
        publish.run(&mut host);
        host.resource_mut::<Battle>().tick = 2;
        assert!(
            host.resource_mut::<MatchRules>()
                .kill(Some(1), 0, Vec3::ZERO, KillCause::Gun)
        );
        publish.run(&mut host);
        drop(host);

        // Simulate multiple render polls with no intervening fixed update.
        wait_until(|| {
            client.poll();
            client.error().is_some()
        });
        assert!(client.has_disconnected_snapshot());
        assert!(client.slot().is_none());
        assert!(!client.send(&()));
        let mut guest = World::new();
        guest.insert_resource(client);
        guest.insert_resource(Battle {
            tuning: default(),
            headless: false,
            tick: 0,
        });
        guest.insert_resource(MatchRules::new(Mode::TeamDeathmatch, &[]));
        guest.init_resource::<KillFeed>();
        guest.init_resource::<Messages<Effect>>();
        guest.init_resource::<ReplicaProps>();
        guest.run_system_once(receive_frame).unwrap();
        assert!(!guest.resource::<Client>().has_disconnected_snapshot());
        let me = guest
            .query_filtered::<&Soldier, With<LocalPlayer>>()
            .single(&guest)
            .unwrap();
        assert_eq!(me.id, 1);
        crate::multiplayer::menu::assert_guest_scoreboard(&mut guest);
    }

    fn actor(id: u32) -> Actor<'static> {
        Actor {
            id,
            name: "Guest".into(),
            class: Cow::Owned(Loadout::default()),
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            angles: [0.; 2],
            height: [1.8, 1.6],
            grounded: true,
            sprinting: false,
            dive: None,
            mantle: None,
            recovery: 0.,
            hp: 100,
            equipment: [1, 2],
            throwing: None,
            hit: 0.,
            hurt: 0.,
            status: default(),
            respawn: 0.,
            killer: None,
            gun: "weapon.mp7_mp".into(),
            clip: 30,
            other: None,
            reserve: 60,
            playback: WeaponInventory::default().playback(),
        }
    }

    #[test]
    fn the_first_climb_snapshot_limits_guest_yaw_without_replacing_local_look() {
        use crate::multiplayer::rules::Mode;

        let battle = Battle {
            tuning: default(),
            headless: false,
            tick: 0,
        };
        let mut rules = MatchRules::new(Mode::TeamDeathmatch, &[]);
        assert!(rules.join(0, 0));
        let mut guest = Pawn::new(
            &battle,
            0,
            "Guest".into(),
            0,
            Vec3::ZERO,
            0.,
            default(),
            false,
        );
        let mut snapshot = actor(0);
        snapshot.mantle = serde_json::from_str(
            r#"{"start":[0,0,0],"top":[0,1.3,-1],"elapsed":0.2,"seconds":0.8}"#,
        )
        .unwrap();
        snapshot.grounded = false;
        assert!(snapshot.valid(&rules));
        guest.player.pitch = 0.25;
        for (turn, expected) in [(95_f32, 60.), (-30., -30.)] {
            guest.player.yaw = turn.to_radians();
            snapshot.apply(
                &battle,
                &rules,
                true,
                &mut guest.player,
                &mut guest.soldier,
                &mut guest.vitality,
                &mut guest.inventory,
                &mut guest.sprint,
                &mut guest.mobility,
                &mut guest.feedback,
            );
            assert!((guest.player.yaw.to_degrees() - expected).abs() < 0.001);
            assert_eq!(guest.player.pitch, 0.25);
        }
    }

    #[test]
    fn snapshots_require_unique_ids_in_the_human_and_bot_ranges() {
        use crate::multiplayer::rules::Mode;

        let mut rules = MatchRules::new(Mode::TeamDeathmatch, &[]);
        let bot = players::FIRST_BOT;
        let reserved = u32::from(MAX_PLAYERS);
        for id in [0, bot, reserved, u32::MAX] {
            assert!(rules.join(id, 0));
        }
        let actors = [actor(bot), actor(0)];
        let mut sliding = actor(0);
        sliding.dive = Some(Dive {
            launch_height: -3.5,
            elapsed: 0.8,
            slide_remaining: Some(0.2),
        });
        let wire = serde_json::to_vec(&sliding).unwrap();
        let replica: Actor = serde_json::from_slice(&wire).unwrap();
        assert!(replica.valid(&rules));
        assert_eq!(replica.dive.unwrap().slide_remaining, Some(0.2));
        sliding.dive.as_mut().unwrap().elapsed = f32::NAN;
        assert!(!sliding.valid(&rules));
        sliding.dive = None;
        sliding.recovery = -1.;
        assert!(!sliding.valid(&rules));
        let slots = index_actors(&actors, &rules).unwrap();
        assert_eq!(slots[0].unwrap().id, 0);
        assert_eq!(slots[bot as usize].unwrap().id, bot);
        assert!(index_actors(&[actor(0), actor(0)], &rules).is_none());
        assert!(index_actors(&[actor(reserved)], &rules).is_none());
        assert!(index_actors(&[actor(u32::MAX)], &rules).is_none());
    }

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
