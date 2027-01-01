use super::{
    models::{Clip, Library},
    rigs::{KnifeGrip, Playback, Role},
    sound::Cue,
};
use crate::{
    animation::{AimBlend, BlendGraphHandle, BlendNodeIndex, ClipAssets, ClipBlend, SceneClips},
    movement::{Dive, Mobility, SprintState},
    multiplayer::combat::{Soldier, Throw},
    player::Player,
    presentation::locomotion::MovementClock,
    weapons::{WeaponInventory, WeaponSignal},
};
use bevy::prelude::*;

#[derive(Default)]
pub(super) struct Clock {
    sequence: Option<(u64, WeaponSignal)>,
    elapsed: f32,
    pending_blend: Option<(String, f32)>,
    aim: [Option<BlendNodeIndex>; 2],
    aim_blend: AimBlend,
    dive: Option<DivePlayback>,
    movement: MovementClock,
    pub(super) sustained: bool,
}

impl Clock {
    // Automatic weapons become ready before the firing clip ends. Keep
    // sampling that shot until its last frame or the next action, without
    // starting a second report when the simulation switches back to Idle.
    fn finishing_shot(&self, stamp: (u64, WeaponSignal)) -> bool {
        stamp.1 == WeaponSignal::Idle
            && self.sequence == Some((stamp.0.wrapping_sub(1), WeaponSignal::Fire))
    }

    // A new clip can finish loading on a frame with no simulation delta.
    // Retain just its missed blend time, without replaying sound or action clocks.
    fn sample_pose(&mut self, path: &str, dt: f32, sample: impl FnOnce(f32) -> bool) -> bool {
        let retry = self.pending_blend.take().filter(|(old, _)| old == path);
        let elapsed = dt + retry.as_ref().map_or(0., |(_, missed)| *missed);
        if sample(elapsed) {
            return true;
        }
        let key = retry.map_or_else(|| path.to_owned(), |(key, _)| key);
        self.pending_blend = Some((key, elapsed));
        false
    }
}

#[test]
fn a_late_clip_uses_only_its_own_missed_blend_time_once() {
    use crate::animation::GoalWeight;

    let mut clock = Clock::default();
    let mut blend = GoalWeight::default();
    blend.set(1., 0.085);
    assert!(!clock.sample_pose("fire", 0.2, |_| false));
    assert!(!clock.sample_pose("reload", 0.03, |_| false));
    assert!(!clock.sample_pose("reload", 0., |_| false));
    assert!(clock.sample_pose("reload", 0.01, |dt| {
        assert!((dt - 0.04).abs() < 1e-6);
        assert!((0.46..0.49).contains(&blend.advance(dt)));
        true
    }));
    assert!(clock.sample_pose("reload", 0., |dt| dt == 0.));
    assert!(!clock.sample_pose("idle", 1.5, |_| false));
    assert!(clock.sample_pose("idle", 0., |dt| blend.advance(dt) == 1.));
}

#[derive(Clone, Copy)]
enum DivePlayback {
    Flight(f32),
    Landing(f32),
}

fn movement(player: &Player, sprint: &SprintState, inventory: &WeaponInventory) -> &'static str {
    if !player.grounded {
        return "pb_runjump_takeoff";
    }
    let forward = Quat::from_rotation_y(-player.yaw) * player.velocity;
    let moving = forward.x * forward.x + forward.z * forward.z > 0.1;
    if !moving {
        return match (player.prone, player.crouched, inventory.ads > 0.2) {
            (true, _, _) => "pb_prone_aim",
            (_, true, true) => "pb_crouch_ads",
            (_, true, _) => "pb_crouch_alert",
            (_, _, true) => "pb_stand_ads",
            _ => "pb_stand_alert",
        };
    }
    let direction = if forward.x.abs() > forward.z.abs() {
        if forward.x > 0. { 1 } else { 0 }
    } else if forward.z > 0. {
        2
    } else {
        3
    };
    if player.prone {
        return [
            "pb_prone_crawl_left",
            "pb_prone_crawl_right",
            "pb_prone_crawl_back",
            "pb_prone_crawl",
        ][direction];
    }
    if player.crouched {
        return [
            "pb_crouch_run_left",
            "pb_crouch_run_right",
            "pb_crouch_run_back",
            "pb_crouch_run_forward",
        ][direction];
    }
    if sprint.sprinting {
        return "pb_sprint";
    }
    if inventory.ads > 0.5 && direction == 3 {
        return "pb_stand_shoot_walk_forward";
    }
    [
        "pb_combatrun_left_loop",
        "pb_combatrun_right_loop",
        "pb_combatrun_back_loop",
        "pb_combatrun_forward_loop",
    ][direction]
}

fn action(
    signal: WeaponSignal,
    empty: bool,
    last: bool,
    intro: bool,
) -> (&'static [&'static str], &'static [&'static str]) {
    use WeaponSignal::*;
    let keys: &[&str] = match signal {
        Prime => &["holdFireAnim", "pullbackAnim"],
        Idle => &[],
        Equip if empty => &["emptyRaiseAnim", "raiseAnim"],
        Equip => &["raiseAnim"],
        FirstEquip => &["firstRaiseAnim", "raiseAnim"],
        QuickEquip => &["quickRaiseAnim", "raiseAnim"],
        Unequip if empty => &["emptyDropAnim", "dropAnim", "quickDropAnim"],
        Unequip => &["dropAnim", "quickDropAnim"],
        Fire if last => {
            return (
                &["lastShotAnim", "fireAnim"],
                &["adsLastShotAnim", "adsFireAnim"],
            );
        }
        Fire if intro => {
            return (
                &["fireIntroAnim", "fireAnim"],
                &["adsFireIntroAnim", "adsFireAnim"],
            );
        }
        Fire => return (&["fireAnim"], &["adsFireAnim"]),
        Rechamber => return (&["rechamberAnim"], &["adsRechamberAnim"]),
        DryFire => &["dryFireAnim"],
        Reload => &["reloadAnim"],
        ReloadEmpty => &["reloadEmptyAnim", "reloadAnim"],
        ShellInsert => &["reloadAnim"],
        ReloadStart => &["reloadStartAnim", "reloadAnim"],
        ReloadEnd => &["reloadEndAnim"],
        Melee => &["meleeAnim", "meleeChargeAnim"],
    };
    (keys, &[])
}

fn track<'a>(rig: &Playback, keys: &[&str], library: &'a Library) -> Option<&'a Clip> {
    keys.iter()
        .find_map(|&key| library.clips.get(rig.actions.get(key)?))
}

fn crawl_direction(actor: &Player, ads: f32) -> Vec2 {
    if !actor.prone || ads > 0. || actor.velocity.xz().length_squared() <= 0.1 {
        return Vec2::ZERO;
    }
    let local = Quat::from_rotation_y(-actor.yaw) * actor.velocity;
    Vec2::new(local.x, -local.z)
}

fn ground_track<'a>(
    rig: &Playback,
    empty: bool,
    library: &'a Library,
) -> Option<(&'a Clip, f32, bool, f32)> {
    use crate::origins::content::WeaponAnimation::*;
    let motion = &rig.clock.movement;
    let (keys, looping) = match motion.phase? {
        SprintEnter => (["sprintInEmptyAnim", "sprintInAnim"], false),
        SprintLoop => (["sprintLoopEmptyAnim", "sprintLoopAnim"], true),
        SprintLeave => (["sprintOutEmptyAnim", "sprintOutAnim"], false),
        ProneEnter => (["crawlEmptyInAnim", "crawlInAnim"], false),
        ProneLoop => (["crawlEmptyForwardAnim", "crawlForwardAnim"], true),
        ProneBack => (["crawlEmptyBackAnim", "crawlBackAnim"], true),
        ProneRight => (["crawlEmptyRightAnim", "crawlRightAnim"], true),
        ProneLeft => (["crawlEmptyLeftAnim", "crawlLeftAnim"], true),
        ProneLeave => (["crawlEmptyOutAnim", "crawlOutAnim"], false),
        _ => return None,
    };
    let clip = track(rig, if empty { &keys } else { &keys[1..] }, library)?;
    let rate = if motion.duration > 0. {
        clip.seconds / motion.duration
    } else {
        1.
    };
    Some((clip, motion.elapsed * rate, looping, rate))
}

fn dive_track<'a>(
    rig: &mut Playback,
    dive: Option<Dive>,
    [enter, cycle, leave]: [f32; 3],
    empty: bool,
    dt: f32,
    library: &'a Library,
) -> Option<(&'a Clip, f32, bool)> {
    use DivePlayback::*;
    // Advance between snapshots, catching up to the simulation if a frame was missed.
    rig.clock.dive = match (dive, rig.clock.dive) {
        (Some(d), prior) if d.slide_remaining.is_none() => Some(Flight(match prior {
            Some(Flight(age)) => (age + dt).max(d.elapsed),
            _ => d.elapsed,
        })),
        (_, Some(Landing(age))) if dive.is_some() || age + dt < leave => Some(Landing(age + dt)),
        (Some(_), _) | (None, Some(Flight(_))) => Some(Landing(0.)),
        _ => None,
    };
    let (keys, elapsed, duration, looping) = match rig.clock.dive? {
        Flight(age) if age < enter => (["dtp_empty_in", "dtp_in"], age, enter, false),
        Flight(age) => (["dtp_empty_loop", "dtp_loop"], age - enter, cycle, true),
        Landing(age) if age < leave => (["dtp_empty_out", "dtp_out"], age, leave, false),
        Landing(_) => return None,
    };
    let clip = track(rig, if empty { &keys } else { &keys[1..] }, library)?;
    (duration > 0.).then(|| (clip, elapsed / duration * clip.seconds, looping))
}

#[cfg(test)]
fn movement_rig(keys: &[&str]) -> (Playback, Library) {
    let mut library: Library = serde_json::from_value(serde_json::json!({
        "camos": {"bindings": {}, "finishes": []},
        "roots": {}, "weapons": {}, "clips": {}, "sounds": {}
    }))
    .unwrap();
    let mut actions = std::collections::BTreeMap::new();
    for &key in keys {
        actions.insert(key.to_owned(), key.to_owned());
        library.clips.insert(
            key.to_owned(),
            Clip {
                path: key.to_owned(),
                seconds: 0.5,
                notes: vec![],
            },
        );
    }
    let rig = Playback {
        owner: Entity::PLACEHOLDER,
        role: Role::Hands,
        left: false,
        actions: actions.into(),
        clock: default(),
    };
    (rig, library)
}

#[test]
fn an94_intro_survives_cooldown_and_yields_to_sustained_and_last_shots() {
    use crate::weapons::WeaponIntent;
    let gun = super::Gun::new("an94_mp").definition().unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(&gun).unwrap();
    let tick = |inv: &mut WeaponInventory, dt, held| {
        inv.tick(
            dt,
            WeaponIntent { held, ..default() },
            std::slice::from_ref(&gun),
        );
    };
    let shot = |inv: &WeaponInventory| {
        let (hip, ads) = action(
            WeaponSignal::Fire,
            false,
            inv.hand_last_shot(false),
            gun.intro_shot(inv.shots_in_run),
        );
        (hip[0], ads[0])
    };
    tick(&mut inventory, 0., true);
    assert_eq!(shot(&inventory), ("fireIntroAnim", "adsFireIntroAnim"));
    let clock = Clock {
        sequence: Some((inventory.sequence, inventory.signal)),
        ..default()
    };
    let mut released = inventory.clone();
    tick(&mut released, 0.08, false);
    assert!(clock.finishing_shot((released.sequence, released.signal)));
    assert_eq!(released.hand_shot_elapsed(false), Some(0.08));
    assert_eq!(shot(&released), ("fireIntroAnim", "adsFireIntroAnim"));
    tick(&mut inventory, 0.08, true);
    assert!(!clock.finishing_shot((inventory.sequence, inventory.signal)));
    assert_eq!(shot(&inventory), ("fireAnim", "adsFireAnim"));
    for _ in 2..gun.magazine {
        tick(&mut inventory, gun.fire_interval, true);
    }
    assert_eq!(shot(&inventory), ("lastShotAnim", "adsLastShotAnim"));
}

#[test]
fn knife_sprint_tracks_weapon_time_instead_of_match_time() {
    let (mut rig, mut library) = movement_rig(&["sprintInAnim", "sprintLoopAnim", "sprintOutAnim"]);
    let knife = super::Gun::new("knife_ballistic_mp").definition().unwrap();
    for (name, duration) in [
        ("sprintInAnim", 1. / 3.),
        ("sprintLoopAnim", 1.),
        ("sprintOutAnim", 1. / 3.),
    ] {
        library.clips.get_mut(name).unwrap().seconds = duration;
    }
    let mut sample = |running, dt| {
        let clock = &mut rig.clock.movement;
        clock.elapsed += dt;
        clock.advance_ground(
            running,
            Vec2::ZERO,
            false,
            knife.mechanics.sprint_seconds,
            knife.mechanics.crawl_seconds,
        );
        ground_track(&rig, false, &library)
            .map(|(clip, at, looping, _)| (clip.path.clone(), (at * 1000.).round() as u32, looping))
    };
    assert_eq!(sample(true, 7.3), Some(("sprintInAnim".into(), 0, false)));
    assert_eq!(sample(true, 0.1), Some(("sprintInAnim".into(), 167, false)));
    assert_eq!(
        sample(true, 0.4),
        Some(("sprintLoopAnim".into(), 500, true))
    );
    assert_eq!(
        sample(false, 0.01),
        Some(("sprintOutAnim".into(), 0, false))
    );
    assert_eq!(
        sample(false, 0.1),
        Some(("sprintOutAnim".into(), 167, false))
    );
    assert_eq!(sample(false, 0.1), None);
    assert_eq!(sample(true, 0.1), Some(("sprintInAnim".into(), 0, false)));
}

#[test]
fn movement_uses_local_crawl_direction_and_per_hand_empty_tracks() {
    let (mut rig, library) = movement_rig(&[
        "sprintInEmptyAnim",
        "sprintInAnim",
        "sprintLoopAnim",
        "crawlInAnim",
        "crawlEmptyLeftAnim",
        "crawlLeftAnim",
        "crawlRightAnim",
        "crawlBackAnim",
        "crawlForwardAnim",
        "crawlOutAnim",
    ]);
    let mut actor = Player::standing(&crate::assets::Tuning::default(), 1.2);
    actor.prone = true;
    let mut sample = |running, direction, empty, dt| {
        actor.velocity = Quat::from_rotation_y(actor.yaw) * direction;
        let clock = &mut rig.clock.movement;
        clock.elapsed += dt;
        clock.advance_ground(
            running,
            crawl_direction(&actor, 0.),
            false,
            [0.25, 1., 0.25],
            [0.25; 7],
        );
        ground_track(&rig, empty, &library).map(|(clip, ..)| clip.path.as_str())
    };
    assert_eq!(
        sample(true, Vec3::ZERO, true, 0.),
        Some("sprintInEmptyAnim")
    );
    assert_eq!(sample(true, Vec3::ZERO, false, 0.), Some("sprintInAnim"));
    assert_eq!(sample(true, Vec3::ZERO, true, 0.25), Some("sprintLoopAnim"));
    sample(false, Vec3::ZERO, true, 0.);
    assert_eq!(sample(false, Vec3::NEG_X, true, 0.25), Some("crawlInAnim"));
    assert_eq!(
        sample(false, Vec3::NEG_X, true, 0.25),
        Some("crawlEmptyLeftAnim")
    );
    assert_eq!(sample(false, Vec3::NEG_X, false, 0.), Some("crawlLeftAnim"));
    assert_eq!(sample(false, Vec3::X, true, 0.), Some("crawlRightAnim"));
    assert_eq!(sample(false, Vec3::Z, true, 0.), Some("crawlBackAnim"));
    assert_eq!(
        sample(false, Vec3::NEG_Z, true, 0.),
        Some("crawlForwardAnim")
    );
    assert_eq!(sample(false, Vec3::Y, true, 0.), Some("crawlOutAnim"));
    assert_eq!(sample(false, Vec3::Y, true, 0.25), None);
}

#[test]
fn dive_uses_weapon_timing_between_snapshots_and_lands_once() {
    let (mut rig, library) = movement_rig(&["dtp_in", "dtp_loop", "dtp_out", "dtp_empty_in"]);
    let mut sample = |dive, empty, dt| {
        dive_track(&mut rig, dive, [0.125, 1., 0.25], empty, dt, &library)
            .map(|(clip, at, looping)| (clip.path.clone(), at, looping))
    };
    let mut dive = Dive {
        launch_height: 0.,
        elapsed: 0.,
        slide_remaining: None,
    };
    assert_eq!(sample(None, false, 0.), None);
    assert_eq!(
        sample(Some(dive), false, 0.),
        Some(("dtp_in".into(), 0., false))
    );
    assert_eq!(
        sample(Some(dive), true, 0.0625),
        Some(("dtp_empty_in".into(), 0.25, false))
    );
    // An empty weapon without a separate loop still uses its normal dive loop.
    dive.elapsed = 0.625;
    assert_eq!(
        sample(Some(dive), true, 0.0625),
        Some(("dtp_loop".into(), 0.25, true))
    );
    dive.slide_remaining = Some(0.3);
    assert_eq!(
        sample(Some(dive), true, 0.0625),
        Some(("dtp_out".into(), 0., false))
    );
    assert_eq!(sample(Some(dive), true, 0.25), None);
    assert_eq!(sample(Some(dive), true, 0.01), None);
    assert_eq!(sample(None, true, 0.01), None);

    // A short slide can fall entirely between two network snapshots.
    dive.slide_remaining = None;
    sample(Some(dive), false, 0.);
    assert_eq!(
        sample(None, false, 0.1),
        Some(("dtp_out".into(), 0., false))
    );
    assert_eq!(
        sample(None, false, 0.125),
        Some(("dtp_out".into(), 0.25, false))
    );
    assert_eq!(sample(None, false, 0.125), None);
}

fn sound(rig: &Playback, signal: WeaponSignal) -> Option<&str> {
    use WeaponSignal::*;
    let key = match (rig.role, signal) {
        (Role::Hands, Fire) => "fireSoundPlayer",
        (Role::Hands, DryFire) => "emptyFireSoundPlayer",
        (Role::Body, Fire) => "fireSound",
        (Role::Body, DryFire) => "emptyFireSound",
        _ => return None,
    };
    rig.actions.get(key).map(String::as_str)
}

// Several burst weapons carry the entire report on the opening round and
// separate low-frequency or distant layers on each round. Sustained weapons
// already start their own report in sustain().
fn burst_report(rig: &Playback, first_round: bool) -> Option<&str> {
    if !first_round && matches!(rig.clock.sequence, Some((_, WeaponSignal::Fire))) {
        return None;
    }
    let (start, looping) = match rig.role {
        Role::Hands => ("startFireSoundPlayer", "loopFireSoundPlayer"),
        Role::Body => ("startFireSound", "loopFireSound"),
        _ => return None,
    };
    if rig.actions.contains_key(looping) {
        return None;
    }
    let alias = rig.actions.get(start)?;
    // A suppressor can replace the per-shot report without clearing an
    // inherited loud burst alias. Never layer it over the suppressed report.
    if alias == "null_sound"
        || sound(rig, WeaponSignal::Fire).is_some_and(|s| s.contains("_silencer_"))
            && !alias.contains("_silencer_")
    {
        return None;
    }
    Some(alias)
}

// Action timing is authoritative for both the pose and the clip's notes.
// Ammo transfer can happen well before the end of this interval. Resuming a
// paused frame or receiving an older snapshot must never replay a note.
fn action_playhead(start: f32, seconds: f32, timing: (f32, f32)) -> f32 {
    let (duration, remaining) = timing;
    start.max((1. - remaining / duration).clamp(0., 1.) * seconds)
}

fn crossed_note(at: f32, start: f32, end: f32, changed: bool) -> bool {
    (changed && at == 0.) || (at > start && at <= end)
}

#[test]
fn reload_notes_follow_ordinary_fast_and_interrupted_inventory_actions() {
    use crate::weapons::{WeaponAction, WeaponEmission, WeaponIntent};
    let simulate = |fast: bool, interrupt: bool| {
        let mut gun = super::Gun::new("mp7_mp");
        if fast {
            gun.attachments.push("dualclip".into());
        }
        let weapon = gun.definition().unwrap();
        let mut inventory = WeaponInventory::default();
        inventory.grant(&weapon).unwrap();
        let tick = |inventory: &mut WeaponInventory, input| {
            inventory.tick(1. / 60., input, std::slice::from_ref(&weapon))
        };
        let events = tick(
            &mut inventory,
            WeaponIntent {
                pressed: true,
                held: true,
                ..default()
            },
        );
        assert!(events.iter().any(|e| matches!(e, WeaponEmission::Shot(_))));
        for _ in 0..10 {
            tick(&mut inventory, default());
        }
        tick(
            &mut inventory,
            WeaponIntent {
                reload: true,
                ..default()
            },
        );
        let mut hits = [0; 4];
        let mut elapsed = 0.;
        let mut frames = 0;
        let mut transferred = false;
        while let Some(timing) = inventory.reload_timing(&weapon) {
            assert!(frames < 150);
            let end = action_playhead(elapsed, 2.86667, timing);
            for (i, at) in [0., 0.43333, 1.9, 2.6].into_iter().enumerate() {
                if crossed_note(at, elapsed, end, frames == 0) {
                    hits[i] += 1;
                }
                assert!(!crossed_note(at, end, end, false));
            }
            if matches!(
                inventory.action,
                WeaponAction::Reloading {
                    transferred: true,
                    ..
                }
            ) && !transferred
            {
                // A round is already usable, but the action has a remaining tail.
                assert!(end < 2.86667);
                transferred = true;
            }
            elapsed = end;
            frames += 1;
            tick(
                &mut inventory,
                WeaponIntent {
                    sprint: interrupt && frames == 20,
                    ..default()
                },
            );
        }
        assert_eq!(transferred, !interrupt);
        assert_eq!(hits, if interrupt { [1, 1, 0, 0] } else { [1; 4] });
        frames
    };
    let ordinary = simulate(false, false);
    assert!(simulate(true, false) < ordinary);
    assert_eq!(simulate(false, true), 20);
    assert_eq!(action_playhead(1.5, 3., (2., 1.5)), 1.5);
}

#[test]
fn burst_start_is_separate_from_per_round_layers_and_sustained_fire() {
    let mut rig = Playback {
        owner: Entity::PLACEHOLDER,
        role: Role::Hands,
        left: false,
        actions: std::sync::Arc::new(
            [
                ("startFireSoundPlayer", "report"),
                ("fireSoundPlayer", "lfe"),
                ("startFireSound", "remote"),
                ("fireSound", "far"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        ),
        clock: default(),
    };
    assert_eq!(burst_report(&rig, true), Some("report"));
    assert_eq!(sound(&rig, WeaponSignal::Fire), Some("lfe"));
    rig.clock.sequence = Some((1, WeaponSignal::Fire));
    assert_eq!(burst_report(&rig, false), None);
    assert_eq!(sound(&rig, WeaponSignal::Fire), Some("lfe"));
    // A new trigger can follow the last shot between two render frames.
    assert_eq!(burst_report(&rig, true), Some("report"));
    rig.role = Role::Body;
    rig.clock.sequence = Some((2, WeaponSignal::Idle));
    assert_eq!(burst_report(&rig, false), Some("remote"));
    assert_eq!(sound(&rig, WeaponSignal::Fire), Some("far"));
    rig.role = Role::Hands;
    let set = |rig: &mut Playback, key: &str, value: &str| {
        std::sync::Arc::make_mut(&mut rig.actions).insert(key.into(), value.into());
    };
    set(&mut rig, "fireSoundPlayer", "wpn_silencer_fire");
    assert_eq!(burst_report(&rig, true), None);
    set(&mut rig, "fireSoundPlayer", "lfe");
    set(&mut rig, "startFireSoundPlayer", "null_sound");
    assert_eq!(burst_report(&rig, true), None);
    set(&mut rig, "startFireSoundPlayer", "spin-up");
    set(&mut rig, "loopFireSoundPlayer", "sustained");
    assert_eq!(burst_report(&rig, true), None);
}

fn sustain(driver: Entity, rig: &mut Playback, firing: bool, cues: &mut MessageWriter<Cue>) {
    if rig.clock.sustained == firing {
        return;
    }
    let [start, looping, end] = match rig.role {
        Role::Hands => [
            "startFireSoundPlayer",
            "loopFireSoundPlayer",
            "loopFireEndSoundPlayer",
        ],
        Role::Body => ["startFireSound", "loopFireSound", "loopFireEndSound"],
        _ => return,
    };
    let Some(alias) = rig.actions.get(looping) else {
        return;
    };
    rig.clock.sustained = firing;
    let local = rig.role == Role::Hands;
    if let Some(alias) = rig.actions.get(if firing { start } else { end }) {
        cues.write(Cue::new(rig.owner, alias, local));
    }
    if firing {
        cues.write(Cue::new(rig.owner, alias, local).sustain(driver));
    }
}

// A paused BRP step advances virtual elapsed time through FixedMain, then
// clears delta before Update. Consume that elapsed interval exactly once.
#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn sample_delta(
    time: &Time,
    previous: &mut Option<std::time::Duration>,
) -> f32 {
    let now = time.elapsed();
    previous.replace(now).map_or(time.delta_secs(), |last| {
        now.saturating_sub(last).as_secs_f32()
    })
}

#[cfg(all(test, feature = "dev-tools"))]
#[test]
fn paused_steps_advance_weapon_blends_once_per_simulated_interval() {
    use std::time::Duration;

    let mut time: Time = Time::default();
    let mut previous = None;
    time.advance_by(Duration::from_millis(10));
    assert_eq!(sample_delta(&time, &mut previous), 0.01);
    for _ in 0..5 {
        time.advance_by(Duration::from_millis(20));
    }
    time.advance_by(Duration::ZERO);
    assert_eq!(sample_delta(&time, &mut previous), 0.1);
    assert_eq!(sample_delta(&time, &mut previous), 0.);
    time.advance_by(Duration::from_millis(15));
    assert_eq!(sample_delta(&time, &mut previous), 0.015);
}

pub(super) fn sample(
    mut graph_assets: ClipAssets,
    library: Res<Library>,
    mut cues: MessageWriter<Cue>,
    time: Res<Time>,
    #[cfg(feature = "dev-tools")] mut previous: Local<Option<std::time::Duration>>,
    actors: Query<(
        &Player,
        &SprintState,
        &Mobility,
        &WeaponInventory,
        &Soldier,
        Option<&Throw>,
    )>,
    mut rigs: Query<(
        Entity,
        &mut Playback,
        &mut SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
        Option<&mut Visibility>,
        Option<&mut KnifeGrip>,
    )>,
) {
    #[cfg(feature = "dev-tools")]
    let dt = sample_delta(&time, &mut previous);
    #[cfg(not(feature = "dev-tools"))]
    let dt = time.delta_secs();
    for (driver, mut rig, mut scenes, mut player, mut graph, visible, grip) in &mut rigs {
        let Ok((actor, sprint, mobility, inventory, soldier, throwing)) = actors.get(rig.owner)
        else {
            continue;
        };
        // The local action set is fixed for this rig's lifetime. Request it
        // on equip, including the ADS partners of shots and rechambers.
        // Otherwise the first burst can hit an unloaded second-shot clip.
        if rig.role != Role::Body && rig.clock.sequence.is_none() {
            for clip in rig
                .actions
                .values()
                .filter_map(|name| library.clips.get(name))
            {
                scenes.node(&clip.path, &mut graph, &mut graph_assets);
            }
        }
        let left = rig.left;
        let held = throwing.and_then(Throw::visual);
        let signal = match held {
            Some((_, true)) => WeaponSignal::Fire,
            Some((_, false)) => WeaponSignal::Prime,
            None => inventory.hand_signal(left),
        };
        let stamp = (inventory.hand_sequence(left), signal);
        let weapon = inventory.definition(&soldier.weapons);
        let finishing = rig.clock.finishing_shot(stamp)
            && inventory.hand_shot_elapsed(left).is_some()
            && !sprint.sprinting
            && weapon.is_some_and(|weapon| weapon.mechanics.rechamber.is_none());
        let changed = !finishing && rig.clock.sequence != Some(stamp);
        let start = if changed { 0. } else { rig.clock.elapsed };
        if changed {
            if signal == WeaponSignal::Fire
                && let Some(alias) = burst_report(
                    &rig,
                    !inventory.dual_wielding() && inventory.shots_in_run == 1,
                )
            {
                cues.write(Cue::new(rig.owner, alias, rig.role == Role::Hands));
            }
            rig.clock.sequence = Some(stamp);
            rig.clock.pending_blend = None;
            if let Some(alias) = sound(&rig, signal) {
                cues.write(Cue::new(rig.owner, alias, rig.role == Role::Hands));
            }
        }
        sustain(
            driver,
            &mut rig,
            signal == WeaponSignal::Fire && start < 0.14,
            &mut cues,
        );
        let empty = inventory.active().is_some_and(|g| {
            if left {
                g.left_magazine == Some(0)
            } else {
                g.magazine == 0
            }
        });
        let pose = if finishing {
            WeaponSignal::Fire
        } else {
            signal
        };
        let firing = pose == WeaponSignal::Fire && held.is_none();
        let (keys, aimed_keys) = action(
            pose,
            empty,
            firing && inventory.hand_last_shot(left),
            firing && weapon.is_some_and(|w| w.intro_shot(inventory.shots_in_run)),
        );
        let event = track(&rig, keys, &library);
        let timing = weapon.filter(|_| held.is_none()).and_then(|weapon| {
            inventory.hand_reload_timing(left).or_else(|| {
                let melee = if signal == WeaponSignal::Melee
                    && weapon.mechanics.delivery != crate::origins::WeaponDelivery::Melee
                {
                    inventory
                        .melee_definition(&soldier.weapons)
                        .unwrap_or(weapon)
                } else {
                    weapon
                };
                inventory.presentation_timing(weapon, melee)
            })
        });
        let seconds = if let Some((clip, timing)) = event.zip(timing) {
            action_playhead(start, clip.seconds, timing)
        } else if firing && let Some(age) = inventory.hand_shot_elapsed(left) {
            age.max(start)
        } else {
            start + dt
        };
        rig.clock.elapsed = seconds;
        let active = event
            .filter(|t| timing.is_some() || seconds < t.seconds || signal == WeaponSignal::Prime);
        if finishing && active.is_none() {
            rig.clock.sequence = Some(stamp);
        }
        let dive = if rig.role != Role::Body
            && held.is_none()
            && (mobility.dive.is_some() || rig.clock.dive.is_some())
            && (mobility.busy() || active.is_none() && inventory.ads == 0.)
            && let Some(weapon) = weapon
        {
            dive_track(
                &mut rig,
                mobility.dive,
                weapon.mechanics.dive_seconds,
                empty,
                dt,
                &library,
            )
        } else {
            rig.clock.dive = None;
            None
        };
        let ground = if rig.role != Role::Body
            && held.is_none()
            && active.is_none()
            && dive.is_none()
            && !mobility.busy()
            && (sprint.sprinting || actor.prone || rig.clock.movement.phase.is_some())
            && let Some(weapon) = weapon
        {
            rig.clock.movement.elapsed += dt;
            rig.clock.movement.advance_ground(
                sprint.sprinting,
                crawl_direction(actor, inventory.ads),
                false,
                soldier.sprint_seconds(weapon),
                weapon.mechanics.crawl_seconds,
            );
            ground_track(&rig, empty, &library)
        } else {
            rig.clock.movement = default();
            None
        };
        if rig.role == Role::Hands
            && dive.is_none()
            && let Some(clip) = event
        {
            for (at, alias) in &clip.notes {
                if crossed_note(*at, start, seconds, changed) {
                    cues.write(Cue::new(rig.owner, alias, true));
                }
            }
        }
        let (clip, sample_at, looping) = if rig.role == Role::Body {
            let name = movement(actor, sprint, inventory);
            let clip = library
                .clips
                .get(name)
                .or_else(|| library.clips.get("pb_stand_alert"));
            (clip, time.elapsed_secs(), true)
        } else if let Some((clip, at, looping)) = dive {
            (Some(clip), at, looping)
        } else if let Some(clip) = active {
            (Some(clip), seconds, false)
        } else if let Some((clip, at, looping, _)) = ground {
            (Some(clip), at, looping)
        } else {
            let keys: &[&str] = if empty {
                &["emptyIdleAnim", "idleAnim"]
            } else {
                &["idleAnim"]
            };
            (track(&rig, keys, &library), time.elapsed_secs(), true)
        };
        let Some(clip) = clip else { continue };
        let transition = if dive.is_none() && pose == WeaponSignal::Fire && !looping {
            0.015
        } else {
            0.085
        };
        let body = rig.role == Role::Body;
        let aimed = (!body
            && active.is_some()
            && dive.is_none()
            && held.is_none()
            && inventory.ads > 0.
            && clip.seconds > 0.)
            .then(|| track(&rig, aimed_keys, &library))
            .flatten()
            .filter(|aimed| aimed.path != clip.path);
        let mut pair = None;
        let sampled = rig.clock.sample_pose(&clip.path, dt, |blend_dt| {
            let blend = ClipBlend::crossfade(transition);
            if body {
                return scenes.sample_transition(
                    Some(&clip.path),
                    sample_at,
                    looping,
                    blend,
                    1.,
                    blend_dt,
                    &mut player,
                    &mut graph,
                    &mut graph_assets,
                );
            }
            if !scenes.ready {
                return false;
            }
            let Some((main, duration)) = scenes.node(&clip.path, &mut graph, &mut graph_assets)
            else {
                return false;
            };
            // Resolve both clips before changing any player weights. Keep
            // the last complete pose while either half is still loading.
            if let Some(aimed) = aimed {
                let Some((node, length)) = scenes.node(&aimed.path, &mut graph, &mut graph_assets)
                else {
                    return false;
                };
                pair = Some((main, node, (sample_at / clip.seconds).min(1.) * length));
            }
            scenes.blend_preloaded(
                main,
                duration,
                sample_at,
                looping,
                blend,
                ground.map_or(1., |(_, _, _, rate)| rate),
                blend_dt,
                &mut player,
            );
            true
        });
        if !sampled {
            continue;
        }
        if ground.is_some()
            && matches!(
                rig.clock.movement.phase,
                Some(
                    crate::origins::content::WeaponAnimation::SprintLoop
                        | crate::origins::content::WeaponAnimation::SprintLeave
                )
            )
        {
            scenes.sample_sprint_seam(&mut player, &graph, &graph_assets);
        }
        for old in std::mem::take(&mut rig.clock.aim).into_iter().flatten() {
            player.stop(old);
        }
        scenes.stop_pair(&mut player);
        if let Some(mut grip) = grip {
            // Keep the grip correction only for the actual idle layer.
            grip.idle =
                track(&rig, &["idleAnim"], &library).and_then(|idle| scenes.layer_node(&idle.path));
        }
        if let Some((main, node, at)) = pair {
            scenes.pair_action(&mut player, main, node, inventory.ads, at);
        }
        if rig.role == Role::Hands && !left && held.is_none() && dive.is_none() {
            let samples =
                rig.clock
                    .aim_blend
                    .sample(inventory.native_ads_requested(), inventory.ads, dt);
            for (index, key) in ["adsUpAnim", "adsDownAnim"].into_iter().enumerate() {
                let Some(aim) = track(&rig, &[key], &library) else {
                    continue;
                };
                let Some((node, duration)) = scenes.node(&aim.path, &mut graph, &mut graph_assets)
                else {
                    continue;
                };
                let (weight, fraction) = samples[index];
                player
                    .play(node)
                    .set_weight(weight)
                    .set_seek_time(fraction * duration)
                    .pause();
                rig.clock.aim[index] = Some(node);
            }
        }
        if matches!(rig.role, Role::Body | Role::Hands)
            && let Some(mut visible) = visible
        {
            visible.set_if_neq(Visibility::Inherited);
        }
    }
}
