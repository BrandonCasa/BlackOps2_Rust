use super::*;
use ShellPhase::{End, Loop, Start};

// Keep authored reload and switch boundaries on their fixed tick.
pub(super) const TOL: f32 = 1e-5;
fn countdown(time: f32, step: f32) -> f32 {
    if time > step + TOL { time - step } else { 0. }
}

fn load_signal(empty: bool) -> S {
    if empty { S::ReloadEmpty } else { S::Reload }
}

impl WeaponDefinition {
    pub(super) fn load_time(&self, empty: bool) -> f32 {
        if empty {
            self.mechanics.empty_reload
        } else {
            self.reload_seconds
        }
    }
    pub(super) fn phase_time(&self, phase: ShellPhase) -> f32 {
        match phase {
            Start => self.mechanics.reload_start_seconds,
            Loop => self.reload_seconds,
            End => self.mechanics.reload_end_seconds,
        }
    }
    fn marker(&self, empty: bool, total: f32) -> Option<f32> {
        let t = self.mechanics.reload_transfer_seconds?[empty as usize];
        Some(if t > 0. { t.min(total) } else { total })
    }
    fn announcement(&self, magazine: u32, seconds: f32) -> Emission {
        Emission::ReloadStarted {
            weapon: self.id.clone(),
            capacity: self.magazine,
            magazine,
            seconds,
        }
    }
}

impl Stock {
    fn transfer(&mut self, mag: &mut u32, capacity: u32, limit: u32) -> bool {
        let n = self.count.min(limit).min(capacity.saturating_sub(*mag));
        self.count -= n;
        *mag += n;
        n != 0
    }
}

impl Hand {
    fn notify(&mut self, s: S) {
        self.sequence = self.sequence.wrapping_add(1);
        self.signal = s;
    }
    fn advance(
        &mut self,
        w: &WeaponDefinition,
        mag: &mut u32,
        pool: &mut Stock,
        step: f32,
        interrupt: bool,
        out: &mut Vec<Emission>,
    ) {
        let Some(t) = self.loading.as_mut() else {
            return;
        };
        t.left = countdown(t.left, step);
        if t.marker.is_some_and(|m| t.full - t.left + TOL >= m) {
            pool.transfer(mag, w.magazine, u32::MAX);
            t.marker = None;
        }
        if t.left == 0. {
            out.push(Emission::ReloadCompleted(w.id.clone()))
        } else if !interrupt {
            return;
        }
        self.loading = None;
        self.notify(S::Idle);
    }
    fn begin(&mut self, w: &WeaponDefinition, mag: u32, scale: f32, out: &mut Vec<Emission>) {
        let empty = mag == 0;
        let full = w.load_time(empty);
        self.loading = Some(Loading {
            full,
            left: full,
            marker: w.marker(empty, full).or(Some(full)),
        });
        self.shot = None;
        self.notify(load_signal(empty));
        out.push(w.announcement(mag, full * scale));
    }
}

impl WeaponInventory {
    pub(super) fn dual_step(
        &mut self,
        dt: f32,
        input: WeaponIntent,
        main: &WeaponDefinition,
        other: &WeaponDefinition,
        out: &mut Vec<Emission>,
    ) {
        let b = &mut self.bag;
        let Some(item) = b.slots[b.index].as_mut() else {
            return;
        };
        let Some(left) = item.left_magazine.as_mut() else {
            return;
        };
        let pool = b.pools.entry(stock::key(main)).or_default();
        let interrupt = input.interrupt();
        let blocked = interrupt || input.suspended;
        let mut signal = S::Idle;
        let sides = [
            (main, &mut item.magazine, input.pressed, input.held),
            (other, left, input.secondary_pressed, input.secondary_held),
        ];
        for (h, (w, mag, press, hold)) in self.hands.iter_mut().zip(sides) {
            let extra = if h.clock > 0. {
                (dt - h.clock).max(0.)
            } else {
                0.
            };
            h.clock = (h.clock - dt).max(0.);
            if let Some(s) = &mut h.shot {
                s.age += dt
            }
            if h.clock == 0. && matches!(h.signal, S::Fire | S::DryFire) {
                h.notify(S::Idle)
            }
            h.advance(w, mag, pool, dt / self.scale, interrupt, out);
            let request = std::mem::take(&mut h.queued) || input.reload;
            if blocked || h.loading.is_some() {
                continue;
            }
            if (request || *mag == 0) && *mag < w.magazine && pool.count > 0 {
                if h.clock > 0. {
                    h.queued = request
                } else {
                    h.begin(w, *mag, self.scale, out)
                }
                continue;
            }
            let auto = hold && matches!(w.mechanics.fire, FirePattern::Automatic);
            if h.clock > 0. || !(press || auto) {
                continue;
            }
            if *mag == 0 {
                h.clock = 0.18;
                h.shot = None;
                h.notify(S::DryFire);
                if signal == S::Idle {
                    signal = S::DryFire
                }
                out.push(Emission::DryFire(w.id.clone()));
                continue;
            }
            *mag -= 1;
            let period = w.cadence(*mag, 1) * self.firing.interval_scale;
            h.clock = (period - if auto { extra } else { 0. }).max(0.);
            h.shot = Some(Shot {
                age: 0.,
                period,
                last: *mag == 0,
            });
            h.notify(S::Fire);
            signal = S::Fire;
            out.push(Emission::Shot(w.id.clone()));
        }
        self.clock = self.hands[0].clock.max(self.hands[1].clock);
        if signal != S::Idle {
            self.signal(signal)
        }
    }
    fn insert(&mut self, w: &WeaponDefinition, limit: u32) {
        let b = &mut self.bag;
        if let Some(item) = &mut b.slots[b.index]
            && let Some(pool) = b.pools.get_mut(&stock::key(w))
            && pool.transfer(&mut item.magazine, w.magazine, limit)
        {
            item.shots_since_cycle = 0;
        }
    }
    pub(super) fn space(&self, w: &WeaponDefinition) -> bool {
        self.active().is_some_and(|item| item.magazine < w.magazine) && self.reserve(w) > 0
    }
    fn clip_scale(&self) -> f32 {
        if self.attachment() == "dualclip" {
            0.675
        } else {
            1.
        }
    }
    pub(super) fn load(&mut self, w: &WeaponDefinition, out: &mut Vec<Emission>) {
        if self.clock > 0. && self.signal == S::Fire {
            self.pending.reload = true;
            return;
        }
        self.burst = 0;
        self.cancel_charge();
        let mag = self.active().unwrap().magazine;
        let empty = mag == 0;
        let duration = if w.mechanics.shell_reload {
            self.phase(w, Start);
            w.phase_time(Start)
        } else {
            let remaining = w.load_time(empty);
            self.action = Reloading {
                empty,
                remaining,
                transferred: false,
            };
            self.signal(load_signal(empty));
            remaining
        };
        out.push(w.announcement(mag, duration * self.scale * self.clip_scale()));
    }
    fn phase(&mut self, w: &WeaponDefinition, phase: ShellPhase) {
        let remaining = w.phase_time(phase);
        let inserted =
            phase == End || phase == Start && w.mechanics.reload_start_insert > remaining;
        self.action = ShellReload {
            phase,
            remaining,
            inserted,
        };
        self.signal(match phase {
            Start => S::ReloadStart,
            Loop => S::ShellInsert,
            End => S::ReloadEnd,
        });
    }
    pub(super) fn loading_step(
        &mut self,
        dt: f32,
        w: &WeaponDefinition,
        input: WeaponIntent,
        out: &mut Vec<Emission>,
    ) -> bool {
        let step = dt / self.scale * (1. / self.clip_scale());
        if let Reloading {
            remaining,
            empty,
            mut transferred,
        } = self.action
        {
            let remaining = countdown(remaining, step);
            let full = w.load_time(empty);
            if !transferred
                && w.marker(empty, full)
                    .is_some_and(|m| full - remaining + TOL >= m)
            {
                self.insert(w, u32::MAX);
                transferred = true;
            }
            if input.interrupt() {
                self.cancel_action();
            } else if remaining > 0. {
                self.action = Reloading {
                    remaining,
                    empty,
                    transferred,
                };
                return true;
            } else {
                if !transferred {
                    self.insert(w, u32::MAX)
                }
                self.idle();
                out.push(Emission::ReloadCompleted(w.id.clone()));
            }
            return false;
        }
        let ShellReload {
            remaining,
            phase,
            mut inserted,
        } = self.action
        else {
            return false;
        };
        let remaining = countdown(remaining, step);
        let duration = w.phase_time(phase);
        let at = if phase == Start {
            w.mechanics.reload_start_insert
        } else {
            w.mechanics.shell_seconds
        };
        if phase != End && !inserted && duration - remaining + TOL >= duration.min(at) {
            self.insert(w, 1);
            inserted = true;
            out.push(Emission::ReloadCompleted(w.id.clone()));
        }
        if input.sprint {
            self.cancel_action();
            return true;
        }
        let fire = input.pressed || input.held;
        if phase == End {
            if input.interrupt() {
                self.pending = WeaponIntent {
                    melee: input.melee && input.slot.is_none(),
                    slot: input.slot.filter(|&i| i != self.bag.index),
                    ..default()
                };
            }
        } else if input.interrupt() || fire && self.active().is_some_and(|x| x.magazine != 0) {
            self.pending = WeaponIntent {
                pressed: fire,
                slot: input.slot,
                melee: input.melee,
                ..default()
            };
            self.phase(w, End);
            return true;
        }
        if remaining > 0. {
            self.action = ShellReload {
                remaining,
                phase,
                inserted,
            }
        } else if phase == End {
            self.idle()
        } else if self.space(w) {
            self.phase(w, Loop)
        } else {
            self.phase(w, End)
        }
        true
    }
}
