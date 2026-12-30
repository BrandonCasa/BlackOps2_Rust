use crate::{
    GameState,
    assets::GameDefinition,
    environment::parts::{PartState, Parts},
    gameplay::{GameStep, Session, SessionEntity},
    input::GameInput,
    interactions::{InteractionFocus, InteractionRejection},
    life::{LifeState, Vitality},
    player::Player,
    staff_upgrades::{CHAMBER_ORDER, RECIPES},
    weapons::WeaponInventory,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
mod source;
pub(crate) const SHIELD_HEALTH: u32 = 1500;

#[derive(Clone, serde::Deserialize)]
pub struct BenchDefinition {
    pub id: String,
    pub source_trigger: String,
    pub targetname: String,
    pub equipname: String,
    pub weaponname: String,
    pub hint: String,
    pub position: [f32; 3],
    pub angles: [f32; 3],
    pub dimensions: [f32; 3],
    pub use_seconds: f32,
    pub persistent: bool,
    pub delete_source: bool,
    pub require_look_at: bool,
}

#[derive(Component, Default)]
pub struct BuildableInventory {
    pub equipped: Option<String>,
    pub owned: BTreeSet<String>,
    pub shield_health: u32,
    pub shield_held: bool,
    pub shield_attack: f32,
    pub deployed_shield: Option<Entity>,
}

impl BuildableInventory {
    pub(crate) fn remove_item(&mut self, id: &str) {
        self.owned.remove(id);
        if id == SHIELD {
            self.shield_held = false;
            self.shield_health = 0;
            self.shield_attack = 0.;
        }
        if self.equipped.as_deref() == Some(id) {
            self.equipped = self.owned.first().cloned();
        }
    }

    /// Report a break so each attack can choose its own feedback. TranZit
    /// consumes its riot shield through Assembly on the next device update.
    pub(crate) fn damage_shield(&mut self, amount: u32) -> bool {
        self.shield_health = self.shield_health.saturating_sub(amount);
        if self.shield_health != 0 {
            return false;
        }
        self.remove_item(SHIELD);
        true
    }
}

#[test]
fn breaking_an_origins_shield_keeps_other_equipment_and_clears_a_stale_attack() {
    for equipped in [SHIELD, DRONE] {
        let mut gear = BuildableInventory {
            equipped: Some(equipped.into()),
            owned: [SHIELD.into(), DRONE.into()].into(),
            shield_held: true,
            shield_health: SHIELD_HEALTH,
            shield_attack: 0.6,
            ..default()
        };
        assert!(!gear.damage_shield(SHIELD_HEALTH - 1));
        assert!(gear.shield_held && gear.owned.contains(SHIELD));
        assert_eq!(gear.shield_health, 1);
        assert!(gear.damage_shield(100));
        assert_eq!(gear.shield_health, 0);
        assert!(!gear.shield_held);
        assert_eq!(gear.shield_attack, 0.);
        assert_eq!(gear.equipped.as_deref(), Some(DRONE));
        assert_eq!(gear.owned, BTreeSet::from([DRONE.to_owned()]));
    }
}

#[test]
fn broken_riot_shield_remains_visible_to_the_device_cleanup_system() {
    let mut gear = BuildableInventory {
        owned: ["riotshield_zm".into()].into(),
        shield_held: true,
        shield_health: 100,
        ..default()
    };
    assert!(gear.damage_shield(100));
    assert!(gear.owned.contains("riotshield_zm"));
    assert!(!gear.shield_held);
}

#[derive(Resource, Default)]
pub struct Crafting {
    pub crafted: BTreeSet<String>,
    pub records: BTreeSet<String>,
    pub gramophone: bool,
    benches: BTreeMap<usize, &'static str>,
    bench_positions: Vec<Vec3>,
    selected: BTreeMap<usize, &'static str>,
    active: Option<Entity>,
    progress: f32,
    latched: bool,
    sound: Option<Entity>,
}
#[derive(Component)]
pub(crate) enum CraftTarget {
    Part(String),
    Bench(usize, &'static str),
}
pub(crate) const SHIELD: &str = "tomb_shield_zm";
pub(crate) const DRONE: &str = "equip_dieseldrone_zm";
fn recipe_name(recipe: &str) -> &'static str {
    match recipe {
        SHIELD => "Zombie Shield",
        DRONE => "Maxis Drone",
        "elemental_staff_air" => "Wind Staff",
        "elemental_staff_water" => "Ice Staff",
        "elemental_staff_fire" => "Fire Staff",
        "elemental_staff_lightning" => "Lightning Staff",
        _ => "Buildable",
    }
}
pub(crate) fn part_name(id: &str) -> &'static str {
    match id.strip_prefix("part.").and_then(|s| s.split_once('.')) {
        Some(("gramophone_vinyl", "player")) => "Gramophone",
        Some(("gramophone_vinyl", "master")) => "Black Record",
        Some(("gramophone_vinyl", "air")) => "Wind Record",
        Some(("gramophone_vinyl", "ice")) => "Ice Record",
        Some(("gramophone_vinyl", "fire")) => "Fire Record",
        Some(("gramophone_vinyl", "elec")) => "Lightning Record",
        Some(("elemental_staff_air", "gem")) => "Wind Crystal",
        Some(("elemental_staff_water", "gem")) => "Ice Crystal",
        Some(("elemental_staff_fire", "gem")) => "Fire Crystal",
        Some(("elemental_staff_lightning", "gem")) => "Lightning Crystal",
        Some(("elemental_staff_air", _)) => "Wind Staff part",
        Some(("elemental_staff_water", _)) => "Ice Staff part",
        Some(("elemental_staff_fire", _)) => "Fire Staff part",
        Some(("elemental_staff_lightning", _)) => "Lightning Staff part",
        Some((DRONE, "brain")) => "Maxis's brain",
        Some((DRONE, _)) => "Maxis Drone part",
        Some((SHIELD, _)) => "Zombie Shield part",
        _ => "part",
    }
}
pub(crate) fn staff_piece(index: usize, piece: usize) -> &'static str {
    source::STAFFS[index][piece].0
}

pub(crate) fn gem(index: usize) -> &'static str {
    staff_piece(index, 3)
}

pub(crate) fn requirements(recipe: &str) -> impl ExactSizeIterator<Item = &'static str> {
    let pieces: &[source::PartModel] = match recipe {
        SHIELD => &source::SHIELD,
        DRONE => &source::DRONE,
        _ => RECIPES
            .iter()
            .position(|&id| id == recipe)
            .map_or(&[][..], |i| &source::STAFFS[i]),
    };
    pieces.iter().map(|&(id, _)| id)
}

fn available(recipe: &str, parts: &Parts) -> bool {
    let mut required = requirements(recipe);
    required.len() > 0
        && required.all(|id| matches!(parts.pieces.get(id), Some(PartState::Owned { .. })))
}

#[cfg(feature = "dev-tools")]
pub(crate) fn start_at(
    In((player, in_chamber)): In<(Entity, bool)>,
    mut commands: Commands,
    mut crafting: ResMut<Crafting>,
    mut parts: ResMut<Parts>,
    mut equipment: Query<&mut BuildableInventory>,
    game: Res<GameDefinition>,
) {
    let mut set = |id: &str, state| {
        if let Some(PartState::Available { entity }) = parts.pieces.insert(id.into(), state) {
            commands.entity(Entity::from_bits(entity)).try_despawn();
        }
    };
    for &(name, _) in source::PART_SITES {
        if let Some(record) = name.strip_prefix("part.gramophone_vinyl.") {
            set(
                name,
                PartState::Owned {
                    player: player.to_bits(),
                },
            );
            if record != "player" {
                crafting.records.insert(record.into());
            }
        }
    }
    crafting.gramophone = !in_chamber;
    for recipe in RECIPES.into_iter().chain([DRONE]) {
        for id in requirements(recipe) {
            set(id, PartState::Consumed);
        }
        crafting.crafted.insert(recipe.into());
    }
    let table = game
        .environment
        .crafting_benches
        .iter()
        .position(|bench| bench.equipname == "open_table")
        .expect("Maxis Drone workbench");
    crafting.benches.insert(table, DRONE);
    let mut inventory = equipment.get_mut(player).expect("player buildables");
    inventory.owned.insert(DRONE.into());
    inventory.equipped = Some(DRONE.into());
}

pub struct CraftingPlugin;
impl Plugin for CraftingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            recover_crystals
                .in_set(GameStep::PlayerLife)
                .run_if(in_state(GameState::Playing)),
        );
        app.init_resource::<Crafting>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (setup, bind_parts)
                    .chain()
                    .in_set(crate::session::SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                select_interaction.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                FixedUpdate,
                (interact, bind_parts, craft_audio)
                    .chain()
                    .in_set(GameStep::Interactions)
                    .after(crate::stations::interact)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn setup(
    mut commands: Commands,
    mut crafting: ResMut<Crafting>,
    mut parts: ResMut<Parts>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
) {
    *crafting = Crafting::default();
    for &(id, sites) in source::PART_SITES {
        let position = Vec3::from_array(sites[session.random() as usize % sites.len()]);
        let entity = commands
            .spawn((
                CraftTarget::Part(id.into()),
                SessionEntity,
                Transform::from_translation(position),
                Visibility::Inherited,
            ))
            .id();
        parts.reveal(id, entity);
    }
    for (index, bench) in game.environment.crafting_benches.iter().enumerate() {
        let position = Vec3::from_array(bench.position);
        crafting.bench_positions.push(position);
        let Some(name) = ["open_table", SHIELD, DRONE]
            .into_iter()
            .chain(RECIPES)
            .find(|&name| name == bench.equipname)
        else {
            continue;
        };
        commands.spawn((
            CraftTarget::Bench(index, name),
            SessionEntity,
            Transform::from_translation(position),
        ));
    }
}
pub(crate) fn part_rotation(position: Vec3) -> Option<Quat> {
    let (_, [pitch, yaw, roll]) = source::PART_ROTATIONS
        .iter()
        .find(|(point, _)| Vec3::from_array(*point).distance_squared(position) < 0.0004)?;
    Some(crate::staff_puzzles::native_rotation(*pitch, *yaw, *roll))
}

pub(crate) fn pickup_rotation(id: &str, position: Vec3) -> Option<Quat> {
    // Offstage pickups retain their authored angles at the actual drop site.
    part_rotation(match id {
        "part.elemental_staff_water.upper_staff" => Vec3::new(264.4648, -16.9926, 198.5264),
        "part.elemental_staff_water.middle_staff" => Vec3::new(265.4808, -16.9926, 198.5264),
        "part.elemental_staff_water.lower_staff" => Vec3::new(266.15898, -17.04213, 198.528178),
        "part.elemental_staff_fire.lower_staff" => Vec3::new(260.94182, -17.156684, 203.325222),
        _ => position,
    })
}

fn bind_parts(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    parts: Query<(Entity, &CraftTarget, &Transform), (Added<CraftTarget>, Without<WorldAssetRoot>)>,
) {
    for (entity, target, pose) in &parts {
        let CraftTarget::Part(id) = target else {
            continue;
        };
        let Some(model) = source::model(id) else {
            continue;
        };
        let Some(scene) = crate::assets::native_scene(&game, model) else {
            continue;
        };
        let mut transform = *pose;
        if let Some(rotation) = pickup_rotation(id, pose.translation) {
            transform.rotation = rotation;
        }
        commands
            .entity(entity)
            .insert((WorldAssetRoot(server.load(scene.clone())), transform));
    }
}
impl Crafting {
    pub(crate) fn all_staffs_crafted(&self) -> bool {
        RECIPES
            .into_iter()
            .all(|staff| self.crafted.contains(staff))
    }

    fn recipe(&self, index: usize, name: &'static str, parts: &Parts) -> Option<&'static str> {
        if name != "open_table" {
            return Some(name);
        }
        if let Some(recipe) = self.benches.get(&index) {
            return Some(recipe);
        }
        match (self.crafted.contains(SHIELD), self.crafted.contains(DRONE)) {
            (true, true) => None,
            (true, false) => Some(DRONE),
            (false, true) => Some(SHIELD),
            (false, false) => Some(self.selected.get(&index).copied().unwrap_or_else(|| {
                if !available(SHIELD, parts) && available(DRONE, parts) {
                    DRONE
                } else {
                    SHIELD
                }
            })),
        }
    }
}

#[test]
fn open_table_prefers_a_complete_recipe_until_the_player_selects_another() {
    let mut crafting = Crafting::default();
    let mut parts = Parts::default();
    let table = "open_table";
    assert_eq!(crafting.recipe(2, table, &parts), Some(SHIELD));
    for id in requirements(DRONE) {
        parts
            .pieces
            .insert(id.into(), PartState::Owned { player: 0 });
    }
    assert_eq!(crafting.recipe(2, table, &parts), Some(DRONE));
    crafting.selected.insert(2, SHIELD);
    assert_eq!(crafting.recipe(2, table, &parts), Some(SHIELD));
    assert_eq!(crafting.recipe(3, table, &parts), Some(DRONE));
    crafting.crafted.insert(SHIELD.into());
    assert_eq!(crafting.recipe(2, table, &parts), Some(DRONE));
    crafting.crafted.insert(DRONE.into());
    assert_eq!(crafting.recipe(2, table, &parts), None);
    crafting.benches.insert(2, SHIELD);
    assert_eq!(crafting.recipe(2, table, &parts), Some(SHIELD));
}

fn select_interaction(
    search: Res<crate::interactions::InteractionSearch>,
    spatial: SpatialQuery,
    targets: Query<(Entity, &CraftTarget, &Transform)>,
    players: Query<(&WeaponInventory, &BuildableInventory)>,
    portals: Res<crate::portals::Portals>,
    upgrades: Res<crate::staff_upgrades::StaffUpgrades>,
    quest: Res<crate::quests::MainQuest>,
    deployment: Res<crate::buildables::BuildableState>,
    crafting: Res<Crafting>,
    parts: Res<Parts>,
) {
    let Ok((inventory, equipment)) = players.get(search.owner) else {
        return;
    };
    for (entity, target, pose) in &targets {
        let point = pose.translation + Vec3::Y * 0.35;
        let Some(score) = search.visible(&spatial, point, 2.54, 0.85, 0.12) else {
            continue;
        };
        let fallback = match target {
            CraftTarget::Part(id) => {
                if !matches!(
                    parts.pieces.get(id),
                    Some(PartState::Available { entity: e }) if *e == entity.to_bits()
                ) {
                    continue;
                }
                if id.ends_with(".gem")
                    && !CHAMBER_ORDER
                        .iter()
                        .zip(portals.crystals_ready)
                        .any(|(&index, ready)| ready && id == gem(index))
                {
                    continue;
                }
                false
            }
            CraftTarget::Bench(index, name) => {
                let Some(recipe) = crafting.recipe(*index, name, &parts) else {
                    continue;
                };
                if let Some(i) = RECIPES.iter().position(|r| *r == recipe)
                    && (upgrades.inserted[i]
                        || quest.placed.contains(&crate::staff_upgrades::ELEMENTS[i])
                        || inventory.owns_staff(upgrades.weapon(i)))
                {
                    continue;
                }
                if equipment.owned.contains(recipe)
                    || recipe == DRONE
                        && crafting.crafted.contains(recipe)
                        && (deployment.drone_disabled
                            || deployment.drone.is_some()
                            || deployment.drone_cooldown > 0.)
                {
                    continue;
                }
                !crafting.crafted.contains(recipe) && !available(recipe, &parts)
            }
        };
        search.offer(entity, score, fallback);
    }
}

pub(crate) fn interact(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut input: ResMut<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    definition: Res<GameDefinition>,
    targets: Query<(Entity, &CraftTarget, &Transform), Without<Player>>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &Vitality,
            &mut WeaponInventory,
            &mut BuildableInventory,
            &mut crate::equipment::GrenadeInventory,
            &mut crate::equipment::TacticalInventory,
            &mut crate::mines::MineInventory,
            Has<crate::perks::PerkDrinking>,
        ),
        With<Player>,
    >,
    deployment: Res<crate::buildables::BuildableState>,
    reserved: Query<&crate::actions::HandReservation>,
    upgrades: Res<crate::staff_upgrades::StaffUpgrades>,
    mut crafting: ResMut<Crafting>,
    mut parts: ResMut<Parts>,
    mut focus: ResMut<InteractionFocus>,
) {
    if !input.continuing_use() && (crafting.latched || crafting.progress > 0.) {
        crafting.latched = false;
        crafting.progress = 0.;
    }
    let Ok((
        owner,
        _,
        _,
        _,
        mut inventory,
        mut equipment,
        mut grenades,
        mut tactical,
        mut mines,
        drinking,
    )) = players.single_mut()
    else {
        return;
    };
    let building = reserved
        .get(owner)
        .is_ok_and(|reservation| reservation.action == crate::actions::HandAction::Crafting);
    let Some((entity, target, _)) = focus.target.and_then(|e| targets.get(e).ok()) else {
        if crafting.active.is_some() {
            crafting.progress = 0.;
            crafting.active = None;
        }
        if building {
            commands
                .entity(owner)
                .remove::<crate::actions::HandReservation>();
        }
        return;
    };
    if crafting.active != Some(entity) {
        crafting.progress = 0.;
        crafting.active = Some(entity);
    }
    focus.progress = 0.;
    let key = settings.label(crate::input::Action::Interact);
    let busy = (!building && reserved.contains(owner)) || drinking;
    match target {
        CraftTarget::Part(id) => {
            if building {
                commands
                    .entity(owner)
                    .remove::<crate::actions::HandReservation>();
                crafting.progress = 0.;
            }
            focus.prompt = format!("Press {key} to collect {}", part_name(id));
            if input.use_held && !crafting.latched && !busy && parts.take(id, entity, owner) {
                crafting.latched = true;
                if id.starts_with("part.gramophone_vinyl.") {
                    let record = id.trim_start_matches("part.gramophone_vinyl.");
                    if record == "player" {
                        crafting.gramophone = true;
                    } else {
                        crafting.records.insert(record.into());
                    }
                }
                commands.entity(entity).despawn();
                crate::audio::emit(
                    &mut commands,
                    "zmb_craftable_pickup",
                    crate::audio::SoundSource::attached(owner),
                );
                let line = if id == "part.gramophone_vinyl.player" {
                    "pickup_gramophone"
                } else if id.starts_with("part.gramophone_vinyl.") {
                    "pickup_record"
                } else if id.starts_with("part.tomb_shield_zm.") {
                    "build_zs_pickup"
                } else if id == "part.equip_dieseldrone_zm.brain" {
                    "pickup_brain"
                } else if id.starts_with("part.equip_dieseldrone_zm.") {
                    "build_dd_pickup"
                } else if id.ends_with(".gem") {
                    "pickup_crystal"
                } else {
                    "pickup_staff_part"
                };
                crate::audio::voice(&mut commands, line, owner);
                focus.accepted += 1;
            }
        }
        CraftTarget::Bench(index, name) => {
            let Some(bench) = definition.environment.crafting_benches.get(*index) else {
                return;
            };
            let Some(recipe) = crafting.recipe(*index, name, &parts) else {
                return;
            };
            let can_cycle = *name == "open_table"
                && !crafting.crafted.contains(SHIELD)
                && !crafting.crafted.contains(DRONE);
            let recipe = if can_cycle && input.buildable {
                input.buildable = false;
                let next = if recipe == SHIELD { DRONE } else { SHIELD };
                crafting.selected.insert(*index, next);
                crafting.progress = 0.;
                next
            } else {
                recipe
            };
            let crafted = crafting.crafted.contains(recipe);
            let label = recipe_name(recipe);
            let ready = crafted || available(recipe, &parts);
            focus.prompt = if crafted {
                format!("Press {key} to take the {label}")
            } else if ready {
                format!("Hold {key} to craft the {label}")
            } else {
                format!("{label}: missing parts")
            };
            if can_cycle {
                let cycle = settings.label(crate::input::Action::Buildable);
                focus.prompt.push_str(&format!("  [{cycle}] Switch recipe"));
            }
            focus.hold_seconds = if crafted { 0. } else { bench.use_seconds };
            let pressed = input.use_held && !crafting.latched && !busy;
            if !pressed || !ready {
                if crafting.progress != 0. {
                    crafting.progress = 0.;
                }
                if building {
                    commands
                        .entity(owner)
                        .remove::<crate::actions::HandReservation>();
                }
                if pressed {
                    focus.rejection = Some(InteractionRejection::Unavailable);
                }
                return;
            }
            if !crafted {
                if crafting.progress == 0. {
                    inventory.cancel_action();
                    grenades.cancel();
                    if let Some(tactical) = tactical.0.as_mut() {
                        tactical.cancel();
                    }
                    mines.cancel();
                    commands
                        .entity(owner)
                        .insert(crate::actions::HandReservation::held(
                            crate::actions::HandAction::Crafting,
                        ));
                }
                crafting.progress += time.delta_secs();
                focus.progress = crafting.progress;
                if crafting.progress < bench.use_seconds {
                    return;
                }
                for id in requirements(recipe) {
                    parts.pieces.insert(id.into(), PartState::Consumed);
                }
                crate::audio::emit(
                    &mut commands,
                    "zmb_buildable_complete",
                    crate::audio::SoundSource::attached(owner),
                );
                crafting.crafted.insert(recipe.into());
                if recipe == DRONE {
                    commands.write_message(crate::audio::NarrativeEvent::DroneBuilt(
                        crate::audio::SoundSource::World(Vec3::from_array(bench.position)),
                    ));
                } else if recipe == SHIELD {
                    crate::audio::voice(&mut commands, "build_zs_final", owner);
                }
                crafting.benches.insert(*index, recipe);
                crafting.progress = 0.;
                commands
                    .entity(owner)
                    .remove::<crate::actions::HandReservation>();
                crafting.latched = true;
                focus.accepted += 1;
                return;
            }
            if recipe == SHIELD || recipe == DRONE {
                if recipe == DRONE
                    && (deployment.drone_disabled
                        || deployment.drone.is_some()
                        || deployment.drone_cooldown > 0.)
                {
                    focus.rejection = Some(InteractionRejection::Unavailable);
                    return;
                }
                if equipment.owned.contains(recipe) {
                    focus.rejection = Some(InteractionRejection::Duplicate);
                    return;
                }
                equipment.owned.insert(recipe.into());
                if equipment.equipped.is_none() {
                    equipment.equipped = Some(recipe.into());
                }
                if recipe == SHIELD {
                    if let Some(previous) = equipment.deployed_shield.take() {
                        commands.entity(previous).despawn();
                    }
                    equipment.shield_health = SHIELD_HEALTH;
                    equipment.shield_held = false;
                }
                crate::audio::voice(
                    &mut commands,
                    if recipe == SHIELD {
                        "build_zs_take"
                    } else {
                        "build_dd_take"
                    },
                    owner,
                );
            } else {
                let Some(element) = RECIPES.iter().position(|family| *family == recipe) else {
                    return;
                };
                let id = upgrades.weapon(element);
                let Some(d) = definition.content.weapon_named(id) else {
                    return;
                };
                if inventory.exchange_staff(d).is_err() {
                    focus.rejection = Some(InteractionRejection::Busy);
                    return;
                }
                if !upgrades.charged[element] {
                    commands.write_message(crate::audio::NarrativeEvent::StaffTaken(element));
                }
            }
            crafting.latched = true;
            focus.accepted += 1;
        }
    }
}

impl Crafting {
    pub fn drone_home(&self) -> Option<Vec3> {
        self.benches
            .iter()
            .find(|(_, recipe)| **recipe == DRONE)
            .and_then(|(index, _)| self.bench_positions.get(*index))
            .copied()
    }
}

pub fn reveal_part(
    commands: &mut Commands,
    parts: &mut Parts,
    id: &str,
    position: Vec3,
) -> Option<Entity> {
    if parts.pieces.contains_key(id) {
        return None;
    }
    let entity = commands
        .spawn((
            CraftTarget::Part(id.into()),
            SessionEntity,
            Transform::from_translation(position),
            Visibility::Inherited,
        ))
        .id();
    parts.reveal(id, entity);
    crate::staff_upgrades::part_glow(commands, entity, id);
    Some(entity)
}

fn recover_crystals(
    mut commands: Commands,
    players: Query<(Entity, &Vitality), With<Player>>,
    mut parts: ResMut<Parts>,
) {
    for (owner, health) in &players {
        if health.state() != LifeState::HumanTerminal {
            continue;
        }
        for &(id, positions) in source::PART_SITES
            .iter()
            .filter(|(name, _)| name.ends_with(".gem"))
        {
            if matches!(parts.pieces.get(id), Some(PartState::Owned { player }) if *player == owner.to_bits())
            {
                parts.pieces.remove(id);
                reveal_part(
                    &mut commands,
                    &mut parts,
                    id,
                    Vec3::from_array(positions[0]),
                );
            }
        }
    }
}

fn craft_audio(
    mut commands: Commands,
    mut crafting: ResMut<Crafting>,
    players: Query<Entity, With<Player>>,
) {
    if crafting.progress > 0. {
        if crafting.sound.is_none()
            && let Ok(owner) = players.single()
        {
            crafting.sound = Some(crate::audio::emit_loop(
                &mut commands,
                "zmb_craftable_loop",
                crate::audio::SoundSource::attached(owner),
            ));
        }
    } else if let Some(sound) = crafting.sound {
        crafting.sound = None;
        commands.entity(sound).try_despawn();
    }
}

#[test]
fn pressing_use_again_between_ticks_restarts_the_bench_hold() {
    use crate::input::{Action::Interact, Actions, finish_tick, scripted_tick};
    use crate::life::PlayerLethalPolicy;
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    let mut game = crate::test_support::GAME.clone();
    game.environment = crate::origins::read(std::path::Path::new(
        "gameplay/origins/crafting_benches.json",
    ));
    let index = game
        .environment
        .crafting_benches
        .iter()
        .position(|bench| bench.equipname == SHIELD)
        .unwrap();
    let bench = world
        .spawn((CraftTarget::Bench(index, SHIELD), Transform::IDENTITY))
        .id();
    world.insert_resource(game);
    world.init_resource::<InteractionFocus>();
    world.resource_mut::<InteractionFocus>().target = Some(bench);
    world.init_resource::<crate::input::ControlSettings>();
    world.init_resource::<GameInput>();
    world.init_resource::<Actions>();
    world.init_resource::<Crafting>();
    world.init_resource::<crate::buildables::BuildableState>();
    world.init_resource::<crate::staff_upgrades::StaffUpgrades>();
    let mut parts = Parts::default();
    for id in requirements(SHIELD) {
        parts
            .pieces
            .insert(id.into(), PartState::Owned { player: 0 });
    }
    world.insert_resource(parts);
    let grenade = crate::test_support::weapon("weapon.frag_grenade_zm");
    world.spawn((
        crate::test_support::standing_player(1.8, 1.6),
        Transform::IDENTITY,
        Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
        WeaponInventory::default(),
        BuildableInventory::default(),
        crate::equipment::GrenadeInventory::new(
            grenade.id.clone(),
            grenade.throwable.as_ref().unwrap(),
        ),
        crate::equipment::TacticalInventory::default(),
        crate::mines::MineInventory::default(),
    ));
    let mut time = Time::<Fixed>::from_hz(60.);
    time.advance_by(time.timestep());
    let dt = time.delta_secs();
    world.insert_resource(time);
    for (release, expected) in [(false, dt), (false, dt * 2.), (true, dt)] {
        if release {
            scripted_tick(&mut world, &[], Vec2::ZERO);
        }
        scripted_tick(&mut world, &[Interact], Vec2::ZERO);
        world.run_system_once(interact).unwrap();
        assert_eq!(world.resource::<InteractionFocus>().progress, expected);
        world.run_system_once(finish_tick).unwrap();
    }
}

#[test]
fn each_recipe_requires_its_own_complete_set_of_parts() {
    let mut all = BTreeSet::new();
    for recipe in RECIPES.into_iter().chain([DRONE, SHIELD]) {
        let mut parts = Parts::default();
        let ids: Vec<_> = requirements(recipe).collect();
        assert_eq!(ids.len(), if RECIPES.contains(&recipe) { 4 } else { 3 });
        for &id in &ids {
            assert!(all.insert(id), "shared part {id}");
            assert!(source::model(id).is_some());
            assert!(!available(recipe, &parts));
            parts
                .pieces
                .insert(id.into(), PartState::Owned { player: 1 });
        }
        assert!(available(recipe, &parts));
        for &id in &ids {
            parts.pieces.insert(id.into(), PartState::Consumed);
            assert!(parts.collected(id));
            assert!(!available(recipe, &parts));
            parts
                .pieces
                .insert(id.into(), PartState::Owned { player: 1 });
        }
    }
    assert!(!available("unknown", &Parts::default()));
    for &(id, positions) in source::PART_SITES {
        assert!(!positions.is_empty() && source::model(id).is_some(), "{id}");
    }
}

#[test]
fn portal_crystals_match_staff_recipes_and_upgraded_weapons() {
    let mut upgrades = crate::staff_upgrades::StaffUpgrades::default();
    for (index, family) in CHAMBER_ORDER
        .into_iter()
        .zip(["fire", "air", "lightning", "water"])
    {
        assert_eq!(gem(index), format!("part.elemental_staff_{family}.gem"));
        assert!(requirements(RECIPES[index]).any(|piece| piece == gem(index)));
        assert!(source::PART_SITES.iter().any(|&(id, _)| id == gem(index)));
        for (charged, suffix) in [(false, ""), (true, "_upgraded")] {
            upgrades.charged[index] = charged;
            let id = upgrades.weapon(index);
            assert_eq!(id, format!("weapon.staff_{family}{suffix}_zm"));
            crate::test_support::weapon(id);
        }
    }
}
