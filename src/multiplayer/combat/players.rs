use super::{
    Battle, CommandsForTick, Control, KillFeed, LocalPlayer, Soldier, WeaponDefinition,
    bots::Bot,
    damage::Wounds,
    equipment::{Device, Item, Projectile, Throw},
    health,
    replication::Peers,
};
use crate::{
    environment::PLAYER_INGRESS_LAYER,
    hit_regions::Hitboxes,
    life::{PlayerLethalPolicy, Vitality},
    movement::{Mobility, MotionFeedback, SprintState},
    multiplayer::{
        Connection, Level, MatchConfig, Spawn,
        arsenal::{Gun, Loadout},
        network::MAX_PLAYERS,
        rules::{MatchRules, Mode, Phase, Presence},
    },
    player::{Player, PreviousEye, player_bounds},
    player_health::Recovery,
    weapons::{WeaponInventory, sample},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub(super) const FIRST_BOT: u32 = 128;

#[derive(Component, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    pub loadout: Loadout,
    pub streaks: [String; 3],
}

impl From<&MatchConfig> for Selection {
    fn from(config: &MatchConfig) -> Self {
        Self {
            loadout: config.loadout.clone(),
            streaks: config.streaks.clone(),
        }
    }
}

#[cfg(feature = "dev-tools")]
pub fn inspect_players(world: &mut World) -> serde_json::Value {
    let camera = world
        .query_filtered::<(&Transform, &Projection), With<super::CombatCamera>>()
        .single(world)
        .ok()
        .and_then(|(pose, projection)| match projection {
            Projection::Perspective(lens) => {
                Some((pose.translation.to_array(), lens.fov.to_degrees()))
            }
            _ => None,
        });
    let props: Vec<_> = world
        .query::<(Entity, &Device)>()
        .iter(world)
        .map(|(id, device)| device.prop(id))
        .collect();
    let shots: Vec<_> = world
        .query::<(Entity, &super::equipment::Projectile)>()
        .iter(world)
        .map(|(id, projectile)| projectile.prop(id))
        .collect();
    let mut query = world.query::<(
        &Soldier,
        &Vitality,
        &Transform,
        &Player,
        &SprintState,
        &Mobility,
        &WeaponInventory,
        &Throw,
        Has<LocalPlayer>,
        Has<Bot>,
    )>();
    let mut players = query
        .iter(world)
        .map(
            |(soldier, life, pose, player, sprint, mobility, inventory, hand, local, bot)| {
                let weapon = inventory.definition(&soldier.weapons);
                let devices = props
                    .iter()
                    .chain(&shots)
                    .filter(|prop| prop.owner == soldier.id)
                    .collect::<Vec<_>>();
                let mut value = serde_json::json!({
                    "id": soldier.id,
                    "name": soldier.name,
                    "team": soldier.team,
                    "bot": bot,
                    "local": local,
                    "health": health(life),
                    "position": pose.translation.to_array(),
                    "velocity": player.velocity.to_array(),
                    "yaw": player.yaw,
                    "pitch": player.pitch,
                    "height": player.height,
                    "eye_height": player.eye_height,
                    "grounded": player.grounded,
                    "crouched": player.crouched,
                    "prone": player.prone,
                    "sprinting": sprint.sprinting,
                    "sprint_remaining": sprint.remaining,
                    "ads": inventory.ads,
                    "slot": inventory.active_slot(),
                    "weapon": weapon.map(|w| w.id.0.trim_start_matches("weapon.")),
                    "magazine": inventory.active().map_or(0, |w| w.magazine),
                    "left_magazine": inventory.active().and_then(|w| w.left_magazine),
                    "capacity": weapon.map_or(0, |w| w.magazine),
                    "reserve": weapon.map_or(0, |w| inventory.reserve(w)),
                    "sequence": inventory.sequence,
                    "signal": inventory.signal,
                    "action": inventory.action,
                    "grenades": soldier.grenades,
                    "tactical": soldier.tactical,
                    "throwing": hand.busy(),
                    "hit_marker": soldier.hit_marker,
                    "damage_flash": soldier.damage_flash,
                    "respawn": soldier.respawn,
                    "killer": soldier.killer,
                    "jammed": soldier.jammed(),
                });
                if local {
                    value["camera_position"] = serde_json::json!(camera.map(|c| c.0));
                    value["vertical_fov"] = serde_json::json!(camera.map(|c| c.1));
                }
                if inventory
                    .active()
                    .is_some_and(|held| held.left_magazine.is_some())
                {
                    value["hand_reload"] = serde_json::json!([
                        inventory.hand_reload_timing(false),
                        inventory.hand_reload_timing(true)
                    ]);
                    value["hand_signals"] = serde_json::json!([
                        inventory.hand_signal(false),
                        inventory.hand_signal(true)
                    ]);
                }
                value["mantling"] = mobility.mantle.is_some().into();
                value["diving"] = mobility.dive.is_some().into();
                value["sliding"] = mobility
                    .dive
                    .is_some_and(|d| d.slide_remaining.is_some())
                    .into();
                value["recovery"] = mobility.recovery.into();
                value["status"] = serde_json::json!(soldier.status);
                value["loadout"] = serde_json::json!(soldier.loadout);
                value["devices"] = serde_json::json!(devices);
                value
            },
        )
        .collect::<Vec<_>>();
    players.sort_unstable_by_key(|value| value["id"].as_u64());
    serde_json::Value::Array(players)
}

#[cfg(feature = "dev-tools")]
pub fn choose_class(world: &mut World, id: u32, loadout: Loadout) -> Result<(), String> {
    loadout.validate()?;
    choice(world, id)?.loadout = loadout;
    Ok(())
}

#[cfg(feature = "dev-tools")]
pub fn choose_streaks(world: &mut World, id: u32, streaks: [String; 3]) -> Result<(), String> {
    if !crate::multiplayer::rules::valid_streaks(&streaks) {
        return Err("Choose three different scorestreaks".into());
    }
    choice(world, id)?.streaks = streaks;
    Ok(())
}

#[cfg(feature = "dev-tools")]
fn choice(world: &mut World, id: u32) -> Result<Mut<'_, Selection>, String> {
    let mut query = world.query::<(&Soldier, &mut Selection)>();
    let Some((_, selection)) = query.iter_mut(world).find(|(soldier, _)| soldier.id == id) else {
        return Err(format!("Player {id} is not in the match"));
    };
    Ok(selection)
}

#[derive(Bundle)]
pub(super) struct Pawn {
    pub soldier: Soldier,
    pub player: Player,
    pub position: Transform,
    pub previous_eye: PreviousEye,
    pub sprint: SprintState,
    pub mobility: Mobility,
    pub feedback: MotionFeedback,
    pub inventory: WeaponInventory,
    pub vitality: Vitality,
    pub bounds: Collider,
    pub layers: CollisionLayers,
    pub hitboxes: Hitboxes,
    pub visibility: Visibility,
    pub input: CommandsForTick,
    recovery: Recovery,
    wounds: Wounds,
    pub throwing: Throw,
}

pub(super) fn vitality(maximum: u32, health: u32) -> Vitality {
    let mut life = Vitality::human(
        health.clamp(1, maximum),
        maximum,
        1,
        PlayerLethalPolicy::SoloOrLastEligiblePlayer,
    )
    .expect("multiplayer health range");
    if health == 0 {
        life.kill_human().unwrap();
    }
    life
}

impl Pawn {
    pub(super) fn new(
        battle: &Battle,
        id: u32,
        name: String,
        team: u8,
        feet: Vec3,
        yaw: f32,
        class: Loadout,
        hardcore: bool,
    ) -> Self {
        let tuning = &battle.tuning;
        let height = tuning.standing_height;
        let mut soldier = Soldier {
            id,
            team,
            name,
            loadout: class,
            weapons: vec![],
            grenades: 0,
            tactical: 0,
            hit_marker: 0.,
            damage_flash: 0.,
            respawn: 0.,
            killer: None,
            status: default(),
            ghost: default(),
        };
        let inventory = soldier.equip();
        let health = if hardcore { 30 } else { 100 };
        Self {
            player: Player::standing(tuning, yaw),
            soldier,
            inventory,
            position: Transform::from_translation(feet + Vec3::Y * (height * 0.5)),
            previous_eye: PreviousEye(feet + Vec3::Y * tuning.eye_height),
            sprint: SprintState::new(tuning.sprint_seconds),
            mobility: default(),
            feedback: default(),
            vitality: vitality(health, health),
            bounds: player_bounds(tuning.radius, height),
            layers: CollisionLayers::new(PLAYER_INGRESS_LAYER, LayerMask::NONE),
            hitboxes: Hitboxes::humanoid(height, tuning.radius),
            visibility: Visibility::Inherited,
            input: CommandsForTick {
                current: Control::looking(yaw, 0.),
                ..default()
            },
            recovery: default(),
            wounds: default(),
            throwing: default(),
        }
    }
}

fn is_reward(id: &str) -> bool {
    matches!(id, "weapon.m32_mp" | "weapon.minigun_mp")
}

impl Soldier {
    pub(super) fn equip_reward(
        &mut self,
        inventory: &mut WeaponInventory,
        weapon: WeaponDefinition,
    ) {
        inventory.equip_reward(&weapon);
        self.weapons.retain(|w| !is_reward(&w.id.0));
        self.weapons.push(weapon);
    }

    pub(super) fn replica_weapon(
        &mut self,
        inventory: &mut WeaponInventory,
        id: &str,
    ) -> Option<&WeaponDefinition> {
        if let Some(index) = self.weapons.iter().position(|w| w.id.0 == id) {
            let weapon = &self.weapons[index];
            inventory.equip_replica(weapon, &self.weapons);
            return Some(weapon);
        }
        // Only handheld scorestreaks can appear outside the replicated class.
        if !is_reward(id) {
            return None;
        }
        self.equip_reward(
            inventory,
            Gun::new(id.strip_prefix("weapon.")?).definition()?,
        );
        self.weapons.last()
    }

    fn class_weapons(&self) -> Vec<WeaponDefinition> {
        let mut weapons = self.loadout.definitions();
        if self.loadout.has_perk("fast_hands") {
            for weapon in &mut weapons {
                let m = &mut weapon.mechanics;
                m.equip_seconds *= 0.5;
                m.quick_equip_seconds *= 0.5;
                m.empty_equip_seconds *= 0.5;
                m.unequip_seconds *= 0.5;
                m.empty_unequip_seconds *= 0.5;
            }
        }
        weapons
    }

    pub(super) fn replace_gun(&mut self, slot: usize, gun: Gun) {
        // Selection is the class for the next spawn. The current loadout follows
        // the physical guns, including their sights, camo and off-hand definitions.
        let kit = &mut self.loadout;
        if kit.primary.is_none() {
            kit.primary = kit
                .secondary
                .take()
                .or_else(|| Some(Gun::new("knife_held_mp")));
        }
        if slot == 0 {
            kit.primary = Some(gun);
        } else {
            kit.secondary = Some(gun);
        }
        let mut weapons = self.class_weapons();
        for weapon in self.weapons.drain(..) {
            if (weapon.id.0 == "weapon.knife_held_mp" || is_reward(&weapon.id.0))
                && !weapons.iter().any(|other| other.id == weapon.id)
            {
                weapons.push(weapon);
            }
        }
        self.weapons = weapons;
    }

    pub(super) fn equip(&mut self) -> WeaponInventory {
        self.grenades = self.loadout.lethal.len() as u8;
        self.tactical = self.loadout.tactical.len() as u8;
        self.weapons = self.class_weapons();
        let mut inventory = WeaponInventory::default();
        // Extra definitions cover the off hand of dual weapons.
        let slots = usize::from(self.loadout.primary.is_some())
            + usize::from(self.loadout.secondary.is_some());
        for weapon in self.weapons.iter().take(slots.max(1)) {
            inventory
                .grant(weapon)
                .expect("validated multiplayer weapon slot");
        }
        if let Some(first) = self.weapons.first() {
            inventory.equip_new(first);
        }
        if let Some(knife) = Gun::new("knife_held_mp").definition() {
            inventory.set_melee_override(Some(knife.id.clone()));
            if !self.weapons.iter().any(|weapon| weapon.id == knife.id) {
                self.weapons.push(knife);
            }
        }
        inventory
    }

    pub(super) fn perk(&self, rules: &MatchRules, perk: &str) -> bool {
        if rules.mode != Mode::Sharpshooter {
            return self.loadout.has_perk(perk);
        }
        let streak = rules.player(self.id).map_or(0, |p| p.kills_in_row);
        match perk {
            "toughness" => streak >= 1,
            "lightweight" => streak >= 2,
            "extreme_conditioning" => streak >= 4,
            _ => false,
        }
    }
}

pub(super) fn mode_class(rules: &MatchRules, id: u32, chosen: &Loadout) -> Loadout {
    let Some(weapon) = rules.weapon(id) else {
        return chosen.clone();
    };
    let mut loadout = Loadout::empty();
    let mut gun = Gun::new(weapon);
    gun.attachments
        .extend(rules.attachments(id).map(str::to_owned));
    loadout.primary = Some(gun);
    if rules.mode == Mode::SticksAndStones {
        loadout.secondary = Some(Gun::new("knife_ballistic_mp"));
        loadout.lethal.push("hatchet_mp".into());
    }
    loadout
}

#[derive(Default)]
struct Occupants {
    positions: Vec<(u8, Vec3)>,
    teams: [u8; 6],
}

impl Occupants {
    fn team(&self, count: u8) -> u8 {
        (0..count)
            .min_by_key(|&team| self.teams[team as usize])
            .unwrap_or(0)
    }

    fn reserve(&mut self, team: u8, position: Vec3) {
        self.teams[team as usize] += 1;
        self.positions.push((team, position));
    }

    fn spawn<'a>(
        &mut self,
        level: &'a Level,
        rules: &MatchRules,
        team: u8,
        first: bool,
        seed: u64,
    ) -> &'a Spawn {
        let mode = rules.mode;
        let attack = team == rules.attacking_team();
        let side = if attack { "allies" } else { "axis" };
        let role = if attack { "attacker" } else { "defender" };
        let start = if first { "_start" } else { "" };
        let kind = match mode {
            Mode::Domination if first => format!("mp_dom_spawn_{side}_start"),
            Mode::Domination => "mp_dom_spawn".into(),
            Mode::SearchAndDestroy => format!("mp_sd_spawn_{role}"),
            Mode::Demolition => format!("mp_dem_spawn_{role}{start}"),
            Mode::CaptureTheFlag | Mode::OneFlag => format!("mp_ctf_spawn_{side}{start}"),
            _ if mode.party() => "mp_wager_spawn".into(),
            Mode::FreeForAll => "mp_dm_spawn".into(),
            _ if first && rules.settings.team_count > 2 => {
                format!("mp_tdm_spawn_team{}_start", team + 1)
            }
            _ if first => format!("mp_tdm_spawn_{side}_start"),
            _ => "mp_tdm_spawn".into(),
        };
        let candidates = [
            kind.as_str(),
            if mode.team_based() {
                "mp_tdm_spawn"
            } else {
                "mp_dm_spawn"
            },
        ];
        let preferred = candidates
            .into_iter()
            .find(|&kind| level.spawns.iter().any(|s| s.kind == kind));
        let rank = |index: usize, point: &Spawn| {
            let mut nearest_enemy_sq = 35_f32 * 35.;
            let mut occupied = false;
            for &(other, position) in &self.positions {
                let distance_sq = point.position.distance_squared(position);
                occupied |= distance_sq < 1.1 * 1.1;
                if !mode.team_based() || team != other {
                    nearest_enemy_sq = nearest_enemy_sq.min(distance_sq);
                }
            }
            let noise = sample(seed.wrapping_add(index as u64)) * 2.;
            let priority = if preferred.is_some_and(|kind| kind == point.kind) {
                100.
            } else {
                0.
            };
            priority + noise + nearest_enemy_sq.sqrt() - if occupied { 1000. } else { 0. }
        };
        let (_, spawn) = level
            .spawns
            .iter()
            .enumerate()
            .map(|(i, point)| (rank(i, point), point))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("validated multiplayer spawn points");
        self.reserve(team, spawn.position);
        spawn
    }
}

fn spawn(
    battle: &Battle,
    level: &Level,
    rules: &mut MatchRules,
    occupied: &mut Occupants,
    id: u32,
    name: String,
    choice: &Selection,
    first: bool,
) -> Pawn {
    let team = rules.player(id).expect("joined before spawn").team;
    let point = occupied.spawn(level, rules, team, first, (id as u64) << 32 | battle.tick);
    let class = mode_class(rules, id, &choice.loadout);
    if !rules.mode.party() {
        rules.select_streaks(id, choice.streaks.clone());
        rules.set_hardline(id, class.has_perk("hardline"));
    }
    Pawn::new(
        battle,
        id,
        name,
        team,
        point.position,
        point.yaw,
        class,
        rules.settings.hardcore,
    )
}

pub(super) fn roster(
    mut commands: Commands,
    battle: Res<Battle>,
    level: Res<Level>,
    config: Res<MatchConfig>,
    mut peers: ResMut<Peers>,
    mut rules: ResMut<MatchRules>,
    mut players: Query<(
        Entity,
        &mut Soldier,
        &Player,
        &Transform,
        &Vitality,
        &mut Wounds,
    )>,
    devices: Query<(Entity, &Device)>,
    shots: Query<(Entity, &Projectile)>,
    mut feed: ResMut<KillFeed>,
) {
    if (battle.tick != 1 && !peers.changed) || rules.phase == Phase::Finished {
        return;
    }
    peers.changed = false;
    let capacity = match config.connection {
        Connection::Host { capacity, .. } => capacity,
        _ => MAX_PLAYERS,
    };
    // A client loading its map has a network slot but cannot replace a bot yet.
    let ready = peers
        .slots
        .iter()
        .flatten()
        .filter(|peer| peer.entity.is_some() || peer.initial.is_some())
        .count();
    let human_count = u8::from(!battle.headless) + ready as u8;
    let bot_count = config.bots.min(capacity.saturating_sub(human_count));
    let mut occupied = Occupants::default();
    let mut existing_bots = 0;
    for (entity, soldier, player, transform, life, _) in &players {
        let bot = soldier.id >= FIRST_BOT;
        let departing = if bot {
            soldier.id >= FIRST_BOT + u32::from(bot_count)
        } else {
            matches!(config.connection, Connection::Host { .. })
                && (battle.headless || soldier.id != 0)
                && peers.slots[soldier.id as usize]
                    .as_ref()
                    .and_then(|p| p.entity)
                    != Some(entity)
        };
        if departing {
            rules.remove_player(soldier.id);
            commands.entity(entity).despawn();
            continue;
        }
        existing_bots += u8::from(bot);
        occupied.teams[soldier.team as usize] += 1;
        if health(life) > 0 {
            occupied
                .positions
                .push((soldier.team, feet(player, transform)));
        }
    }
    // Slots can be reassigned in this tick. Retire the old owner's state
    // after departures, while the slot is still absent from the standings.
    let present = |id| rules.players.contains_key(&id);
    for (entity, owner) in devices
        .iter()
        .map(|(e, d)| (e, d.owner))
        .chain(shots.iter().map(|(e, s)| (e, s.owner)))
    {
        if !present(owner) {
            commands.entity(entity).despawn();
        }
    }
    for (_, mut soldier, _, _, _, mut wound) in &mut players {
        soldier.killer.take_if(|id| !present(*id));
        wound.attackers.retain(|&(id, _)| present(id));
    }
    feed.0
        .retain(|event| present(event.victim) && event.killer.is_none_or(present));

    let mut join = |id, name: String, choice: Selection| {
        let team = occupied.team(rules.settings.team_count);
        if !rules.join(id, team) {
            return None;
        }
        let pawn = spawn(
            &battle,
            &level,
            &mut rules,
            &mut occupied,
            id,
            name.clone(),
            &choice,
            true,
        );
        let mut entity = commands.spawn((Name::new(name), pawn, choice));
        if id >= FIRST_BOT {
            entity.insert(Bot::default());
        } else if id == 0 && !battle.headless {
            entity.insert(LocalPlayer);
        }
        Some(entity.id())
    };
    if battle.tick == 1 && !battle.headless {
        join(0, config.name.clone(), Selection::from(&*config));
    }
    for (id, seat) in peers.slots.iter_mut().enumerate() {
        if let Some(peer) = seat
            && peer.entity.is_none()
            && let Some(choice) = peer.initial.take()
        {
            peer.entity = join(id as u32, std::mem::take(&mut peer.name), choice);
        }
    }
    for index in existing_bots..bot_count {
        let id = FIRST_BOT + index as u32;
        join(id, format!("Bot {}", index + 1), Bot::selection(index));
    }
    rules.check_elimination();
}

pub(super) fn feet(player: &Player, transform: &Transform) -> Vec3 {
    transform.translation - Vec3::Y * (player.height * 0.5)
}

pub(super) fn respawn(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    battle: Res<Battle>,
    level: Res<Level>,
    config: Res<MatchConfig>,
    mut rules: ResMut<MatchRules>,
    mut devices: Query<&mut Device>,
    mut players: Query<(
        Entity,
        &mut Soldier,
        &Player,
        &Transform,
        &Vitality,
        &mut Selection,
        Has<LocalPlayer>,
        &CommandsForTick,
    )>,
) {
    let mut pending = false;
    for (_, mut soldier, _, _, life, mut choice, local, _) in &mut players {
        if local && config.is_changed() {
            choice.set_if_neq(Selection::from(&*config));
        }
        if health(life) == 0 {
            soldier.respawn = (soldier.respawn - time.delta_secs()).max(0.);
            pending |= soldier.respawn == 0. && rules.can_respawn(soldier.id);
        }
    }
    if !pending {
        return;
    }
    let round_start = rules.at_round_start();
    let mut occupied = Occupants::default();
    for (_, soldier, player, pose, life, ..) in &players {
        if health(life) != 0 {
            occupied.reserve(soldier.team, feet(player, pose));
        }
    }
    for (entity, soldier, _, _, life, choice, _, input) in &players {
        if health(life) != 0 || soldier.respawn > 0. || !rules.respawn(soldier.id) {
            continue;
        }
        let mut pawn = spawn(
            &battle,
            &level,
            &mut rules,
            &mut occupied,
            soldier.id,
            soldier.name.clone(),
            choice,
            round_start,
        );
        // Holding a button through death is not a second grenade, melee or streak press.
        pawn.input.previous = input.previous;
        if let Some(mut insertion) = devices.iter_mut().find(|device| {
            device.kind == Item::Insertion && device.owner == soldier.id && device.health > 0
        }) {
            let forward = insertion.forward;
            let yaw = (-forward.x).atan2(-forward.z);
            pawn.position.translation = insertion.position + Vec3::Y * (0.5 * pawn.player.height);
            pawn.previous_eye.0 = pawn.player.eye(&pawn.position);
            pawn.player.yaw = yaw;
            pawn.input.current = Control::looking(yaw, 0.);
            insertion.health = 0;
        }
        commands
            .entity(entity)
            .remove::<ColliderDisabled>()
            .insert(pawn);
    }
}

pub(super) fn objectives(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut rules: ResMut<MatchRules>,
    mut players: Query<(
        Entity,
        &mut Soldier,
        &Player,
        &Transform,
        &mut Vitality,
        &CommandsForTick,
        &Mobility,
    )>,
    mut present: Local<Vec<Presence>>,
) {
    if players.is_empty() || rules.phase == Phase::Finished {
        return;
    }
    present.clear();
    present.extend(
        players
            .iter()
            .filter(|(_, _, _, _, life, _, _)| health(life) > 0)
            .map(|(_, soldier, player, pose, _, input, mobility)| Presence {
                id: soldier.id,
                position: feet(player, pose),
                interacting: input.current.interact && !soldier.remote_camera() && !mobility.busy(),
            }),
    );
    rules.tick(time.delta_secs(), &present);
    for (entity, mut soldier, _, _, mut vitality, _, _) in &mut players {
        if !rules.alive(soldier.id) && health(&vitality) > 0 {
            vitality.kill_human().unwrap();
            soldier.killer = None;
            soldier.respawn = 0.;
            commands
                .entity(entity)
                .insert((Visibility::Hidden, ColliderDisabled));
        }
    }
}

pub(super) fn update_mode_weapons(
    rules: Res<MatchRules>,
    mut players: Query<(&mut Soldier, &mut WeaponInventory, &Vitality)>,
) {
    if !rules.mode.party() {
        return;
    }
    for (mut soldier, mut inventory, life) in &mut players {
        if health(life) == 0 {
            continue;
        }
        let Some(weapon) = rules.weapon(soldier.id) else {
            continue;
        };
        if !soldier
            .loadout
            .primary
            .as_ref()
            .is_some_and(|gun| gun.weapon == weapon)
        {
            soldier.loadout = mode_class(&rules, soldier.id, &soldier.loadout);
            *inventory = soldier.equip();
        }
        if rules.mode == Mode::OneInTheChamber {
            let bullets = rules.player(soldier.id).unwrap().bullets as u32;
            if let Some(definition) = inventory.definition(&soldier.weapons) {
                inventory.set_ammo(definition, bullets, None, 0);
            }
        }
    }
}
