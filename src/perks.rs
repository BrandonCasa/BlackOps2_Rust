use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::GameStep,
    interactions::InteractionRejection,
    life::{LifeState, Vitality},
    origins::{PerkDefinition, PerkId, WeaponAnimation, WeaponId},
    player::Player,
    solo_revive::SoloReviveProfile,
    weapons::WeaponInventory,
};
use bevy::prelude::*;
use std::collections::BTreeSet;
mod machines;
mod vendors;
pub(crate) use machines::{PerkMachine, bind_machines};
pub(crate) use vendors::grant_random_perk;
pub(crate) use vendors::interact as vendors_interaction;

#[derive(Component, Default)]
pub struct PerkInventory {
    pub owned: BTreeSet<PerkId>,
    pub solo_purchases: u32,
    pub earned_slots: u32,
}
impl PerkInventory {
    pub fn purchase_limit(&self) -> usize {
        (4 + self.earned_slots.min(4)) as usize
    }
    pub fn can_buy_solo(&self, profile: &SoloReviveProfile) -> Result<(), InteractionRejection> {
        if self.owned.contains(&profile.perk) {
            return Err(InteractionRejection::Duplicate);
        }
        if self.solo_purchases >= profile.maximum_purchases {
            return Err(InteractionRejection::Unavailable);
        }
        Ok(())
    }
    pub fn buy_solo(&mut self, profile: &SoloReviveProfile) -> Result<(), InteractionRejection> {
        self.can_buy_solo(profile)?;
        self.owned.insert(profile.perk.clone());
        self.solo_purchases += 1;
        Ok(())
    }

    // Effects are applied in the catalog's order, including simultaneous grants.
    pub(crate) fn effects<'a>(
        &'a self,
        game: &'a GameDefinition,
    ) -> impl Iterator<Item = &'a PerkDefinition> {
        game.content
            .perks
            .iter()
            .filter(|perk| self.owned.contains(&perk.id))
    }

    pub(crate) fn maximum_health(&self, game: &GameDefinition) -> u32 {
        self.effects(game)
            .filter_map(|perk| perk.maximum_health)
            .max()
            .unwrap_or(game.player_health.maximum)
    }

    pub(crate) fn apply_to_weapons(&self, game: &GameDefinition, inventory: &mut WeaponInventory) {
        let mut reload = 1_f32;
        let mut firing = crate::origins::content::PerkFiringDefinition::default();
        for perk in self.effects(game) {
            if let Some(scale) = perk.reload_duration_scale {
                reload = reload.min(scale);
            }
            if let Some(p) = perk.firing {
                firing.interval_scale = firing.interval_scale.min(p.interval_scale);
                firing.bullet_copies = firing.bullet_copies.max(p.bullet_copies);
                firing.hip_spread_scale = firing.hip_spread_scale.min(p.hip_spread_scale);
            }
        }
        inventory.set_reload_duration_scale(reload);
        inventory.firing = firing;
    }
}

pub(crate) fn music(id: &PerkId) -> Option<&'static str> {
    Some(match id.0.as_str() {
        "perk.quick_revive" => "revive",
        "perk.juggernog" => "jugganog",
        "perk.speed_cola" => "speed",
        "perk.stamin_up" => "stamin",
        "perk.mule_kick" => "mulekick",
        "perk.double_tap" => "doubletap",
        "perk.deadshot" => "deadshot",
        "perk.electric_cherry" => "cherry",
        "perk.phd_flopper" => "phdflopper",
        "perk.whos_who" => "whoswho",
        "perk.vulture_aid" => "vulture",
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrinkPhase {
    Drinking,
    Lowering,
    Returning,
}
#[derive(Component)]
pub struct PerkDrinking {
    pub perk: PerkId,
    pub bottle: WeaponId,
    pub phase: DrinkPhase,
    pub remaining: f32,
    pub duration: f32,
    pub elapsed: f32,
    pub activated: bool,
    activation_at: f32,
    lower_seconds: f32,
    return_weapon: WeaponId,
    return_seconds: f32,
}
impl PerkDrinking {
    pub fn new(
        perk: &PerkDefinition,
        inventory: &WeaponInventory,
        game: &GameDefinition,
    ) -> Result<Self, InteractionRejection> {
        let drink = perk
            .drink
            .as_ref()
            .ok_or(InteractionRejection::Unavailable)?;
        let primary = inventory
            .definition(&game.content.weapons)
            .ok_or(InteractionRejection::Unavailable)?;
        Ok(Self {
            perk: perk.id.clone(),
            bottle: drink.bottle.clone(),
            phase: DrinkPhase::Drinking,
            remaining: drink.seconds,
            duration: drink.seconds,
            elapsed: 0.,
            activated: false,
            activation_at: drink.seconds
                + drink
                    .activation_delay
                    .min(drink.lower_seconds + primary.mechanics.equip_seconds),
            lower_seconds: drink.lower_seconds,
            return_weapon: primary.id.clone(),
            return_seconds: primary.mechanics.equip_seconds,
        })
    }
    pub(crate) fn selection(&self) -> crate::presentation::offhand::Selection {
        crate::presentation::offhand::Selection {
            weapon: if self.phase == DrinkPhase::Returning {
                self.return_weapon.clone()
            } else {
                self.bottle.clone()
            },
            // Lowering holds the drink's final pose. The separate lower clip
            // duplicates the entire drink, including all three sound cues.
            action: WeaponAnimation::Equip,
            timing: Some((
                self.duration,
                if self.phase == DrinkPhase::Lowering {
                    0.
                } else {
                    self.remaining
                },
            )),
        }
    }
}
pub struct PerkPlugin;
impl Plugin for PerkPlugin {
    fn build(&self, app: &mut App) {
        if crate::maps::is_origins(app) {
            app.add_plugins(vendors::VendorPlugin);
        }
        app.add_systems(
            Update,
            machines::update.run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            tick.in_set(GameStep::Interactions)
                .before(crate::interactions::interact)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            (update_maximum, update_inventory)
                .in_set(GameStep::Interactions)
                .after(tick)
                .before(crate::interactions::interact)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            (update_maximum, update_inventory)
                .in_set(GameStep::PlayerLife)
                .after(crate::solo_revive::finish)
                .before(crate::player_health::HealthUpdate)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            cancel
                .in_set(GameStep::PlayerLife)
                .before(crate::solo_revive::finish)
                .run_if(in_state(GameState::Playing)),
        );
    }
}
fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut players: Query<
        (
            Entity,
            &Vitality,
            &mut PerkDrinking,
            &mut PerkInventory,
            &mut WeaponInventory,
        ),
        With<Player>,
    >,
) {
    for (owner, health, mut drink, mut perks, mut inventory) in &mut players {
        if health.state() != LifeState::Standing {
            continue;
        }
        drink.elapsed += time.delta_secs();
        drink.remaining = (drink.remaining - time.delta_secs()).max(0.);
        if !drink.activated && drink.elapsed + 0.00001 >= drink.activation_at {
            let accepted = if drink.perk == game.solo_revive.perk {
                perks.buy_solo(&game.solo_revive).is_ok()
            } else {
                game.content
                    .perk(&drink.perk)
                    .is_some_and(PerkDefinition::has_supported_effect)
                    && perks.owned.insert(drink.perk.clone())
            };
            if accepted {
                drink.activated = true;
            } else {
                commands.entity(owner).remove::<PerkDrinking>();
                continue;
            }
        }
        if drink.remaining > 0. {
            continue;
        }
        match drink.phase {
            DrinkPhase::Drinking => {
                drink.phase = DrinkPhase::Lowering;
                drink.duration = drink.lower_seconds;
                drink.remaining = drink.duration;
            }
            DrinkPhase::Lowering => {
                drink.phase = DrinkPhase::Returning;
                drink.duration = drink.return_seconds;
                drink.remaining = drink.duration;
            }
            DrinkPhase::Returning => {
                inventory.cancel_action();
                commands.entity(owner).remove::<PerkDrinking>();
            }
        }
    }
}
fn update_maximum(
    game: Res<GameDefinition>,
    mut players: Query<(Entity, &PerkInventory, &mut Vitality), With<Player>>,
) {
    for (owner, perks, mut health) in &mut players {
        let maximum = perks.maximum_health(&game);
        if health.maximum() != maximum
            && let Err(error) = health.set_human_maximum(maximum)
        {
            error!("Perk maximum rejected for {owner:?}: {error}");
        }
    }
}
fn update_inventory(
    game: Res<GameDefinition>,
    mut players: Query<(&PerkInventory, &mut WeaponInventory), With<Player>>,
) {
    for (perks, mut inventory) in &mut players {
        let enabled = perks.effects(&game).any(|p| p.third_weapon);
        if inventory.capacity() != 4 && (inventory.capacity() == 3) != enabled {
            inventory.set_third_slot(enabled, &game.content.weapons);
        }
    }
}
fn cancel(mut commands: Commands, players: Query<(Entity, &Vitality), With<PerkDrinking>>) {
    for (owner, health) in &players {
        if health.state() != LifeState::Standing {
            commands.entity(owner).remove::<PerkDrinking>();
        }
    }
}

#[test]
fn losing_perks_resets_all_weapon_and_health_modifiers() {
    let game = &crate::test_support::GAME;
    let mut inventory = WeaponInventory::default();
    let mut perks = PerkInventory {
        owned: [
            "perk.juggernog",
            "perk.speed_cola",
            "perk.double_tap",
            "perk.deadshot",
        ]
        .map(|id| PerkId(id.into()))
        .into(),
        ..default()
    };

    for (health, reload, interval, copies, spread) in
        [(250, 0.5, 0.75, 2, 0.65), (100, 1., 1., 1, 1.)]
    {
        perks.apply_to_weapons(game, &mut inventory);
        assert_eq!(perks.maximum_health(game), health);
        assert_eq!(inventory.reload_duration_scale(), reload);
        assert_eq!(inventory.firing.interval_scale, interval);
        assert_eq!(inventory.firing.bullet_copies, copies);
        assert_eq!(inventory.firing.hip_spread_scale, spread);
        perks.owned.clear();
    }
}
