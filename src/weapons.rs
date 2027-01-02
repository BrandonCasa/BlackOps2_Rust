mod actions;
mod ballistics;
pub(crate) mod dead_air;
mod inventory;
#[cfg(test)]
mod tests;

use crate::origins::content::{FirePattern, WeaponDefinition, WeaponId};
pub use ballistics::{HitRegion, damage_at, location_damage, sample, spread_direction};
use bevy::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct AmmoSnapshot {
    pub weapon: OwnedWeapon,
    pub reserve: u32,
    pub reserve_capacity: u32,
    pub magazine_capacity: u32,
}
impl AmmoSnapshot {
    pub(crate) fn rounds(&self) -> u32 {
        self.reserve.saturating_add(self.weapon.loaded_rounds())
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct OwnedWeapon {
    pub definition: WeaponId,
    pub magazine: u32,
    pub left_magazine: Option<u32>,
    pub attachment: Option<String>,
    #[serde(default)]
    zoomed: bool,
    raised: bool,
    shots_since_cycle: u32,
    rechamber_elapsed: Option<f32>,
}
impl OwnedWeapon {
    fn new(definition: &WeaponDefinition) -> Self {
        Self {
            definition: definition.id.clone(),
            magazine: definition.magazine,
            left_magazine: definition.dual_weapon.as_ref().map(|_| definition.magazine),
            attachment: None,
            zoomed: false,
            raised: false,
            shots_since_cycle: 0,
            rechamber_elapsed: None,
        }
    }
    fn loaded_rounds(&self) -> u32 {
        self.magazine
            .saturating_add(self.left_magazine.unwrap_or(0))
    }
    pub(crate) fn fires_left(&self, id: &WeaponId) -> bool {
        self.left_magazine.is_some() && self.definition != *id
    }
    fn attachment_name(&self) -> &str {
        self.attachment.as_deref().unwrap_or("defaultattachment")
    }
    fn consume_rounds(&mut self, definition: &WeaponDefinition, cost: u32) {
        self.magazine -= cost;
        if let Some(cycle) = definition.mechanics.rechamber {
            self.shots_since_cycle += 1;
            if self.shots_since_cycle == cycle.shots {
                self.shots_since_cycle = 0;
                self.rechamber_elapsed = (self.magazine > 0).then_some(0.);
            }
        }
    }
}

const REVIVE_AMMO: &str = "ammo.staff_revive";

impl WeaponDefinition {
    fn ammo_key(&self) -> &str {
        if self.id.0 == "weapon.staff_revive_zm" {
            return REVIVE_AMMO;
        }
        self.ammo_group
            .as_ref()
            .map_or(&self.id.0, |group| &group.0)
    }

    fn upgraded_staff(&self) -> bool {
        self.id.0.starts_with("weapon.staff_") && self.id.0.contains("_upgraded")
    }
    pub(crate) fn intro_shot(&self, shot: u32) -> bool {
        (1..=self.mechanics.intro_fire_shots).contains(&shot)
            && self.mechanics.intro_fire_seconds > 0.
    }
    fn reload_duration(&self, empty: bool) -> f32 {
        if empty {
            self.mechanics.empty_reload
        } else {
            self.reload_seconds
        }
    }
    fn reload_transfer(&self, empty: bool, duration: f32) -> f32 {
        self.mechanics
            .reload_transfer_seconds
            .map(|time| time[usize::from(empty)])
            .filter(|seconds| *seconds > 0.)
            .unwrap_or(duration)
            .min(duration)
    }
    fn fire_seconds(&self, remaining: u32, shot: u32, burst_complete: bool) -> f32 {
        let interval = if remaining == 0 && self.mechanics.last_fire_seconds > 0. {
            self.mechanics.last_fire_seconds
        } else if self.intro_shot(shot) {
            self.mechanics.intro_fire_seconds
        } else {
            self.fire_interval
        };
        if burst_complete && matches!(self.mechanics.fire, FirePattern::Burst { .. }) {
            interval + self.mechanics.burst_delay
        } else {
            interval
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WeaponAction {
    Ready,
    Equipping {
        remaining: f32,
        duration: f32,
    },
    Unequipping {
        remaining: f32,
        duration: f32,
        target: Option<usize>,
    },
    Reloading {
        remaining: f32,
        empty: bool,
        transferred: bool,
    },
    ShellReload {
        remaining: f32,
        phase: ShellPhase,
        inserted: bool,
    },
    Melee {
        remaining: f32,
        hit: bool,
    },
}

impl WeaponAction {
    pub(crate) fn ready_or_reloading(self) -> bool {
        matches!(
            self,
            Self::Ready | Self::Reloading { .. } | Self::ShellReload { .. }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShellPhase {
    Start,
    Loop,
    End,
}

#[derive(Clone, Default)]
struct AmmoPool {
    rounds: u32,
    capacity: u32,
}
impl AmmoPool {
    fn transfer(&mut self, magazine: &mut u32, capacity: u32, limit: u32) -> bool {
        let transfer = capacity
            .saturating_sub(*magazine)
            .min(limit)
            .min(self.rounds);
        *magazine += transfer;
        self.rounds -= transfer;
        transfer != 0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct FiredRound {
    elapsed: f32,
    interval: f32,
    last: bool,
}
impl FiredRound {
    fn new(interval: f32, remaining: u32) -> Self {
        Self {
            elapsed: 0.,
            interval,
            last: remaining == 0,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct WeaponHand {
    cooldown: f32,
    // Rounds already fired in an unfinished burst. Playback must never queue shots.
    #[serde(skip)]
    burst_fired: u32,
    reload_requested: bool,
    reload: Option<HandReload>,
    signal: WeaponSignal,
    sequence: u64,
    shot: Option<FiredRound>,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct HandReload {
    duration: f32,
    remaining: f32,
    transfer: f32,
    transferred: bool,
}

/// Presentation clocks for a remote weapon. Ammunition and ownership remain
/// separate so applying a pose can never grant a weapon or advance simulation.
#[cfg(not(feature = "renzora"))]
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct WeaponPlayback {
    pub(crate) action: WeaponAction,
    pub(crate) signal: WeaponSignal,
    pub(crate) sequence: u64,
    pub(crate) ads: f32,
    #[serde(default)]
    ads_requested: bool,
    #[serde(default)]
    zoom_from_ads: bool,
    #[serde(default)]
    zoomed: bool,
    #[serde(default)]
    zoom_blend: f32,
    charge: u32,
    burst_shots: u32,
    cooldown: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    shot: Option<FiredRound>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hands: Option<[WeaponHand; 2]>,
}

#[cfg(not(feature = "renzora"))]
impl WeaponPlayback {
    pub(crate) fn valid(&self) -> bool {
        let finite = f32::is_finite;
        let shot = |round: FiredRound| finite(round.elapsed) && finite(round.interval);
        let action = match self.action {
            WeaponAction::Ready => true,
            WeaponAction::Equipping {
                remaining,
                duration,
            }
            | WeaponAction::Unequipping {
                remaining,
                duration,
                ..
            } => finite(remaining) && finite(duration),
            WeaponAction::Melee { remaining, .. }
            | WeaponAction::ShellReload { remaining, .. }
            | WeaponAction::Reloading { remaining, .. } => finite(remaining),
        };
        action
            && (0. ..=1.).contains(&self.ads)
            && (0. ..=1.).contains(&self.zoom_blend)
            && finite(self.cooldown)
            && self.shot.is_none_or(shot)
            && self.hands.iter().flatten().all(|hand| {
                finite(hand.cooldown)
                    && hand.shot.is_none_or(shot)
                    && hand.reload.is_none_or(|r| {
                        finite(r.duration) && finite(r.remaining) && finite(r.transfer)
                    })
            })
    }
}

#[cfg(not(feature = "renzora"))]
impl WeaponInventory {
    pub(crate) fn playback(&self) -> WeaponPlayback {
        WeaponPlayback {
            action: self.action,
            signal: self.signal,
            sequence: self.sequence,
            ads: self.ads,
            ads_requested: self.ads_requested,
            zoom_from_ads: self.zoom_from_ads,
            zoomed: self.active().is_some_and(|weapon| weapon.zoomed),
            zoom_blend: self.zoom_blend,
            charge: self.charge_level,
            burst_shots: self.shots_in_run,
            cooldown: self.cooldown,
            shot: self.shot,
            hands: self.dual_wielding().then(|| {
                self.hands.map(|hand| WeaponHand {
                    burst_fired: 0,
                    ..hand
                })
            }),
        }
    }

    pub(crate) fn apply_playback(&mut self, playback: WeaponPlayback) {
        self.action = playback.action;
        self.signal = playback.signal;
        self.sequence = playback.sequence;
        self.ads = playback.ads;
        self.ads_requested = playback.ads_requested;
        self.zoom_from_ads = playback.zoom_from_ads;
        if let Some(weapon) = self.slots[self.active].as_mut() {
            weapon.zoomed = playback.zoomed;
        }
        self.zoom_blend = playback.zoom_blend;
        self.charge_level = playback.charge;
        self.shots_in_run = playback.burst_shots;
        self.cooldown = playback.cooldown;
        self.shot = playback.shot;
        self.hands = playback.hands.unwrap_or_default();
    }
}

/// The camera and raw look input use the same instantaneous focal length.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SightZoom {
    pub progress: f32,
    pub tangent_ratio: f32,
    pub ads: f32,
    pub vertical_tan: f32,
}

impl SightZoom {
    pub(crate) fn hip(vertical: f32) -> Self {
        Self {
            progress: 0.,
            tangent_ratio: 1.,
            ads: 0.,
            vertical_tan: (vertical.to_radians() * 0.5).tan(),
        }
    }

    fn curve(ads: f32, window: f32) -> f32 {
        if ads >= 1. {
            1.
        } else if window > 0. {
            ((ads - (1. - window)) / window).clamp(0., 1.)
        } else {
            0.
        }
    }
}

#[derive(Component, Clone)]
pub struct WeaponInventory {
    slots: [Option<OwnedWeapon>; 4],
    active: usize,
    capacity: usize,
    ammunition: BTreeMap<String, AmmoPool>,
    pub action: WeaponAction,
    cooldown: f32,
    hands: [WeaponHand; 2],
    burst: u32,
    pub(crate) shots_in_run: u32,
    pub sequence: u64,
    pub signal: WeaponSignal,
    shot: Option<FiredRound>,
    pub ads: f32,
    pub charge_level: u32,
    charging: f32,
    alternate: Option<inventory::Alternate>,
    revive_ammo: BTreeMap<WeaponId, (u32, AmmoPool)>,
    alternate_ammo: BTreeMap<WeaponId, u32>,
    melee_override: Option<WeaponId>,
    zoom_blend: f32,
    zoom_from_ads: bool,
    stored_staff: BTreeMap<WeaponId, AmmoSnapshot>,
    staff_ammo: BTreeMap<WeaponId, (String, u32, u32)>,
    ads_requested: bool,
    spread_amount: f32,
    spread_angles: Option<Vec2>,
    pending: WeaponIntent,
    reload_duration_scale: f32,
    pub firing: crate::origins::content::PerkFiringDefinition,
}
impl Default for WeaponInventory {
    fn default() -> Self {
        Self {
            slots: [None, None, None, None],
            active: 0,
            capacity: 2,
            ammunition: BTreeMap::new(),
            action: WeaponAction::Ready,
            cooldown: 0.,
            hands: default(),
            burst: 0,
            shots_in_run: 0,
            sequence: 0,
            signal: WeaponSignal::Idle,
            shot: None,
            ads: 0.,
            charge_level: 0,
            charging: 0.,
            alternate: None,
            revive_ammo: BTreeMap::new(),
            alternate_ammo: BTreeMap::new(),
            melee_override: None,
            zoom_blend: 0.,
            zoom_from_ads: false,
            stored_staff: BTreeMap::new(),
            staff_ammo: BTreeMap::new(),
            ads_requested: false,
            spread_amount: 0.,
            spread_angles: None,
            pending: WeaponIntent::default(),
            reload_duration_scale: 1.,
            firing: default(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WeaponSignal {
    Prime,
    #[default]
    Idle,
    Equip,
    FirstEquip,
    QuickEquip,
    Unequip,
    Fire,
    Rechamber,
    DryFire,
    Reload,
    ReloadEmpty,
    ShellInsert,
    ReloadStart,
    ReloadEnd,
    Melee,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WeaponIntent {
    pub suspended: bool,
    pub sprint: bool,
    pub pressed: bool,
    pub held: bool,
    pub secondary_pressed: bool,
    pub secondary_held: bool,
    pub reload: bool,
    pub melee: bool,
    pub cycle: bool,
    pub slot: Option<usize>,
    pub ads: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryError {
    Full,
    AlreadyOwned,
    InvalidSlot,
    MissingDefinition,
    Busy,
}
#[derive(Clone)]
pub enum WeaponEmission {
    Ads {
        weapon: WeaponId,
        aiming: bool,
    },
    Shot(WeaponId),
    Eject(WeaponId),
    DryFire(WeaponId),
    Melee,
    ReloadStarted {
        weapon: WeaponId,
        magazine: u32,
        capacity: u32,
        seconds: f32,
    },
    ReloadCompleted(WeaponId),
}

// Switch and reload markers are authored in milliseconds. Repeated 60 Hz subtraction
// can leave a few microseconds at a marker and slip a whole simulation tick.
const MARKER_EPSILON: f32 = 0.00001;

fn reload_remaining(remaining: f32, dt: f32) -> f32 {
    if remaining <= dt + MARKER_EPSILON {
        0.
    } else {
        remaining - dt
    }
}

// Carry fractional time only between consecutive shots. Round off residual
// nanoseconds so a click on the exact ready tick is accepted by either hand.
fn advance_cooldown(remaining: &mut f32, dt: f32) -> f32 {
    if *remaining == 0. {
        return 0.;
    }
    let overrun = dt - *remaining;
    *remaining = if *remaining <= dt + 1e-6 {
        0.
    } else {
        -overrun
    };
    overrun.max(0.)
}

impl WeaponInventory {
    pub(crate) fn jump_spread(&mut self) {
        self.spread_amount = (self.spread_amount + 64. / 255.).min(1.);
    }

    pub(crate) fn update_spread(
        &mut self,
        player: &crate::player::Player,
        moving: bool,
        base_speed: f32,
        dt: f32,
        definitions: &[WeaponDefinition],
    ) {
        let angles = Vec2::new(player.yaw, player.pitch);
        let previous = self.spread_angles.replace(angles).unwrap_or(angles);
        let Some(profile) = self
            .definition(definitions)
            .and_then(|w| w.mechanics.hip_spread)
        else {
            return;
        };
        if self.ads == 1. {
            self.spread_amount = 0.;
            return;
        }
        let delta = (angles - previous).map(|angle| {
            (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
        });
        let mut added = delta.abs().element_sum().to_degrees() * 0.01 * profile.turn_add;
        let speed = player.velocity.xz().length();
        if moving && speed > 11. * crate::assets::SOURCE_UNIT_METERS {
            added += dt * speed / base_speed * profile.move_add;
        }
        if !player.grounded {
            added += dt * 2.56;
        }
        if profile.decay == 0. {
            self.spread_amount = (self.spread_amount - dt).max(0.);
        } else if added > 0. {
            self.spread_amount = (self.spread_amount + added).min(1.);
        } else {
            let stance = if !player.grounded {
                0.5
            } else if player.prone {
                profile.stance_decay[1]
            } else if player.crouched {
                profile.stance_decay[0]
            } else {
                1.
            };
            self.spread_amount = (self.spread_amount - dt * profile.decay * stance).max(0.);
        }
    }

    pub(crate) fn spread_angle(&self, weapon: &WeaponDefinition, eye_height: f32) -> f32 {
        let minimum = weapon.mechanics.spread;
        let maximum = weapon
            .mechanics
            .hip_spread
            .map_or([minimum[0], minimum[1], minimum[2]], |profile| {
                profile.maximum
            });
        let eye = (eye_height / crate::assets::SOURCE_UNIT_METERS).clamp(11., 60.);
        let (low, high, fraction) = if eye <= 40. {
            (2, 1, (eye - 11.) / 29.)
        } else {
            (1, 0, (eye - 40.) / 20.)
        };
        let hip_min = minimum[low] + (minimum[high] - minimum[low]) * fraction;
        let hip_max = maximum[low] + (maximum[high] - maximum[low]) * fraction;
        let base = if self.ads == 1. { minimum[3] } else { hip_min };
        let spread = base + (hip_max - base) * self.spread_amount;
        let perk_scale = if self.ads == 1. {
            1.
        } else {
            self.firing.hip_spread_scale
        };
        spread * perk_scale * self.attachment_spread()
    }

    pub fn cancel_charge(&mut self) {
        self.charging = 0.;
        self.charge_level = 0;
    }
    pub fn toggle_zoom(&mut self, definition: &WeaponDefinition) -> bool {
        if self.ads == 1.
            && let Some(weapon) = self.slots[self.active].as_mut()
            && definition
                .attachments
                .get(weapon.attachment_name())
                .is_some_and(|a| a.ads_fov.len() > 1)
        {
            weapon.zoomed = !weapon.zoomed;
            return true;
        }
        false
    }
    pub(crate) fn ads_overlay<'a>(
        &self,
        definition: &'a WeaponDefinition,
    ) -> Option<&'a crate::origins::ContentId> {
        definition
            .attachments
            .get(self.attachment())?
            .ads_overlay
            .as_ref()
    }
    pub fn effective_ads_fov(&self, definition: &WeaponDefinition) -> f32 {
        definition
            .attachments
            .get(self.attachment())
            .and_then(|a| {
                if self.active().is_some_and(|gun| gun.zoomed) {
                    a.ads_fov.first()
                } else {
                    a.ads_fov.last()
                }
            })
            .copied()
            .unwrap_or(definition.mechanics.ads_fov)
    }
    pub fn effective_ads_sight<'a>(
        &self,
        definition: &'a WeaponDefinition,
    ) -> Option<&'a crate::origins::content::AdsSight> {
        definition
            .attachments
            .get(self.attachment())
            .and_then(|a| a.ads_sight.as_ref())
            .or(definition.mechanics.ads_sight.as_ref())
    }
    pub fn ads_zoom(&self, mechanics: &crate::origins::content::WeaponMechanics) -> f32 {
        SightZoom::curve(
            self.ads,
            mechanics.ads_zoom_fraction[usize::from(self.zoom_from_ads)],
        )
    }
    pub(crate) fn native_ads_requested(&self) -> bool {
        self.ads_requested
    }
    fn sight_zoom(&self, hip_vertical: f32, definition: &WeaponDefinition) -> SightZoom {
        let mut zoom = SightZoom::hip(hip_vertical);
        zoom.ads = self.ads;
        let optic = definition.attachments.get(self.attachment());
        // Default attachment fractions are zero. Each direction falls back
        // independently, while a zero on the weapon itself means a hard cut.
        let progress = optic
            .and_then(|a| a.ads_zoom_fraction)
            .map(|windows| windows[usize::from(self.zoom_from_ads)])
            .filter(|&window| window != 0.)
            .map_or_else(
                || self.ads_zoom(&definition.mechanics),
                |window| SightZoom::curve(self.ads, window),
            );
        if progress == 0. {
            return zoom;
        }
        // MP 00797eb0 / ZM 00796400 interpolate reference 4:3 horizontal
        // angles. The catalog and Bevy store vertical FOVs.
        let hip = zoom.vertical_tan.atan2(0.75);
        let horizontal = |vertical: f32| (vertical.to_radians() * 0.5).tan().atan2(0.75).min(hip);
        let angles = optic.map_or(&[][..], |a| a.ads_fov.as_slice());
        let target = match angles {
            [narrow, wide, ..] => horizontal(*wide).lerp(horizontal(*narrow), self.zoom_blend),
            [single] => horizontal(*single),
            [] => horizontal(definition.mechanics.ads_fov),
        };
        if target > 0. {
            zoom.progress = progress;
            let half_angle = hip.lerp(target, progress).max(5_f32.to_radians());
            let current = 0.75 * half_angle.tan();
            zoom.tangent_ratio = current / zoom.vertical_tan;
            zoom.vertical_tan = current;
        }
        zoom
    }

    pub(crate) fn look_zoom(&self, hip_vertical: f32, weapons: &[WeaponDefinition]) -> SightZoom {
        if self.ads <= 0. {
            return SightZoom::hip(hip_vertical);
        }
        self.definition(weapons).map_or_else(
            || SightZoom::hip(hip_vertical),
            |weapon| self.sight_zoom(hip_vertical, weapon),
        )
    }

    pub fn ads_fov(&self, hip_vertical: f32, definition: &WeaponDefinition) -> f32 {
        if self.ads <= 0. {
            return hip_vertical.to_radians();
        }
        2. * self
            .sight_zoom(hip_vertical, definition)
            .vertical_tan
            .atan()
    }
    pub fn set_reload_duration_scale(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0. && scale <= 1. {
            self.reload_duration_scale = scale;
        }
    }
    pub fn reload_duration_scale(&self) -> f32 {
        self.reload_duration_scale
    }
    pub fn reload_timing(&self, definition: &WeaponDefinition) -> Option<(f32, f32)> {
        match self.action {
            WeaponAction::Reloading {
                remaining, empty, ..
            } => Some((definition.reload_duration(empty), remaining)),
            WeaponAction::ShellReload {
                remaining, phase, ..
            } => Some((
                match phase {
                    ShellPhase::Start => definition.mechanics.reload_start_seconds,
                    ShellPhase::Loop => definition.reload_seconds,
                    ShellPhase::End => definition.mechanics.reload_end_seconds,
                },
                remaining,
            )),
            _ => None,
        }
        .filter(|(duration, _)| *duration > 0.)
    }
    pub(crate) fn fire_ready(&self) -> bool {
        self.action == WeaponAction::Ready
            && self.active().is_some_and(|weapon| {
                if weapon.left_magazine.is_some() {
                    self.hands[0].cooldown == 0. && self.hands[0].reload.is_none()
                } else {
                    self.cooldown == 0. && weapon.rechamber_elapsed.is_none()
                }
            })
    }

    pub fn presentation_timing(
        &self,
        definition: &WeaponDefinition,
        melee: &WeaponDefinition,
    ) -> Option<(f32, f32)> {
        if let Some(cycle) = definition.mechanics.rechamber {
            let active = self.active()?;
            match self.signal {
                WeaponSignal::Fire => {
                    return Some((self.shot?.interval, self.cooldown));
                }
                WeaponSignal::Rechamber => {
                    return Some((cycle.seconds, cycle.seconds - active.rechamber_elapsed?));
                }
                _ => {}
            }
        }
        self.reload_timing(definition).or_else(|| {
            match self.action {
                WeaponAction::Equipping {
                    remaining,
                    duration,
                }
                | WeaponAction::Unequipping {
                    remaining,
                    duration,
                    ..
                } => Some((duration, remaining)),
                WeaponAction::Melee { remaining, .. } => Some((
                    melee.mechanics.melee_seconds[1].max(melee.mechanics.melee_seconds[0]),
                    remaining,
                )),
                _ => None,
            }
            .filter(|(duration, _)| *duration > 0.)
        })
    }
    pub(crate) fn equip_new(&mut self, definition: &WeaponDefinition) {
        self.cancel_action();
        self.cooldown = 0.;
        self.raise_weapon(definition);
    }
    fn raise_weapon(&mut self, definition: &WeaponDefinition) {
        use crate::origins::WeaponAnimation::{EquipEmpty, FirstEquip};
        let Some(weapon) = self.slots[self.active].as_mut() else {
            return;
        };
        self.zoom_blend = f32::from(weapon.zoomed);
        let mechanics = &definition.mechanics;
        let first = !weapon.raised
            && mechanics.first_equip_seconds > 0.
            && definition.animation_actions.contains_key(&FirstEquip);
        weapon.raised = true;
        let duration = if first {
            mechanics.first_equip_seconds
        } else if weapon.magazine == 0
            && mechanics.empty_equip_seconds > 0.
            && definition.animation_actions.contains_key(&EquipEmpty)
        {
            mechanics.empty_equip_seconds
        } else {
            mechanics.equip_seconds
        };
        self.action = WeaponAction::Equipping {
            remaining: duration,
            duration,
        };
        self.emit(if first {
            WeaponSignal::FirstEquip
        } else {
            WeaponSignal::Equip
        });
    }
    pub fn cancel_action(&mut self) {
        self.cancel_charge();
        self.hands = default();
        self.shot = None;
        self.action = WeaponAction::Ready;
        self.burst = 0;
        self.pending = WeaponIntent::default();
        self.emit(WeaponSignal::Idle);
    }
    pub(crate) fn suspend(&mut self) {
        if self.action != WeaponAction::Ready
            || self.signal != WeaponSignal::Idle
            || self.shot.is_some()
            || self
                .hands
                .iter()
                .any(|h| h.reload.is_some() || h.shot.is_some())
        {
            let cooldowns = self.hands.each_ref().map(|hand| hand.cooldown);
            self.cancel_action();
            for (hand, cooldown) in self.hands.iter_mut().zip(cooldowns) {
                hand.cooldown = cooldown;
            }
        }
    }
    pub(crate) fn stow(&mut self) {
        self.suspend();
        self.cancel_charge();
        self.pending = default();
        self.burst = 0;
        self.shots_in_run = 0;
        self.ads = 0.;
        self.ads_requested = false;
        self.zoom_from_ads = false;
    }
    pub(crate) fn restore_offhand(&mut self, seconds: f32) {
        self.cancel_action();
        self.action = WeaponAction::Equipping {
            remaining: seconds,
            duration: seconds,
        };
        self.emit(WeaponSignal::QuickEquip);
    }
    // Sample the spread before applying the shot's increase, once for the entire volley.
    #[cfg(any(test, not(feature = "renzora")))]
    pub(crate) fn attack_directions(
        &mut self,
        aim: Quat,
        eye_height: f32,
        weapon: Option<&WeaponDefinition>,
        seed: u64,
    ) -> impl Iterator<Item = Dir3> + use<> {
        let (spread, pellets) = if let Some(gun) = weapon {
            let spread = self.spread_angle(gun, eye_height);
            self.shot_spread(gun);
            (spread, gun.mechanics.pellets.max(1))
        } else {
            (0., 1)
        };
        (0..pellets).map(move |pellet| {
            spread_direction(aim, spread, seed.wrapping_add(u64::from(pellet) * 19))
        })
    }

    pub(crate) fn shot_spread(&mut self, definition: &WeaponDefinition) {
        if self.ads != 1.
            && let Some(profile) = definition.mechanics.hip_spread
        {
            self.spread_amount = (self.spread_amount + profile.fire_add).min(1.);
        }
    }
    fn emit(&mut self, signal: WeaponSignal) {
        if !matches!(signal, WeaponSignal::Fire | WeaponSignal::Idle) {
            self.shot = None;
        }
        self.signal = signal;
        self.sequence = self.sequence.wrapping_add(1);
    }
    fn insert(&mut self, definition: &WeaponDefinition, amount: u32) {
        let Some(weapon) = self.slots[self.active].as_mut() else {
            return;
        };
        let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) else {
            return;
        };
        if pool.transfer(&mut weapon.magazine, definition.magazine, amount) {
            weapon.shots_since_cycle = 0;
        }
    }
    pub fn hand_signal(&self, left: bool) -> WeaponSignal {
        if self.dual_wielding() && self.action == WeaponAction::Ready {
            self.hands[usize::from(left)].signal
        } else {
            self.signal
        }
    }
    pub fn hand_sequence(&self, left: bool) -> u64 {
        if self.dual_wielding() && self.action == WeaponAction::Ready {
            self.hands[usize::from(left)].sequence
        } else {
            self.sequence
        }
    }
    fn hand_shot(&self, left: bool) -> Option<FiredRound> {
        if self.dual_wielding() {
            self.hands[usize::from(left)].shot
        } else {
            self.shot
        }
    }
    pub fn hand_shot_elapsed(&self, left: bool) -> Option<f32> {
        self.hand_shot(left).map(|shot| shot.elapsed)
    }
    pub(crate) fn hand_last_shot(&self, left: bool) -> bool {
        self.hand_shot(left).is_some_and(|shot| shot.last)
    }
    pub fn hand_reload_timing(&self, left: bool) -> Option<(f32, f32)> {
        self.hands[usize::from(left)]
            .reload
            .as_ref()
            .map(|reload| (reload.duration, reload.remaining))
    }
    fn tick_dual(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definitions: [&WeaponDefinition; 2],
        emissions: &mut Vec<WeaponEmission>,
    ) {
        let Some(weapon) = self.slots[self.active].as_mut() else {
            return;
        };
        let Some(left) = weapon.left_magazine.as_mut() else {
            return;
        };
        let magazines = [&mut weapon.magazine, left];
        let pool = self
            .ammunition
            .get_mut(definitions[0].ammo_key())
            .expect("equipped dual weapon has an ammunition pool");
        let triggers = [
            (intent.pressed, intent.held),
            (intent.secondary_pressed, intent.secondary_held),
        ];
        let mut fired = false;
        let mut dry_fire = false;
        let interrupted = intent.sprint || intent.melee || intent.slot.is_some();
        for ((hand, (magazine, definition)), (pressed, held)) in self
            .hands
            .iter_mut()
            .zip(magazines.into_iter().zip(definitions))
            .zip(triggers)
        {
            let overrun = advance_cooldown(&mut hand.cooldown, dt);
            if interrupted || intent.suspended {
                hand.burst_fired = 0;
            }
            if let Some(shot) = &mut hand.shot {
                shot.elapsed += dt;
            }
            if hand.cooldown == 0.
                && hand.burst_fired == 0
                && matches!(hand.signal, WeaponSignal::Fire | WeaponSignal::DryFire)
            {
                hand.signal = WeaponSignal::Idle;
                hand.sequence = hand.sequence.wrapping_add(1);
            }
            if let Some(reload) = &mut hand.reload {
                reload.remaining =
                    reload_remaining(reload.remaining, dt / self.reload_duration_scale);
                if !reload.transferred
                    && reload.duration - reload.remaining + MARKER_EPSILON >= reload.transfer
                {
                    pool.transfer(magazine, definition.magazine, u32::MAX);
                    reload.transferred = true;
                }
                if reload.remaining == 0. {
                    hand.reload = None;
                    hand.signal = WeaponSignal::Idle;
                    hand.sequence = hand.sequence.wrapping_add(1);
                    emissions.push(WeaponEmission::ReloadCompleted(definition.id.clone()));
                }
            }
            if interrupted && hand.reload.take().is_some() {
                hand.signal = WeaponSignal::Idle;
                hand.sequence = hand.sequence.wrapping_add(1);
            }
            let requested = std::mem::take(&mut hand.reload_requested) || intent.reload;
            if !interrupted
                && !intent.suspended
                && (requested || *magazine == 0)
                && hand.reload.is_none()
                && *magazine < definition.magazine
                && pool.rounds > 0
            {
                if hand.cooldown > 0. {
                    hand.reload_requested = requested;
                    continue;
                }
                let empty = *magazine == 0;
                let duration = definition.reload_duration(empty);
                let transfer = definition.reload_transfer(empty, duration);
                hand.burst_fired = 0;
                hand.reload = Some(HandReload {
                    duration,
                    remaining: duration,
                    transfer,
                    transferred: false,
                });
                hand.signal = if empty {
                    WeaponSignal::ReloadEmpty
                } else {
                    WeaponSignal::Reload
                };
                hand.sequence = hand.sequence.wrapping_add(1);
                hand.shot = None;
                emissions.push(WeaponEmission::ReloadStarted {
                    weapon: definition.id.clone(),
                    magazine: *magazine,
                    capacity: definition.magazine,
                    seconds: duration * self.reload_duration_scale,
                });
            }
            let continuing = hand.burst_fired > 0
                || held && matches!(definition.mechanics.fire, FirePattern::Automatic);
            if interrupted
                || intent.suspended
                || !(pressed || continuing)
                || hand.reload.is_some()
                || hand.cooldown > 0.
            {
                continue;
            }
            hand.sequence = hand.sequence.wrapping_add(1);
            if *magazine == 0 {
                hand.burst_fired = 0;
                hand.cooldown = 0.18;
                hand.signal = WeaponSignal::DryFire;
                hand.shot = None;
                emissions.push(WeaponEmission::DryFire(definition.id.clone()));
                dry_fire = true;
            } else {
                *magazine -= 1;
                let shot = hand.burst_fired + 1;
                hand.burst_fired = match definition.mechanics.fire {
                    FirePattern::Burst { shots } if shot < shots && *magazine > 0 => shot,
                    _ => 0,
                };
                let interval = definition.fire_seconds(*magazine, shot, hand.burst_fired == 0)
                    * self.firing.interval_scale;
                hand.cooldown = (interval - if continuing { overrun } else { 0. }).max(0.);
                hand.signal = WeaponSignal::Fire;
                hand.shot = Some(FiredRound::new(interval, *magazine));
                emissions.push(WeaponEmission::Shot(definition.id.clone()));
                fired = true;
            }
        }
        self.cooldown = self
            .hands
            .iter()
            .map(|hand| hand.cooldown)
            .fold(0., f32::max);
        if fired {
            self.emit(WeaponSignal::Fire);
        } else if dry_fire {
            self.emit(WeaponSignal::DryFire);
        }
    }
    pub fn select(
        &mut self,
        slot: usize,
        definitions: &[WeaponDefinition],
    ) -> Result<(), InventoryError> {
        if slot >= self.capacity || self.slots[slot].is_none() {
            return Err(InventoryError::InvalidSlot);
        }
        if slot == self.active {
            return Ok(());
        }
        if self.action != WeaponAction::Ready {
            return Err(InventoryError::Busy);
        }
        self.leave_attachment();
        let definition = self
            .definition(definitions)
            .ok_or(InventoryError::MissingDefinition)?;
        self.hands = default();
        self.burst = 0;
        let duration = if self.active().is_some_and(|w| w.magazine == 0)
            && definition.mechanics.empty_unequip_seconds > 0.
            && definition
                .animation_actions
                .contains_key(&crate::origins::WeaponAnimation::UnequipEmpty)
        {
            definition.mechanics.empty_unequip_seconds
        } else {
            definition.mechanics.unequip_seconds
        };
        self.lower_weapon(duration, Some(slot));
        Ok(())
    }
    fn lower_weapon(&mut self, duration: f32, target: Option<usize>) {
        self.cancel_charge();
        self.action = WeaponAction::Unequipping {
            remaining: duration,
            duration,
            target,
        };
        self.emit(WeaponSignal::Unequip);
    }
    fn advance_rechamber(
        &mut self,
        definition: &WeaponDefinition,
        step: f32,
        emissions: &mut Vec<WeaponEmission>,
    ) -> Option<f32> {
        let cycle = definition.mechanics.rechamber?;
        let weapon = self.slots[self.active].as_mut()?;
        let elapsed = weapon.rechamber_elapsed?;
        let scale = self.firing.interval_scale;
        let next = elapsed + step / scale;
        if definition.effects.shell.is_some()
            && next >= cycle.bolt_seconds
            && (elapsed < cycle.bolt_seconds || elapsed == 0. && next > 0.)
        {
            emissions.push(WeaponEmission::Eject(definition.id.clone()));
        }
        if next + 1e-6 < cycle.seconds {
            weapon.rechamber_elapsed = Some(next);
            if self.signal != WeaponSignal::Rechamber {
                self.emit(WeaponSignal::Rechamber);
            }
            return None;
        }
        weapon.rechamber_elapsed = None;
        self.emit(WeaponSignal::Idle);
        Some(((next - cycle.seconds) * scale).max(0.))
    }
    fn fire_round(
        &mut self,
        definition: &WeaponDefinition,
        cost: u32,
        overrun: f32,
    ) -> WeaponEmission {
        let weapon = self.slots[self.active].as_mut().expect("firing weapon");
        weapon.consume_rounds(definition, cost);
        self.burst = self.burst.saturating_sub(1).min(weapon.magazine);
        let interval = definition.fire_seconds(weapon.magazine, self.shots_in_run, self.burst == 0)
            * self.firing.interval_scale;
        self.cooldown = (interval - overrun).max(0.);
        self.shot = Some(FiredRound::new(interval, weapon.magazine));
        self.emit(WeaponSignal::Fire);
        WeaponEmission::Shot(definition.id.clone())
    }
    fn dry_fire(&mut self, definition: &WeaponDefinition) -> WeaponEmission {
        self.burst = 0;
        self.cooldown = 0.18;
        self.emit(WeaponSignal::DryFire);
        WeaponEmission::DryFire(definition.id.clone())
    }
    fn charge_shot(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definition: &WeaponDefinition,
        definitions: &[WeaponDefinition],
    ) -> Option<WeaponEmission> {
        const COSTS: [u32; 3] = [1, 3, 6];
        let magazine = self.active()?.magazine;
        // A fresh press while charging means the previous trigger was
        // released between ticks. Fire its charge before starting another.
        let released_between_ticks = intent.pressed && self.charge_level > 0;
        if !released_between_ticks && (intent.held || intent.pressed) {
            if magazine == 0 {
                if !intent.pressed {
                    return None;
                }
                return Some(self.dry_fire(definition));
            }
            self.charging = (self.charging + dt).min(1.);
            let queued = 1 + ((self.charging + 1e-6) / 0.5) as u32;
            self.charge_level = queued.min(COSTS.partition_point(|&cost| cost <= magazine) as u32);
            return None;
        }
        let level = self.charge_level as usize;
        self.cancel_charge();
        if level == 0 || magazine == 0 {
            return None;
        }
        let mut shot = definition;
        let mut cost = COSTS[0];
        for &price in &COSTS[1..level] {
            let Some(next) = shot
                .mechanics
                .alternate
                .as_ref()
                .filter(|_| price <= magazine)
                .and_then(|id| definitions.iter().find(|w| w.id == *id))
            else {
                break;
            };
            shot = next;
            cost = price;
        }
        self.shots_in_run = 1;
        Some(self.fire_round(shot, cost, 0.))
    }
    pub fn tick(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definitions: &[WeaponDefinition],
    ) -> Vec<WeaponEmission> {
        let mut emissions = Vec::new();
        let mut intent = self.prepare_intent(intent);
        if let Some(shot) = &mut self.shot {
            shot.elapsed += dt;
        }
        let was_cooling = self.cooldown > 0.;
        let mut fire_overrun = advance_cooldown(&mut self.cooldown, dt);
        if was_cooling
            && self.cooldown == 0.
            && self.burst == 0
            && self.action == WeaponAction::Ready
            && matches!(self.signal, WeaponSignal::Fire | WeaponSignal::DryFire)
        {
            self.emit(WeaponSignal::Idle);
        }
        let Some(definition) = self.definition(definitions) else {
            return emissions;
        };
        intent.reload |= !intent.suspended
            && !intent.sprint
            && self.cooldown == 0.
            && self
                .active()
                .is_some_and(|w| w.magazine == 0 && w.left_magazine.is_none())
            && self.reserve(definition) > 0
            && !(intent.ads && definition.mechanics.no_ads_auto_reload);
        self.update_aim(dt, intent, definition, &mut emissions);
        if self.action != WeaponAction::Ready
            && self.advance_action(dt, &mut intent, definition, definitions, &mut emissions)
        {
            return emissions;
        }
        intent.pressed |= std::mem::take(&mut self.pending.pressed) && intent.held;
        intent.secondary_pressed |=
            std::mem::take(&mut self.pending.secondary_pressed) && intent.secondary_held;
        if let Some(partner) = definition
            .dual_weapon
            .as_ref()
            .and_then(|id| definitions.iter().find(|w| w.id == *id))
        {
            self.tick_dual(dt, intent, [definition, partner], &mut emissions);
            if !intent.melee && intent.slot.is_none() {
                return emissions;
            }
        }
        if let Some(slot) = intent.slot {
            let _ = self.select(slot, definitions);
        }
        if self.action != WeaponAction::Ready {
            return emissions;
        }
        if intent.melee {
            self.hands = default();
            self.burst = 0;
            self.action = WeaponAction::Melee {
                remaining: self.melee_timing(definition, definitions).1,
                hit: false,
            };
            self.emit(WeaponSignal::Melee);
            return emissions;
        }
        if !intent.suspended && self.active().is_some_and(|w| w.rechamber_elapsed.is_some()) {
            let step = if was_cooling { fire_overrun } else { dt };
            if self.cooldown == 0.
                && let Some(overrun) = self.advance_rechamber(definition, step, &mut emissions)
            {
                fire_overrun = overrun;
            } else {
                self.pending.reload = intent.reload;
                return emissions;
            }
        }
        if intent.reload && self.can_reload(definition) {
            if self.cooldown > 0. && self.signal == WeaponSignal::Fire {
                self.pending.reload = true;
                return emissions;
            }
            self.start_reload(definition, &mut emissions);
            return emissions;
        }
        if matches!(definition.mechanics.fire, FirePattern::Charge) {
            if !intent.suspended && self.fire_ready() {
                emissions.extend(self.charge_shot(dt, intent, definition, definitions));
            }
            return emissions;
        }
        if intent.pressed
            && let FirePattern::Burst { shots } = definition.mechanics.fire
            && self.burst == 0
            && self.cooldown == 0.
        {
            self.shots_in_run = 0;
            self.burst = shots;
        }
        let firing = match definition.mechanics.fire {
            FirePattern::Semi => intent.pressed,
            FirePattern::Automatic => intent.held || intent.pressed,
            FirePattern::Burst { .. } => self.burst > 0,
            FirePattern::Charge => false,
        };
        if firing && self.fire_ready() {
            if self.active().is_some_and(|w| w.magazine == 0) {
                emissions.push(self.dry_fire(definition));
            } else {
                self.shots_in_run = if was_cooling && self.shot.is_some() {
                    self.shots_in_run.saturating_add(1)
                } else {
                    1
                };
                if matches!(definition.mechanics.fire, FirePattern::Semi) {
                    fire_overrun = 0.;
                }
                emissions.push(self.fire_round(definition, 1, fire_overrun));
            }
        }
        emissions
    }
}
