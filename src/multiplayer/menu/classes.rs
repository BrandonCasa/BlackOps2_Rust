use super::{
    Choice, Field, Menu, Page, Row,
    arsenal::{Gun, Loadout, catalog},
    rules::valid_streaks,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Weapon(bool),
    Attachments(bool),
    Camo(bool),
    Perk(usize),
    Lethal,
    Tactical,
    Wildcards,
}

impl Slot {
    const ALL: [Self; 12] = [
        Self::Weapon(true),
        Self::Attachments(true),
        Self::Camo(true),
        Self::Weapon(false),
        Self::Attachments(false),
        Self::Camo(false),
        Self::Perk(0),
        Self::Perk(1),
        Self::Perk(2),
        Self::Lethal,
        Self::Tactical,
        Self::Wildcards,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Weapon(true) => "Primary",
            Self::Weapon(false) => "Secondary",
            Self::Attachments(true) => "Primary attachments",
            Self::Attachments(false) => "Secondary attachments",
            Self::Camo(true) => "Primary camo",
            Self::Camo(false) => "Secondary camo",
            Self::Perk(0) => "Perk 1",
            Self::Perk(1) => "Perk 2",
            Self::Perk(_) => "Perk 3",
            Self::Lethal => "Lethal",
            Self::Tactical => "Tactical",
            Self::Wildcards => "Wildcards",
        }
    }

    pub fn value(self, class: &Loadout) -> String {
        let labels = |items: &[String]| {
            items
                .iter()
                .map(|id| catalog().label(id))
                .collect::<Vec<_>>()
                .join(" + ")
        };
        match self {
            Self::Weapon(primary) => gun(class, primary)
                .map_or_else(String::new, |g| catalog().label(&g.weapon).to_owned()),
            Self::Camo(primary) => gun(class, primary)
                .map_or_else(String::new, |g| catalog().label(&g.camo).to_owned()),
            Self::Attachments(primary) => {
                gun(class, primary).map_or_else(String::new, |g| labels(&g.attachments))
            }
            Self::Perk(index) => labels(&class.perks[index]),
            Self::Lethal => labels(&class.lethal),
            Self::Tactical => labels(&class.tactical),
            Self::Wildcards => labels(&class.wildcards),
        }
    }

    pub fn weapon_details(self, class: &Loadout, id: &str) -> Option<String> {
        let gun = match self {
            Self::Weapon(_) => Gun::new(id),
            Self::Attachments(primary) => {
                let mut gun = gun(class, primary)?.clone();
                if !gun.has(id) {
                    if !class.can_attach(primary, id) {
                        return Some(
                            if class.points() >= Loadout::LIMIT {
                                "FREE A CLASS POINT FIRST"
                            } else if gun.fits(id) {
                                "REMOVE AN ATTACHMENT TO FREE A SLOT"
                            } else {
                                "REMOVE A CONFLICTING ATTACHMENT FIRST"
                            }
                            .into(),
                        );
                    }
                    gun.attachments.push(id.to_owned());
                }
                gun
            }
            _ => return None,
        };
        let definition = gun.definition()?;
        Some(format!(
            "DAMAGE {}      /      MAG {}      /      RELOAD {:.1} S",
            definition.damage, definition.magazine, definition.reload_seconds,
        ))
    }

    fn options(self, class: &Loadout) -> Vec<Row> {
        let entries = catalog();
        let mut rows = vec![
            Row::new("Remove", Choice::ClearSlot(self))
                .hint("Clear this slot and return to your class."),
        ];
        let mut item = |id: &str, equipped: bool, note: &str| {
            let hint = match id {
                "perk1_greed" => "Equip two perks from tier one.",
                "perk2_greed" => "Equip two perks from tier two.",
                "perk3_greed" => "Equip two perks from tier three.",
                "primary_gunfighter" => "Fit a third attachment on your primary weapon.",
                "secondary_gunfighter" => "Fit a second attachment on your secondary weapon.",
                "overkill" => "Use a second primary weapon in your secondary slot.",
                "danger_close" => "Carry two pieces of lethal equipment.",
                "tactician" => "Replace lethal equipment with tactical equipment.",
                "lightweight" => "Move faster and avoid fall damage.",
                "ghost" => "Stay off enemy UAV sweeps while moving.",
                "dexterity" => "Recover from sprinting more quickly.",
                "scavenger" => "Recover supplies from enemy packs.",
                "hardline" => "Earn scorestreaks more quickly.",
                "blind_eye" => "Avoid automated targeting by hostile scorestreaks.",
                "extreme_conditioning" => "Sprint for longer.",
                "flak_jacket" => "Take less damage from explosions.",
                "toughness" => "Flinch less when an enemy hits you.",
                "cold_blooded" => "Stay hidden from enemy sensor grenades.",
                "fast_hands" => "Switch weapons and ready equipment faster.",
                "hard_wired" => "Keep your radar working through enemy interference.",
                "engineer" => "Spot enemy equipment and delay proximity triggers.",
                "tactical_mask" => "Recover faster from flashbangs and concussions.",
                "dead_silence" => "Reduce the distance at which enemies hear your movement.",
                "awareness" => "Hear enemy movement from farther away.",
                "frag_grenade_mp" => "Hold to cook the grenade. Release to throw.",
                "sticky_grenade_mp" => "Throw a timed explosive that sticks on impact.",
                "hatchet_mp" => "Throw a combat axe. Collect it to use it again.",
                "bouncingbetty_mp" => "Place a proximity mine. Crouching avoids the trigger.",
                "satchel_charge_mp" => "Throw a charge and detonate it remotely.",
                "claymore_mp" => "Place a mine that detects enemies in front of it.",
                "concussion_grenade_mp" => "Slow nearby enemies. Select twice to carry two.",
                "willy_pete_mp" => "Create a smoke screen to block lines of sight.",
                "sensor_grenade_mp" => "Reveal nearby enemies with repeated sensor pulses.",
                "emp_grenade_mp" => "Disrupt enemy electronics in the blast radius.",
                "proximity_grenade_mp" => "Shock enemies who approach this trap.",
                "pda_hack_mp" => "Take control of nearby enemy equipment.",
                "flash_grenade_mp" => "Temporarily blind enemies caught in the blast.",
                "trophy_system_mp" => "Intercept incoming grenades and rockets.",
                "tactical_insertion_mp" => "Mark the location of your next spawn.",
                "dualoptic" | "vzoom" => {
                    "Use Fire mode / zoom while aiming to switch magnification."
                }
                "sf" => "Use Fire mode / zoom to switch firing modes.",
                _ if matches!(self, Self::Camo(_)) => "Camouflage costs no class points.",
                _ => "Select to equip. Delete clears this slot.",
            };
            rows.push(
                Row::new(entries.label(id), Choice::Item(self, id.to_owned()))
                    .value(if equipped { "EQUIPPED" } else { note })
                    .hint(hint),
            );
        };
        match self {
            Self::Weapon(primary) => {
                for weapon in &entries.weapons {
                    let allowed = if primary {
                        class.can_equip_primary(&weapon.id)
                    } else {
                        class.can_equip_secondary(&weapon.id)
                    };
                    let current = gun(class, primary).is_some_and(|g| g.weapon == weapon.id);
                    if allowed || current {
                        item(&weapon.id, current, &weapon.category);
                    }
                }
            }
            Self::Camo(primary) => {
                if let Some(g) = gun(class, primary) {
                    for camo in &entries.camos {
                        if camo.id != "none" {
                            item(&camo.id, camo.id == g.camo, "");
                        }
                    }
                }
            }
            Self::Attachments(primary) => {
                if let Some(g) = gun(class, primary)
                    && let Some(weapon) = entries.weapons.iter().find(|w| w.id == g.weapon)
                {
                    for id in &weapon.attachments {
                        let current = g.attachments.contains(id);
                        let note = if current || class.can_attach(primary, id) {
                            ""
                        } else if class.points() >= Loadout::LIMIT {
                            "PICK 10 FULL"
                        } else if g.fits(id) {
                            "SLOTS FULL"
                        } else {
                            "CONFLICT"
                        };
                        item(id, current, note);
                    }
                }
            }
            Self::Perk(index) => {
                for perk in &entries.perks {
                    if perk.tier == index + 1 {
                        item(&perk.id, class.perks[index].contains(&perk.id), "");
                    }
                }
            }
            Self::Lethal => {
                let tactician = class.wildcards.iter().any(|id| id == "tactician");
                if tactician {
                    for gear in &entries.tactical {
                        item(&gear.id, class.lethal.contains(&gear.id), "");
                    }
                } else {
                    for gear in &entries.lethal {
                        item(&gear.id, class.lethal.contains(&gear.id), "");
                    }
                }
            }
            Self::Tactical => {
                for gear in &entries.tactical {
                    item(&gear.id, class.tactical.contains(&gear.id), "");
                }
            }
            Self::Wildcards => {
                for card in &entries.wildcards {
                    item(&card.id, class.wildcards.contains(&card.id), "");
                }
            }
        }
        rows
    }

    pub(super) fn change(self, class: &mut Loadout, id: Option<&str>) -> Result<(), String> {
        let wildcard = |key: &str| class.wildcards.iter().any(|entry| entry == key);
        match self {
            Self::Weapon(primary) => {
                let slot = if primary {
                    &mut class.primary
                } else {
                    &mut class.secondary
                };
                *slot = match id {
                    Some(id) if slot.as_ref().is_none_or(|g| g.weapon != id) => Some(Gun::new(id)),
                    _ => None,
                };
            }
            Self::Attachments(primary) | Self::Camo(primary) => {
                if matches!(self, Self::Attachments(_))
                    && let Some(id) = id
                    && !gun(class, primary).is_some_and(|g| g.attachments.iter().any(|a| a == id))
                    && !class.can_attach(primary, id)
                {
                    return Err("Check attachment slots, conflicts and wildcards.".into());
                }
                let weapon = if primary {
                    &mut class.primary
                } else {
                    &mut class.secondary
                };
                let weapon = weapon.as_mut().ok_or("Select a weapon first.")?;
                if matches!(self, Self::Camo(_)) {
                    weapon.camo = id.filter(|id| *id != weapon.camo).unwrap_or("none").into();
                } else {
                    toggle(&mut weapon.attachments, id, 3, false)?;
                }
            }
            Self::Perk(tier) => {
                let greed = wildcard(["perk1_greed", "perk2_greed", "perk3_greed"][tier]);
                toggle(&mut class.perks[tier], id, if greed { 2 } else { 1 }, false)?;
            }
            Self::Lethal => {
                let count = if wildcard("danger_close") { 2 } else { 1 };
                toggle(&mut class.lethal, id, count, true)?;
            }
            Self::Tactical => toggle(&mut class.tactical, id, 2, true)?,
            Self::Wildcards => toggle(&mut class.wildcards, id, 3, false)?,
        }
        Ok(())
    }
}

pub(super) fn gun(class: &Loadout, primary: bool) -> Option<&Gun> {
    if primary {
        class.primary.as_ref()
    } else {
        class.secondary.as_ref()
    }
}

fn toggle(
    items: &mut Vec<String>,
    id: Option<&str>,
    max: usize,
    stack: bool,
) -> Result<(), String> {
    let Some(id) = id else {
        items.clear();
        return Ok(());
    };
    if stack && items.first().is_some_and(|key| key != id) {
        items.clear();
    }
    if let Some(index) = items.iter().position(|item| item == id)
        && (!stack || items.len() >= max)
    {
        items.remove(index);
    } else if max == 1 {
        *items = vec![id.to_owned()];
    } else if items.len() < max {
        items.push(id.to_owned());
    } else {
        return Err("Remove an item to make space.".into());
    }
    Ok(())
}

impl Menu {
    pub(super) fn class_rows(&self) -> Vec<Row> {
        match self.page {
            Page::Classes => self
                .player
                .classes
                .iter()
                .enumerate()
                .map(|(index, class)| {
                    let label = &self.player.class_names[index];
                    let hint = if self.in_match {
                        "Equip for the next spawn."
                    } else {
                        "Customize your weapons, attachments, equipment and perks."
                    };
                    Row::new(label, Choice::Class(index))
                        .value(if self.player.selected == index {
                            "EQUIPPED".into()
                        } else {
                            Slot::Weapon(true).value(class)
                        })
                        .hint(hint)
                })
                .collect(),
            Page::Class => {
                let mut rows = vec![
                    Row::new("Save and equip", Choice::SaveClass)
                        .hint("Save this class and take it into your next match."),
                ];
                for slot in Slot::ALL {
                    let value = slot.value(&self.draft);
                    rows.push(
                        Row::new(slot.label(), Choice::Open(Page::Items(slot)))
                            .value(if value.is_empty() {
                                "—".into()
                            } else {
                                value
                            })
                            .hint(match slot {
                                Slot::Tactical => "Select an item twice to carry two where allowed. Delete clears this slot.",
                                Slot::Lethal if self.draft.wildcard("danger_close") => {
                                    "With Danger Close, select the same item twice to carry two where allowed."
                                }
                                _ => "Choose an item. Delete clears this slot.",
                            }),
                    );
                }
                rows.push(
                    Row::new("Rename class", Choice::Edit(Field::ClassName))
                        .value(&self.draft_name)
                        .hint("The new name is applied when you save and equip this class."),
                );
                rows.push(
                    Row::new("Reset to preset", Choice::ResetClass).hint(
                        "Restore the original loadout for this class. Your name is unchanged.",
                    ),
                );
                rows.push(
                    Row::new("Clear class", Choice::ClearClass)
                        .hint("Remove all items. Use Save and equip to keep your changes."),
                );
                rows
            }
            Page::Items(slot) => slot.options(&self.draft),
            Page::Streaks => self
                .player
                .streaks
                .iter()
                .enumerate()
                .map(|(index, id)| {
                    Row::new(
                        format!("Scorestreak {}", index + 1),
                        Choice::Open(Page::Streak(index)),
                    )
                    .value(catalog().label(id))
                    .hint(
                        "Choose three different rewards. Earn score in one life to activate them.",
                    )
                })
                .collect(),
            Page::Streak(index) => catalog()
                .scorestreaks
                .iter()
                .map(|reward| {
                    let note = if self.player.streaks.contains(&reward.id) {
                        "  •  EQUIPPED"
                    } else {
                        ""
                    };
                    Row::new(&reward.name, Choice::SetStreak(index, reward.id.clone()))
                        .value(format!("{}{}", reward.score, note))
                        .hint(streak_hint(&reward.id))
                })
                .collect(),
            _ => unreachable!(),
        }
    }

    pub(super) fn set_streak(&mut self, index: usize, id: String) -> Result<(), String> {
        let mut slots = self.player.streaks.clone();
        slots[index] = id;
        if !valid_streaks(&slots) {
            return Err("Choose three different scorestreaks.".into());
        }
        self.player.streaks = slots;
        self.save_player();
        self.back();
        Ok(())
    }
}

fn streak_hint(id: &str) -> &'static str {
    match id {
        "spyplane" => "Reveal enemies on your team's radar.",
        "rcbomb" => "Drive a remote-controlled explosive car.",
        "missile_drone" => "Launch a drone that seeks out a hostile target.",
        "supply_drop" => "Call in a package containing a random reward.",
        "counteruav" => "Jam enemy radar.",
        "microwave_turret" => "Deploy a Guardian to cover an approach.",
        "remote_missile" => "Guide a missile toward enemy positions.",
        "planemortar" => "Call in a targeted air strike.",
        "auto_turret" => "Deploy an automated gun to defend an area.",
        "minigun" => "Equip a high-rate-of-fire minigun.",
        "m32" => "Equip a rapid grenade launcher.",
        "qrdrone" => "Pilot a small armed drone.",
        "ai_tank_drop" => "Deploy an armored ground drone.",
        "helicopter_comlink" => "Call in an attack helicopter.",
        "spyplane_direction" => "Track enemy positions with orbital surveillance.",
        "helicopter_guard" => "Call in an armed escort to protect you.",
        "emp" => "Disrupt enemy electronics across the map.",
        "straferun" => "Call in strafing runs over the battlefield.",
        "remote_mortar" => "Direct missiles from an airborne platform.",
        "helicopter_player_gunner" => "Control an airborne gunship.",
        "dogs" => "Deploy a pack of attack dogs.",
        "missile_swarm" => "Send a swarm of Hunter Killer drones after enemies.",
        _ => "Choose a reward to earn in a single life.",
    }
}
