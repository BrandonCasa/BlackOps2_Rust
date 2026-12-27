//! Each group registers its plugins once. System sets still determine tick order.

use crate::{GameState, gameplay::GameStep, rounds};
use bevy::{app::PluginGroupBuilder, prelude::*};

macro_rules! group {
    ($name:ident, $($plugin:path),+) => {
        pub(crate) struct $name;
        impl PluginGroup for $name {
            fn build(self) -> PluginGroupBuilder {
                PluginGroupBuilder::start::<Self>()$(.add($plugin))+
            }
        }
    }
}

group!(
    GamePlugins,
    crate::animation::GameAnimationPlugin,
    crate::assets::GameAssetsPlugin,
    crate::input::GameInputPlugin,
    crate::rendering::GameRenderingPlugin,
    crate::player::PlayerPlugin,
    crate::gameplay::GameplayPlugin,
    crate::cheats::CheatPlugin,
    crate::damage::DamagePlugin,
    crate::session::SessionPlugin,
    crate::frontend::FrontendPlugin,
    crate::combat_effects::CombatEffectsPlugin,
    crate::navigation::NavigationPlugin,
    crate::audio::GameAudioPlugin,
    crate::player_health::PlayerHealthPlugin,
    crate::hit_regions::HitRegionsPlugin,
    crate::equipment::EquipmentPlugin,
    crate::interactions::InteractionPlugin,
    crate::presentation::PresentationPlugin,
    crate::hud::HudPlugin,
    crate::native_fx::NativeFxPlugin,
    crate::actions::ActionPlugin
);

group!(
    ZombiesPlugins,
    RoundPlugin,
    crate::solo_revive::SoloRevivePlugin,
    crate::perks::PerkPlugin,
    crate::perk_effects::PerkEffectsPlugin,
    crate::access::AccessPlugin,
    crate::barriers::BarrierPlugin,
    crate::enemies::EnemyPlugin,
    crate::powerups::PowerupPlugin,
    crate::stations::StationPlugin
);

group!(
    OriginsPlugins,
    crate::crafting::CraftingPlugin,
    crate::buildables::BuildablePlugin,
    crate::environment::EnvironmentPlugin,
    crate::generators::GeneratorPlugin,
    crate::quests::QuestPlugin,
    crate::tank::TankPlugin,
    crate::panzer::PanzerPlugin,
    crate::side_rewards::SideRewardPlugin,
    crate::side_secrets::SecretPlugin,
    crate::achievements::AchievementPlugin,
    crate::portals::PortalPlugin,
    crate::robots::RobotPlugin,
    crate::rituals::RitualPlugin,
    crate::staff_fields::StaffFieldsPlugin,
    crate::chamber::ChamberPlugin,
    crate::staff_puzzles::StaffPuzzlePlugin,
    crate::staff_upgrades::StaffUpgradePlugin,
    crate::tablets::TabletPlugin,
    crate::main_quest::MainQuestPlugin,
    crate::quest_recovery::RecoveryPlugin,
    crate::finale::FinalePlugin,
    crate::cinematics::CinematicPlugin
);

struct RoundPlugin;
impl Plugin for RoundPlugin {
    fn build(&self, app: &mut App) {
        let tick = rounds::advance
            .in_set(GameStep::Rounds)
            .run_if(crate::maps::rounds_active)
            .run_if(crate::cheats::rounds_active);
        let stats = crate::economy::record_downs
            .after(GameStep::PlayerLife)
            .before(GameStep::Rewards);
        app.add_message::<rounds::RoundStarted>()
            .add_message::<rounds::RoundEnding>();
        app.init_resource::<rounds::Population>()
            .init_resource::<rounds::RoundEvidence>();
        app.add_systems(
            FixedUpdate,
            (tick, stats).run_if(in_state(GameState::Playing)),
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
        let mut app = App::new();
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
        .add_plugins(ZombiesPlugins)
        .add_plugins(OriginsPlugins);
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
