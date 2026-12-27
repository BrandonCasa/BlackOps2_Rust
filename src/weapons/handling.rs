use super::*;
use crate::assets::SOURCE_UNIT_METERS as UNIT;
use std::f32::consts::{PI, TAU};

pub(super) fn melee_duration(w: &WeaponDefinition) -> f32 {
    let [contact, end] = w.mechanics.melee_seconds;
    end.max(contact)
}

impl WeaponInventory {
    pub(crate) fn jump_spread(&mut self) {
        self.add_bloom(64. / 255.)
    }
    fn add_bloom(&mut self, change: f32) {
        self.bloom = (self.bloom + change).min(1.)
    }
    pub(crate) fn shot_spread(&mut self, w: &WeaponDefinition) {
        if self.ads != 1.
            && let Some(p) = w.mechanics.hip_spread
        {
            self.add_bloom(p.fire_add)
        }
    }
    pub(crate) fn update_spread(
        &mut self,
        player: &crate::player::Player,
        moving: bool,
        base_speed: f32,
        dt: f32,
        all: &[WeaponDefinition],
    ) {
        let now = Vec2::new(player.yaw, player.pitch);
        let turn = now - self.view.replace(now).unwrap_or(now);
        let Some(p) = self.definition(all).and_then(|d| d.mechanics.hip_spread) else {
            return;
        };
        if self.ads == 1. {
            self.bloom = 0.;
            return;
        }
        if p.decay == 0. {
            self.bloom = (self.bloom - dt).max(0.);
            return;
        }
        fn angle(a: f32) -> f32 {
            ((a + PI).rem_euclid(TAU) - PI).abs()
        }
        let mut growth = (angle(turn.x) + angle(turn.y)).to_degrees() * 0.01 * p.turn_add;
        let speed = player.velocity.xz().length();
        if moving && speed > 11. * UNIT {
            growth += dt * speed / base_speed * p.move_add
        }
        if !player.grounded {
            growth += dt * 2.56
        }
        if growth > 0. {
            return self.add_bloom(growth);
        }
        let factor = match (player.grounded, player.prone, player.crouched) {
            (false, ..) => 0.5,
            (_, true, _) => p.stance_decay[1],
            (_, _, true) => p.stance_decay[0],
            _ => 1.,
        };
        self.bloom = (self.bloom - dt * p.decay * factor).max(0.);
    }
    pub(crate) fn spread_angle(&self, w: &WeaponDefinition, eye_height: f32) -> f32 {
        let h = (eye_height / UNIT).clamp(11., 60.);
        let (i, t) = if h > 40. {
            (1, (h - 40.) / 20.)
        } else {
            (2, (h - 11.) / 29.)
        };
        let interpolate = |a: &[f32]| a[i] + (a[i - 1] - a[i]) * t;
        let m = &w.mechanics;
        let hip = interpolate(&m.spread);
        let upper = m.hip_spread.map_or(hip, |p| interpolate(&p.maximum));
        let (base, scale) = if self.ads == 1. {
            (m.spread[3], 1.)
        } else {
            (hip, self.firing.hip_spread_scale)
        };
        (base + (upper - base) * self.bloom) * scale * self.attachment_spread()
    }
    pub fn toggle_zoom(&mut self, w: &WeaponDefinition) {
        if let Some(a) = w.attachments.get(self.attachment())
            && a.ads_fov.len() >= 2
        {
            self.zoom = 1 - self.zoom;
        }
    }
    pub(crate) fn ads_overlay<'a>(&self, w: &'a WeaponDefinition) -> Option<&'a ContentId> {
        w.attachments
            .get(self.attachment())
            .and_then(|a| a.ads_overlay.as_ref())
    }
    pub fn effective_ads_sight<'a>(&self, w: &'a WeaponDefinition) -> Option<&'a AdsSight> {
        w.attachments
            .get(self.attachment())
            .and_then(|a| a.ads_sight.as_ref())
            .or_else(|| w.mechanics.ads_sight.as_ref())
    }
    pub fn effective_ads_fov(&self, w: &WeaponDefinition) -> f32 {
        if let Some(a) = w.attachments.get(self.attachment())
            && let Some(&degrees) = a.ads_fov.get(self.zoom).or_else(|| a.ads_fov.last())
        {
            return degrees;
        }
        w.mechanics.ads_fov
    }
    fn fraction(&self, limits: [f32; 2]) -> f32 {
        let length = limits[self.leaving as usize];
        if length <= 0. {
            return (self.ads >= 1.) as u8 as f32;
        }
        ((self.ads - (1. - length)) / length).clamp(0., 1.)
    }
    pub fn ads_zoom(&self, m: &WeaponMechanics) -> f32 {
        self.fraction(m.ads_zoom_fraction)
    }
    pub(crate) fn native_ads_requested(&self) -> bool {
        self.aimed
    }
    pub fn ads_fov(&self, hip_vertical: f32, w: &WeaponDefinition) -> f32 {
        let limits = w
            .attachments
            .get(self.attachment())
            .and_then(|a| a.ads_zoom_fraction)
            .unwrap_or(w.mechanics.ads_zoom_fraction);
        // Interpolate in horizontal radians at the authored 4:3 aspect ratio.
        fn width(v: f32) -> f32 {
            (v.to_radians() / 2.).tan().atan2(0.75) * 2.
        }
        let start = width(hip_vertical);
        let span = width(self.effective_ads_fov(w)) - start;
        let horizontal = start + span * self.fraction(limits);
        ((horizontal / 2.).tan() * 0.75).atan() * 2.
    }
    pub(super) fn aim(
        &mut self,
        w: &WeaponDefinition,
        aiming: bool,
        dt: f32,
        out: &mut Vec<Emission>,
    ) {
        if self.aimed != aiming {
            self.aimed = aiming;
            self.leaving = !aiming;
            out.push(Emission::Ads {
                weapon: w.id.clone(),
                aiming,
            });
        }
        let goal = aiming as u8 as f32;
        let mut seconds = w.mechanics.ads_seconds[(!aiming) as usize];
        if aiming && self.attachment() == "is" {
            seconds *= 0.85
        }
        let rate = dt / seconds;
        let diff = goal - self.ads;
        if diff.abs() <= rate + 1e-6 {
            self.ads = goal
        } else {
            self.ads += rate.copysign(diff)
        }
    }
    pub fn set_melee_override(&mut self, weapon: Option<WeaponId>) {
        if !matches!(self.action, Melee { .. }) {
            self.blade = weapon
        }
    }
    pub fn melee_definition<'a>(
        &self,
        all: &'a [WeaponDefinition],
    ) -> Option<&'a WeaponDefinition> {
        if let Some(id) = &self.blade {
            return find(all, id);
        }
        let item = self.bag.staff.as_ref().or_else(|| self.active())?;
        let name = item.definition.0.strip_suffix("_upgraded_zm")?;
        if !name.starts_with("weapon.staff_") {
            return None;
        }
        let variant = format!("{name}_melee_zm");
        all.iter().find(|d| d.id.0 == variant)
    }

    pub fn set_reload_duration_scale(&mut self, scale: f32) {
        if scale > 0. && scale <= 1. {
            self.scale = scale
        }
    }
    pub fn reload_duration_scale(&self) -> f32 {
        self.scale
    }
    pub fn reload_timing(&self, w: &WeaponDefinition) -> Option<(f32, f32)> {
        let (total, left) = match self.action {
            Reloading {
                remaining, empty, ..
            } => (w.load_time(empty), remaining),
            ShellReload {
                remaining, phase, ..
            } => (w.phase_time(phase), remaining),
            _ => return None,
        };
        (total > 0.).then_some((total, left))
    }
    pub fn presentation_timing(
        &self,
        w: &WeaponDefinition,
        melee: &WeaponDefinition,
    ) -> Option<(f32, f32)> {
        if let Some(c) = w.mechanics.rechamber {
            let item = self.active()?;
            if self.signal == S::Fire {
                return Some((self.shot?.period, self.clock));
            }
            if self.signal == S::Rechamber {
                return Some((c.seconds, c.seconds - item.rechamber_elapsed?));
            }
        }
        let pair = match self.action {
            Melee { remaining, .. } => (melee_duration(melee), remaining),
            Equipping {
                remaining,
                duration,
            }
            | Unequipping {
                remaining,
                duration,
                ..
            } => (duration, remaining),
            _ => return self.reload_timing(w),
        };
        (pair.0 > 0.).then_some(pair)
    }
    fn dual(&self) -> bool {
        self.active().is_some_and(|x| x.left_magazine.is_some())
    }
    fn track(&self, left: bool) -> (S, u64) {
        if self.action != Ready || !self.dual() {
            return (self.signal, self.sequence);
        }
        let h = &self.hands[left as usize];
        (h.signal, h.sequence)
    }
    pub fn hand_signal(&self, left: bool) -> S {
        self.track(left).0
    }
    pub fn hand_sequence(&self, left: bool) -> u64 {
        self.track(left).1
    }
    pub fn shot_elapsed(&self) -> Option<f32> {
        Some(self.shot?.age)
    }
    fn recent(&self, left: bool) -> Option<Shot> {
        if self.dual() {
            self.hands[left as usize].shot
        } else {
            self.shot
        }
    }
    pub fn hand_shot_elapsed(&self, left: bool) -> Option<f32> {
        Some(self.recent(left)?.age)
    }
    pub(crate) fn hand_last_shot(&self, left: bool) -> bool {
        self.recent(left).is_some_and(|s| s.last)
    }
    pub fn hand_reload_timing(&self, left: bool) -> Option<(f32, f32)> {
        let timer = self.hands[left as usize].loading.as_ref()?;
        Some((timer.full, timer.left))
    }
    pub(crate) fn fire_ready(&self) -> bool {
        if self.action != Ready {
            return false;
        }
        let Some(item) = self.active() else {
            return false;
        };
        if item.left_magazine.is_none() {
            return self.clock == 0. && item.rechamber_elapsed.is_none();
        }
        let main = &self.hands[0];
        main.clock == 0. && main.loading.is_none()
    }
    pub(super) fn raise(&mut self, duration: f32, signal: S) {
        self.action = Equipping {
            duration,
            remaining: duration,
        };
        self.signal(signal);
    }
    fn lower(&mut self, duration: f32, target: Option<usize>) {
        self.cancel_charge();
        self.action = Unequipping {
            target,
            duration,
            remaining: duration,
        };
        self.signal(S::Unequip);
    }
    pub(crate) fn restore_offhand(&mut self, seconds: f32) {
        self.cancel_action();
        self.raise(seconds, S::QuickEquip);
    }
    fn draw(&mut self, w: &WeaponDefinition, switch: bool) {
        let m = &w.mechanics;
        let fresh = self
            .held()
            .is_some_and(|x| !std::mem::replace(&mut x.raised, true));
        if fresh
            && m.first_equip_seconds > 0.
            && w.animation_actions
                .contains_key(&WeaponAnimation::FirstEquip)
        {
            return self.raise(m.first_equip_seconds, S::FirstEquip);
        }
        let empty = switch
            && self.active().is_some_and(|x| x.magazine == 0)
            && m.empty_equip_seconds > 0.
            && w.animation_actions
                .contains_key(&WeaponAnimation::EquipEmpty);
        self.raise(
            if empty {
                m.empty_equip_seconds
            } else {
                m.equip_seconds
            },
            S::Equip,
        );
    }
    pub(crate) fn equip_new(&mut self, w: &WeaponDefinition) {
        self.cancel_action();
        self.clock = 0.;
        self.draw(w, false);
    }
    pub fn toggle_staff_mode(&mut self, all: &[WeaponDefinition]) -> bool {
        if self.action != Ready {
            return false;
        }
        let Some(w) = self.definition(all) else {
            return false;
        };
        if self.bag.staff.is_none() && !w.staff_charge() {
            return self.change_mode(all);
        }
        self.lower(w.mechanics.unequip_seconds, None);
        true
    }
    pub fn select(&mut self, slot: usize, all: &[WeaponDefinition]) -> Result<(), InventoryError> {
        if slot >= self.capacity || self.bag.slots[slot].is_none() {
            return Err(InvalidSlot);
        }
        if slot == self.bag.index {
            return Ok(());
        }
        if self.action != Ready {
            return Err(Busy);
        }
        if self.bag.parent.is_some() {
            self.revert()
        }
        let w = self.definition(all).ok_or(MissingDefinition)?;
        let m = &w.mechanics;
        self.burst = 0;
        self.hands = default();
        let empty = self.active().unwrap().magazine == 0
            && m.empty_unequip_seconds > 0.
            && w.animation_actions
                .contains_key(&WeaponAnimation::UnequipEmpty);
        self.lower(
            if empty {
                m.empty_unequip_seconds
            } else {
                m.unequip_seconds
            },
            Some(slot),
        );
        Ok(())
    }
    pub(super) fn dropped(&mut self, target: Option<usize>, all: &[WeaponDefinition]) {
        let Some(i) = target else {
            if !self.change_mode(all) {
                self.cancel_action()
            }
            return;
        };
        let Some(w) = self.bag.slots[i]
            .as_ref()
            .and_then(|x| find(all, &x.definition))
        else {
            return self.cancel_action();
        };
        if i != self.bag.index {
            self.revert();
            self.bag.index = i;
            self.clock = 0.;
        }
        self.draw(w, true);
    }
}
