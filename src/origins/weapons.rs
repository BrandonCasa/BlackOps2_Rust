use super::{
    AnimationDefinition, AnimationNotification, ContentId, GameDefinition, LocalizedString,
    PresentationDefinition, UiAsset, WeaponAnimation, WeaponDefinition,
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};
#[derive(Deserialize)]
struct Catalog {
    weapons: Vec<WeaponDefinition>,
    presentations: Vec<PresentationDefinition>,
    animations: Vec<AnimationDefinition>,
    ui_assets: Vec<UiAsset>,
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
#[derive(Deserialize)]
struct SourceClip {
    frames: u32,
    fps: f32,
    looped: bool,
    notes: Vec<(String, f32)>,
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
        audio.timelines.insert(
            animation.id.0.clone(),
            self.notes
                .iter()
                .filter_map(|(note, seconds)| {
                    let alias = note
                        .strip_prefix("sndnt#")
                        .or_else(|| note_sounds.get(note.as_str()).copied())?;
                    Some(crate::audio::SoundNote {
                        seconds: (seconds * self.fps).round() / self.fps,
                        alias: alias.into(),
                    })
                })
                .collect(),
        );
        Ok(())
    }
}
fn canonical_clip(id: &mut ContentId) {
    if let Some((prefix, name)) = id.0.rsplit_once('.') {
        id.0 = format!("{prefix}.{}", name.to_ascii_lowercase());
    }
}
pub(crate) fn bind(game: &mut GameDefinition, root: &Path) -> Result<(), String> {
    let mut catalog: Catalog = super::read(&root.join("weapons.json"));
    let file = root.join("source-weapons.json");
    let facts: BTreeMap<String, SourceWeapon> =
        serde_json::from_slice(&std::fs::read(&file).map_err(|error| {
            format!(
                "Required weapon source bindings {}: {error}",
                file.display()
            )
        })?)
        .map_err(|error| format!("Invalid weapon source bindings: {error}"))?;
    let file = root.join("source-hands.json");
    let hands: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_slice(&std::fs::read(&file).map_err(|error| {
            format!("Required hands source bindings {}: {error}", file.display())
        })?)
        .map_err(|error| format!("Invalid hands source bindings: {error}"))?;
    let hands = hands
        .get("dempsey")
        .ok_or("Required named Dempsey source hand clip bindings absent")?;
    let tracks: BTreeMap<String, SourceClip> =
        super::read(&root.join("source-viewmodel-clips.json"));
    for weapon in &mut catalog.weapons {
        for clip in weapon.animation_actions.values_mut() {
            canonical_clip(clip);
        }
    }
    for presentation in &mut catalog.presentations {
        for clip in &mut presentation.animations {
            canonical_clip(clip);
        }
    }
    for animation in &mut catalog.animations {
        canonical_clip(&mut animation.id);
        let name = animation.id.0.rsplit('.').next().unwrap();
        if let Some(track) = tracks.get(name) {
            track.apply(animation, &mut game.audio, &BTreeMap::new())?;
        }
    }
    for weapon in &mut catalog.weapons {
        if (weapon.throwable.is_some() || weapon.mine.is_some())
            && weapon.mechanics.projectile_clipmask == 0
        {
            return Err(format!(
                "Required source explosion clipmask absent for {}",
                weapon.id.0
            ));
        }
        let name = weapon
            .id
            .0
            .strip_prefix("weapon.")
            .ok_or_else(|| format!("Invalid source weapon ID {}", weapon.id.0))?;
        let Some(source) = facts.get(name) else {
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
        let text = |key: &str| {
            source
                .info
                .get(key)
                .filter(|v| !v.is_empty())
                .map(String::as_str)
        };
        if name.starts_with("staff_") {
            for slot in 1..=8 {
                if let Some(model) = text(&format!("attachWorldModel{slot}"))
                    && let Some(tag) = text(&format!("attachWorldModelTag{slot}"))
                {
                    weapon.world_parts.push((tag.into(), model.into()));
                }
            }
        }
        if let Some(tags) = text("hideTags") {
            weapon
                .attachments
                .entry("defaultattachment".into())
                .or_default()
                .hide_tags = tags.split_whitespace().map(str::to_owned).collect();
        }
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
            weapon.fire_interval = fire_time;
        }
        weapon.mechanics.burst_delay = number("burstFireDelay")?;
        weapon.mechanics.intro_fire_shots = number("introFireLength")? as u32;
        weapon.mechanics.intro_fire_seconds = number("introFireTime")?;
        weapon.mechanics.last_fire_seconds = number("lastFireTime")?;
        if text("boltAction") == Some("1") {
            weapon.mechanics.rechamber = Some(super::content::Rechamber {
                seconds: number("rechamberTime")?,
                bolt_seconds: number("rechamberBoltTime")?,
                shots: (number("shotsBeforeRechamber")? as u32).max(1),
            });
        }
        weapon.mechanics.sprint_duration_scale = motion_number("sprintDurationScale")?;
        weapon.mechanics.spread = [
            motion_number("hipSpreadStandMin")?,
            motion_number("hipSpreadDuckedMin")?,
            motion_number("hipSpreadProneMin")?,
            motion_number("adsSpread")?,
        ];
        weapon.mechanics.hip_spread = Some(super::content::WeaponHipSpread {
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
        weapon.mechanics.view_motion = super::content::WeaponViewMotion {
            scoped_ads: text("adsOverlayReticle").is_some_and(|value| value != "none"),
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
        if let Some(throwable) = &mut weapon.throwable {
            throwable.speed = number("projectileSpeed")? * crate::assets::SOURCE_UNIT_METERS;
            throwable.up_speed = number("projectileSpeedUp")? * crate::assets::SOURCE_UNIT_METERS;
            throwable.relative_up_speed =
                number("projectileSpeedRelativeUp")? * crate::assets::SOURCE_UNIT_METERS;
            throwable.rotating = text("rotate") == Some("1");
        }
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
            melee_swipe: text("meleeSwipeEffect").map(str::to_owned),
            melee: text("meleeImpactEffect").map(str::to_owned),
            melee_no_blood: text("meleeImpactNoBloodEffect").map(str::to_owned),
        };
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
        let player_sound = |key| {
            let alias = text(key)?;
            if game.audio.aliases.contains_key(alias) {
                return Some(alias);
            }
            Some(match alias {
                "wpn_waterstaff1straise_plr" | "wpn_airstaff_1straise_plr"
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
            })
        };
        for (event, key) in [
            ("shot", "fireSoundPlayer"),
            ("start_fire", "startFireSoundPlayer"),
            ("zoom", "adsZoomSound"),
            ("dry_fire", "emptyFireSoundPlayer"),
            ("equip", "raiseSoundPlayer"),
            ("first_equip", "firstRaiseSoundPlayer"),
            ("unequip", "putawaySoundPlayer"),
            ("ads_enter", "adsRaiseSoundPlayer"),
            ("ads_leave", "adsLowerSoundPlayer"),
            ("prime", "pullbackSoundPlayer"),
            ("melee", "meleeSwipeSoundPlayer"),
            ("hit", "meleeHitSound"),
            ("purchase", "pickupSoundPlayer"),
            ("ammo", "ammoPickupSoundPlayer"),
            ("reload", "reloadSoundPlayer"),
        ] {
            if let Some(alias) = player_sound(key) {
                game.audio
                    .bindings
                    .insert(format!("{}.{}", weapon.id.0, event), alias.into());
            }
        }
        if let Some(alias) = text("lastShotSoundPlayer").or_else(|| text("fireSoundPlayer")) {
            game.audio
                .bindings
                .insert(format!("{}.last_shot", weapon.id.0), alias.into());
        }
        if let Some(alias) =
            player_sound("reloadEmptySoundPlayer").or_else(|| player_sound("reloadSoundPlayer"))
        {
            game.audio
                .bindings
                .insert(format!("{}.reload_empty", weapon.id.0), alias.into());
        }
        let melee = match name {
            "tomb_shield_zm" => Some("fly_riotshield_zm_swing".to_owned()),
            "one_inch_punch_fire_zm" => Some("wpn_one_inch_punch_fire_plr".into()),
            "one_inch_punch_air_zm" => Some("wpn_one_inch_punch_air_plr".into()),
            "one_inch_punch_ice_zm" => Some("wpn_one_inch_punch_ice_plr".into()),
            "one_inch_punch_lightning_zm" => Some("wpn_one_inch_punch_lightning_plr".into()),
            "one_inch_punch_zm" | "one_inch_punch_upgraded_zm" => {
                Some("wpn_one_inch_punch_plr".into())
            }
            name if name.starts_with("staff_") && name.contains("melee") => {
                Some("zmb_melee_staff_upgraded_plr".into())
            }
            "knife_zm" => Some("zmb_melee_whoosh_plr".into()),
            _ => None,
        };
        if let Some(alias) = melee {
            game.audio
                .bindings
                .insert(format!("{}.melee", weapon.id.0), alias);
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
