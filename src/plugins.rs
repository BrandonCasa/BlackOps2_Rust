//! Game services, Zombies rules and the selected map are composed at startup.
//! Each group registers plugins once. System sets still determine tick order.
use bevy::{app::PluginGroupBuilder, prelude::*};

pub(crate) struct GamePlugins;

impl PluginGroup for GamePlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(crate::animation::GameAnimationPlugin)
            .add(crate::assets::GameAssetsPlugin)
            .add(crate::input::GameInputPlugin)
            .add(crate::rendering::GameRenderingPlugin)
            .add(crate::player::PlayerPlugin)
            .add(crate::gameplay::GameplayPlugin)
            .add(crate::cheats::CheatPlugin)
            .add(crate::damage::DamagePlugin)
            .add(crate::session::SessionPlugin)
            .add(crate::frontend::FrontendPlugin)
            .add(crate::combat_effects::CombatEffectsPlugin)
            .add(crate::navigation::NavigationPlugin)
            .add(crate::audio::GameAudioPlugin)
            .add(crate::player_health::PlayerHealthPlugin)
            .add(crate::hit_regions::HitRegionsPlugin)
            .add(crate::equipment::EquipmentPlugin)
            .add(crate::interactions::InteractionPlugin)
            .add(crate::presentation::PresentationPlugin)
            .add(crate::hud::HudPlugin)
            .add(crate::native_fx::NativeFxPlugin)
            .add(crate::actions::ActionPlugin)
    }
}

pub(crate) struct ZombiesPlugins;

impl PluginGroup for ZombiesPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(RoundPlugin)
            .add(crate::solo_revive::SoloRevivePlugin)
            .add(crate::perks::PerkPlugin)
            .add(crate::perk_effects::PerkEffectsPlugin)
            .add(crate::access::AccessPlugin)
            .add(crate::barriers::BarrierPlugin)
            .add(crate::enemies::EnemyPlugin)
            .add(crate::powerups::PowerupPlugin)
            .add(crate::stations::StationPlugin)
    }
}

pub(crate) struct OriginsPlugins;

impl PluginGroup for OriginsPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(crate::crafting::CraftingPlugin)
            .add(crate::buildables::BuildablePlugin)
            .add(crate::environment::EnvironmentPlugin)
            .add(crate::generators::GeneratorPlugin)
            .add(crate::quests::QuestPlugin)
            .add(crate::tank::TankPlugin)
            .add(crate::panzer::PanzerPlugin)
            .add(crate::side_rewards::SideRewardPlugin)
            .add(crate::side_secrets::SecretPlugin)
            .add(crate::achievements::AchievementPlugin)
            .add(crate::portals::PortalPlugin)
            .add(crate::robots::RobotPlugin)
            .add(crate::rituals::RitualPlugin)
            .add(crate::staff_fields::StaffFieldsPlugin)
            .add(crate::chamber::ChamberPlugin)
            .add(crate::staff_puzzles::StaffPuzzlePlugin)
            .add(crate::staff_upgrades::StaffUpgradePlugin)
            .add(crate::tablets::TabletPlugin)
            .add(crate::main_quest::MainQuestPlugin)
            .add(crate::quest_recovery::RecoveryPlugin)
            .add(crate::finale::FinalePlugin)
            .add(crate::cinematics::CinematicPlugin)
    }
}

struct RoundPlugin;

impl Plugin for RoundPlugin {
    fn build(&self, app: &mut App) {
        use crate::{GameState, gameplay::GameStep};
        app.add_message::<crate::rounds::RoundStarted>()
            .add_message::<crate::rounds::RoundEnding>()
            .init_resource::<crate::rounds::Population>()
            .init_resource::<crate::rounds::RoundEvidence>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                crate::session::reset::<crate::rounds::RoundEvidence>
                    .in_set(crate::session::SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                (
                    crate::rounds::advance
                        .in_set(GameStep::Rounds)
                        .run_if(crate::maps::rounds_active)
                        .run_if(crate::cheats::rounds_active),
                    crate::economy::record_downs
                        .after(GameStep::PlayerLife)
                        .before(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_groups_exclude_origins_mechanics() {
        let game = GamePlugins.build();
        assert!(game.enabled::<crate::player::PlayerPlugin>());
        assert!(!game.contains::<RoundPlugin>());
        let shared = game.add_group(ZombiesPlugins);
        assert!(shared.enabled::<RoundPlugin>());
        assert!(shared.enabled::<crate::enemies::EnemyPlugin>());
        assert!(!shared.contains::<crate::generators::GeneratorPlugin>());
        assert!(!shared.contains::<crate::robots::RobotPlugin>());
        let origins = shared.add_group(OriginsPlugins);
        assert!(origins.enabled::<crate::generators::GeneratorPlugin>());
        assert!(origins.enabled::<crate::robots::RobotPlugin>());
    }

    #[test]
    fn round_state_belongs_to_the_mode() {
        let mut app = App::new();
        app.add_plugins(RoundPlugin);
        assert!(app.world().contains_resource::<crate::rounds::Population>());
        assert!(
            app.world()
                .contains_resource::<Messages<crate::rounds::RoundStarted>>()
        );
        assert!(
            app.world()
                .contains_resource::<Messages<crate::rounds::RoundEnding>>()
        );
    }

    #[test]
    fn gameplay_schedules_initialize_together_without_a_renderer() {
        check_schedules(crate::maps::MapId::Origins);
    }

    #[test]
    fn dead_air_schedules_initialize_and_tear_down() {
        check_schedules(crate::maps::MapId::DeadAir);
    }

    fn check_schedules(map: crate::maps::MapId) {
        let mut app = App::new();
        app.insert_resource(map);
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            AssetPlugin::default(),
            bevy::input::InputPlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<Shader>()
        .init_state::<crate::GameState>()
        .add_plugins(
            GamePlugins
                .build()
                .disable::<crate::rendering::GameRenderingPlugin>(),
        )
        .add_plugins(ZombiesPlugins);
        if crate::maps::is_origins(&app) {
            app.add_plugins(OriginsPlugins);
        } else {
            app.add_plugins(crate::maps::ScenarioPlugin);
        }
        app.world_mut()
            .schedule_scope(FixedUpdate, |world, schedule| {
                schedule.initialize(world).unwrap();
            });
        app.world_mut().schedule_scope(
            OnEnter(crate::GameState::StartingSession),
            |world, schedule| {
                schedule.initialize(world).unwrap();
            },
        );
        let entity = app.world_mut().spawn(crate::gameplay::SessionEntity).id();
        crate::session::teardown(app.world_mut());
        assert!(app.world().get_entity(entity).is_err());
    }
}
