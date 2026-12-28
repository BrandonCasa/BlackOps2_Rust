use super::{Input, LevelReady, Survival, SurvivalStep, Survivor, Walker};
use crate::{
    access::ZoneAccess,
    assets::GameDefinition,
    life::{LifeState, PlayerLethalPolicy, ResolvedDamage, Vitality},
    multiplayer::{
        combat::Control,
        network::{Client, Event, InputBuffer, MAX_ZOMBIES_PLAYERS, Server},
    },
    origins::content::ContentId,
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
    crouched: bool,
    prone: bool,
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
    fn capture(s: &Survivor, pose: &Transform, life: Vitality, game: &GameDefinition) -> Self {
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
            crouched: player.crouched,
            prone: player.prone,
            life: HumanLife::capture(life),
            points: s.points,
            kills: s.kills,
            downed: s.downed,
            revive: s.revive,
            ammo,
            playback: inventory.playback(),
        }
    }

    fn apply(self, s: &mut Survivor, game: &GameDefinition) {
        s.name = self.name;
        s.prompt = self.prompt;
        let player = &mut s.player;
        player.velocity = self.velocity;
        player.yaw = self.yaw;
        player.pitch = self.pitch;
        player.height = self.height;
        player.eye_height = self.eye_height;
        player.grounded = self.grounded;
        player.crouched = self.crouched;
        player.prone = self.prone;
        s.points = self.points;
        s.kills = self.kills;
        s.downed = self.downed;
        s.revive = self.revive;
        let inventory = &mut s.inventory;
        if let Some(ammo) = self.ammo
            && let Some(weapon) = game
                .content
                .weapons
                .iter()
                .find(|weapon| weapon.id == ammo.weapon.definition)
        {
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
    mut peers: Local<[Option<Remote>; MAX_ZOMBIES_PLAYERS as usize]>,
) {
    for event in server.drain::<Request>() {
        match event {
            Event::Joined { slot, name } => {
                peers[slot as usize] = Some(Remote::Loading(name));
            }
            Event::Left { slot } => {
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
    players: Query<(&Survivor, &Transform, &Vitality)>,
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
    if frame.open != access.open {
        frame.open.clone_from(&access.open);
    }
    frame.survivors.fill_with(|| None);
    for (s, pose, life) in &players {
        frame.survivors[s.id as usize] = Some(SurvivorFrame::capture(s, pose, *life, &game));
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
    mut access: ResMut<ZoneAccess>,
    mut players: Query<(Entity, &mut Survivor, &mut Transform, &mut Vitality), Without<Walker>>,
    mut enemies: Query<(Entity, &mut Walker, &mut Transform, &mut Vitality), Without<Survivor>>,
) {
    let Some(mut frame) = client.snapshot::<Frame>() else {
        return;
    };
    survival.round = frame.round;
    survival.remaining = frame.remaining;
    survival.intermission = frame.intermission;
    survival.over = frame.over;
    if access.open != frame.open {
        access.open = frame.open;
        access.refresh(&game.content);
    }
    // Consume entries as we update persistent entities. Leftovers are new arrivals.
    for (entity, mut s, mut pose, mut life) in &mut players {
        let Some(state) = frame.survivors[s.id as usize].take() else {
            commands.entity(entity).despawn();
            continue;
        };
        if let Some(received) = state.life.restore() {
            *life = received;
            pose.translation = state.position;
            state.apply(&mut s, &game);
        }
    }
    for (slot, state) in frame.survivors.into_iter().enumerate() {
        let Some(state) = state else { continue };
        let Some(life) = state.life.restore() else {
            continue;
        };
        let mut survivor = Survivor::new(slot as u8, state.name.clone(), &game);
        let pose = Transform::from_translation(state.position);
        let input = Control::looking(state.yaw, state.pitch);
        state.apply(&mut survivor, &game);
        commands.spawn((survivor, pose, life, Input(input), Visibility::Inherited));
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
        }
    }
    for (id, state) in frame.walkers {
        if let Ok(life) = Vitality::ordinary_actor(state.health, state.maximum) {
            let mut walker = Walker::new(id);
            walker.attack = state.attack;
            let pose = Transform::from_translation(state.position).with_rotation(state.rotation);
            commands.spawn((walker, pose, life, Visibility::Inherited));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let (view_ready, rigs) = super::display::ready_rigs(world);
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
            "prompt": s.prompt,
            "open_doors": doors,
            "position": pose.translation.to_array(), "velocity": s.player.velocity.to_array(),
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
                "rig_ready": rigs.contains(&entity),
                "health": life.current().unwrap_or_default(), "attack": walker.attack,
            })
        })
        .collect::<Vec<_>>();
    players.sort_unstable_by_key(|p| p["id"].as_u64());
    walkers.sort_unstable_by_key(|p| p["id"].as_u64());
    json!({"players": players, "walkers": walkers})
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
