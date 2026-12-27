use super::*;
use handling::melee_duration;
use loading::TOL;

impl WeaponDefinition {
    pub(crate) fn intro_shot(&self, shot: u32) -> bool {
        shot != 0
            && shot <= self.mechanics.intro_fire_shots
            && self.mechanics.intro_fire_seconds > 0.
    }
    pub(super) fn cadence(&self, rounds: u32, run: u32) -> f32 {
        let m = &self.mechanics;
        match rounds {
            0 if m.last_fire_seconds > 0. => m.last_fire_seconds,
            _ if self.intro_shot(run) => m.intro_fire_seconds,
            _ => self.fire_interval,
        }
    }
}

impl WeaponIntent {
    pub(super) fn interrupt(&self) -> bool {
        self.slot.is_some() || self.melee || self.sprint
    }
    fn triggers(&mut self, queue: &mut Self) {
        self.pressed |= std::mem::take(&mut queue.pressed) && self.held;
        self.secondary_pressed |=
            std::mem::take(&mut queue.secondary_pressed) && self.secondary_held;
    }
}

fn advance(time: f32, dt: f32) -> f32 {
    if time <= dt + 1e-6 { 0. } else { time - dt }
}

impl WeaponInventory {
    fn prepare(&mut self, mut input: WeaponIntent) -> WeaponIntent {
        if input.suspended {
            self.suspend();
            self.cancel_charge();
            self.pending = default();
            input = WeaponIntent {
                suspended: true,
                ..default()
            };
        }
        let q = &mut self.pending;
        if self.action != Ready {
            q.pressed |= input.pressed;
            q.secondary_pressed |= input.secondary_pressed;
        } else {
            input.triggers(q);
            input.melee |= q.melee;
            input.reload |= q.reload;
            input.cycle |= q.cycle;
            input.slot = input.slot.or(q.slot);
            *q = default();
        }
        let current = self.bag.index;
        let selected = match self.action {
            Unequipping {
                target: Some(i), ..
            } => i,
            Equipping { .. }
            | ShellReload {
                phase: ShellPhase::End,
                ..
            } => q.slot.unwrap_or(current),
            _ => current,
        };
        input.slot = match input.slot {
            None if input.cycle => (1..self.capacity)
                .map(|n| (selected + n) % self.capacity)
                .find(|&i| self.bag.slots[i].is_some()),
            other => {
                other.filter(|&i| i != selected && i < self.capacity && self.bag.slots[i].is_some())
            }
        };
        input.cycle = false;
        if input.slot.is_some() || input.melee || self.action != Ready {
            self.cancel_charge()
        }
        input
    }
    fn busy(
        &mut self,
        dt: f32,
        input: &mut WeaponIntent,
        all: &[WeaponDefinition],
        w: &WeaponDefinition,
        blade: &WeaponDefinition,
        out: &mut Vec<Emission>,
    ) -> bool {
        match self.action {
            Ready => return false,
            Reloading { .. } | ShellReload { .. } => return self.loading_step(dt, w, *input, out),
            Unequipping {
                target,
                duration,
                remaining,
            } => {
                let target = target.map(|old| input.slot.unwrap_or(old));
                if remaining > dt + TOL {
                    self.action = Unequipping {
                        target,
                        duration,
                        remaining: remaining - dt,
                    };
                } else {
                    self.dropped(target, all)
                }
                return true;
            }
            Equipping {
                duration,
                remaining,
            } => {
                if let Some(i) = input.slot {
                    self.pending.slot = (i != self.bag.index).then_some(i)
                }
                if remaining > dt + TOL {
                    self.action = Equipping {
                        duration,
                        remaining: remaining - dt,
                    };
                    return true;
                }
                input.slot = self.pending.slot.take();
            }
            Melee { mut hit, remaining } => {
                let remaining = advance(remaining, dt);
                if !hit
                    && melee_duration(blade) - remaining + 1e-6 >= blade.mechanics.melee_seconds[0]
                {
                    hit = true;
                    out.push(Emission::Melee);
                }
                if remaining > 0. {
                    self.action = Melee { hit, remaining };
                    return true;
                }
            }
        }
        self.idle();
        false
    }
    fn bolt(&mut self, w: &WeaponDefinition, dt: f32, out: &mut Vec<Emission>) -> Option<f32> {
        if self.clock != 0. {
            return None;
        }
        let timing = w.mechanics.rechamber?;
        let rate = self.firing.interval_scale;
        let item = self.held()?;
        let before = item.rechamber_elapsed?;
        let elapsed = before + dt / rate;
        let crossed = before < timing.bolt_seconds || (before == 0. && elapsed > 0.);
        if crossed && elapsed >= timing.bolt_seconds && w.effects.shell.is_some() {
            out.push(Emission::Eject(w.id.clone()));
        }
        if elapsed + 1e-6 >= timing.seconds {
            item.rechamber_elapsed = None;
            self.signal(S::Idle);
            return Some(((elapsed - timing.seconds) * rate).max(0.));
        }
        item.rechamber_elapsed = Some(elapsed);
        if self.signal != S::Rechamber {
            self.signal(S::Rechamber)
        }
        None
    }
    fn fire(&mut self, w: &WeaponDefinition, price: u32, credit: f32) -> Emission {
        let item = self.held().expect("firing weapon");
        item.magazine -= price;
        let count = item.magazine;
        if let Some(bolt) = w.mechanics.rechamber {
            item.shots_since_cycle += 1;
            if bolt.shots == item.shots_since_cycle {
                item.rechamber_elapsed = (count != 0).then_some(0.);
                item.shots_since_cycle = 0;
            }
        }
        self.burst = count.min(self.burst.saturating_sub(1));
        let mut period = w.cadence(count, self.shots_in_run);
        if matches!(w.mechanics.fire, FirePattern::Burst { .. }) && self.burst == 0 {
            period += w.mechanics.burst_delay;
        }
        period *= self.firing.interval_scale;
        self.shot = Some(Shot {
            period,
            age: 0.,
            last: count == 0,
        });
        self.clock = (period - credit).max(0.);
        self.signal(S::Fire);
        Emission::Shot(w.id.clone())
    }
    fn empty(&mut self, w: &WeaponDefinition) -> Emission {
        self.clock = 0.18;
        self.burst = 0;
        self.signal(S::DryFire);
        Emission::DryFire(w.id.clone())
    }
    fn charged<'a>(
        &mut self,
        dt: f32,
        input: WeaponIntent,
        mut w: &'a WeaponDefinition,
        all: &'a [WeaponDefinition],
    ) -> Option<Emission> {
        let mag = self.active()?.magazine;
        if input.pressed || input.held {
            if mag == 0 {
                return input.pressed.then(|| self.empty(w));
            }
            self.charge = (dt + self.charge).min(1.);
            let affordable = match mag {
                1..=2 => 1,
                3..=5 => 2,
                _ => 3,
            };
            self.charge_level = affordable.min(1 + ((self.charge + 1e-6) * 2.) as u32);
            return None;
        }
        let level = self.charge_level;
        self.cancel_charge();
        if level == 0 || mag == 0 {
            return None;
        }
        let mut price = 1;
        for cost in [3, 6].into_iter().take((level - 1) as usize) {
            if cost > mag {
                break;
            }
            let Some(mode) = w.mechanics.alternate.as_ref().and_then(|id| find(all, id)) else {
                break;
            };
            w = mode;
            price = cost;
        }
        self.shots_in_run = 1;
        Some(self.fire(w, price, 0.))
    }
    fn trigger(
        &mut self,
        input: WeaponIntent,
        w: &WeaponDefinition,
        continued: bool,
        credit: f32,
    ) -> Option<Emission> {
        let requested = match w.mechanics.fire {
            FirePattern::Automatic => input.pressed || input.held,
            FirePattern::Burst { shots } => {
                if input.pressed && self.clock == 0. && self.burst == 0 {
                    self.burst = shots;
                    self.shots_in_run = 0;
                }
                self.burst != 0
            }
            FirePattern::Semi => input.pressed,
            FirePattern::Charge => false,
        };
        if !requested || !self.fire_ready() {
            return None;
        }
        if self.active()?.magazine == 0 {
            return Some(self.empty(w));
        }
        if continued && self.shot.is_some() {
            self.shots_in_run += 1
        } else {
            self.shots_in_run = 1
        }
        let offset = if matches!(w.mechanics.fire, FirePattern::Semi) {
            0.
        } else {
            credit
        };
        Some(self.fire(w, 1, offset))
    }
    pub fn tick(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definitions: &[WeaponDefinition],
    ) -> Vec<WeaponEmission> {
        let mut out = Vec::new();
        let mut input = self.prepare(intent);
        if let Some(s) = &mut self.shot {
            s.age += dt
        }
        let cooling = self.clock > 0.;
        let mut extra = if cooling {
            (dt - self.clock).max(0.)
        } else {
            0.
        };
        self.clock = advance(self.clock, dt);
        if cooling
            && self.clock == 0.
            && self.action == Ready
            && self.burst == 0
            && matches!(self.signal, S::Fire | S::DryFire)
        {
            self.signal(S::Idle);
        }
        let Some(w) = self.definition(definitions) else {
            return out;
        };
        let m = &w.mechanics;
        let held = self.active().unwrap();
        if !input.suspended
            && !input.sprint
            && self.clock == 0.
            && held.left_magazine.is_none()
            && held.magazine == 0
            && !(input.ads && m.no_ads_auto_reload)
            && self.reserve(w) > 0
        {
            input.reload = true;
        }
        let aiming = input.ads
            && m.ads_enabled
            && w.dual_weapon.is_none()
            && self.action == Ready
            && !input.melee
            && input.slot.is_none()
            && !(input.reload && self.space(w));
        self.aim(w, aiming, dt, &mut out);
        let blade = self
            .melee_definition(definitions)
            .or_else(|| definitions.iter().find(|d| d.id.0 == "weapon.knife_zm"))
            .unwrap_or(w);
        if self.busy(dt, &mut input, definitions, w, blade, &mut out) {
            return out;
        }
        input.triggers(&mut self.pending);
        if let Some(other) = w.dual_weapon.as_ref().and_then(|id| find(definitions, id)) {
            self.dual_step(dt, input, w, other, &mut out);
            if input.slot.is_none() && !input.melee {
                return out;
            }
        }
        if let Some(i) = input.slot {
            let _ = self.select(i, definitions);
            if self.action != Ready {
                return out;
            }
        }
        if input.melee {
            self.action = Melee {
                remaining: melee_duration(blade),
                hit: false,
            };
            self.burst = 0;
            self.hands = default();
            self.signal(S::Melee);
            return out;
        }
        if !input.suspended && self.active().is_some_and(|x| x.rechamber_elapsed.is_some()) {
            let Some(left) = self.bolt(w, if cooling { extra } else { dt }, &mut out) else {
                self.pending.reload = input.reload;
                return out;
            };
            extra = left;
        }
        if input.reload && self.space(w) {
            self.load(w, &mut out);
        } else if matches!(m.fire, FirePattern::Charge) {
            if !input.suspended && self.fire_ready() {
                out.extend(self.charged(dt, input, w, definitions))
            }
        } else {
            out.extend(self.trigger(input, w, cooling, extra));
        }
        out
    }
}
