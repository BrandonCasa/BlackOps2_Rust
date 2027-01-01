//! Pending controls and timed actions. Finishing an action can leave
//! the same tick available to the next input.
use super::*;
impl WeaponInventory {
    fn reload_delta(&self, dt: f32) -> f32 {
        dt / self.reload_duration_scale
            * if self.attachment() == "dualclip" {
                1. / 0.675
            } else {
                1.
            }
    }
    pub(super) fn prepare_intent(&mut self, mut intent: WeaponIntent) -> WeaponIntent {
        if intent.suspended {
            self.suspend();
            self.cancel_charge();
            self.pending = default();
            intent = WeaponIntent {
                suspended: true,
                ..default()
            };
        }
        if self.action == WeaponAction::Ready {
            intent.pressed |= self.pending.pressed && intent.held && !intent.suspended;
            intent.secondary_pressed |=
                self.pending.secondary_pressed && intent.secondary_held && !intent.suspended;
            intent.melee |= self.pending.melee;
            intent.reload |= self.pending.reload;
            intent.cycle |= self.pending.cycle;
            intent.slot = intent.slot.or(self.pending.slot);
            self.pending = WeaponIntent::default();
        } else if !intent.suspended {
            self.pending.pressed |= intent.pressed;
            self.pending.secondary_pressed |= intent.secondary_pressed;
        }
        let occupied = |&slot: &usize| slot < self.capacity && self.slots[slot].is_some();
        let target = match self.action {
            WeaponAction::Unequipping { target, .. } => target,
            WeaponAction::Equipping { .. }
            | WeaponAction::ShellReload {
                phase: ShellPhase::End,
                ..
            } => self.pending.slot,
            _ => None,
        };
        let selected = target.filter(occupied).unwrap_or(self.active);
        let direct_selection = intent.slot.is_some();
        intent.slot = intent
            .slot
            .filter(occupied)
            .filter(|&slot| slot != selected);
        if !direct_selection && intent.cycle {
            intent.slot = (1..self.capacity)
                .map(|offset| (selected + offset) % self.capacity)
                .find(|&slot| self.slots[slot].is_some());
        }
        intent.cycle = false;
        if intent.melee || intent.slot.is_some() || self.action != WeaponAction::Ready {
            self.cancel_charge();
        }
        intent
    }
    pub(super) fn can_reload(&self, definition: &WeaponDefinition) -> bool {
        self.active()
            .is_some_and(|w| w.magazine < definition.magazine)
            && self.reserve(definition) > 0
    }
    pub(super) fn update_aim(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definition: &WeaponDefinition,
        emissions: &mut Vec<WeaponEmission>,
    ) {
        let reloading = intent.reload && self.can_reload(definition);
        let aiming = intent.ads
            && definition.mechanics.ads_enabled
            && definition.dual_weapon.is_none()
            && self.action == WeaponAction::Ready
            && !reloading
            && !intent.melee
            && intent.slot.is_none();
        if aiming != self.ads_requested {
            emissions.push(WeaponEmission::Ads {
                weapon: definition.id.clone(),
                aiming,
            });
        }
        self.ads_requested = aiming;
        // Variable zoom takes 125 ms. Dual optics have separate switch
        // times for each direction. Neither changes the weapon pose clock.
        let zoomed = self.active().is_some_and(|gun| gun.zoomed);
        let change = f32::from(zoomed) - self.zoom_blend;
        if change != 0. {
            let duration = definition
                .attachments
                .get(self.attachment())
                .and_then(|a| a.alt_scope_seconds)
                .map_or(0.125, |times| times[usize::from(!zoomed)]);
            let step = dt / duration;
            self.zoom_blend += change.clamp(-step, step);
        }
        let target = if aiming { 1. } else { 0. };
        let attachment_scale = if aiming && self.attachment() == "is" {
            0.85
        } else {
            1.
        };
        let duration = definition.mechanics.ads_seconds[usize::from(!aiming)] * attachment_scale;
        let step = if duration > 0. { dt / duration } else { 1. };
        // Full ADS switches the shot to its aimed spread and kick profile.
        // Discard accumulated rounding error at both ends of the transition.
        let delta = target - self.ads;
        self.ads = if delta.abs() <= step + 1e-6 {
            target
        } else {
            self.ads + step.copysign(delta)
        };
        // The last endpoint selects the zoom window. Reversing the pose
        // mid-transition must retrace the same FOV curve.
        if self.ads == 0. || self.ads == 1. {
            self.zoom_from_ads = self.ads == 1.;
        }
    }
    pub(super) fn melee_timing(
        &self,
        definition: &WeaponDefinition,
        definitions: &[WeaponDefinition],
    ) -> (f32, f32) {
        // MP equips a quick-melee knife even when the held weapon itself
        // supplies the strike. Zombies still resolves its melee upgrades.
        let melee = if definition.mechanics.delivery == crate::origins::WeaponDelivery::Melee
            && definition.id.0.ends_with("_mp")
        {
            definition
        } else {
            self.melee_definition(definitions)
                .or_else(|| definitions.iter().find(|w| w.id.0 == "weapon.knife_zm"))
                .unwrap_or(definition)
        };
        let [hit, end] = melee.mechanics.melee_seconds;
        (hit, end.max(hit))
    }
    pub(super) fn start_reload(
        &mut self,
        definition: &WeaponDefinition,
        emissions: &mut Vec<WeaponEmission>,
    ) {
        self.cancel_charge();
        self.burst = 0;
        let empty = self.active().is_some_and(|w| w.magazine == 0);
        let duration = if definition.mechanics.shell_reload {
            definition.mechanics.reload_start_seconds
        } else {
            definition.reload_duration(empty)
        };
        emissions.push(WeaponEmission::ReloadStarted {
            weapon: definition.id.clone(),
            magazine: self.active().map_or(0, |w| w.magazine),
            capacity: definition.magazine,
            seconds: duration
                * self.reload_duration_scale
                * if self.attachment() == "dualclip" {
                    0.675
                } else {
                    1.
                },
        });
        self.action = if definition.mechanics.shell_reload {
            WeaponAction::ShellReload {
                remaining: duration,
                phase: ShellPhase::Start,
                inserted: definition.mechanics.reload_start_insert
                    > definition.mechanics.reload_start_seconds,
            }
        } else {
            WeaponAction::Reloading {
                remaining: duration,
                empty,
                transferred: false,
            }
        };
        self.emit(if definition.mechanics.shell_reload {
            WeaponSignal::ReloadStart
        } else if empty {
            WeaponSignal::ReloadEmpty
        } else {
            WeaponSignal::Reload
        });
    }
    fn close_shell_reload(&mut self, definition: &WeaponDefinition) {
        self.action = WeaponAction::ShellReload {
            remaining: definition.mechanics.reload_end_seconds,
            phase: ShellPhase::End,
            inserted: true,
        };
        self.emit(WeaponSignal::ReloadEnd);
    }
    /// Return true when the action consumes this tick's input.
    pub(super) fn advance_action(
        &mut self,
        dt: f32,
        intent: &mut WeaponIntent,
        definition: &WeaponDefinition,
        definitions: &[WeaponDefinition],
        emissions: &mut Vec<WeaponEmission>,
    ) -> bool {
        match self.action {
            WeaponAction::Ready => {}
            WeaponAction::Melee { remaining, mut hit } => {
                let (hit_at, duration) = self.melee_timing(definition, definitions);
                let remaining = if remaining <= dt + 0.000001 {
                    0.
                } else {
                    remaining - dt
                };
                if !hit && duration - remaining + 0.000001 >= hit_at {
                    emissions.push(WeaponEmission::Melee);
                    hit = true;
                }
                if remaining > 0. {
                    self.action = WeaponAction::Melee { remaining, hit };
                    return true;
                }
                self.action = WeaponAction::Ready;
                self.emit(WeaponSignal::Idle);
            }
            WeaponAction::Equipping {
                remaining,
                duration,
            } => {
                if let Some(slot) = intent.slot {
                    self.pending.slot = (slot != self.active).then_some(slot);
                }
                if remaining > dt + MARKER_EPSILON {
                    self.action = WeaponAction::Equipping {
                        remaining: remaining - dt,
                        duration,
                    };
                    return true;
                }
                intent.slot = self.pending.slot.take();
                self.action = WeaponAction::Ready;
                self.emit(WeaponSignal::Idle);
            }
            WeaponAction::Unequipping {
                remaining,
                duration,
                target,
            } => {
                // A slot selection can also retarget a staff mode change
                // (no target) without restarting the lowering animation.
                let target = intent.slot.or(target);
                if remaining > dt + MARKER_EPSILON {
                    self.action = WeaponAction::Unequipping {
                        remaining: remaining - dt,
                        duration,
                        target,
                    };
                } else if let Some(target) = target
                    && let Some(next) = self
                        .slots
                        .get(target)
                        .and_then(Option::as_ref)
                        .and_then(|w| definitions.iter().find(|d| d.id == w.definition))
                {
                    if target != self.active {
                        self.restore_primary();
                        self.active = target;
                        self.cooldown = 0.;
                    }
                    self.raise_weapon(next);
                } else if target.is_some() || !self.switch_alternate(definitions) {
                    self.cancel_action();
                }
                return true;
            }
            WeaponAction::Reloading {
                remaining,
                empty,
                mut transferred,
            } => {
                let remaining = reload_remaining(remaining, self.reload_delta(dt));
                if !transferred && definition.mechanics.reload_transfer_seconds.is_some() {
                    let duration = definition.reload_duration(empty);
                    let transfer = definition.reload_transfer(empty, duration);
                    if duration - remaining + MARKER_EPSILON >= transfer {
                        self.insert(definition, u32::MAX);
                        transferred = true;
                    }
                }
                if intent.sprint || intent.melee || intent.slot.is_some() {
                    self.cancel_action();
                } else if remaining > 0. {
                    self.action = WeaponAction::Reloading {
                        remaining,
                        empty,
                        transferred,
                    };
                    return true;
                } else {
                    if !transferred {
                        self.insert(definition, u32::MAX);
                    }
                    emissions.push(WeaponEmission::ReloadCompleted(definition.id.clone()));
                    self.action = WeaponAction::Ready;
                    self.emit(WeaponSignal::Idle);
                }
            }
            WeaponAction::ShellReload {
                remaining,
                phase,
                mut inserted,
            } => {
                let remaining = reload_remaining(remaining, self.reload_delta(dt));
                let duration = if phase == ShellPhase::Start {
                    definition.mechanics.reload_start_seconds
                } else {
                    definition.reload_seconds
                };
                let at = if phase == ShellPhase::Start {
                    definition.mechanics.reload_start_insert
                } else {
                    definition.mechanics.shell_seconds
                };
                if phase != ShellPhase::End
                    && !inserted
                    && duration - remaining + MARKER_EPSILON >= at.min(duration)
                {
                    self.insert(definition, 1);
                    emissions.push(WeaponEmission::ReloadCompleted(definition.id.clone()));
                    inserted = true;
                }
                if intent.sprint {
                    self.cancel_action();
                    return true;
                }
                if phase == ShellPhase::End && (intent.slot.is_some() || intent.melee) {
                    self.pending = WeaponIntent {
                        slot: intent.slot.filter(|&slot| slot != self.active),
                        melee: intent.slot.is_none() && intent.melee,
                        ..default()
                    };
                }
                let interrupt = intent.slot.is_some()
                    || intent.melee
                    || ((intent.pressed || intent.held)
                        && self.active().is_some_and(|w| w.magazine > 0));
                if phase != ShellPhase::End && interrupt {
                    // Auto-reload was computed before this tick inserted the first shell.
                    // Only carry the action that interrupted the reload through the close.
                    self.pending = WeaponIntent {
                        pressed: intent.pressed || intent.held,
                        melee: intent.melee,
                        slot: intent.slot,
                        ..default()
                    };
                    self.close_shell_reload(definition);
                    return true;
                }
                if remaining > 0. {
                    self.action = WeaponAction::ShellReload {
                        remaining,
                        phase,
                        inserted,
                    };
                    return true;
                }
                if phase == ShellPhase::End {
                    self.action = WeaponAction::Ready;
                    self.emit(WeaponSignal::Idle);
                    return true;
                }
                if self.can_reload(definition) {
                    self.action = WeaponAction::ShellReload {
                        remaining: definition.reload_seconds,
                        phase: ShellPhase::Loop,
                        inserted: false,
                    };
                    self.emit(WeaponSignal::ShellInsert);
                } else {
                    self.close_shell_reload(definition);
                }
                return true;
            }
        }
        false
    }
}
