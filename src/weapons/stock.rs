use super::*;

const REVIVE: &str = "weapon.staff_revive_zm";
fn revive_key() -> ContentId {
    ContentId("ammo.staff_revive".into())
}
pub(super) fn key(w: &WeaponDefinition) -> ContentId {
    if w.id.0 == REVIVE {
        return revive_key();
    }
    w.ammo_group
        .clone()
        .unwrap_or_else(|| ContentId(w.id.0.clone()))
}

impl OwnedWeapon {
    fn fresh(w: &WeaponDefinition) -> Self {
        Self {
            definition: w.id.clone(),
            magazine: w.magazine,
            left_magazine: w.dual_weapon.is_some().then_some(w.magazine),
            shots_since_cycle: 0,
            raised: false,
            attachment: None,
            rechamber_elapsed: None,
        }
    }
    pub(crate) fn fires_left(&self, id: &WeaponId) -> bool {
        &self.definition != id && self.left_magazine.is_some()
    }
    fn accessory(&self) -> &str {
        self.attachment.as_deref().unwrap_or("defaultattachment")
    }
}

impl WeaponDefinition {
    pub(super) fn staff_charge(&self) -> bool {
        self.id.0.contains("_upgraded") && self.id.0.starts_with("weapon.staff_")
    }
}

impl Armory {
    fn record(&mut self, w: &WeaponDefinition) {
        self.sizes
            .insert(w.id.clone(), (key(w), w.magazine, w.reserve));
    }
    fn install(&mut self, i: usize, w: &WeaponDefinition) -> Option<OwnedWeapon> {
        let pool = self.pools.entry(key(w)).or_default();
        pool.limit = w.reserve.max(pool.limit);
        pool.count = w.mechanics.starting_reserve.max(pool.count).min(pool.limit);
        self.slots[i].replace(OwnedWeapon::fresh(w))
    }
    fn matching(&mut self, w: &WeaponDefinition) -> impl Iterator<Item = &mut OwnedWeapon> {
        self.slots
            .iter_mut()
            .flatten()
            .filter(move |item| item.definition == w.id)
    }
    fn rounds(&self, k: &ContentId) -> u32 {
        self.pools.get(k).map_or(0, |s| s.count)
    }
    fn first(&mut self, n: usize) {
        self.index = self.slots[..n]
            .iter()
            .position(Option::is_some)
            .unwrap_or_default();
    }
}

impl WeaponInventory {
    pub fn active_slot(&self) -> usize {
        self.bag.index
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    pub fn perk_weapon(&self) -> Option<&OwnedWeapon> {
        self.bag.slots[..self.capacity].get(2)?.as_ref()
    }
    pub fn owned(&self) -> impl Iterator<Item = (usize, &OwnedWeapon)> {
        self.bag
            .slots
            .iter()
            .enumerate()
            .flat_map(|(i, slot)| slot.iter().map(move |w| (i, w)))
    }
    pub(crate) fn owned_ids(&self) -> impl Iterator<Item = &WeaponId> {
        self.owned()
            .map(|(_, w)| w)
            .chain(&self.bag.staff)
            .chain(&self.bag.parent)
            .map(|w| &w.definition)
    }
    pub(crate) fn owns_staff(&self, id: &str) -> bool {
        self.owned_ids().any(|wid| wid.0 == id)
    }
    fn lookup(&self, w: &WeaponDefinition) -> Option<usize> {
        self.owned()
            .find_map(|(i, item)| (item.definition == w.id).then_some(i))
    }
    pub fn attachment(&self) -> &str {
        self.active()
            .map(OwnedWeapon::accessory)
            .unwrap_or("defaultattachment")
    }
    pub fn set_attachment(&mut self, id: &WeaponId, attachment: Option<String>) {
        if let Some(item) = self
            .bag
            .slots
            .iter_mut()
            .flatten()
            .find(|x| &x.definition == id)
        {
            item.attachment = attachment;
        }
    }
    pub fn attachment_spread(&self) -> f32 {
        1.
    }
    pub fn attachment_range(&self) -> f32 {
        match self.attachment() {
            "silencer" => 0.7,
            "extbarrel" => 1.16,
            _ => 1.,
        }
    }
    pub fn reserve(&self, w: &WeaponDefinition) -> u32 {
        self.bag.rounds(&key(w))
    }
    pub fn total_ammunition(&self, w: &WeaponDefinition) -> u32 {
        let reserve = self.reserve(w);
        let Some(i) = self.lookup(w) else {
            return reserve;
        };
        let item = self.bag.slots[i].as_ref().unwrap();
        reserve
            .saturating_add(item.magazine)
            .saturating_add(item.left_magazine.unwrap_or_default())
    }
    pub fn debit_ammunition(&mut self, w: &WeaponDefinition, mut amount: u32) {
        fn spend(balance: &mut u32, amount: &mut u32) {
            let used = (*balance).min(*amount);
            *balance -= used;
            *amount -= used;
        }
        if let Some(s) = self.bag.pools.get_mut(&key(w)) {
            spend(&mut s.count, &mut amount)
        }
        if let Some(item) = self.bag.matching(w).next() {
            spend(&mut item.magazine, &mut amount);
            if let Some(left) = &mut item.left_magazine {
                spend(left, &mut amount)
            }
        }
    }
    pub(crate) fn recover_blade(&mut self, w: &WeaponDefinition) -> bool {
        let Some(i) = self.lookup(w) else {
            return false;
        };
        let Some(s) = self.bag.pools.get_mut(&key(w)) else {
            return false;
        };
        let mag = &mut self.bag.slots[i].as_mut().unwrap().magazine;
        let total = s.count + *mag;
        if total > w.reserve {
            return false;
        }
        if *mag == 0 && i != self.bag.index {
            *mag = 1
        } else if *mag == 0 && total > 0 {
            return false;
        } else {
            s.count += 1
        }
        true
    }
    pub fn temporary(w: &WeaponDefinition, reserve_clips: u32) -> Self {
        let mut out = Self::default();
        out.grant(w).expect("empty temporary inventory");
        let limit = reserve_clips.saturating_mul(w.magazine);
        out.bag.pools.insert(
            key(w),
            Stock {
                limit,
                count: limit,
            },
        );
        out
    }
    pub fn last_stand(
        &self,
        w: &WeaponDefinition,
        reserve_clips: u32,
        free_ammunition: bool,
    ) -> (Self, u32) {
        let mut out = Self::temporary(w, reserve_clips);
        if let Some(i) = self.lookup(w) {
            out.bag.slots[0] = self.bag.slots[i].clone();
            if !free_ammunition {
                let count = match w.id.0.as_str() {
                    "weapon.ray_gun_zm" | "weapon.ray_gun_upgraded_zm" => {
                        out.held().expect("selected last-stand weapon").magazine =
                            w.magazine.min(self.total_ammunition(w));
                        0
                    }
                    _ => self.reserve(w).min(out.reserve(w)),
                };
                out.bag
                    .pools
                    .get_mut(&key(w))
                    .expect("temporary ammunition pool")
                    .count = count;
            }
        }
        let debit = if free_ammunition {
            0
        } else {
            out.total_ammunition(w)
        };
        (out, debit)
    }
    pub fn ammo_snapshot(&self, w: &WeaponDefinition) -> Option<AmmoSnapshot> {
        Some(AmmoSnapshot {
            weapon: self.active()?.clone(),
            reserve: self.reserve(w),
            reserve_capacity: w.reserve,
            magazine_capacity: w.magazine,
        })
    }
    pub(crate) fn store_staff(&mut self, item: &OwnedWeapon) {
        let id = &item.definition;
        if !id.0.starts_with("weapon.staff_") {
            return;
        }
        let Some((group, mag, cap)) = self.bag.sizes.get(id) else {
            return;
        };
        let snapshot = AmmoSnapshot {
            weapon: item.clone(),
            reserve: self.bag.rounds(group),
            reserve_capacity: *cap,
            magazine_capacity: *mag,
        };
        self.bag.stored.insert(id.clone(), snapshot);
    }
    pub fn restore_received(&mut self, w: &WeaponDefinition, saved: &AmmoSnapshot) {
        fn resize(count: u32, old: u32, new: u32) -> u32 {
            new.min(count.saturating_add(new.saturating_sub(old)))
        }
        let source = &saved.weapon;
        let adjust = |count| resize(count, saved.magazine_capacity, w.magazine);
        for item in self.bag.matching(w) {
            item.magazine = adjust(source.magazine);
            item.left_magazine = source.left_magazine.map(adjust);
            if source.definition == w.id {
                item.rechamber_elapsed = source.rechamber_elapsed;
                item.shots_since_cycle = source.shots_since_cycle;
            }
        }
        let count = resize(saved.reserve, saved.reserve_capacity, w.reserve);
        self.bag.pools.insert(
            key(w),
            Stock {
                count,
                limit: w.reserve,
            },
        );
    }
    pub fn fill_received(&mut self, w: &WeaponDefinition) {
        for item in self.bag.matching(w) {
            item.left_magazine = w.dual_weapon.is_some().then_some(w.magazine);
            item.magazine = w.magazine;
        }
        self.bag.pools.insert(
            key(w),
            Stock {
                count: w.reserve,
                limit: w.reserve,
            },
        );
    }
    pub fn refill_weapon(&mut self, w: &WeaponDefinition) -> bool {
        let Some(stock) = self.bag.pools.get_mut(&key(w)) else {
            return false;
        };
        if stock.count >= stock.limit {
            return false;
        }
        stock.count = stock.limit;
        true
    }
    pub fn refill(&mut self, all: &[WeaponDefinition]) {
        let b = &mut self.bag;
        for s in b.stored.values_mut() {
            s.reserve = s.reserve_capacity
        }
        for (_, s) in b.revive.values_mut() {
            s.count = s.limit
        }
        if let Some(s) = b.pools.get_mut(&revive_key()) {
            s.count = s.limit
        }
        for item in b.slots.iter().flatten().chain(&b.staff).chain(&b.parent) {
            let Some(w) = find(all, &item.definition) else {
                continue;
            };
            let attached = w
                .attachments
                .get(item.accessory())
                .and_then(|a| a.alternate.as_ref())
                .and_then(|id| find(all, id));
            for mode in [Some(w), attached].into_iter().flatten() {
                let s = b.pools.entry(key(mode)).or_default();
                s.limit = mode.reserve.max(s.limit);
                s.count = s.limit;
            }
        }
    }
    pub fn grant(&mut self, w: &WeaponDefinition) -> Result<usize, InventoryError> {
        self.bag.record(w);
        if self.lookup(w).is_some() {
            return Err(AlreadyOwned);
        }
        let i = self.bag.slots[..self.capacity]
            .iter()
            .position(Option::is_none)
            .ok_or(Full)?;
        self.bag.install(i, w);
        Ok(i)
    }
    fn swappable(&self) -> Result<(), InventoryError> {
        match self.action {
            Ready | ShellReload { .. } | Reloading { .. } => Ok(()),
            _ => Err(Busy),
        }
    }
    pub fn replace(&mut self, slot: usize, w: &WeaponDefinition) -> Result<(), InventoryError> {
        self.bag.record(w);
        if slot >= self.capacity {
            return Err(InvalidSlot);
        }
        if self.owned().any(|(i, x)| i != slot && x.definition == w.id) {
            return Err(AlreadyOwned);
        }
        self.swappable()?;
        let current = slot == self.bag.index;
        if current {
            self.revert()
        }
        if let Some(old) = self.bag.install(slot, w) {
            self.store_staff(&old)
        }
        if current {
            self.equip_new(w)
        }
        Ok(())
    }
    pub fn receive(&mut self, w: &WeaponDefinition) -> Result<usize, InventoryError> {
        self.swappable()?;
        if self.owned_ids().any(|id| id == &w.id) {
            return Err(AlreadyOwned);
        }
        self.revert();
        for slot in &mut self.bag.slots {
            slot.take_if(|x| x.definition.0 == "weapon.zombie_fists_zm");
        }
        match self.grant(w) {
            Ok(i) => {
                self.bag.index = i;
                self.equip_new(w);
            }
            Err(Full) => self.replace(self.bag.index, w)?,
            Err(e) => return Err(e),
        }
        Ok(self.bag.index)
    }
    pub(crate) fn equip_from_menu(&mut self, w: &WeaponDefinition) {
        if self.active().is_some_and(|item| item.definition == w.id) {
            return;
        }
        self.revert();
        if let Some(i) = self.lookup(w) {
            self.bag.index = i;
            self.equip_new(w);
            return;
        }
        self.action = Ready;
        if self.receive(w).is_ok() {
            self.fill_received(w)
        }
    }
    pub fn exchange_staff(&mut self, w: &WeaponDefinition) -> Result<usize, InventoryError> {
        if self.action != Ready {
            return Err(Busy);
        }
        self.revert();
        for i in 0..self.capacity {
            let old = self.bag.slots[i].take_if(|x| x.definition.0.starts_with("weapon.staff_"));
            if let Some(item) = old {
                self.store_staff(&item)
            }
        }
        let i = self.receive(w)?;
        if let Some(saved) = self.bag.stored.remove(&w.id) {
            self.restore_received(w, &saved)
        }
        Ok(i)
    }
    pub fn deposit_active(&mut self) -> Result<OwnedWeapon, InventoryError> {
        if self.action != Ready {
            return Err(Busy);
        }
        self.revert();
        let old = self.bag.slots[self.bag.index].take().ok_or(InvalidSlot)?;
        self.bag.first(self.capacity);
        self.cancel_action();
        Ok(old)
    }
    pub(crate) fn grant_fourth_weapon(&mut self) {
        self.capacity = 4
    }
    pub fn set_third_slot(
        &mut self,
        enabled: bool,
        all: &[WeaponDefinition],
    ) -> Option<OwnedWeapon> {
        if self.capacity == 4 {
            return None;
        }
        if enabled {
            self.capacity = 3;
            return None;
        }
        if self.capacity == 2 {
            return None;
        }
        if self.bag.index == 2 {
            self.revert()
        }
        self.capacity = 2;
        let old = self.bag.slots[2].take();
        if let Some(item) = &old {
            self.store_staff(item);
            if let Some(w) = find(all, &item.definition) {
                let k = key(w);
                let shared = self
                    .owned()
                    .filter_map(|(_, x)| find(all, &x.definition))
                    .any(|d| key(d) == k);
                if !shared {
                    self.bag.pools.remove(&k);
                }
            }
        }
        if self.bag.index == 2 {
            self.bag.first(2)
        }
        self.cancel_action();
        old
    }
    pub(super) fn revert(&mut self) {
        let b = &mut self.bag;
        let slot = &mut b.slots[b.index];
        if let Some(staff) = b.staff.take() {
            let n = slot.as_ref().expect("equipped revive staff").magazine;
            let pool = b
                .pools
                .remove(&revive_key())
                .expect("equipped revive staff has its own ammunition");
            b.revive.insert(staff.definition.clone(), (n, pool));
            *slot = Some(staff);
        }
        if let Some(mut parent) = b.parent.take() {
            if let Some(mode) = slot.take() {
                let groups = b
                    .sizes
                    .get(&mode.definition)
                    .zip(b.sizes.get(&parent.definition));
                if groups.is_some_and(|(m, p)| m.0 == p.0) {
                    parent.magazine = mode.magazine
                }
                b.clips.insert(mode.definition, mode.magazine);
            }
            *slot = Some(parent);
        }
    }
    pub(super) fn enter_mode(&mut self, all: &[WeaponDefinition]) -> Option<()> {
        let base = self.definition(all)?;
        let staff = base.staff_charge();
        let mode = if staff {
            all.iter().find(|d| d.id.0 == REVIVE)?
        } else {
            let selected = base
                .attachments
                .get(self.attachment())
                .and_then(|a| a.alternate.as_ref());
            find(all, selected.or(base.mechanics.alternate.as_ref())?)?
        };
        let b = &mut self.bag;
        let original = b.slots[b.index].take().expect("active weapon");
        let stock = Stock {
            limit: mode.reserve,
            count: mode.mechanics.starting_reserve,
        };
        let group = key(mode);
        let mut item = OwnedWeapon::fresh(mode);
        item.raised = true;
        if staff {
            let (clip, s) = b
                .revive
                .remove(&original.definition)
                .unwrap_or((mode.magazine, stock));
            item.magazine = clip;
            b.pools.insert(group, s);
            b.staff = Some(original);
        } else {
            item.magazine = if key(base) == group {
                original.magazine
            } else {
                b.clips.remove(&mode.id).unwrap_or(mode.magazine)
            };
            b.record(mode);
            b.pools.entry(group).or_insert(stock);
            b.parent = Some(original);
        }
        b.slots[b.index] = Some(item);
        Some(())
    }
    pub(super) fn change_mode(&mut self, all: &[WeaponDefinition]) -> bool {
        if self.bag.staff.is_some() || self.bag.parent.is_some() {
            self.revert()
        } else if self.enter_mode(all).is_none() {
            return false;
        }
        let Some(w) = self.definition(all) else {
            return false;
        };
        self.cancel_action();
        self.raise(w.mechanics.equip_seconds, S::Equip);
        true
    }
}
