use super::{Gun, catalog};
use crate::origins::content::{ContentId, WeaponDefinition, WeaponId};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Spec {
    pub base: WeaponDefinition,
    #[serde(default)]
    variants: BTreeMap<String, String>,
    motion: BTreeMap<String, String>,
    steps: Vec<[f32; 2]>,
}

impl Spec {
    pub fn bind(&mut self, common: &BTreeMap<String, String>) {
        let mut params = common.clone();
        params.append(&mut self.motion);
        self.base
            .bind_motion(&params)
            .expect("multiplayer weapon motion");
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub(super) struct Modifier {
    magazine: f32,
    reload: f32,
    empty_reload: f32,
    transfer: f32,
    interval: f32,
    center: f32,
    range: f32,
    idle: f32,
    spread: f32,
    max_spread: f32,
    movement: Option<f32>,
    ads_in: f32,
    ads_out: f32,
    zoom: Vec<f32>,
    ads_zoom_fraction: Option<[f32; 2]>,
    alt_scope_seconds: Option<[f32; 2]>,
    sway: Option<[f32; 6]>,
}

impl Default for Modifier {
    fn default() -> Self {
        Self {
            magazine: 1.,
            reload: 1.,
            empty_reload: 1.,
            transfer: 1.,
            interval: 1.,
            center: 1.,
            range: 1.,
            idle: 1.,
            spread: 1.,
            max_spread: 1.,
            movement: None,
            ads_in: 1.,
            ads_out: 1.,
            zoom: Vec::new(),
            ads_zoom_fraction: None,
            alt_scope_seconds: None,
            sway: None,
        }
    }
}

impl Modifier {
    fn apply(&self, def: &mut WeaponDefinition) {
        let m = &mut def.mechanics;
        if self.magazine != 1. {
            let old = def.magazine;
            def.magazine = (old as f32 * self.magazine) as u32;
            if old > 1 {
                def.reserve = def.reserve / old * def.magazine;
                m.starting_reserve = m.starting_reserve / old * def.magazine;
            }
        }
        def.fire_interval *= self.interval;
        m.intro_fire_seconds *= self.interval;
        m.last_fire_seconds *= self.interval;
        def.reload_seconds *= self.reload;
        m.empty_reload *= self.empty_reload;
        m.shell_seconds *= self.transfer;
        if let Some(transfer) = m.reload_transfer_seconds.as_mut() {
            *transfer = transfer.map(|s| s * self.transfer);
        }
        m.damage_range = m.damage_range.map(|d| d * self.range);
        // The fitted stock supplies the weapon's ADS pace. Applying both
        // values would make an aimed SMG move faster than a sprint.
        if let Some(aimed) = self.movement {
            m.movement[1] = aimed;
        }
        m.view_motion.kick[1].center *= self.center;
        m.view_motion.idle_amount[1] *= self.idle;
        m.ads_seconds[0] *= self.ads_in;
        m.ads_seconds[1] *= self.ads_out;
        for angle in &mut m.spread[..3] {
            *angle *= self.spread;
        }
        if let Some(hip) = &mut m.hip_spread {
            hip.maximum = hip.maximum.map(|a| a * self.max_spread);
        }
        if let Some(sway) = self.sway {
            m.view_motion.ads_sway = sway;
        }
        if let Some(fractions) = self.ads_zoom_fraction {
            let optic = def
                .attachments
                .entry("defaultattachment".into())
                .or_default();
            optic.ads_zoom_fraction = Some(fractions);
            if let Some(fov) = self.zoom.last() {
                optic.ads_fov.clone_from(&self.zoom);
                if self.alt_scope_seconds.is_some() {
                    // Dual optics switch between slot 3 (inherited weapon)
                    // and slot 1. Slot 2 is for variable magnification.
                    optic.ads_fov.push(m.ads_fov);
                    optic.alt_scope_seconds = self.alt_scope_seconds;
                } else {
                    m.ads_fov = *fov;
                }
            }
        }
    }
}

impl Gun {
    pub fn definition(&self) -> Option<WeaponDefinition> {
        let list = catalog();
        if self.has("dw") {
            let base = self.weapon.strip_suffix("_mp")?;
            return Some(list.specs.get(&format!("{base}_dw_mp"))?.base.clone());
        }
        let spec = list.specs.get(&self.weapon)?;
        let mut weapon = spec.base.clone();
        for key in &self.attachments {
            let modifier = spec.variants.get(key).unwrap_or(key);
            list.modifiers.get(modifier)?.apply(&mut weapon);
            match key.as_str() {
                "fmj" => {
                    if let Some(depths) = &mut weapon.mechanics.penetration {
                        *depths = depths.map(|metres| metres * 2.);
                    }
                }
                "gl" | "sf" => {
                    let id = format!("{key}_{}", self.weapon);
                    if list.specs.contains_key(&id) {
                        weapon.mechanics.alternate = Some(WeaponId(format!("weapon.{id}")));
                    }
                }
                "acog" | "is" => {
                    if let Some(attachment) = weapon.attachments.get_mut("defaultattachment") {
                        attachment.ads_overlay = None;
                    }
                }
                "vzoom" | "ir" => {
                    let name = if self.has("vzoom") {
                        if spec.variants.get("vzoom").is_some_and(|v| v == "vzoom_lmg") {
                            "scope_overlay_specter"
                        } else {
                            "scope_overlay_vzoom"
                        }
                    } else {
                        "scope_overlay_envg_ir"
                    };
                    weapon
                        .attachments
                        .entry("defaultattachment".into())
                        .or_default()
                        .ads_overlay = Some(ContentId(format!("ui.{name}")));
                }
                "stackfire" => {
                    weapon.mechanics.pellets = 3;
                    weapon.mechanics.spread.fill(1.5);
                }
                _ => {}
            }
        }
        Some(weapon)
    }

    pub(super) fn alternate(&self, id: &WeaponId) -> WeaponDefinition {
        let key = id.0.trim_start_matches("weapon.");
        let mut other = catalog().specs[key].base.clone();
        if key.starts_with("sf_") {
            let spec = &catalog().specs[&self.weapon];
            for key in &self.attachments {
                let modifier = spec.variants.get(key).unwrap_or(key);
                catalog().modifiers[modifier].apply(&mut other);
            }
            other.ammo_group = Some(ContentId(spec.base.id.0.clone()));
        }
        other
    }
}

// Damage is piecewise linear. Consecutive source inches often form a sharp step.
pub fn damage_at(weapon: &WeaponDefinition, metres: f32) -> u32 {
    let [near, far] = weapon.mechanics.damage_range;
    if metres <= near || near >= far {
        return weapon.damage;
    }
    let minimum = weapon.mechanics.minimum_damage;
    if metres >= far {
        return minimum;
    }
    let mut previous = [near, weapon.damage as f32];
    let sample = |[x, y]: [f32; 2], [end, value]: [f32; 2]| {
        (y + (value - y) * ((metres - x) / (end - x))) as u32
    };
    if let Some(spec) = catalog()
        .specs
        .get(weapon.id.0.trim_start_matches("weapon."))
    {
        let scale = far / spec.base.mechanics.damage_range[1];
        for &[range, damage] in &spec.steps {
            let step = [range * scale, damage];
            if step[0] <= previous[0] || step[0] >= far {
                continue;
            }
            if metres <= step[0] {
                return sample(previous, step);
            }
            previous = step;
        }
    }
    sample(previous, [far, minimum as f32])
}
