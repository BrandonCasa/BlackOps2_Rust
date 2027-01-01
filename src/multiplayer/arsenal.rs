use crate::origins::content::WeaponDefinition;
use bevy::prelude::{App, Plugin, Startup};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

mod ballistics;
mod camo;
mod models;
mod playback;
mod rigs;
mod scope;
mod sound;
pub use ballistics::damage_at;
pub(super) use camo::{MapCache, texture};
pub use models::Models;
#[cfg(feature = "dev-tools")]
pub(super) use playback::sample_delta;
#[cfg(feature = "dev-tools")]
pub(super) use rigs::{inspect, set_blade_visible, set_viewmodel_visible};
#[cfg(test)]
mod tests;

pub struct ArsenalPlugin;

impl Plugin for ArsenalPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::animation::GameAnimationPlugin)
            .add_message::<sound::Cue>()
            .add_systems(Startup, (models::load, scope::spawn));
        camo::install(app);
        rigs::install(app);
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Gun {
    pub weapon: String,
    pub attachments: Vec<String>,
    pub camo: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Loadout {
    pub primary: Option<Gun>,
    pub secondary: Option<Gun>,
    pub perks: [Vec<String>; 3],
    pub lethal: Vec<String>,
    pub tactical: Vec<String>,
    pub wildcards: Vec<String>,
}

#[derive(Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
pub struct Weapon {
    pub id: String,
    pub name: String,
    pub category: String,
    pub primary: bool,
    pub attachments: Vec<String>,
}

#[derive(Deserialize)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    compatible: Vec<String>,
}

#[derive(Deserialize)]
pub struct Perk {
    pub id: String,
    pub name: String,
    pub tier: usize,
}

#[derive(Deserialize)]
pub struct Scorestreak {
    pub id: String,
    pub name: String,
    pub score: u32,
}

#[derive(Deserialize)]
pub struct Catalog {
    pub weapons: Vec<Weapon>,
    pub attachments: Vec<Attachment>,
    pub camos: Vec<Item>,
    pub perks: Vec<Perk>,
    pub lethal: Vec<Item>,
    pub tactical: Vec<Item>,
    pub wildcards: Vec<Item>,
    pub scorestreaks: Vec<Scorestreak>,
    specs: BTreeMap<String, ballistics::Spec>,
    modifiers: BTreeMap<String, ballistics::Modifier>,
}

pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        #[derive(Deserialize)]
        struct Source {
            motion: BTreeMap<String, String>,
            #[serde(flatten)]
            catalog: Catalog,
        }
        let Source {
            motion,
            mut catalog,
        } = serde_json::from_str(include_str!("../../gameplay/multiplayer/arsenal.json"))
            .expect("multiplayer weapon catalog");
        for spec in catalog.specs.values_mut() {
            spec.bind(&motion);
        }
        catalog
    })
}

impl Catalog {
    pub fn weapon(&self, id: &str) -> Option<&Weapon> {
        self.weapons.iter().find(|w| w.id == id)
    }

    pub fn label<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some(spec) = self.specs.get(id) {
            return &spec.base.name;
        }
        if let Some(entry) = self.attachments.iter().find(|a| a.id == id) {
            return &entry.name;
        }
        if let Some(entry) = self.perks.iter().find(|a| a.id == id) {
            return &entry.name;
        }
        if let Some(entry) = self.scorestreaks.iter().find(|a| a.id == id) {
            return &entry.name;
        }
        self.camos
            .iter()
            .chain(&self.wildcards)
            .find(|a| a.id == id)
            .map_or(id, |a| &a.name)
    }
}

impl Default for Gun {
    fn default() -> Self {
        Self::new("mp7_mp")
    }
}

impl Gun {
    pub fn new(id: &str) -> Self {
        Self {
            weapon: id.into(),
            camo: "none".into(),
            attachments: Vec::new(),
        }
    }

    pub fn has(&self, attachment: &str) -> bool {
        self.attachments.iter().any(|a| a == attachment)
    }

    pub(super) fn fits(&self, attachment: &str) -> bool {
        let list = catalog();
        list.weapon(&self.weapon)
            .is_some_and(|gun| gun.attachments.iter().any(|a| a == attachment))
            && list
                .attachments
                .iter()
                .find(|a| a.id == attachment)
                .is_some_and(|a| {
                    self.attachments
                        .iter()
                        .all(|other| other == attachment || a.compatible.contains(other))
                })
    }

    pub(super) fn validate(&self, capacity: usize) -> Result<(), String> {
        if !catalog().specs.contains_key(&self.weapon) {
            return Err("Unknown weapon".into());
        }
        if self.attachments.len() > capacity {
            return Err(format!(
                "{} allows {capacity} attachments",
                catalog().label(&self.weapon)
            ));
        }
        if !catalog().camos.iter().any(|c| c.id == self.camo) {
            return Err("Unknown camouflage".into());
        }
        for (i, attachment) in self.attachments.iter().enumerate() {
            if self.attachments[..i].contains(attachment) || !self.fits(attachment) {
                return Err(format!(
                    "{} conflicts with this setup",
                    catalog().label(attachment)
                ));
            }
        }
        Ok(())
    }
}

impl Default for Loadout {
    fn default() -> Self {
        Self::preset(0)
    }
}

impl Loadout {
    pub const LIMIT: usize = 10;
    const PRESETS: [(&str, &str); 5] = [
        ("mp7_mp", "fiveseven_mp"),
        ("tar21_mp", "smaw_mp"),
        ("mk48_mp", "smaw_mp"),
        ("870mcs_mp", "smaw_mp"),
        ("svu_mp", "fiveseven_mp"),
    ];
    pub(super) const CLASS_COUNT: usize = Self::PRESETS.len();

    pub fn empty() -> Self {
        Self {
            primary: None,
            secondary: None,
            perks: Default::default(),
            lethal: Vec::new(),
            tactical: Vec::new(),
            wildcards: Vec::new(),
        }
    }

    pub(super) fn preset(index: usize) -> Self {
        let (primary, secondary) = Self::PRESETS[index];
        Self {
            primary: Some(Gun::new(primary)),
            secondary: Some(Gun::new(secondary)),
            perks: ["lightweight", "toughness", "dexterity"].map(|perk| vec![perk.into()]),
            lethal: vec!["frag_grenade_mp".into()],
            tactical: vec!["concussion_grenade_mp".into(); 2],
            wildcards: Vec::new(),
        }
    }

    pub fn presets() -> [Self; Self::CLASS_COUNT] {
        std::array::from_fn(Self::preset)
    }

    pub fn points(&self) -> usize {
        self.primary
            .iter()
            .chain(&self.secondary)
            .map(|g| 1 + g.attachments.len())
            .sum::<usize>()
            + self.gear_points()
    }

    fn gear_points(&self) -> usize {
        self.perks.iter().map(Vec::len).sum::<usize>()
            + self.lethal.len()
            + self.tactical.len()
            + self.wildcards.len()
    }

    pub fn has_perk(&self, id: &str) -> bool {
        self.perks.iter().flatten().any(|p| p == id)
    }

    pub fn wildcard(&self, id: &str) -> bool {
        self.wildcards.iter().any(|p| p == id)
    }

    pub fn can_equip_primary(&self, id: &str) -> bool {
        catalog().weapon(id).is_some_and(|w| w.primary)
            && self.secondary.as_ref().is_none_or(|s| s.weapon != id)
    }

    pub fn can_equip_secondary(&self, id: &str) -> bool {
        catalog()
            .weapon(id)
            .is_some_and(|w| !w.primary || self.wildcard("overkill"))
            && self.primary.as_ref().is_none_or(|p| p.weapon != id)
    }

    fn capacity(&self, primary: bool) -> usize {
        if primary {
            2 + usize::from(self.wildcard("primary_gunfighter"))
        } else {
            1 + usize::from(self.wildcard("secondary_gunfighter"))
        }
    }

    pub fn can_attach(&self, primary: bool, id: &str) -> bool {
        let gun = if primary {
            &self.primary
        } else {
            &self.secondary
        };
        gun.as_ref().is_some_and(|gun| {
            !gun.has(id)
                && gun.attachments.len() < self.capacity(primary)
                && gun.fits(id)
                && self.points() < Self::LIMIT
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.points() > Self::LIMIT {
            return Err("Remove an item to stay within Pick 10".into());
        }
        if let Some(gun) = &self.primary {
            if !self.can_equip_primary(&gun.weapon) {
                return Err("Choose a different primary weapon".into());
            }
            gun.validate(self.capacity(true))?;
        }
        if let Some(gun) = &self.secondary {
            if !self.can_equip_secondary(&gun.weapon) {
                return Err("Choose a secondary weapon or equip Overkill".into());
            }
            gun.validate(self.capacity(false))?;
        }
        self.validate_gear()
    }

    // Traded guns can occupy either slot and do not count toward the spawn budget.
    pub(super) fn valid_after_pickups(&self) -> bool {
        // A matching definition refills the existing gun on pickup. Dual
        // pistols have their own inventory ID even with the same base gun.
        if let (Some(a), Some(b)) = (&self.primary, &self.secondary)
            && a.weapon == b.weapon
            && a.has("dw") == b.has("dw")
        {
            return false;
        }
        self.gear_points() <= Self::LIMIT
            && self.validate_gear().is_ok()
            && self.primary.iter().chain(&self.secondary).all(|gun| {
                if gun.weapon == "knife_held_mp" {
                    return gun.camo == "none" && gun.attachments.is_empty();
                }
                catalog().weapon(&gun.weapon).is_some() && gun.validate(3).is_ok()
            })
    }

    fn validate_gear(&self) -> Result<(), String> {
        let list = catalog();
        if self.wildcards.len() > 3
            || self.wildcards.iter().enumerate().any(|(i, id)| {
                self.wildcards[..i].contains(id) || !list.wildcards.iter().any(|c| c.id == *id)
            })
        {
            return Err("Choose up to three different wildcards".into());
        }
        for (i, choices) in self.perks.iter().enumerate() {
            let tier = i + 1;
            let greed = ["perk1_greed", "perk2_greed", "perk3_greed"][i];
            if choices.len() > 1 + usize::from(self.wildcard(greed)) {
                return Err(format!("Equip Perk {tier} Greed to select two perks"));
            }
            for (index, perk) in choices.iter().enumerate() {
                if choices[..index].contains(perk)
                    || !list.perks.iter().any(|p| p.tier == tier && p.id == *perk)
                {
                    return Err(format!("Invalid tier {tier} perk combination"));
                }
            }
        }
        let tactician = self.wildcard("tactician");
        if tactician
            && (self.wildcard("danger_close")
                || !self.lethal.is_empty() && self.lethal.first() == self.tactical.first())
        {
            return Err(
                "Tactician requires different tactical equipment and excludes Danger Close".into(),
            );
        }
        let valid = |slot: &[String], options: &[Item], count| {
            slot.first().is_none_or(|id| {
                slot.len() <= count
                    && slot.iter().all(|other| other == id)
                    && options.iter().any(|item| item.id == *id)
                    && (slot.len() == 1
                        || id != "pda_hack_mp"
                            && list.specs[id]
                                .base
                                .throwable
                                .as_ref()
                                .is_some_and(|t| t.capacity >= slot.len() as u32))
            })
        };
        let permitted = if tactician {
            &list.tactical
        } else {
            &list.lethal
        };
        if !valid(
            &self.lethal,
            permitted,
            1 + usize::from(self.wildcard("danger_close")),
        ) || !valid(&self.tactical, &list.tactical, 2)
        {
            return Err("Invalid equipment type or count".into());
        }
        Ok(())
    }

    pub fn definitions(&self) -> Vec<WeaponDefinition> {
        let mut weapons = Vec::with_capacity(2);
        let mut auxiliary = Vec::new();
        for gun in self.primary.iter().chain(&self.secondary) {
            let Some(weapon) = gun.definition() else {
                continue;
            };
            if let Some(id) = &weapon.dual_weapon {
                let left = &catalog().specs[id.0.trim_start_matches("weapon.")].base;
                auxiliary.push(left.clone());
            }
            if let Some(id) = &weapon.mechanics.alternate {
                auxiliary.push(gun.alternate(id));
            }
            weapons.push(weapon);
        }
        if weapons.is_empty() {
            weapons.push(
                Gun::new("knife_held_mp")
                    .definition()
                    .expect("combat knife"),
            );
        }
        weapons.extend(auxiliary);
        weapons
    }
}
