mod assembly;
mod devices;
mod interaction;
mod motion;
pub(crate) use motion::Motion;
mod doors;
mod movers;
pub(crate) use movers::{MoverShapes, platform};
mod buried;
mod dierise;
mod exchange;
mod power;
mod profile;
mod retrieval;
pub(crate) mod walls;
pub(crate) use buried::{BuriedVision, spawn_ghost, summon_sloth};
pub(crate) use dierise::spawn_leaper;
pub(crate) use dierise::whos_who::{WhosWhoTransition, WhosWhoVision, has_whos_who};
pub(crate) use profile::{Profile, Side};
mod tranzit;
pub(crate) use assembly::{Assembly, Part, Recipe};
pub(crate) use tranzit::{
    Blackout, BoardingBus, BusAscent, DenizenAttack, DenizenHands, DenizenHint, Electrified, Jet,
    Lava, LavaBurn, ReactorGrade, spawn_denizen, summon_avogadro,
};

use crate::{
    GameState,
    assets::{GameDefinition, native_scene},
    gameplay::{GameStep, SessionEntity},
    session::SessionSetup,
};
use bevy::{prelude::*, world_serialization::WorldAssetRoot};
use interaction::{Activated, UseSite};
const INCH: f32 = 0.0254;

fn native_angles(text: &str) -> Quat {
    let mut values = text
        .split_whitespace()
        .map(|s| s.parse::<f32>().unwrap().to_radians());
    let pitch = values.next().unwrap_or_default();
    let yaw = values.next().unwrap_or_default();
    let roll = values.next().unwrap_or_default();
    Quat::from_rotation_y(yaw) * Quat::from_rotation_z(-pitch) * Quat::from_rotation_x(roll)
}

#[derive(Clone)]
pub(crate) struct Site {
    pub id: u32,
    pub pose: Transform,
    pub fields: std::collections::BTreeMap<String, String>,
    pub collider: Option<avian3d::prelude::Collider>,
}

impl Site {
    fn get(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", String::as_str)
    }
    fn named(&self, name: &str) -> bool {
        self.get("targetname") == name
    }
    fn model(&self) -> &str {
        self.get("model")
    }
    fn class(&self) -> &str {
        self.get("classname")
    }
    fn spawn(
        &self,
        commands: &mut Commands,
        game: &GameDefinition,
        server: &AssetServer,
    ) -> Entity {
        prop(commands, game, server, self.model(), self.pose)
    }
}

impl GameDefinition {
    fn site(&self, name: &str) -> &Site {
        self.sites
            .iter()
            .find(|s| s.named(name))
            .unwrap_or_else(|| panic!("{} missing script target {name}", self.map.title()))
    }
}

fn prop(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    model: &str,
    pose: Transform,
) -> Entity {
    let scene = native_scene(game, model)
        .unwrap_or_else(|| panic!("missing {} prop {model}", game.map.title()));
    commands
        .spawn((
            SessionEntity,
            WorldAssetRoot(server.load(scene.clone())),
            pose,
            Visibility::Inherited,
        ))
        .id()
}

fn sound(commands: &mut Commands, alias: &str, point: Vec3) {
    crate::audio::emit(commands, alias, crate::audio::SoundSource::World(point));
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct UseMap;

#[derive(Message, Clone, Copy)]
pub(crate) struct EmpPulse {
    pub owner: Entity,
    pub center: Vec3,
    pub radius: f32,
}

#[derive(Component)]
pub(crate) struct Inaccessible;

use std::path::{Path, PathBuf};

#[derive(
    Resource, Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum MapId {
    #[default]
    Origins,
    TranZit,
    DieRise,
    Buried,
}

impl MapId {
    pub const ALL: [Self; 4] = [Self::Origins, Self::TranZit, Self::DieRise, Self::Buried];

    pub fn zone(self) -> &'static str {
        match self {
            Self::Origins => "zm_tomb",
            Self::TranZit => "zm_transit",
            Self::DieRise => "zm_highrise",
            Self::Buried => "zm_buried",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Origins => "Origins",
            Self::TranZit => "TranZit",
            Self::DieRise => "Die Rise",
            Self::Buried => "Buried",
        }
    }

    pub(crate) fn full_title(self) -> &'static str {
        match self {
            Self::Origins => "Origins - Excavation Site 64",
            Self::TranZit => "TranZit - Green Run",
            Self::DieRise => "Die Rise - Great Leap Forward",
            Self::Buried => "Buried - Resolution 1295",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Origins => "origins",
            Self::TranZit => "tranzit",
            Self::DieRise => "dierise",
            Self::Buried => "buried",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| {
            [id.key(), id.title(), id.zone()]
                .iter()
                .any(|s| s.eq_ignore_ascii_case(name))
                || (*id == Self::TranZit && name.eq_ignore_ascii_case("transit"))
        })
    }

    pub(crate) fn at(root: &Path) -> Self {
        let manifest = root.join("map.json");
        if manifest.is_file() {
            crate::origins::read(&manifest)
        } else {
            Self::Origins
        }
    }

    pub(crate) fn root(self, library: &Path) -> PathBuf {
        if self == Self::Origins {
            library.to_owned()
        } else {
            library.join("levels").join(self.key())
        }
    }

    pub(crate) fn characters(self) -> [&'static str; 4] {
        match self {
            Self::Origins => ["dempsey", "nikolai", "richtofen", "takeo"],
            _ => ["oldman", "reporter", "farmgirl", "engineer"],
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Power {
    pub on: bool,
    pub turbines: Vec<Vec3>,
    pub jammed: f32,
    outages: Vec<(Vec3, f32, f32)>,
}

impl Power {
    pub fn disabled(&self, point: Vec3) -> bool {
        self.outages
            .iter()
            .any(|(origin, radius, _)| origin.distance_squared(point) < radius * radius)
    }

    pub fn supplied(&self, point: Vec3) -> bool {
        self.turbines
            .iter()
            .any(|origin| origin.distance_squared(point) <= (335. * INCH).powi(2))
    }

    pub fn local(&self, point: Vec3) -> bool {
        !self.disabled(point) && (self.on || self.supplied(point))
    }

    pub fn perk_online(&self, id: &crate::origins::PerkId, point: Vec3) -> bool {
        (id.0 == "perk.quick_revive" && !self.disabled(point)) || self.local(point)
    }
}

#[derive(Resource, Default)]
pub(crate) struct OnBus(pub bool);

#[derive(Component)]
pub(crate) struct OnVehicle;

#[derive(Resource, Default)]
pub(crate) struct SuspendRounds(pub bool);

pub(crate) fn rounds_active(paused: Option<Res<SuspendRounds>>) -> bool {
    paused.is_none_or(|paused| !paused.0)
}

pub(crate) fn is_origins(app: &App) -> bool {
    app.world()
        .get_resource::<MapId>()
        .is_none_or(|map| *map == MapId::Origins)
}

pub(crate) fn origins_only(map: Option<Res<MapId>>) -> bool {
    map.is_none_or(|map| *map == MapId::Origins)
}

pub(crate) struct ScenarioPlugin;
impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        // Shared combat, movement and presentation read these even in the absence
        // of the corresponding level scripts.
        app.add_message::<EmpPulse>()
            .add_systems(
                crate::session::SessionTeardown,
                crate::session::clear::<EmpPulse>,
            )
            .init_resource::<crate::generators::Generators>()
            .init_resource::<crate::generators::GeneratorRaids>()
            .init_resource::<crate::quests::MainQuest>()
            .init_resource::<crate::tank::Tank>()
            .init_resource::<crate::panzer::PanzerWaves>()
            .add_plugins(crate::side_secrets::SecretPlugin)
            .add_plugins(crate::achievements::AchievementPlugin)
            .init_resource::<crate::portals::Portals>()
            .init_resource::<crate::robots::Robots>()
            .init_resource::<crate::rituals::Rituals>()
            .init_resource::<crate::staff_upgrades::StaffUpgrades>()
            .init_resource::<crate::tablets::TabletProgress>()
            .init_resource::<crate::crafting::Crafting>()
            .init_resource::<crate::buildables::BuildableState>()
            .init_resource::<OnBus>()
            .init_resource::<SuspendRounds>()
            .init_resource::<Power>()
            .add_plugins((
                crate::environment::EnvironmentPlugin,
                crate::cinematics::CinematicPlugin,
            ))
            .configure_sets(
                FixedUpdate,
                UseMap
                    .in_set(GameStep::Interactions)
                    .after(interaction::activate)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                OnEnter(GameState::StartingSession),
                doors::assemble.in_set(SessionSetup::World),
            )
            .add_plugins((
                interaction::Plugin,
                assembly::Plugin,
                devices::Plugin,
                power::Plugin,
                profile::Plugin,
                retrieval::Plugin,
                dierise::Plugin,
                buried::Plugin,
                tranzit::Plugin,
                exchange::Plugin,
            ))
            .add_systems(
                FixedUpdate,
                walls::animate
                    .after(GameStep::Interactions)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, movers::animate.run_if(in_state(GameState::Playing)))
            .add_systems(
                OnEnter(crate::GameState::StartingSession),
                (
                    crate::session::reset::<Power>,
                    crate::session::reset::<OnBus>,
                    crate::session::reset::<SuspendRounds>,
                )
                    .in_set(crate::session::SessionSetup::Prepare),
            );
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let map = world.get_resource::<MapId>().copied().unwrap_or_default();
    result["map"] = json!(map);
    if !world.contains_resource::<GameDefinition>() {
        return;
    }
    let mut perks = Vec::new();
    let mut walls = Vec::new();
    for (e, u, t, inaccessible, machine) in world
        .query::<(
            Entity,
            &crate::interactions::Usable,
            &Transform,
            Has<Inaccessible>,
            Option<&crate::perks::PerkMachine>,
        )>()
        .iter(world)
    {
        use crate::origins::InteractionAction;
        match &u.source.action {
            InteractionAction::Perk { perk } => {
                let enabled =
                    !inaccessible && machine.is_some_and(crate::perks::PerkMachine::online);
                perks.push(
                    json!({"entity":e.to_bits(), "perk":perk, "position":t.translation,
                    "aim":crate::interactions::perk_use_point(t), "reach":u.source.reach, "enabled":enabled}),
                );
            }
            InteractionAction::Weapon {
                weapon,
                price,
                ammo_price,
            } => {
                walls.push(json!({"entity":e.to_bits(), "weapon":weapon, "position":t.translation,
                    "reach":u.source.reach, "seconds":u.source.hold_seconds, "price":price,"ammo_price":ammo_price,
                    "enabled":!inaccessible}));
            }
            _ => {}
        }
    }
    result["perk_machines"] = json!(perks);
    result["wall_buys"] = json!(walls);
    match map {
        MapId::DieRise => dierise::inspect(world, result),
        MapId::TranZit => tranzit::inspect(world, result),
        MapId::Buried => buried::inspect(world, result),
        MapId::Origins => return,
    }
    if let Ok((inventory, tactical)) = world
        .query_filtered::<(
            &crate::weapons::WeaponInventory,
            &crate::equipment::TacticalInventory,
        ), With<crate::player::Player>>()
        .single(world)
    {
        let game = world.resource::<GameDefinition>();
        result["melee"] = json!(
            inventory
                .melee_definition(&game.content.weapons)
                .map(|w| &w.id)
        );
        result["tactical"] = json!(tactical.0.as_ref().map(
            |t| json!({"weapon":t.definition,"count":t.count,"capacity":t.capacity,"busy":t.busy()})
        ));
    }
    exchange::inspect(world, result);
    if let Some(achievements) = world.get_resource::<crate::achievements::Achievements>() {
        result["achievements"] = json!(achievements.earned);
    }
    profile::inspect(world, result);
    retrieval::inspect(world, result);
    devices::inspect(world, result);
    result["assembly"] = json!(world.get_resource::<Assembly>());
    if let Some(power) = world.get_resource::<Power>() {
        result["power"] = json!({"on":power.on, "jammed":power.jammed, "outages":power.outages, "turbines":power.turbines.iter().map(|p|p.to_array()).collect::<Vec<_>>()});
    }
    let sites=world.query::<(Entity,&UseSite,&Transform,Option<&Part>,Option<&assembly::Bench>)>()
        .iter(world).map(|(e,s,t,part,bench)|json!({
            "entity":e.to_bits(),"part":part,"bench":bench.map(|b|b.recipe),
            "position":t.transform_point(s.offset).to_array(),"reach":s.reach,"seconds":s.seconds,
            "prompt":s.prompt,"hint":s.hint,"enabled":s.enabled
        })).collect::<Vec<_>>();
    result["map_interactions"] = json!(sites);
    crate::side_secrets::inspect_collectibles(world, result);
}
