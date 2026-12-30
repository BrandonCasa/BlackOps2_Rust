use super::content::WeaponPickupPart;
use super::{
    AnimationDefinition, AnimationNotification, ContentId, GameDefinition, LocalizedString,
    PresentationDefinition, UiAsset, WeaponAnimation, WeaponDefinition,
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};
#[derive(Deserialize)]
pub(crate) struct Catalog {
    pub(crate) weapons: Vec<WeaponDefinition>,
    presentations: Vec<PresentationDefinition>,
    pub(crate) animations: Vec<AnimationDefinition>,
    pub(crate) ui_assets: Vec<UiAsset>,
    definitions: Vec<ContentId>,
    localized_strings: Vec<LocalizedString>,
}
#[derive(Deserialize)]
struct SourceWeapon {
    info: BTreeMap<String, String>,
    scene: String,
    clip_bindings: BTreeMap<String, String>,
    #[serde(default)]
    parts: Vec<super::WeaponModelPart>,
}

// World magazines and scopes with no socket use offsets from the pickup root.
// The tagged staff components follow their existing bone attachments instead.
fn pickup_parts<'a>(
    info: &BTreeMap<String, String>,
    body: &str,
    scene_for: impl Fn(&str) -> Option<&'a str>,
) -> Vec<WeaponPickupPart> {
    let mut parts = Vec::<WeaponPickupPart>::new();
    let value = |key: &str| info.get(key).map(|s| s.trim()).filter(|s| !s.is_empty());
    for slot in 1..=8 {
        let Some(model) = value(&format!("attachWorldModel{slot}")) else {
            continue;
        };
        if value(&format!("attachWorldModelTag{slot}")).is_some() {
            continue;
        }
        let Some(scene) = scene_for(model).map(str::trim) else {
            continue;
        };
        if scene.is_empty() || scene == body || parts.iter().any(|part| part.scene == scene) {
            continue;
        }
        let offset = |axis: char| {
            value(&format!("attachWorldModelOffset{axis}{slot}"))
                .unwrap_or("0")
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
        };
        let (Some(x), Some(y), Some(z)) = (offset('X'), offset('Y'), offset('Z')) else {
            continue;
        };
        parts.push(WeaponPickupPart {
            scene: scene.to_owned(),
            translation: [x, z, -y].map(|v| v * crate::assets::SOURCE_UNIT_METERS),
        });
    }
    parts
}

#[derive(Deserialize)]
struct SourceClip {
    frames: u32,
    fps: f32,
    looped: bool,
    notes: Vec<(String, f32)>,
}

// Base-only and older installs can lack specific player reload effects.
// Keep a fallback on the weapon's note only, never on arbitrary world sounds.
fn reload_note<'a>(audio: &crate::audio::AudioDefinition, clip: &str, alias: &'a str) -> &'a str {
    if matches!(
        alias,
        "fly_gear_reload_plr" | "fly_reload_cloth_med" | "fly_reload_cloth_sm"
    ) && (clip.contains("reload") || clip.contains("rechamber"))
        && !audio.aliases.contains_key(alias)
        && audio.aliases.contains_key("fly_cloth_plr")
    {
        return "fly_cloth_plr";
    }
    alias
}

fn player_dry_fire<'a>(
    audio: &crate::audio::AudioDefinition,
    weapon: &str,
    alias: &'a str,
) -> &'a str {
    let fallback = match alias {
        "wpn_crossbow_dryfire_plr" if weapon.starts_with("knife_ballistic_") => {
            "wpn_bal_knife_dryfire_plr"
        }
        "wpn_raygun_raise_deny_plr" | "dryfire_pistol_plr" if weapon.starts_with("ray_gun_") => {
            "wpn_generic_dryfire_plr"
        }
        _ => return alias,
    };
    if !audio.aliases.contains_key(alias) && audio.aliases.contains_key(fallback) {
        return fallback;
    }
    alias
}

impl SourceClip {
    fn apply(
        &self,
        animation: &mut AnimationDefinition,
        audio: &mut crate::audio::AudioDefinition,
        note_sounds: &BTreeMap<&str, &str>,
    ) -> Result<(), String> {
        if self.fps <= 0. || !self.fps.is_finite() || self.frames == 0 {
            return Err(format!(
                "Weapon source track {} has invalid timing",
                animation.id.0
            ));
        }
        animation.seconds = self.frames as f32 / self.fps;
        animation.looping = self.looped;
        animation.notifications = self
            .notes
            .iter()
            .map(|(event, seconds)| AnimationNotification {
                event: event.clone(),
                seconds: (seconds * self.fps).round() / self.fps,
            })
            .collect();
        let clip = animation.id.0.rsplit('.').next().unwrap_or_default();
        let timeline = self
            .notes
            .iter()
            .filter_map(|(note, seconds)| {
                let alias = note
                    .strip_prefix("sndnt#")
                    .or_else(|| note_sounds.get(note.as_str()).copied())?;
                Some(crate::audio::SoundNote {
                    seconds: (seconds * self.fps).round() / self.fps,
                    alias: reload_note(audio, clip, alias).into(),
                })
            })
            .collect();
        audio.timelines.insert(animation.id.0.clone(), timeline);
        Ok(())
    }
}
impl WeaponAnimation {
    pub(crate) fn equip_event(self) -> Option<&'static str> {
        match self {
            Self::Equip | Self::EquipEmpty | Self::QuickEquip => Some("equip"),
            Self::FirstEquip => Some("first_equip"),
            Self::Unequip | Self::UnequipEmpty => Some("unequip"),
            _ => None,
        }
    }
}

impl WeaponDefinition {
    pub(crate) fn bind_motion(&mut self, info: &BTreeMap<String, String>) -> Result<(), String> {
        let name = self.id.0.strip_prefix("weapon.").unwrap_or(&self.id.0);
        let text = |key: &str| info.get(key).filter(|v| !v.is_empty()).map(String::as_str);
        let number = |key: &str| -> Result<f32, String> {
            text(key)
                .unwrap_or("0")
                .parse::<f32>()
                .map_err(|_| format!("Weapon {name} has invalid {key}"))
        };
        let motion_number = |key: &str| -> Result<f32, String> {
            let value = text(key)
                .ok_or_else(|| format!("Weapon {name} lacks required motion value {key}"))?
                .parse::<f32>()
                .map_err(|_| format!("Weapon {name} has invalid motion value {key}"))?;
            if !value.is_finite() {
                return Err(format!("Weapon {name} has nonfinite motion value {key}"));
            }
            Ok(value)
        };
        let sway = |prefix: &str| -> Result<[f32; 6], String> {
            Ok([
                motion_number(&format!("{prefix}MaxAngle"))?,
                motion_number(&format!("{prefix}LerpSpeed"))?,
                motion_number(&format!("{prefix}PitchScale"))?,
                motion_number(&format!("{prefix}YawScale"))?,
                motion_number(&format!("{prefix}HorizScale"))?,
                motion_number(&format!("{prefix}VertScale"))?,
            ])
        };
        let fire_time = number("fireTime")?;
        if fire_time > 0. {
            self.fire_interval = fire_time;
        }
        self.mechanics.burst_delay = number("burstFireDelay")?;
        self.mechanics.intro_fire_shots = number("introFireLength")? as u32;
        self.mechanics.intro_fire_seconds = number("introFireTime")?;
        self.mechanics.last_fire_seconds = number("lastFireTime")?;
        if text("boltAction") == Some("1") {
            self.mechanics.rechamber = Some(super::content::Rechamber {
                seconds: number("rechamberTime")?,
                bolt_seconds: number("rechamberBoltTime")?,
                shots: (number("shotsBeforeRechamber")? as u32).max(1),
            });
        }
        self.mechanics.sprint_duration_scale = motion_number("sprintDurationScale")?;
        self.mechanics.spread = [
            motion_number("hipSpreadStandMin")?,
            motion_number("hipSpreadDuckedMin")?,
            motion_number("hipSpreadProneMin")?,
            motion_number("adsSpread")?,
        ];
        self.mechanics.hip_spread = Some(super::content::WeaponHipSpread {
            maximum: [
                motion_number("hipSpreadMax")?,
                motion_number("hipSpreadDuckedMax")?,
                motion_number("hipSpreadProneMax")?,
            ],
            decay: motion_number("hipSpreadDecayRate")?,
            fire_add: motion_number("hipSpreadFireAdd")?,
            turn_add: motion_number("hipSpreadTurnAdd")?,
            move_add: motion_number("hipSpreadMoveAdd")?,
            stance_decay: [
                motion_number("hipSpreadDuckedDecay")?,
                motion_number("hipSpreadProneDecay")?,
            ],
        });
        let kick = |prefix: &str| -> Result<super::content::KickProfile, String> {
            let value = |key: &str| motion_number(&format!("{prefix}{key}"));
            let range = |key: &str| -> Result<_, String> {
                Ok([value(&format!("{key}Min"))?, value(&format!("{key}Max"))?])
            };
            Ok(super::content::KickProfile {
                view_pitch: range("ViewKickPitch")?,
                view_yaw: range("ViewKickYaw")?,
                minimum: value("ViewKickMinMagnitude")?,
                center: value("ViewKickCenterSpeed")?,
                gun_pitch: range("GunKickPitch")?,
                gun_yaw: range("GunKickYaw")?,
                acceleration: value("GunKickAccel")?,
                speed_limit: value("GunKickSpeedMax")?,
                speed_decay: value("GunKickSpeedDecay")?,
                static_decay: value("GunKickStaticDecay")?,
                reduced_shots: value("GunKickReducedKickBullets")? as u32,
                reduced_scale: value("GunKickReducedKickPercent")? * 0.01,
            })
        };
        let vector = |prefix: &str, axes: [char; 3]| -> Result<_, String> {
            let [x, y, z] = axes.map(|axis| motion_number(&format!("{prefix}{axis}")));
            Ok([x?, y?, z?])
        };
        let offset = |prefix: &str| vector(prefix, ['F', 'R', 'U']);
        let movement = |prefix: &str, suffix: &str| -> Result<_, String> {
            Ok(super::content::WeaponMovement {
                offset: offset(&format!("{prefix}{suffix}"))?,
                angles: vector(&format!("{prefix}Rot"), ['P', 'Y', 'R'])?,
                minimum_speed: number(&format!("{prefix}MoveMinSpeed"))?,
            })
        };
        self.mechanics.view_motion = super::content::WeaponViewMotion {
            kick: [kick("hip")?, kick("ads")?],
            gun_limit: [motion_number("gunMaxPitch")?, motion_number("gunMaxYaw")?],
            center_stance: [
                motion_number("adsViewKickCenterDuckedScale")?,
                motion_number("adsViewKickCenterProneScale")?,
            ],
            movement: [
                movement("stand", "Move")?,
                movement("ducked", "Move")?,
                movement("prone", "Move")?,
            ],
            stance_offset: [offset("duckedOfs")?, offset("proneOfs")?],
            strafe: movement("strafe", "Move")?,
            sprint: movement("sprint", "Ofs")?,
            dive: movement("dtp", "Ofs")?,
            move_rate: [
                motion_number("posMoveRate")?,
                motion_number("posProneMoveRate")?,
            ],
            rotate_rate: [
                motion_number("posRotRate")?,
                motion_number("posProneRotRate")?,
            ],
            explosion_shake: [
                motion_number("explosionCameraShakeScale")?,
                motion_number("explosionCameraShakeDuration")? * 0.001,
                motion_number("explosionCameraShakeRadius")? * crate::assets::SOURCE_UNIT_METERS,
            ],
            sway: sway("sway")?,
            ads_sway: sway("adsSway")?,
            idle_amount: [
                motion_number("hipIdleAmount")?,
                motion_number("adsIdleAmount")?,
            ],
            idle_speed: [
                motion_number("hipIdleSpeed")?,
                motion_number("adsIdleSpeed")?,
            ],
            idle_stance: [
                motion_number("idleCrouchFactor")?,
                motion_number("idleProneFactor")?,
            ],
            sprint_bob: [motion_number("sprintBobH")?, motion_number("sprintBobV")?],
            dive_bob: [motion_number("dtpBobH")?, motion_number("dtpBobV")?],
            sprint_cycle: motion_number("sprintScale")?,
            dive_cycle: motion_number("dtpScale")?,
            ads_bob: motion_number("adsBobFactor")?,
            ads_view_bob: motion_number("adsViewBobMult")?,
        };
        Ok(())
    }

    pub(crate) fn equip_animation(
        &self,
        signal: crate::weapons::WeaponSignal,
        empty: bool,
    ) -> Option<WeaponAnimation> {
        use crate::weapons::WeaponSignal;
        use WeaponAnimation::*;
        let has = |action| self.animation_actions.contains_key(&action);
        Some(match signal {
            WeaponSignal::FirstEquip => FirstEquip,
            WeaponSignal::QuickEquip if has(QuickEquip) => QuickEquip,
            WeaponSignal::Equip if empty && has(EquipEmpty) => EquipEmpty,
            WeaponSignal::Equip | WeaponSignal::QuickEquip => Equip,
            WeaponSignal::Unequip if empty && has(UnequipEmpty) => UnequipEmpty,
            WeaponSignal::Unequip => Unequip,
            _ => return None,
        })
    }
}

fn canonical_clip(id: &mut ContentId) {
    if let Some((prefix, name)) = id.0.rsplit_once('.') {
        id.0 = format!("{prefix}.{}", name.to_ascii_lowercase());
    }
}

type Sources = BTreeMap<String, SourceWeapon>;

fn source_for<'a>(
    weapon: &WeaponDefinition,
    sources: &'a Sources,
) -> Result<Option<(&'a str, &'a SourceWeapon)>, String> {
    let id = weapon
        .id
        .0
        .strip_prefix("weapon.")
        .ok_or_else(|| format!("Invalid source weapon ID {}", weapon.id.0))?;
    Ok(sources
        .get_key_value(id)
        .map(|(name, data)| (name.as_str(), data)))
}

impl SourceWeapon {
    fn text(&self, key: &str) -> Option<&str> {
        self.info
            .get(key)
            .filter(|v| !v.is_empty())
            .map(String::as_str)
    }

    fn number(&self, name: &str, key: &str) -> Result<f32, String> {
        self.text(key)
            .unwrap_or("0")
            .parse::<f32>()
            .map_err(|_| format!("Weapon {name} has invalid {key}"))
    }
}

pub(super) fn survival(
    game: &GameDefinition,
    root: &Path,
) -> Result<Vec<WeaponDefinition>, String> {
    let (catalog, _) = load(game, root)?;
    Ok(catalog.weapons)
}

// Both simulations need the action names. They determine when a first or
// empty raise takes precedence over a weapon's standard draw time.
fn load(game: &GameDefinition, root: &Path) -> Result<(Catalog, Sources), String> {
    let mut catalog: Catalog = super::try_read(&root.join("weapons.json"))?;
    let facts: Sources = super::try_read(&root.join("source-weapons.json"))?;
    for presentation in &mut catalog.presentations {
        for clip in &mut presentation.animations {
            canonical_clip(clip);
        }
    }
    for animation in &mut catalog.animations {
        canonical_clip(&mut animation.id);
    }
    for weapon in &mut catalog.weapons {
        for clip in weapon.animation_actions.values_mut() {
            canonical_clip(clip);
        }
        if (weapon.throwable.is_some() || weapon.mine.is_some())
            && weapon.mechanics.projectile_clipmask == 0
        {
            return Err(format!(
                "Required source explosion clipmask absent for {}",
                weapon.id.0
            ));
        }
        let Some((name, source)) = source_for(weapon, &facts)? else {
            continue;
        };
        let text = |key: &str| source.text(key);
        let number = |key: &str| source.number(name, key);
        weapon.bind_motion(&source.info)?;
        // Older shared weapon definitions capped several genuine ADS modifiers
        // at 1.0. Preserve the source multiplier for both solo and co-op.
        if weapon.mechanics.ads_enabled
            && weapon.dual_weapon.is_none()
            && text("adsMoveSpeedScale").is_some()
        {
            let scale = number("adsMoveSpeedScale")?;
            if !scale.is_finite() || scale < 0. {
                return Err(format!("Weapon {name} has invalid adsMoveSpeedScale"));
            }
            weapon.mechanics.movement[1] = scale;
        }
        // The War Machine and its upgrade share a three-second fuse, but only
        // the unupgraded round ricochets instead of exploding on impact.
        if text("weaponClass") == Some("grenade") && text("forceBounce") == Some("1") {
            use super::content::{LauncherImpact, LauncherSurface};
            weapon.mechanics.projectile_lifetime = number("fuseTime")?;
            weapon.mechanics.launcher = Some(if text("projImpactExplode") == Some("1") {
                LauncherImpact::Explode
            } else {
                let prefix = text("bounceSound")
                    .filter(|name| game.audio.aliases.contains_key(&format!("{name}_default")))
                    .unwrap_or("wpn_grenade_bounce");
                let mut surfaces = BTreeMap::new();
                for key in source.info.keys() {
                    let Some(material) = key
                        .strip_prefix("parallel")
                        .and_then(|s| s.strip_suffix("Bounce"))
                    else {
                        continue;
                    };
                    let surface = material.to_ascii_lowercase();
                    let sound = game.audio.surface_alias(prefix, &surface);
                    surfaces.insert(
                        surface,
                        LauncherSurface {
                            tangent: number(key)?,
                            normal: number(&format!("perpendicular{material}Bounce"))?,
                            sound,
                        },
                    );
                }
                if !surfaces.contains_key("default") {
                    return Err(format!("Missing surface response for {name}"));
                }
                LauncherImpact::Bounce(surfaces)
            });
        } else if text("weaponClass") == Some("grenade") && text("projImpactExplode") == Some("1") {
            let distance = number("projectileActivateDist")? * crate::assets::SOURCE_UNIT_METERS;
            if distance > 0. {
                let cue = |key: &str| {
                    text(key)
                        .map(str::to_owned)
                        .ok_or_else(|| format!("Weapon {name} lacks required {key}"))
                };
                weapon.mechanics.launcher = Some(super::content::LauncherImpact::ArmAfter {
                    distance,
                    effect: cue("projDudEffect")?,
                    sound: cue("projDudSound")?,
                });
            }
        }
        if let Some(throwable) = &mut weapon.throwable {
            throwable.speed = number("projectileSpeed")? * crate::assets::SOURCE_UNIT_METERS;
            throwable.up_speed = number("projectileSpeedUp")? * crate::assets::SOURCE_UNIT_METERS;
            throwable.relative_up_speed =
                number("projectileSpeedRelativeUp")? * crate::assets::SOURCE_UNIT_METERS;
            throwable.rotating = text("rotate") == Some("1");
            if text("isRollingGrenade") == Some("1") && throwable.native_launch.is_none() {
                throwable.native_launch = Some(crate::equipment::GrenadeLaunch::rolling(
                    throwable.rotating,
                    text("keepRolling") == Some("1"),
                ));
            }
        }
        // These T6 impact types have no equivalent in the Origins weapon templates.
        match text("impactType") {
            Some("rocket_explode") => weapon.mechanics.impact_type = 9,
            Some("bolt") => weapon.mechanics.impact_type = 14,
            _ => {}
        }
        let Some(id) = &weapon.presentation else {
            continue;
        };
        let presentation = catalog
            .presentations
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| format!("Missing weapon presentation {}", id.0))?;
        presentation.scene = Some(source.scene.clone());
        let prefix = weapon
            .animation_actions
            .get(&WeaponAnimation::Idle)
            .and_then(|id| id.0.rsplit_once('.').map(|(prefix, _)| prefix.to_owned()))
            .unwrap_or_else(|| {
                format!("animation.{}", id.0.strip_prefix("actor.").unwrap_or(&id.0))
            });
        for (action, key) in [
            (WeaponAnimation::Idle, "idleAnimLeft"),
            (WeaponAnimation::IdleEmpty, "emptyIdleAnimLeft"),
            (WeaponAnimation::Fire, "fireAnimLeft"),
            (WeaponAnimation::LastShot, "lastShotAnimLeft"),
            (WeaponAnimation::Reload, "reloadAnimLeft"),
            (WeaponAnimation::ReloadEmpty, "reloadEmptyAnimLeft"),
            (WeaponAnimation::AdsEnter, "adsUpAnim"),
            (WeaponAnimation::AdsLeave, "adsDownAnim"),
            (WeaponAnimation::FireIntro, "fireIntroAnim"),
            (WeaponAnimation::AdsFireIntro, "adsFireIntroAnim"),
            (WeaponAnimation::FirstEquip, "firstRaiseAnim"),
            (WeaponAnimation::EquipEmpty, "emptyRaiseAnim"),
            (WeaponAnimation::QuickEquip, "quickRaiseAnim"),
            (WeaponAnimation::UnequipEmpty, "emptyDropAnim"),
            (WeaponAnimation::HoldFire, "holdFireAnim"),
            (WeaponAnimation::SprintEnterEmpty, "sprintInEmptyAnim"),
            (WeaponAnimation::SprintLoopEmpty, "sprintLoopEmptyAnim"),
            (WeaponAnimation::SprintLeaveEmpty, "sprintOutEmptyAnim"),
        ] {
            let Some(name) = text(key).map(str::to_lowercase) else {
                continue;
            };
            let clip_id = ContentId(format!("{prefix}.{name}"));
            weapon.animation_actions.insert(action, clip_id.clone());
            if !catalog.animations.iter().any(|a| a.id == clip_id) {
                catalog.animations.push(AnimationDefinition {
                    id: clip_id.clone(),
                    path: String::new(),
                    skeleton: id.clone(),
                    seconds: 0.,
                    looping: false,
                    notifications: Vec::new(),
                    root_motion: None,
                });
                presentation.animations.push(clip_id);
            }
        }
        if text("adsUpAnim").is_some() && text("adsDownAnim").is_some() {
            weapon.mechanics.native_ads_pitch = Some(number("adsAimPitch")?);
        }
        weapon.mechanics.no_ads_auto_reload = text("noADSAutoReload") == Some("1");
        weapon.mechanics.first_equip_seconds = number("firstRaiseTime")?;
        weapon.mechanics.quick_equip_seconds = number("quickRaiseTime")?;
        weapon.mechanics.empty_equip_seconds = number("emptyRaiseTime")?;
        weapon.mechanics.empty_unequip_seconds = number("emptyDropTime")?;
    }
    Ok((catalog, facts))
}

pub(super) fn bind(game: &mut GameDefinition, root: &Path) -> Result<(), String> {
    let (mut catalog, facts) = load(game, root)?;
    let hands: BTreeMap<String, BTreeMap<String, String>> =
        super::try_read(&root.join("source-hands.json"))?;
    let hands = hands
        .get(game.map.characters()[0])
        .ok_or_else(|| format!("{} hand clip bindings missing", game.map.title()))?;
    let tracks: BTreeMap<String, SourceClip> =
        super::try_read(&root.join("source-viewmodel-clips.json"))?;
    for animation in &mut catalog.animations {
        let name = animation.id.0.rsplit('.').next().unwrap();
        if let Some(track) = tracks.get(name) {
            track.apply(animation, &mut game.audio, &BTreeMap::new())?;
        }
    }
    for weapon in &mut catalog.weapons {
        let Some((name, source)) = source_for(weapon, &facts)? else {
            continue;
        };
        weapon.model_parts = source.parts.clone();
        let required_parts = (1..=8)
            .filter(|index| {
                source
                    .info
                    .get(&format!("attachViewModel{index}"))
                    .is_some_and(|model| !model.is_empty())
            })
            .count();
        if weapon.model_parts.len() != required_parts {
            return Err(format!(
                "Weapon {name} requires {required_parts} source model pieces; refresh the weapon piece export"
            ));
        }
        let text = |key: &str| source.text(key);
        let number = |key: &str| source.number(name, key);
        if name.starts_with("staff_") {
            for slot in 1..=8 {
                if let Some(model) = text(&format!("attachWorldModel{slot}"))
                    && let Some(tag) = text(&format!("attachWorldModelTag{slot}"))
                {
                    weapon.world_parts.push((tag.into(), model.into()));
                }
            }
        } else if let Some(pickup) = &weapon.pickup
            && let Some(body) = catalog
                .presentations
                .iter()
                .find(|p| p.id == *pickup)
                .and_then(|p| p.scene.as_deref())
        {
            weapon.pickup_parts = pickup_parts(&source.info, body, |model| {
                crate::assets::native_scene(game, model).map(String::as_str)
            });
        }
        if let Some(shader) = text("adsOverlayShader") {
            weapon
                .attachments
                .entry("defaultattachment".into())
                .or_default()
                .ads_overlay = Some(ContentId(format!("ui.{shader}")));
        }
        if let Some(tags) = text("hideTags") {
            weapon
                .attachments
                .entry("defaultattachment".into())
                .or_default()
                .hide_tags = tags.split_whitespace().map(str::to_owned).collect();
        }
        // Ray and staff bolts use single-triangle tag models to carry their trail FX.
        let projectile_scene = if weapon.mechanics.delivery
            == super::content::WeaponDelivery::Projectile
            && let Some(model) = text("projectileModel")
            && !matches!(model, "tag_flash" | "tag_flash_none")
        {
            Some(
                crate::assets::native_scene(game, model)
                    .ok_or_else(|| format!("Missing projectile model {model} for {name}"))?
                    .clone(),
            )
        } else {
            None
        };
        weapon.effects = super::content::WeaponEffects {
            flash: text("viewFlashEffect").map(str::to_owned),
            shell: text("viewShellEjectEffect").map(str::to_owned),
            last_shell: text("viewLastShotEjectEffect").map(str::to_owned),
            flash_offset: [
                number("viewFlashOffsetF")?,
                number("viewFlashOffsetR")?,
                number("viewFlashOffsetU")?,
            ],
            shell_offset: [
                number("viewShellEjectOffsetF")?,
                number("viewShellEjectOffsetR")?,
                number("viewShellEjectOffsetU")?,
            ],
            shell_rotation: [
                number("viewShellEjectRotationP")?,
                number("viewShellEjectRotationY")?,
                number("viewShellEjectRotationR")?,
            ],
            alternate_flash: text("useAltTagFlash") == Some("1"),
            tracer: text("tracerType").map(str::to_owned),
            projectile_scene,
            projectile_flesh: text("projExplosionEffect2").map(str::to_owned),
            melee_swipe: text("meleeSwipeEffect").map(str::to_owned),
            melee: text("meleeImpactEffect").map(str::to_owned),
            melee_no_blood: text("meleeImpactNoBloodEffect").map(str::to_owned),
        };
        let Some(id) = &weapon.presentation else {
            continue;
        };
        let melee = match name {
            "tomb_shield_zm" => Some("fly_riotshield_zm_swing"),
            "one_inch_punch_fire_zm" => Some("wpn_one_inch_punch_fire_plr"),
            "one_inch_punch_air_zm" => Some("wpn_one_inch_punch_air_plr"),
            "one_inch_punch_ice_zm" => Some("wpn_one_inch_punch_ice_plr"),
            "one_inch_punch_lightning_zm" => Some("wpn_one_inch_punch_lightning_plr"),
            "one_inch_punch_zm" | "one_inch_punch_upgraded_zm" => Some("wpn_one_inch_punch_plr"),
            name if name.starts_with("staff_") && name.contains("melee") => {
                Some("zmb_melee_staff_upgraded_plr")
            }
            "knife_zm" => Some("zmb_melee_whoosh_plr"),
            _ => text("meleeSwipeSoundPlayer"),
        };
        let shot = text("fireSoundPlayer");
        let family = match name.split('_').next().unwrap_or(name) {
            "c96" => "1911",
            "mp44" => "ak47",
            "thompson" => "tommy",
            "fivesevendw" | "fivesevenlh" => "fiveseven",
            "870mcs" | "ksg" | "srm1216" => "shotgun",
            family => family,
        };
        let raise = format!("wpn_{family}_raise_plr");
        let first_raise = format!("wpn_{family}_1straise_plr");
        let equip = |key, specific: &str, alternate: &str| {
            let declared = text(key);
            match declared {
                Some("fly_generic_raise_plr" | "fly_generic_first_raise_plr") => game
                    .audio
                    .aliases
                    .get_key_value(specific)
                    .or_else(|| game.audio.aliases.get_key_value(alternate))
                    .map(|(name, _)| name.as_str())
                    .or(declared),
                Some("wpn_raygun_foley") => Some("wpn_weap_raise_plr"),
                None if name.starts_with("raygun_mark2_") => Some("wpn_weap_raise_plr"),
                _ => declared,
            }
        };
        let equipped = equip("raiseSoundPlayer", &raise, &first_raise);
        let first = equip("firstRaiseSoundPlayer", &first_raise, &raise).or(equipped);
        let reload = text("reloadSoundPlayer");
        let world = |field| text(field).filter(|alias| game.audio.aliases.contains_key(*alias));
        let world_shot = world("fireSound");
        let explosion = match text("projExplosionSound") {
            // The regular Ray Gun plays its impact sound from the effect itself.
            Some("weap_rgun_exp") if name == "ray_gun_zm" => None,
            Some("weap_rgun_exp") => Some("wpn_rgun_exp"),
            Some("wpn_humangun_proj_explode") => Some("wpn_slipgun_explode"),
            None if weapon.mechanics.impact_type == 9 => Some("wpn_rocket_explode"),
            declared => declared,
        };
        for (event, alias) in [
            ("shot", shot),
            (
                "explode",
                explosion.filter(|alias| game.audio.aliases.contains_key(*alias)),
            ),
            ("last_shot", text("lastShotSoundPlayer").or(shot)),
            ("start_fire", text("startFireSoundPlayer")),
            ("shot_world", world_shot),
            ("last_shot_world", world("lastShotSound").or(world_shot)),
            ("dry_fire_world", world("emptyFireSound")),
            ("zoom", text("adsZoomSound")),
            (
                "dry_fire",
                text("emptyFireSoundPlayer").map(|alias| player_dry_fire(&game.audio, name, alias)),
            ),
            ("equip", equipped),
            ("first_equip", first),
            ("unequip", text("putawaySoundPlayer")),
            ("ads_enter", text("adsRaiseSoundPlayer")),
            ("ads_leave", text("adsLowerSoundPlayer")),
            ("prime", text("pullbackSoundPlayer")),
            ("melee", melee),
            ("hit", text("meleeHitSound")),
            ("purchase", text("pickupSoundPlayer")),
            ("ammo", text("ammoPickupSoundPlayer")),
            ("reload", reload),
            ("reload_empty", text("reloadEmptySoundPlayer").or(reload)),
        ] {
            let Some(alias) = alias else { continue };
            let alias = match alias {
                _ if game.audio.aliases.contains_key(alias) => alias,
                "wpn_waterstaff1straise_plr"
                | "wpn_airstaff_1straise_plr"
                | "wpn_tesla_1straise_plr" => "wpn_waterstaff_1straise_plr",
                "wpn_airstaff_raise_plr" | "wpn_tesla_raise_plr" => "wpn_waterstaff_raise_plr",
                "wpn_airstaff_pickup_plr" | "wpn_tesla_pickup_plr" => "wpn_waterstaff_pickup_plr",
                "dryfire_rifle_plr" if name.starts_with("staff_") => "wpn_waterstaff_dryfire_plr",
                "dryfire_rifle_plr" => "wpn_generic_dryfire_plr",
                "gear_player" => "fly_gear_reload_plr",
                "weap_pickup_plr" => "wpn_weap_pickup_plr",
                "weap_raise_plr" => "wpn_weap_raise_plr",
                "tesla_foley" => "wpn_weap_putaway_plr",
                _ => alias,
            };
            game.audio
                .bindings
                .insert(format!("{}.{event}", weapon.id.0), alias.into());
        }
        let note_sounds: BTreeMap<_, _> = text("notetrackSoundMap")
            .unwrap_or("")
            .lines()
            .filter_map(|line| {
                let mut tokens = line.split_whitespace();
                Some((tokens.next()?, tokens.next()?))
            })
            .collect();
        for animation in catalog
            .animations
            .iter_mut()
            .filter(|animation| &animation.skeleton == id)
        {
            let name = animation
                .id
                .0
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_lowercase();
            animation.path = source
                .clip_bindings
                .get(&name)
                .or_else(|| hands.get(&name))
                .cloned()
                .ok_or_else(|| {
                    format!("Required exported weapon animation {name} has no exact asset binding")
                })?;
            if let Some(track) = tracks.get(&name) {
                track.apply(animation, &mut game.audio, &note_sounds)?;
            } else if name.starts_with("viewmodel_") {
                return Err(format!("Required weapon source track {name}"));
            }
        }
    }
    game.content.weapons = catalog.weapons;
    game.content.presentations.extend(catalog.presentations);
    game.content.animations.extend(catalog.animations);
    game.content.ui_assets.extend(catalog.ui_assets);
    game.content
        .localized_strings
        .extend(catalog.localized_strings);
    game.content.definitions.extend(catalog.definitions);
    Ok(())
}

#[test]
fn reload_and_dry_fire_fallbacks_are_scoped_and_prefer_installed_effects() {
    let mut audio = crate::audio::AudioDefinition::default();
    let cloth = "fly_reload_cloth_sm";
    let crossbow = "wpn_crossbow_dryfire_plr";
    let blade = "knife_ballistic_bowie_upgraded_zm";
    let ray = "wpn_raygun_raise_deny_plr";
    assert_eq!(reload_note(&audio, "reload", cloth), cloth);
    assert_eq!(player_dry_fire(&audio, blade, crossbow), crossbow);
    for alias in [
        "fly_cloth_plr",
        "wpn_bal_knife_dryfire_plr",
        "wpn_generic_dryfire_plr",
    ] {
        audio
            .aliases
            .insert(alias.into(), crate::audio::Alias { native: vec![] });
    }
    for requested in [cloth, "fly_gear_reload_plr", "fly_reload_cloth_med"] {
        assert_eq!(
            reload_note(&audio, "viewmodel_reload_empty", requested),
            "fly_cloth_plr"
        );
        assert_eq!(reload_note(&audio, "viewmodel_idle", requested), requested);
    }
    assert_eq!(
        player_dry_fire(&audio, blade, crossbow),
        "wpn_bal_knife_dryfire_plr"
    );
    assert_eq!(player_dry_fire(&audio, "crossbow_zm", crossbow), crossbow);
    for requested in [ray, "dryfire_pistol_plr"] {
        assert_eq!(
            player_dry_fire(&audio, "ray_gun_zm", requested),
            "wpn_generic_dryfire_plr"
        );
        assert_eq!(player_dry_fire(&audio, "m1911_zm", requested), requested);
    }
    for requested in [cloth, crossbow, ray] {
        audio
            .aliases
            .insert(requested.into(), crate::audio::Alias { native: vec![] });
    }
    assert_eq!(reload_note(&audio, "reload", cloth), cloth);
    assert_eq!(player_dry_fire(&audio, blade, crossbow), crossbow);
    assert_eq!(player_dry_fire(&audio, "ray_gun_zm", ray), ray);
}

#[test]
fn zombies_source_timing_and_motion_survive_weapon_binding() {
    use serde_json::json;
    use std::fs;

    let mut game = crate::test_support::GAME.clone();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let write = |file: &str, data: serde_json::Value| {
        fs::write(root.join(file), serde_json::to_vec(&data).unwrap()).unwrap();
    };
    write(
        "weapons.json",
        json!({
            "weapons": [{"id": "weapon.dsr50_zm", "name": "DSR 50", "category": "bullet",
                         "damage": 100, "magazine": 4, "reserve": 48, "fire_interval": 1.0,
                         "reload_seconds": 3.0, "presentation": "actor.dsr50"}],
            "presentations": [{"id": "actor.dsr50", "animations": [], "sounds": []}],
            "animations": [], "ui_assets": [], "definitions": [],
            "localized_strings": []
        }),
    );
    let mut info = BTreeMap::new();
    let mut keys = |prefix: &str, names: &str| {
        for name in names.split_whitespace() {
            info.insert(format!("{prefix}{name}"), "1");
        }
    };
    keys(
        "",
        "sprintDurationScale hipSpreadStandMin hipSpreadDuckedMin hipSpreadProneMin adsSpread
        hipSpreadMax hipSpreadDuckedMax hipSpreadProneMax hipSpreadDecayRate hipSpreadFireAdd
        hipSpreadTurnAdd hipSpreadMoveAdd hipSpreadDuckedDecay hipSpreadProneDecay
        gunMaxPitch gunMaxYaw adsViewKickCenterDuckedScale adsViewKickCenterProneScale
        posMoveRate posProneMoveRate posRotRate posProneRotRate explosionCameraShakeScale
        explosionCameraShakeDuration explosionCameraShakeRadius hipIdleAmount adsIdleAmount
        hipIdleSpeed adsIdleSpeed idleCrouchFactor idleProneFactor sprintBobH sprintBobV dtpBobH
        dtpBobV sprintScale dtpScale adsBobFactor adsViewBobMult",
    );
    for prefix in ["sway", "adsSway"] {
        keys(
            prefix,
            "MaxAngle LerpSpeed PitchScale YawScale HorizScale VertScale",
        );
    }
    for prefix in ["hip", "ads"] {
        keys(
            prefix,
            "ViewKickPitchMin ViewKickPitchMax ViewKickYawMin ViewKickYawMax
            ViewKickMinMagnitude ViewKickCenterSpeed GunKickPitchMin GunKickPitchMax GunKickYawMin
            GunKickYawMax GunKickAccel GunKickSpeedMax GunKickSpeedDecay GunKickStaticDecay
            GunKickReducedKickBullets GunKickReducedKickPercent",
        );
    }
    for prefix in ["stand", "ducked", "prone", "strafe", "sprint", "dtp"] {
        keys(prefix, "MoveF MoveR MoveU OfsF OfsR OfsU RotP RotY RotR");
    }
    for (key, value) in [
        ("fireTime", "0.4"),
        ("fireSound", "test_npc_report"),
        ("lastShotSound", "test_absent_npc_tail"),
        ("emptyFireSound", "test_npc_empty"),
        ("fireSoundPlayer", "test_player_report"),
        ("firstRaiseAnim", "DSR_RAISE"),
        ("firstRaiseTime", "0.75"),
        ("boltAction", "1"),
        ("rechamberTime", "1.1"),
        ("rechamberBoltTime", "0.7"),
        ("adsGunKickReducedKickPercent", "75"),
        ("adsMoveSpeedScale", "2"),
        ("hipSpreadProneMin", "2.5"),
        ("adsSwayPitchScale", "-2"),
        ("explosionCameraShakeDuration", "500"),
        ("explosionCameraShakeRadius", "100"),
    ] {
        info.insert(key.to_owned(), value);
    }
    let source = |info: &BTreeMap<String, &str>| {
        write(
            "source-weapons.json",
            json!({"dsr50_zm": {"info": info, "scene": "", "clip_bindings": {}}}),
        )
    };
    source(&info);
    // The headless host needs draw times without hands, tracks or sound assets.
    let server = survival(&game, &root).unwrap();
    assert_eq!(server[0].mechanics.first_equip_seconds, 0.75);
    assert_eq!(server[0].mechanics.movement[1], 2.);
    assert!(
        server[0]
            .animation_actions
            .contains_key(&WeaponAnimation::FirstEquip)
    );
    write(
        "source-hands.json",
        json!({(game.map.characters()[0]): {"dsr_raise": "raise.clip"}}),
    );
    write("source-viewmodel-clips.json", json!({}));
    for alias in ["test_npc_report", "test_npc_empty", "test_player_report"] {
        game.audio
            .aliases
            .insert(alias.into(), crate::audio::Alias { native: vec![] });
    }
    bind(&mut game, &root).unwrap();
    for (event, expected) in [
        ("shot_world", "test_npc_report"),
        ("last_shot_world", "test_npc_report"),
        ("dry_fire_world", "test_npc_empty"),
        ("shot", "test_player_report"),
    ] {
        assert_eq!(
            game.audio.bindings[&format!("weapon.dsr50_zm.{event}")],
            expected
        );
    }
    let gun = &game.content.weapons[0];
    assert_eq!(gun.animation_actions, server[0].animation_actions);
    assert_eq!(gun.mechanics.movement, server[0].mechanics.movement);
    assert_eq!(
        gun.mechanics.first_equip_seconds,
        server[0].mechanics.first_equip_seconds
    );
    assert_eq!(gun.fire_interval, server[0].fire_interval);
    let raise = &gun.animation_actions[&WeaponAnimation::FirstEquip];
    assert!(
        game.content
            .animations
            .iter()
            .any(|a| a.id == *raise && a.path == "raise.clip")
    );
    assert_eq!(gun.fire_interval, 0.4);
    let cycle = gun.mechanics.rechamber.unwrap();
    assert_eq!(
        (cycle.seconds, cycle.bolt_seconds, cycle.shots),
        (1.1, 0.7, 1)
    );
    assert_eq!(gun.mechanics.spread, [1., 1., 2.5, 1.]);
    let motion = &gun.mechanics.view_motion;
    assert_eq!(motion.kick[1].reduced_scale, 0.75);
    assert_eq!(motion.ads_sway[2], -2.);
    assert_eq!(
        motion.explosion_shake,
        [1., 0.5, 100. * crate::assets::SOURCE_UNIT_METERS]
    );
    info.insert("adsSwayPitchScale".into(), "NaN");
    source(&info);
    assert!(
        bind(&mut game, &root)
            .unwrap_err()
            .contains("nonfinite motion value adsSwayPitchScale")
    );
    info.remove("adsSwayPitchScale");
    source(&info);
    assert!(
        bind(&mut game, &root)
            .unwrap_err()
            .contains("lacks required motion value adsSwayPitchScale")
    );
}

#[test]
fn pickup_parts_preserve_the_dsr_scope_and_magazine_in_weapon_space() {
    let info = BTreeMap::from([
        ("attachWorldModel1".into(), "scope".into()),
        ("attachWorldModelOffsetX1".into(), "-6.337".into()),
        ("attachWorldModelOffsetZ1".into(), "0.609".into()),
        ("attachWorldModel2".into(), "body".into()),
        ("attachWorldModel3".into(), "alias".into()),
        ("attachWorldModel4".into(), "empty".into()),
        ("attachWorldModel5".into(), "tagged".into()),
        ("attachWorldModelTag5".into(), "socket".into()),
        ("attachWorldModel6".into(), "missing".into()),
        ("attachWorldModel7".into(), "magazine".into()),
        ("attachWorldModelTag7".into(), String::new()),
        ("attachWorldModelOffsetX7".into(), "-16.437".into()),
        ("attachWorldModelOffsetZ7".into(), "-2.213".into()),
    ]);
    let parts = pickup_parts(&info, "body.glb", |name| match name {
        "scope" | "alias" => Some("scope.glb"),
        "body" => Some("body.glb"),
        "magazine" => Some("magazine.glb"),
        "tagged" => Some("tagged.glb"),
        "empty" => Some("  "),
        _ => None,
    });
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].scene, "scope.glb");
    assert_eq!(parts[1].scene, "magazine.glb");
    let unit = crate::assets::SOURCE_UNIT_METERS;
    assert_eq!(parts[0].translation, [-6.337 * unit, 0.609 * unit, 0.]);
    assert_eq!(parts[1].translation, [-16.437 * unit, -2.213 * unit, 0.]);
}

#[test]
fn pickup_offsets_convert_the_side_axis_and_ignore_invalid_parts() {
    let info = BTreeMap::from([
        ("attachWorldModel1".into(), "invalid".into()),
        ("attachWorldModelOffsetY1".into(), "NaN".into()),
        ("attachWorldModel7".into(), "magazine".into()),
        ("attachWorldModelOffsetY7".into(), "0.015".into()),
    ]);
    let parts = pickup_parts(&info, "body.glb", |_| Some("magazine.glb"));
    assert_eq!(parts.len(), 1);
    assert_eq!(
        parts[0].translation,
        [0., 0., -0.015 * crate::assets::SOURCE_UNIT_METERS]
    );
}
