//! Slot ownership, ammunition, and alternate fire modes.
use super::*;

// One active slot can temporarily hold one alternate. Remember the ammo
// relationship at selection so drops, snapshots and restoration agree.
#[derive(Clone)]
pub(super) struct Alternate {
    parent: OwnedWeapon,
    ammo: AlternateAmmo,
}

#[derive(Clone, Copy, PartialEq)]
enum AlternateAmmo {
    Shared,
    Separate,
    Revive,
}

impl WeaponInventory {
    pub fn set_melee_override(&mut self, weapon: Option<WeaponId>) {
        if !matches!(self.action, WeaponAction::Melee { .. }) {
            self.melee_override = weapon;
        }
    }
    pub fn melee_definition<'a>(
        &self,
        definitions: &'a [WeaponDefinition],
    ) -> Option<&'a WeaponDefinition> {
        if let Some(id) = &self.melee_override {
            return definitions.iter().find(|w| w.id == *id);
        }
        let active = self.revive_parent().or_else(|| self.active())?;
        let family = active
            .definition
            .0
            .strip_prefix("weapon.staff_")?
            .strip_suffix("_upgraded_zm")?;
        let melee = format!("weapon.staff_{family}_melee_zm");
        definitions.iter().find(|w| w.id.0 == melee)
    }
    fn revive_parent(&self) -> Option<&OwnedWeapon> {
        self.alternate
            .as_ref()
            .filter(|m| m.ammo == AlternateAmmo::Revive)
            .map(|m| &m.parent)
    }
    pub(super) fn leave_attachment(&mut self) {
        if self.alternate.is_some() && self.revive_parent().is_none() {
            self.restore_primary();
        }
    }
    pub(super) fn restore_primary(&mut self) {
        let Some(Alternate { mut parent, ammo }) = self.alternate.take() else {
            return;
        };
        let current = self.slots[self.active].take().expect("equipped alternate");
        match ammo {
            AlternateAmmo::Revive => {
                let reserve = self
                    .ammunition
                    .remove(REVIVE_AMMO)
                    .expect("revive ammunition");
                self.revive_ammo
                    .insert(parent.definition.clone(), (current.magazine, reserve));
            }
            AlternateAmmo::Shared => parent.magazine = current.magazine,
            AlternateAmmo::Separate => {
                self.alternate_ammo
                    .insert(current.definition, current.magazine);
            }
        }
        self.slots[self.active] = Some(parent);
    }
    pub fn toggle_staff_mode(&mut self, definitions: &[WeaponDefinition]) -> bool {
        if self.action != WeaponAction::Ready {
            return false;
        }
        let Some(current) = self.definition(definitions) else {
            return false;
        };
        if self.revive_parent().is_some() || current.upgraded_staff() {
            self.lower_weapon(current.mechanics.unequip_seconds, None);
            return true;
        }
        self.switch_alternate(definitions)
    }
    pub(super) fn switch_alternate(&mut self, definitions: &[WeaponDefinition]) -> bool {
        if self.alternate.is_some() {
            self.restore_primary();
        } else if !self.equip_alternate(definitions) {
            return false;
        }
        let Some(weapon) = self.definition(definitions) else {
            return false;
        };
        self.cancel_action();
        let duration = weapon.mechanics.equip_seconds;
        self.action = WeaponAction::Equipping {
            remaining: duration,
            duration,
        };
        self.emit(WeaponSignal::Equip);
        true
    }
    pub(super) fn equip_alternate(&mut self, definitions: &[WeaponDefinition]) -> bool {
        if self.alternate.is_some() {
            return false;
        }
        let Some(current) = self.definition(definitions) else {
            return false;
        };
        let staff = current.upgraded_staff();
        let alternate = if staff {
            definitions
                .iter()
                .find(|w| w.id.0 == "weapon.staff_revive_zm")
        } else {
            current
                .attachments
                .get(self.attachment())
                .and_then(|a| a.alternate.as_ref())
                .or(current.mechanics.alternate.as_ref())
                .and_then(|id| definitions.iter().find(|w| w.id == *id))
        };
        let Some(alternate) = alternate else {
            return false;
        };
        let active = self.slots[self.active].take().expect("active weapon");
        let group = alternate.ammo_key();
        let initial = AmmoPool {
            rounds: alternate.mechanics.starting_reserve.min(alternate.reserve),
            capacity: alternate.reserve,
        };
        let (magazine, ammo) = if staff {
            let (magazine, reserve) = self
                .revive_ammo
                .remove(&active.definition)
                .unwrap_or((alternate.magazine, initial));
            self.ammunition.insert(group.to_owned(), reserve);
            (magazine, AlternateAmmo::Revive)
        } else if current.ammo_key() == group {
            (active.magazine, AlternateAmmo::Shared)
        } else {
            self.ammunition.entry(group.to_owned()).or_insert(initial);
            (
                self.alternate_ammo
                    .remove(&alternate.id)
                    .unwrap_or(alternate.magazine),
                AlternateAmmo::Separate,
            )
        };
        self.alternate = Some(Alternate {
            parent: active,
            ammo,
        });
        self.slots[self.active] = Some(OwnedWeapon {
            magazine,
            raised: true,
            ..OwnedWeapon::new(alternate)
        });
        true
    }
    pub fn active(&self) -> Option<&OwnedWeapon> {
        self.slots[self.active].as_ref()
    }
    pub(crate) fn dual_wielding(&self) -> bool {
        self.active().is_some_and(|gun| gun.left_magazine.is_some())
    }
    pub fn attachment(&self) -> &str {
        self.active()
            .map_or("defaultattachment", OwnedWeapon::attachment_name)
    }
    pub fn set_attachment(&mut self, id: &WeaponId, attachment: Option<String>) {
        let active = self.active().is_some_and(|gun| gun.definition == *id);
        if let Some(weapon) = self
            .slots
            .iter_mut()
            .flatten()
            .find(|w| w.definition == *id)
            && weapon.attachment != attachment
        {
            weapon.attachment = attachment;
            weapon.zoomed = false;
            if active {
                self.zoom_blend = 0.;
            }
        }
    }
    pub fn attachment_spread(&self) -> f32 {
        1.
    }
    pub fn attachment_range(&self) -> f32 {
        match self.attachment() {
            "extbarrel" => 1.16,
            "silencer" => 0.7,
            _ => 1.,
        }
    }
    // Alternate fire replaces the active slot, but its parent is still owned.
    fn all_weapons(&self) -> impl Iterator<Item = (usize, &OwnedWeapon)> {
        self.owned()
            .chain(self.alternate.as_ref().map(|m| (self.active, &m.parent)))
    }
    pub(crate) fn owned_ids(&self) -> impl Iterator<Item = &WeaponId> {
        self.all_weapons().map(|(_, weapon)| &weapon.definition)
    }
    pub(crate) fn owns_staff(&self, id: &str) -> bool {
        self.owned_ids().any(|weapon| weapon.0 == id)
    }
    pub(crate) fn store_staff(&mut self, weapon: &OwnedWeapon) {
        if !weapon.definition.0.starts_with("weapon.staff_") {
            return;
        }
        let Some((group, magazine, reserve)) = self.staff_ammo.get(&weapon.definition) else {
            return;
        };
        self.stored_staff.insert(
            weapon.definition.clone(),
            AmmoSnapshot {
                weapon: weapon.clone(),
                magazine_capacity: *magazine,
                reserve_capacity: *reserve,
                reserve: self.ammunition.get(group).map_or(0, |pool| pool.rounds),
            },
        );
    }
    pub fn exchange_staff(
        &mut self,
        definition: &WeaponDefinition,
    ) -> Result<usize, InventoryError> {
        if self.action != WeaponAction::Ready {
            return Err(InventoryError::Busy);
        }
        self.restore_primary();
        for slot in 0..self.capacity {
            if let Some(weapon) =
                self.slots[slot].take_if(|w| w.definition.0.starts_with("weapon.staff_"))
            {
                self.store_staff(&weapon);
            }
        }
        let slot = self.receive(definition)?;
        if let Some(snapshot) = self.stored_staff.remove(&definition.id) {
            self.restore_received(definition, &snapshot);
        }
        Ok(slot)
    }
    pub fn deposit_active(&mut self) -> Result<OwnedWeapon, InventoryError> {
        if self.action != WeaponAction::Ready {
            return Err(InventoryError::Busy);
        }
        self.restore_primary();
        let weapon = self.slots[self.active]
            .take()
            .ok_or(InventoryError::InvalidSlot)?;
        self.active = self.slots[..self.capacity]
            .iter()
            .position(Option::is_some)
            .unwrap_or(0);
        self.cancel_action();
        Ok(weapon)
    }
    // Select fire can have zero reserve in the asset. Its ammo still belongs
    // to the parent pool when applying a snapshot or filling the weapon.
    fn reserve_capacity(&self, definition: &WeaponDefinition) -> u32 {
        if self
            .alternate
            .as_ref()
            .is_some_and(|mode| mode.ammo == AlternateAmmo::Shared)
            && self.active().is_some_and(|w| w.definition == definition.id)
            && let Some(pool) = self.ammunition.get(definition.ammo_key())
        {
            return pool.capacity;
        }
        definition.reserve
    }
    pub fn ammo_snapshot(&self, definition: &WeaponDefinition) -> Option<AmmoSnapshot> {
        let active = self.active()?;
        let weapon = if active.definition == definition.id {
            active.clone()
        } else {
            let alternate = self
                .alternate
                .as_ref()
                .filter(|mode| mode.parent.definition == definition.id)?;
            let mut parent = alternate.parent.clone();
            if alternate.ammo == AlternateAmmo::Shared {
                parent.magazine = active.magazine;
            }
            parent
        };
        Some(AmmoSnapshot {
            weapon,
            reserve: self.reserve(definition),
            reserve_capacity: self.reserve_capacity(definition),
            magazine_capacity: definition.magazine,
        })
    }
    pub fn restore_received(&mut self, definition: &WeaponDefinition, snapshot: &AmmoSnapshot) {
        // An upgrade fills the additional capacity without replacing spent rounds.
        let extra = definition
            .magazine
            .saturating_sub(snapshot.magazine_capacity);
        let reserve = self
            .reserve_capacity(definition)
            .saturating_sub(snapshot.reserve_capacity);
        if let Some(weapon) = self.set_ammo(
            definition,
            snapshot.weapon.magazine.saturating_add(extra),
            snapshot
                .weapon
                .left_magazine
                .map(|n| n.saturating_add(extra)),
            snapshot.reserve.saturating_add(reserve),
        ) && definition.id == snapshot.weapon.definition
        {
            weapon.shots_since_cycle = snapshot.weapon.shots_since_cycle;
            weapon.rechamber_elapsed = snapshot.weapon.rechamber_elapsed;
        }
    }
    pub fn fill_received(&mut self, definition: &WeaponDefinition) {
        self.set_ammo(
            definition,
            definition.magazine,
            definition.dual_weapon.as_ref().map(|_| definition.magazine),
            self.reserve_capacity(definition),
        );
    }
    pub(crate) fn set_ammo(
        &mut self,
        definition: &WeaponDefinition,
        magazine: u32,
        left: Option<u32>,
        reserve: u32,
    ) -> Option<&mut OwnedWeapon> {
        let capacity = self.reserve_capacity(definition);
        let weapon = self
            .slots
            .iter_mut()
            .flatten()
            .find(|w| w.definition == definition.id)?;
        let pool = self.ammunition.get_mut(definition.ammo_key())?;
        weapon.magazine = magazine.min(definition.magazine);
        // The receiving gun defines its hand count, even for an old snapshot.
        weapon.left_magazine = definition
            .dual_weapon
            .as_ref()
            .map(|_| left.unwrap_or(0).min(definition.magazine));
        pool.capacity = capacity;
        pool.rounds = reserve.min(pool.capacity);
        Some(weapon)
    }
    pub fn active_slot(&self) -> usize {
        self.active
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    pub fn owned(&self) -> impl Iterator<Item = (usize, &OwnedWeapon)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(slot, weapon)| Some((slot, weapon.as_ref()?)))
    }
    pub fn definition<'a>(
        &self,
        definitions: &'a [WeaponDefinition],
    ) -> Option<&'a WeaponDefinition> {
        let weapon = self.active()?;
        definitions.iter().find(|d| d.id == weapon.definition)
    }
    pub fn reserve(&self, definition: &WeaponDefinition) -> u32 {
        self.ammunition
            .get(definition.ammo_key())
            .map_or(0, |p| p.rounds)
    }
    pub fn temporary(definition: &WeaponDefinition, reserve_clips: u32) -> Self {
        let mut inventory = Self::default();
        inventory
            .grant(definition)
            .expect("empty temporary inventory");
        let reserve = definition.magazine.saturating_mul(reserve_clips);
        let pool = inventory
            .ammunition
            .get_mut(definition.ammo_key())
            .expect("granted ammo");
        pool.capacity = reserve;
        pool.rounds = reserve;
        inventory
    }
    pub(crate) fn recover_blade(&mut self, definition: &WeaponDefinition) -> bool {
        let Some(slot) = self.slots.iter().position(|s| {
            s.as_ref()
                .is_some_and(|gun| gun.definition == definition.id)
        }) else {
            return false;
        };
        let gun = self.slots[slot].as_mut().unwrap();
        let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) else {
            return false;
        };
        let total = pool.rounds.saturating_add(gun.magazine);
        if total > definition.reserve || (slot == self.active && gun.magazine == 0 && total != 0) {
            return false;
        }
        if slot != self.active && gun.magazine == 0 {
            gun.magazine = 1;
        } else {
            pool.rounds += 1;
        }
        true
    }
    pub fn total_ammunition(&self, definition: &WeaponDefinition) -> u32 {
        self.owned()
            .find(|(_, weapon)| weapon.definition == definition.id)
            .map_or(0, |(_, weapon)| weapon.loaded_rounds())
            .saturating_add(self.reserve(definition))
    }
    pub fn last_stand(
        &self,
        definition: &WeaponDefinition,
        reserve_clips: u32,
        free_ammunition: bool,
    ) -> (Self, u32) {
        let mut inventory = Self::temporary(definition, reserve_clips);
        if let Some((_, weapon)) = self
            .owned()
            .find(|(_, weapon)| weapon.definition == definition.id)
        {
            inventory.slots[0] = Some(weapon.clone());
            if !free_ammunition {
                let reserve = if matches!(
                    definition.id.0.as_str(),
                    "weapon.ray_gun_zm" | "weapon.ray_gun_upgraded_zm"
                ) {
                    inventory.slots[0]
                        .as_mut()
                        .expect("selected last-stand weapon")
                        .magazine = self.total_ammunition(definition).min(definition.magazine);
                    0
                } else {
                    self.reserve(definition)
                        .min(definition.magazine.saturating_mul(reserve_clips))
                };
                inventory
                    .ammunition
                    .get_mut(definition.ammo_key())
                    .expect("temporary ammunition pool")
                    .rounds = reserve;
            }
        }
        let given = if free_ammunition {
            0
        } else {
            inventory.total_ammunition(definition)
        };
        (inventory, given)
    }
    pub fn debit_ammunition(&mut self, definition: &WeaponDefinition, amount: u32) {
        let stock = self.reserve(definition);
        if let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) {
            pool.rounds = stock.saturating_sub(amount);
        }
        let magazine_used = amount.saturating_sub(stock);
        if let Some(weapon) = self
            .slots
            .iter_mut()
            .flatten()
            .find(|weapon| weapon.definition == definition.id)
        {
            if let Some(left) = &mut weapon.left_magazine {
                *left = left.saturating_sub(magazine_used.saturating_sub(weapon.magazine));
            }
            weapon.magazine = weapon.magazine.saturating_sub(magazine_used);
        }
    }
    fn grant_ammo(&mut self, definition: &WeaponDefinition) {
        let group = definition.ammo_key();
        if definition.id.0.starts_with("weapon.staff_") {
            self.staff_ammo.insert(
                definition.id.clone(),
                (group.to_owned(), definition.magazine, definition.reserve),
            );
        }
        let pool = self.ammunition.entry(group.to_owned()).or_default();
        pool.capacity = pool.capacity.max(definition.reserve);
        pool.rounds = pool
            .rounds
            .max(definition.mechanics.starting_reserve)
            .min(pool.capacity);
    }
    pub fn grant(&mut self, definition: &WeaponDefinition) -> Result<usize, InventoryError> {
        if self.owned_ids().any(|id| *id == definition.id) {
            return Err(InventoryError::AlreadyOwned);
        }
        let slot = self.slots[..self.capacity]
            .iter()
            .position(Option::is_none)
            .ok_or(InventoryError::Full)?;
        self.grant_ammo(definition);
        self.slots[slot] = Some(OwnedWeapon::new(definition));
        Ok(slot)
    }
    pub fn replace(
        &mut self,
        slot: usize,
        definition: &WeaponDefinition,
    ) -> Result<(), InventoryError> {
        if slot >= self.capacity {
            return Err(InventoryError::InvalidSlot);
        }
        if self
            .all_weapons()
            .any(|(i, w)| i != slot && w.definition == definition.id)
        {
            return Err(InventoryError::AlreadyOwned);
        }
        self.can_receive()?;
        if slot == self.active {
            self.restore_primary();
        }
        if let Some(previous) = self.slots[slot].replace(OwnedWeapon::new(definition)) {
            self.store_staff(&previous);
        }
        self.grant_ammo(definition);
        if slot == self.active {
            self.equip_new(definition);
        }
        Ok(())
    }
    pub(crate) fn grant_fourth_weapon(&mut self) {
        self.capacity = 4;
    }
    pub fn set_third_slot(
        &mut self,
        enabled: bool,
        definitions: &[WeaponDefinition],
    ) -> Option<OwnedWeapon> {
        // Richtofen's endgame retains Mule Kick through last stand.
        if self.capacity == 4 || (self.capacity == 3) == enabled {
            return None;
        }
        if enabled {
            self.capacity = 3;
            return None;
        }
        if self.active == 2 {
            self.restore_primary();
        }
        self.capacity = 2;
        let removed = self.slots[2].take();
        if let Some(weapon) = &removed {
            self.store_staff(weapon);
        }
        if let Some(definition) = removed
            .as_ref()
            .and_then(|w| definitions.iter().find(|d| d.id == w.definition))
        {
            let group = definition.ammo_key();
            let shared = self
                .all_weapons()
                .filter_map(|(_, w)| definitions.iter().find(|d| d.id == w.definition))
                .any(|d| d.ammo_key() == group);
            if !shared {
                self.ammunition.remove(group);
            }
        }
        if self.active == 2 {
            self.active = self.slots[..2]
                .iter()
                .position(Option::is_some)
                .unwrap_or(0);
        }
        self.cancel_action();
        removed
    }
    pub fn refill(&mut self, definitions: &[WeaponDefinition]) {
        for snapshot in self.stored_staff.values_mut() {
            snapshot.reserve = snapshot.reserve_capacity;
        }
        for (_, pool) in self.revive_ammo.values_mut() {
            pool.rounds = pool.capacity;
        }
        if let Some(pool) = self.ammunition.get_mut(REVIVE_AMMO) {
            pool.rounds = pool.capacity;
        }
        for owned in self
            .slots
            .iter()
            .flatten()
            .chain(self.alternate.as_ref().map(|m| &m.parent))
        {
            let Some(weapon) = definitions.iter().find(|d| d.id == owned.definition) else {
                continue;
            };
            let alternate = weapon
                .attachments
                .get(owned.attachment_name())
                .and_then(|a| a.alternate.as_ref())
                .and_then(|id| definitions.iter().find(|d| d.id == *id));
            for definition in std::iter::once(weapon).chain(alternate) {
                let pool = self
                    .ammunition
                    .entry(definition.ammo_key().to_owned())
                    .or_default();
                pool.capacity = pool.capacity.max(definition.reserve);
                pool.rounds = pool.capacity;
            }
        }
    }
    pub fn refill_weapon(&mut self, definition: &WeaponDefinition) -> bool {
        self.add_reserve(definition, u32::MAX) > 0
    }
    pub(crate) fn add_reserve(&mut self, definition: &WeaponDefinition, rounds: u32) -> u32 {
        let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) else {
            return 0;
        };
        let added = rounds.min(pool.capacity.saturating_sub(pool.rounds));
        pool.rounds += added;
        added
    }
    fn can_receive(&self) -> Result<(), InventoryError> {
        self.action
            .ready_or_reloading()
            .then_some(())
            .ok_or(InventoryError::Busy)
    }
    pub fn receive(&mut self, definition: &WeaponDefinition) -> Result<usize, InventoryError> {
        self.can_receive()?;
        if self.owned_ids().any(|id| *id == definition.id) {
            return Err(InventoryError::AlreadyOwned);
        }
        self.restore_primary();
        for slot in &mut self.slots {
            if slot
                .as_ref()
                .is_some_and(|weapon| weapon.definition.0 == "weapon.zombie_fists_zm")
            {
                *slot = None;
            }
        }
        let slot = match self.grant(definition) {
            Ok(slot) => slot,
            Err(InventoryError::Full) => {
                self.replace(self.active, definition)?;
                return Ok(self.active);
            }
            Err(error) => return Err(error),
        };
        self.active = slot;
        self.equip_new(definition);
        Ok(slot)
    }
    // Rewards never occupy a free class slot or displace a class weapon.
    pub(crate) fn equip_reward(&mut self, weapon: &WeaponDefinition) {
        self.restore_primary();
        self.capacity = self.capacity.max(3);
        self.grant_ammo(weapon);
        self.slots[2] = Some(OwnedWeapon::new(weapon));
        self.active = 2;
        self.equip_new(weapon);
        self.fill_received(weapon);
    }

    pub(crate) fn equip_replica(
        &mut self,
        weapon: &WeaponDefinition,
        definitions: &[WeaponDefinition],
    ) {
        if self
            .active()
            .is_some_and(|active| active.definition == weapon.id)
        {
            return;
        }
        // Keep the parent's slot and ammunition even if the first snapshot
        // for this player arrives while an underbarrel weapon is selected.
        if let Some(parent) = definitions
            .iter()
            .find(|def| def.mechanics.alternate.as_ref() == Some(&weapon.id))
        {
            self.equip_from_menu(parent);
            self.equip_alternate(definitions);
        } else {
            self.equip_from_menu(weapon);
        }
    }

    pub(crate) fn equip_from_menu(&mut self, weapon: &WeaponDefinition) {
        if self
            .active()
            .is_some_and(|held| held.definition == weapon.id)
        {
            return;
        }
        // An alternate fire mode can temporarily occupy the parent weapon's slot.
        self.restore_primary();
        let owned = self
            .owned()
            .find_map(|(slot, held)| (held.definition == weapon.id).then_some(slot));
        if let Some(slot) = owned {
            self.active = slot;
            self.equip_new(weapon);
        } else {
            self.action = WeaponAction::Ready;
            if self.receive(weapon).is_ok() {
                self.fill_received(weapon);
            }
        }
    }
}
