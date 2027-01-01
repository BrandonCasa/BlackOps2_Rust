use super::{Input, LevelReady, Survival, SurvivalStep, Survivor, Walker, ordnance};
use crate::{
    access::ZoneAccess,
    assets::GameDefinition,
    life::{LifeState, PlayerLethalPolicy, ResolvedDamage, Vitality},
    movement::{Dive, Mobility, SprintState},
    multiplayer::{
        combat::Control,
        network::{Client, Event, InputBuffer, MAX_ZOMBIES_PLAYERS, Server, valid_pose},
    },
    origins::{ContentId, WeaponDefinition},
    weapons::{AmmoSnapshot, WeaponPlayback},
};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

#[derive(Default, Resource, Serialize, Deserialize)]
struct Frame {
    round: u32,
    remaining: u32,
    intermission: f32,
    over: bool,
    open: BTreeSet<ContentId>,
    survivors: [Option<SurvivorFrame>; MAX_ZOMBIES_PLAYERS as usize],
    walkers: HashMap<u32, WalkerFrame>,
    ordnance: ordnance::Ordnance,
    workbench: ordnance::Workbench,
    // Optional JSON extension for Dead Air only. Legacy maps keep the
    // existing wire format, including smaller snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salvage: Option<super::salvage::Team>,
}

struct SurvivorUpdate<'a> {
    state: SurvivorFrame,
    life: Vitality,
    weapon: Option<&'a WeaponDefinition>,
}

impl Frame {
    // A snapshot replaces the whole scene. Resolve all four slots before
    // advancing round state, releasing doors or removing any entities.
    fn prepare<'a>(
        &mut self,
        game: &'a GameDefinition,
    ) -> Option<[Option<SurvivorUpdate<'a>>; MAX_ZOMBIES_PLAYERS as usize]> {
        if !self.intermission.is_finite()
            || self.intermission < 0.
            || !self.ordnance.valid(game)
            || !self.workbench.valid()
            || self
                .salvage
                .as_ref()
                .is_some_and(|team| game.map != crate::maps::MapId::DeadAir || !team.valid())
            || self.walkers.len() > game.rounds.ordinary_cap as usize
            || self.walkers.values().any(|w| {
                !w.position.is_finite()
                    || !w.rotation.is_normalized()
                    || !w.attack.is_finite()
                    || w.attack < 0.
                    || w.slide.is_some_and(|s| !s.valid())
                    || Vitality::ordinary_actor(w.health, w.maximum).is_err()
            })
        {
            return None;
        }
        let mut roster = [const { None }; MAX_ZOMBIES_PLAYERS as usize];
        for (entry, slot) in roster.iter_mut().zip(&mut self.survivors) {
            let Some(s) = slot.take() else { continue };
            if !valid_pose(
                &s.name,
                s.position,
                s.velocity,
                [s.yaw, s.pitch],
                [s.height, s.eye_height],
            ) || !s.downed.is_finite()
                || s.downed < 0.
                || !s.revive.is_finite()
                || s.revive < 0.
                || s.dive.is_some_and(|d| s.sprinting || !d.valid())
                || !s.playback.valid()
            {
                return None;
            }
            *entry = Some(SurvivorUpdate {
                life: s.life.restore()?,
                weapon: match &s.ammo {
                    Some(ammo) => Some(game.content.weapon(&ammo.weapon.definition)?),
                    None => None,
                },
                state: s,
            });
        }
        Some(roster)
    }
}

#[derive(Serialize, Deserialize)]
struct SurvivorFrame {
    name: String,
    prompt: String,
    position: Vec3,
    velocity: Vec3,
    yaw: f32,
    pitch: f32,
    height: f32,
    eye_height: f32,
    grounded: bool,
    goo_contact: bool,
    crouched: bool,
    prone: bool,
    #[serde(default)]
    sprinting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dive: Option<Dive>,
    life: HumanLife,
    points: u32,
    kills: u32,
    downed: f32,
    revive: f32,
    ammo: Option<AmmoSnapshot>,
    playback: WeaponPlayback,
}

#[derive(Serialize, Deserialize)]
struct WalkerFrame {
    position: Vec3,
    rotation: Quat,
    health: u32,
    maximum: u32,
    attack: f32,
    slide: Option<ordnance::Slide>,
}

#[derive(Serialize, Deserialize)]
struct HumanLife {
    health: u32,
    maximum: u32,
    downed: bool,
}

impl HumanLife {
    fn capture(life: Vitality) -> Self {
        Self {
            health: match life.state() {
                LifeState::Standing | LifeState::Downed => life.current().unwrap_or_default(),
                _ => 0,
            },
            maximum: life.maximum(),
            downed: life.state() == LifeState::Downed,
        }
    }

    fn restore(&self) -> Option<Vitality> {
        let mut life = Vitality::human(
            self.health.max(1),
            self.maximum,
            if self.downed { self.health } else { 1 },
            PlayerLethalPolicy::DownWithEligibleTeammate,
        )
        .ok()?;
        if self.downed {
            life.apply(ResolvedDamage::new(self.health).ok()?).ok()?;
        } else if self.health == 0 {
            life.kill_human().ok()?;
        }
        Some(life)
    }
}

impl SurvivorFrame {
    fn capture(
        s: &Survivor,
        pose: &Transform,
        life: Vitality,
        sprint: &SprintState,
        mobility: &Mobility,
        game: &GameDefinition,
    ) -> Self {
        let player = &s.player;
        let inventory = &s.inventory;
        let ammo = inventory
            .definition(&game.content.weapons)
            .and_then(|weapon| inventory.ammo_snapshot(weapon));
        Self {
            name: s.name.clone(),
            prompt: s.prompt.clone(),
            position: pose.translation,
            velocity: player.velocity,
            yaw: player.yaw,
            pitch: player.pitch,
            height: player.height,
            eye_height: player.eye_height,
            grounded: player.grounded,
            goo_contact: s.goo_contact,
            crouched: player.crouched,
            prone: player.prone,
            sprinting: sprint.sprinting,
            dive: mobility.dive,
            life: HumanLife::capture(life),
            points: s.points,
            kills: s.kills,
            downed: s.downed,
            revive: s.revive,
            ammo,
            playback: inventory.playback(),
        }
    }

    fn apply(
        self,
        s: &mut Survivor,
        sprint: &mut SprintState,
        mobility: &mut Mobility,
        weapon: Option<&WeaponDefinition>,
    ) {
        s.name = self.name;
        s.prompt = self.prompt;
        let player = &mut s.player;
        player.velocity = self.velocity;
        player.yaw = self.yaw;
        player.pitch = self.pitch;
        player.height = self.height;
        player.eye_height = self.eye_height;
        player.grounded = self.grounded;
        s.goo_contact = self.goo_contact;
        player.crouched = self.crouched;
        player.prone = self.prone;
        sprint.sprinting = self.sprinting;
        mobility.dive = self.dive;
        s.points = self.points;
        s.kills = self.kills;
        s.downed = self.downed;
        s.revive = self.revive;
        let inventory = &mut s.inventory;
        if let (Some(ammo), Some(weapon)) = (self.ammo, weapon) {
            inventory.equip_from_menu(weapon);
            inventory.restore_received(weapon, &ammo);
            inventory.set_attachment(&weapon.id, ammo.weapon.attachment);
        }
        inventory.apply_playback(self.playback);
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<ZoneAccess>();
    if app.world().contains_resource::<Client>() {
        app.add_systems(
            FixedUpdate,
            (
                receive_frame.in_set(SurvivalStep::Receive),
                send_input
                    .in_set(SurvivalStep::Publish)
                    .run_if(resource_exists::<LevelReady>),
            ),
        );
    } else {
        app.init_resource::<Frame>().add_systems(
            FixedUpdate,
            (
                receive.in_set(SurvivalStep::Receive),
                broadcast.in_set(SurvivalStep::Publish),
            ),
        );
    }
}

#[derive(Serialize, Deserialize)]
enum Request {
    Ready,
    Control(Control),
}

fn send_input(
    ready: Res<LevelReady>,
    mut client: ResMut<Client>,
    players: Query<(&Survivor, &Input)>,
) {
    // A client has a network slot before loading, but no survivor until this arrives.
    if ready.is_added() {
        client.send(&Request::Ready);
    } else if let Some(slot) = client.slot()
        && let Some((_, input)) = players.iter().find(|(s, _)| s.id == slot)
    {
        client.send(&Request::Control(input.0));
    }
}

enum Remote {
    Loading(String),
    Playing(Entity, InputBuffer<Control>),
}

fn receive(
    mut commands: Commands,
    mut server: ResMut<Server>,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut players: Query<&mut Input>,
    mut survival: Option<ResMut<Survival>>,
    mut peers: Local<[Option<Remote>; MAX_ZOMBIES_PLAYERS as usize]>,
) {
    for event in server.drain::<Request>() {
        match event {
            Event::Joined { slot, name } => {
                peers[slot as usize] = Some(Remote::Loading(name));
            }
            Event::Left { slot } => {
                if let Some(survival) = survival.as_deref_mut() {
                    survival.ordnance.disconnect(slot);
                    survival.workbench.release(slot);
                }
                if let Some(Remote::Playing(entity, _)) = peers[slot as usize].take() {
                    commands.entity(entity).despawn();
                }
            }
            Event::Input {
                slot,
                value: Request::Ready,
            } => {
                let peer = &mut peers[slot as usize];
                if let Some(Remote::Loading(name)) = peer {
                    let pawn = Survivor::spawn(slot, std::mem::take(name), &game);
                    *peer = Some(Remote::Playing(commands.spawn(pawn).id(), default()));
                }
            }
            Event::Input {
                slot,
                value: Request::Control(value),
            } => {
                if let Some(Remote::Playing(_, buffer)) = &mut peers[slot as usize]
                    && let Some(control) = value.normalized()
                {
                    buffer.push(control);
                }
            }
        }
    }
    for peer in peers.iter_mut().flatten() {
        let Remote::Playing(entity, buffer) = peer else {
            continue;
        };
        let Ok(mut input) = players.get_mut(*entity) else {
            continue;
        };
        if let Some(control) = buffer.sample(time.delta_secs()) {
            input.0 = control;
        } else if buffer.stale() {
            input.0 = Control::looking(input.0.yaw, input.0.pitch);
        }
    }
}

fn broadcast(
    mut server: ResMut<Server>,
    mut frame: ResMut<Frame>,
    mut skip: Local<u8>,
    game: Res<GameDefinition>,
    survival: Res<Survival>,
    access: Res<ZoneAccess>,
    players: Query<(&Survivor, &Transform, &Vitality, &SprintState, &Mobility)>,
    enemies: Query<(&Walker, &Transform, &Vitality)>,
) {
    if !server.has_remote_players() {
        *skip = 0;
        return;
    }
    if *skip > 0 {
        *skip -= 1;
        return;
    }
    // Publish at 20 Hz while the host continues simulating at 60 Hz.
    *skip = 2;
    frame.round = survival.round;
    frame.remaining = survival.remaining;
    frame.intermission = survival.intermission;
    frame.over = survival.over;
    frame.ordnance.clone_from(&survival.ordnance);
    frame.workbench.clone_from(&survival.workbench);
    frame.salvage.clone_from(&survival.salvage);
    if frame.open != access.open {
        frame.open.clone_from(&access.open);
    }
    frame.survivors.fill_with(|| None);
    for (s, pose, life, sprint, mobility) in &players {
        frame.survivors[s.id as usize] = Some(SurvivorFrame::capture(
            s, pose, *life, sprint, mobility, &game,
        ));
    }
    frame.walkers.clear();
    for (walker, pose, life) in &enemies {
        if let Some(health) = life.current() {
            frame.walkers.insert(
                walker.id,
                WalkerFrame {
                    position: pose.translation,
                    rotation: pose.rotation,
                    health,
                    maximum: life.maximum(),
                    attack: walker.attack,
                    slide: walker.slide,
                },
            );
        }
    }
    server.broadcast(&*frame);
}

fn receive_frame(
    mut commands: Commands,
    mut client: ResMut<Client>,
    game: Res<GameDefinition>,
    mut survival: ResMut<Survival>,
    goo: Option<ResMut<crate::maps::dierise::Goo>>,
    mut access: ResMut<ZoneAccess>,
    mut players: Query<
        (
            Entity,
            &mut Survivor,
            &mut Transform,
            &mut Vitality,
            &mut SprintState,
            &mut Mobility,
        ),
        Without<Walker>,
    >,
    mut enemies: Query<(Entity, &mut Walker, &mut Transform, &mut Vitality), Without<Survivor>>,
) {
    let Some(mut frame) = client.snapshot::<Frame>() else {
        return;
    };
    let Some(mut roster) = frame.prepare(&game) else {
        return;
    };
    survival.round = frame.round;
    survival.remaining = frame.remaining;
    survival.intermission = frame.intermission;
    survival.over = frame.over;
    survival.ordnance = frame.ordnance;
    survival.workbench = frame.workbench;
    survival.salvage = frame.salvage;
    if let Some(mut goo) = goo {
        survival.ordnance.project(&mut goo);
    }
    if access.open != frame.open {
        access.open = frame.open;
        access.refresh(&game.content);
    }
    // Consume entries as we update persistent entities. Leftovers are new arrivals.
    for (entity, mut s, mut pose, mut life, mut sprint, mut mobility) in &mut players {
        let Some(update) = roster[s.id as usize].take() else {
            commands.entity(entity).despawn();
            continue;
        };
        *life = update.life;
        pose.translation = update.state.position;
        update
            .state
            .apply(&mut s, &mut sprint, &mut mobility, update.weapon);
    }
    for (slot, update) in roster.into_iter().enumerate() {
        let Some(SurvivorUpdate {
            state,
            life,
            weapon,
        }) = update
        else {
            continue;
        };
        let mut survivor = Survivor::new(slot as u8, String::new(), &game);
        let pose = Transform::from_translation(state.position);
        let input = Control::looking(state.yaw, state.pitch);
        let mut sprint = SprintState::new(game.tuning.sprint_seconds);
        let mut mobility = Mobility::default();
        state.apply(&mut survivor, &mut sprint, &mut mobility, weapon);
        commands.spawn((
            survivor,
            pose,
            life,
            sprint,
            mobility,
            Input(input),
            Visibility::Inherited,
        ));
    }
    for (entity, mut enemy, mut pose, mut life) in &mut enemies {
        let Some(state) = frame.walkers.remove(&enemy.id) else {
            commands.entity(entity).despawn();
            continue;
        };
        if let Ok(received) = Vitality::ordinary_actor(state.health, state.maximum) {
            *life = received;
            pose.translation = state.position;
            pose.rotation = state.rotation;
            enemy.attack = state.attack;
            enemy.slide = state.slide;
        }
    }
    for (id, state) in frame.walkers {
        if let Ok(life) = Vitality::ordinary_actor(state.health, state.maximum) {
            let mut walker = Walker::new(id);
            walker.attack = state.attack;
            walker.slide = state.slide;
            let pose = Transform::from_translation(state.position).with_rotation(state.rotation);
            commands.spawn((walker, pose, life, Visibility::Inherited));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let (view_ready, rigs) = super::display::ready_rigs(world);
    let grips = super::display::inspect_grips(world);
    let mut players = world.query::<(Entity, &Survivor, &Transform, &Vitality)>();
    let mut walkers = world.query::<(Entity, &Walker, &Transform, &Vitality)>();
    let game = world.resource::<GameDefinition>();
    let doors = &world.resource::<ZoneAccess>().open;
    let local = match world.get_resource::<Client>() {
        Some(client) => client.slot(),
        None => world
            .contains_resource::<crate::input::GameInput>()
            .then_some(0),
    };
    let mut players = players.iter(world).map(|(entity, s, pose, life)| {
        let weapon = s.inventory.definition(&game.content.weapons);
        json!({
            "id": s.id, "name": s.name, "local": local == Some(s.id),
            "rig_ready": if local == Some(s.id) { view_ready } else { rigs.contains(&entity) },
            "grip":grips.get(&entity),
            "prompt": s.prompt,
            "open_doors": doors,
            "position": pose.translation.to_array(), "velocity": s.player.velocity.to_array(),
            "eye": s.player.eye(pose).to_array(), "goo_contact":s.goo_contact,
            "yaw": s.player.yaw, "pitch": s.player.pitch, "grounded": s.player.grounded,
            "health": HumanLife::capture(*life).health, "maximum": life.maximum(),
            "state": format!("{:?}", life.state()),
            "points": s.points, "kills": s.kills, "downed": s.downed, "revive": s.revive,
            "weapon": weapon.map(|weapon| weapon.id.0.trim_start_matches("weapon.")),
            "magazine": s.inventory.active().map_or(0, |gun| gun.magazine),
            "reserve": weapon.map_or(0, |gun| s.inventory.reserve(gun)),
            "signal": s.inventory.signal, "sequence": s.inventory.sequence, "ads": s.inventory.ads,
        })
    }).collect::<Vec<_>>();
    let mut walkers = walkers
        .iter(world)
        .map(|(entity, walker, pose, life)| {
            json!({
                "id": walker.id, "position": pose.translation.to_array(),
                "slip":walker.slide.and_then(|s|s.label()),
                "rig_ready": rigs.contains(&entity),
                "health": life.current().unwrap_or_default(), "attack": walker.attack,
            })
        })
        .collect::<Vec<_>>();
    players.sort_unstable_by_key(|p| p["id"].as_u64());
    walkers.sort_unstable_by_key(|p| p["id"].as_u64());
    let mut result =
        json!({"players": players, "walkers": walkers,"ordnance":ordnance::inspect(world)});
    if game.map == crate::maps::MapId::DeadAir {
        result["cast"] = crate::maps::dead_air::cast::inspect(world);
        result["salvage"] = json!(world.resource::<Survival>().salvage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_join_receives_all_open_connections_before_the_next_purchase() {
        let mut frame = Frame::default();
        frame.open.insert(ContentId("door.a".into()));
        frame.open.insert(ContentId("door.b".into()));
        let bytes = serde_json::to_vec(&frame).unwrap();
        let received: Frame = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(received.open, frame.open);
    }

    #[test]
    fn replicated_scene_is_checked_before_any_world_state_is_replaced() {
        let game = &crate::test_support::armed_game();
        let survivor = Survivor::new(0, "Guest".into(), game);
        let life =
            Vitality::human(37, 100, 1, PlayerLethalPolicy::DownWithEligibleTeammate).unwrap();
        let mut frame = Frame::default();
        let mut running = SprintState::default();
        running.sprinting = true;
        frame.survivors[0] = Some(SurvivorFrame::capture(
            &survivor,
            &Transform::IDENTITY,
            life,
            &running,
            &Mobility::default(),
            game,
        ));
        frame.walkers.insert(
            1,
            WalkerFrame {
                health: 10,
                maximum: 10,
                position: Vec3::X,
                rotation: Quat::from_rotation_y(1.2),
                attack: 0.5,
                slide: None,
            },
        );
        let mut packet = serde_json::to_value(&frame).unwrap();
        let decode = |packet: &serde_json::Value| {
            serde_json::from_value::<Frame>(packet.clone())
                .unwrap()
                .prepare(game)
        };
        let mut roster = decode(&packet).unwrap();
        let update = roster[0].take().unwrap();
        assert_eq!(update.life.current(), Some(37));
        assert_eq!(update.weapon.unwrap().id.0, "weapon.c96_zm");
        let mut replica = Survivor::new(0, "Guest".into(), game);
        let mut sprint = SprintState::default();
        let mut mobility = Mobility::default();
        update
            .state
            .apply(&mut replica, &mut sprint, &mut mobility, update.weapon);
        assert!(sprint.sprinting);
        packet["survivors"][0]["dive"] = serde_json::json!({
            "elapsed": 0.25, "launch_height": 1., "slide_remaining": null
        });
        assert!(decode(&packet).is_none()); // simultaneous sprint and dive
        packet["survivors"][0]
            .as_object_mut()
            .unwrap()
            .remove("sprinting");
        let update = decode(&packet).unwrap()[0].take().unwrap();
        update
            .state
            .apply(&mut replica, &mut sprint, &mut mobility, update.weapon);
        assert!(!sprint.sprinting);
        assert_eq!(mobility.dive.unwrap().elapsed, 0.25);
        // Each one of these makes the entire update invalid, even if the
        // rest of the entities and their damage values are well-formed.
        for (path, invalid) in [
            ("/walkers/1/health", serde_json::json!(11)),
            ("/walkers/1/rotation", serde_json::json!([0., 0., 0., 0.])),
            ("/survivors/0/life/maximum", serde_json::json!(0)),
            ("/survivors/0/height", serde_json::json!(0.)),
            ("/survivors/0/dive/elapsed", serde_json::json!(-0.1)),
            ("/survivors/0/dive/slide_remaining", serde_json::json!(-1.)),
            ("/survivors/0/playback/ads", serde_json::json!(2.)),
            (
                "/survivors/0/ammo/weapon/definition",
                serde_json::json!("weapon.unknown"),
            ),
        ] {
            let old = std::mem::replace(packet.pointer_mut(path).unwrap(), invalid);
            assert!(decode(&packet).is_none(), "{path}");
            *packet.pointer_mut(path).unwrap() = old;
        }
        frame.survivors[0].as_mut().unwrap().velocity.x = f32::INFINITY;
        assert!(frame.prepare(game).is_none());
    }

    #[test]
    fn replicated_humans_distinguish_downs_from_terminal_damage() {
        let mut authority =
            Vitality::human(37, 250, 1, PlayerLethalPolicy::DownWithEligibleTeammate).unwrap();
        for state in [
            LifeState::Standing,
            LifeState::Downed,
            LifeState::HumanTerminal,
        ] {
            let bytes = serde_json::to_vec(&HumanLife::capture(authority)).unwrap();
            let replica = serde_json::from_slice::<HumanLife>(&bytes)
                .unwrap()
                .restore()
                .unwrap();
            assert_eq!(replica.state(), state);
            assert_eq!(replica.maximum(), 250);
            assert_eq!(
                HumanLife::capture(replica).health,
                HumanLife::capture(authority).health
            );
            if state == LifeState::Standing {
                authority.apply(ResolvedDamage::new(37).unwrap()).unwrap();
            } else {
                authority.kill_human().unwrap();
            }
        }
    }
}
