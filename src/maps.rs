mod assembly;
mod interaction;
mod motion;
mod movers;
pub(crate) use movers::MoverShapes;
mod dierise;
mod power;
pub(crate) use assembly::{Assembly, Part, Recipe};

use crate::{
    GameState,
    assets::{GameDefinition, native_scene},
    gameplay::{GameStep, SessionEntity},
    session::SessionSetup,
};
use bevy::{prelude::*, world_serialization::WorldAssetRoot};
use interaction::{Activated, UseSite};
const INCH: f32 = 0.0254;

#[derive(Clone)]
pub(crate) struct Site {
    pub id: u32,
    pub pose: Transform,
    pub fields: std::collections::BTreeMap<String, String>,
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
            _ => ["engineer", "farmgirl", "oldman", "reporter"],
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Power {
    pub on: bool,
    pub turbines: Vec<Vec3>,
}

impl Power {
    pub fn local(&self, point: Vec3) -> bool {
        self.on
            || self
                .turbines
                .iter()
                .any(|origin| origin.distance_squared(point) <= (160.0f32 * 0.0254).powi(2))
    }

    pub fn perk_online(&self, id: &crate::origins::PerkId, point: Vec3) -> bool {
        id.0 == "perk.quick_revive" || self.local(point)
    }
}

#[derive(Resource, Default)]
pub(crate) struct OnBus(pub bool);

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
        app.init_resource::<crate::generators::Generators>()
            .init_resource::<crate::generators::GeneratorRaids>()
            .init_resource::<crate::quests::MainQuest>()
            .init_resource::<crate::tank::Tank>()
            .init_resource::<crate::panzer::PanzerWaves>()
            .init_resource::<crate::side_secrets::Secrets>()
            .init_resource::<crate::achievements::Achievements>()
            .init_resource::<crate::portals::Portals>()
            .init_resource::<crate::robots::Robots>()
            .init_resource::<crate::rituals::Rituals>()
            .init_resource::<crate::staff_upgrades::StaffUpgrades>()
            .init_resource::<crate::tablets::TabletProgress>()
            .init_resource::<crate::crafting::Crafting>()
            .init_resource::<crate::buildables::BuildableState>()
            .init_resource::<OnBus>()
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
            .add_plugins((
                interaction::Plugin,
                assembly::Plugin,
                power::Plugin,
                dierise::Plugin,
            ))
            .add_systems(Update, movers::animate.run_if(in_state(GameState::Playing)))
            .add_systems(
                OnEnter(crate::GameState::StartingSession),
                (
                    crate::session::reset::<Power>,
                    crate::session::reset::<OnBus>,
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
    if map == MapId::DieRise {
        dierise::inspect(world, result);
    }
    if map == MapId::Origins {
        return;
    }
    result["assembly"] = json!(world.get_resource::<Assembly>());
    if let Some(power) = world.get_resource::<Power>() {
        result["power"] = json!({"on":power.on,"turbines":power.turbines.iter().map(|p|p.to_array()).collect::<Vec<_>>()});
    }
    let sites=world.query::<(Entity,&UseSite,&Transform,Option<&Part>,Option<&assembly::Bench>)>()
        .iter(world).map(|(e,s,t,part,bench)|json!({
            "entity":e.to_bits(),"part":part,"bench":bench.map(|b|b.recipe),
            "position":t.transform_point(s.offset).to_array(),"reach":s.reach,"seconds":s.seconds,
            "prompt":s.prompt,"hint":s.hint,"enabled":s.enabled
        })).collect::<Vec<_>>();
    result["map_interactions"] = json!(sites);
}
