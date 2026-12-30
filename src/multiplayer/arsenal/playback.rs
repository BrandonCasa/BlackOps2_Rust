use super::{
    models::{Clip, Library},
    rigs::{Playback, Role},
    sound::Cue,
};
use crate::{
    animation::{BlendGraphHandle, BlendNodeIndex, ClipAssets, ClipBlend, SceneClips},
    movement::{Dive, Mobility, SprintState},
    multiplayer::combat::{Soldier, Throw},
    player::Player,
    weapons::{WeaponAction, WeaponInventory, WeaponSignal},
};
use bevy::prelude::*;

#[derive(Default)]
pub(super) struct Clock {
    sequence: Option<(u64, WeaponSignal)>,
    elapsed: f32,
    aim: Option<BlendNodeIndex>,
    dive: Option<DivePlayback>,
    pub(super) sustained: bool,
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

fn action(signal: WeaponSignal, ads: bool, last: bool) -> &'static [&'static str] {
    use WeaponSignal::*;
    match signal {
        Prime => &["holdFireAnim", "pullbackAnim"],
        Idle => &[],
        Equip => &["raiseAnim"],
        FirstEquip => &["firstRaiseAnim", "raiseAnim"],
        QuickEquip => &["quickRaiseAnim", "raiseAnim"],
        Unequip => &["dropAnim", "quickDropAnim"],
        Fire if ads && last => &["adsLastShotAnim", "adsFireAnim", "fireAnim"],
        Fire if ads => &["adsFireAnim", "fireAnim"],
        Fire if last => &["lastShotAnim", "fireAnim"],
        Fire => &["fireAnim"],
        Rechamber if ads => &["adsRechamberAnim", "rechamberAnim"],
        Rechamber => &["rechamberAnim"],
        DryFire => &["dryFireAnim"],
        Reload => &["reloadAnim"],
        ReloadEmpty => &["reloadEmptyAnim", "reloadAnim"],
        ShellInsert => &["reloadAnim"],
        ReloadStart => &["reloadStartAnim", "reloadAnim"],
        ReloadEnd => &["reloadEndAnim"],
        Melee => &["meleeAnim", "meleeChargeAnim"],
    }
}

fn track<'a>(rig: &Playback, keys: &[&str], library: &'a Library) -> Option<&'a Clip> {
    keys.iter()
        .find_map(|&key| library.clips.get(rig.actions.get(key)?))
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

#[test]
fn dive_uses_weapon_timing_between_snapshots_and_lands_once() {
    let mut library: Library = serde_json::from_value(serde_json::json!({
        "camos": {"bindings": {}, "finishes": []},
        "roots": {}, "weapons": {}, "clips": {}, "sounds": {}
    }))
    .unwrap();
    let mut actions = std::collections::BTreeMap::new();
    for key in ["dtp_in", "dtp_loop", "dtp_out", "dtp_empty_in"] {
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
    let mut rig = Playback {
        owner: Entity::PLACEHOLDER,
        role: Role::Hands,
        left: false,
        actions: actions.into(),
        clock: default(),
    };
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
fn sample_delta(time: &Time, previous: &mut Option<std::time::Duration>) -> f32 {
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
    )>,
) {
    #[cfg(feature = "dev-tools")]
    let dt = sample_delta(&time, &mut previous);
    #[cfg(not(feature = "dev-tools"))]
    let dt = time.delta_secs();
    for (driver, mut rig, mut scenes, mut player, mut graph, visible) in &mut rigs {
        let Ok((actor, sprint, mobility, inventory, soldier, throwing)) = actors.get(rig.owner)
        else {
            continue;
        };
        let left = rig.left;
        let held = throwing.and_then(Throw::visual);
        let signal = match held {
            Some((_, true)) => WeaponSignal::Fire,
            Some((_, false)) => WeaponSignal::Prime,
            None => inventory.hand_signal(left),
        };
        let stamp = (inventory.hand_sequence(left), signal);
        let changed = rig.clock.sequence != Some(stamp);
        let start = if changed { 0. } else { rig.clock.elapsed };
        if changed {
            rig.clock.sequence = Some(stamp);
            if let Some(alias) = sound(&rig, signal) {
                cues.write(Cue::new(rig.owner, alias, rig.role == Role::Hands));
            }
        }
        let seconds = start + dt;
        rig.clock.elapsed = seconds;
        sustain(
            driver,
            &mut rig,
            signal == WeaponSignal::Fire && start < 0.14,
            &mut cues,
        );
        let aiming = held.is_none() && inventory.ads > 0.5;
        let event = track(
            &rig,
            action(signal, aiming, inventory.hand_last_shot(left)),
            &library,
        );
        let active = event.filter(|t| seconds < t.seconds || signal == WeaponSignal::Prime);
        let empty = inventory.active().is_some_and(|g| {
            if left {
                g.left_magazine == Some(0)
            } else {
                g.magazine == 0
            }
        });
        let dive = if rig.role != Role::Body
            && held.is_none()
            && (mobility.dive.is_some() || rig.clock.dive.is_some())
            && (mobility.busy() || active.is_none() && inventory.ads == 0.)
            && let Some(weapon) = inventory.definition(&soldier.weapons)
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
        if rig.role == Role::Hands
            && dive.is_none()
            && let Some(clip) = event
        {
            for (at, alias) in &clip.notes {
                if *at >= start && *at < seconds {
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
            let at = match inventory.action {
                WeaponAction::Equipping {
                    duration,
                    remaining,
                }
                | WeaponAction::Unequipping {
                    target: _,
                    duration,
                    remaining,
                } if duration > 0. => (1. - remaining / duration).clamp(0., 1.) * clip.seconds,
                _ => seconds,
            };
            (Some(clip), at, false)
        } else {
            let keys: &[&str] = if sprint.sprinting {
                &["sprintLoopAnim", "idleAnim"]
            } else if actor.prone && !mobility.busy() && actor.velocity.length_squared() > 0.1 {
                &["crawlForwardAnim", "idleAnim"]
            } else if empty {
                &["emptyIdleAnim", "idleAnim"]
            } else {
                &["idleAnim"]
            };
            (track(&rig, keys, &library), time.elapsed_secs(), true)
        };
        let Some(clip) = clip else { continue };
        if let Some(old) = rig.clock.aim.take() {
            player.stop(old);
        }
        let transition = if dive.is_none() && signal == WeaponSignal::Fire && !looping {
            0.015
        } else {
            0.085
        };
        let sampled = scenes.sample_transition(
            Some(&clip.path),
            sample_at,
            looping,
            ClipBlend::crossfade(transition),
            1.,
            dt,
            &mut player,
            &mut graph,
            &mut graph_assets,
        );
        if sampled
            && rig.role == Role::Hands
            && !left
            && held.is_none()
            && dive.is_none()
            && let Some(aim) = track(&rig, &["adsUpAnim"], &library)
            && let Some((node, duration)) = scenes.node(&aim.path, &mut graph, &mut graph_assets)
        {
            player
                .play(node)
                .set_weight(1.)
                .set_seek_time(inventory.ads * duration)
                .pause();
            rig.clock.aim = Some(node);
        }
        if sampled
            && matches!(rig.role, Role::Body | Role::Hands)
            && let Some(mut visible) = visible
        {
            visible.set_if_neq(Visibility::Inherited);
        }
    }
}
