use super::*;
use crate::{
    animation::{BlendGraphHandle, ClipAssets, ClipBlend},
    multiplayer::AssetRoot,
    origins::content::EnemyAnimation,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Resource, Default)]
pub(super) struct Cast {
    pub(super) walkers: Vec<usize>,
    shared: BTreeMap<String, String>,
}

const HUMAN_CLIPS: [(Pose, &str); 11] = [
    (Pose::Idle, "pb_stand_alert"),
    (Pose::Pistol, "pb_stand_alert_pistol"),
    (Pose::PistolAim, "pb_stand_ads_pistol"),
    (Pose::Run, "pb_combatrun_forward_loop"),
    (Pose::Attack, "p_knife_stand_pistol"),
    (Pose::Crouch, "pb_crouch_alert_pistol"),
    (Pose::CrouchRun, "pb_crouch_run_forward"),
    (Pose::Prone, "pb_prone_aim_pistol"),
    (Pose::Crawl, "pb_prone_crawl_pistol"),
    (Pose::Down, "pb_laststand_idle"),
    (Pose::Dead, "pb_gen_m_floor_armdown_onback_deathpose"),
];

pub(super) fn prepare(mut commands: Commands, game: Res<GameDefinition>, library: Res<AssetRoot>) {
    let mut cast = Cast::default();
    let enemies = &game.content.enemies;
    if let Some(base) = enemies.iter().position(|e| e.id.0 == "enemy.zombie") {
        cast.walkers.push(base);
        let family = &enemies[base].family;
        for (i, enemy) in enemies.iter().enumerate() {
            if i != base
                && &enemy.family == family
                && enemy.presentation.is_some()
                && enemy.parts.len() == enemies[base].parts.len()
                && enemy
                    .animation_actions
                    .contains_key(&EnemyAnimation::Attack)
                && enemy.animation_actions.contains_key(&EnemyAnimation::Walk)
            {
                cast.walkers.push(i);
            }
        }
    }
    // The Victis levels export the same player skeleton with only scripted
    // clips. The base asset library supplies the matching locomotion tracks.
    if game.map.assets() != MapId::Origins {
        #[derive(Deserialize)]
        struct Model {
            model: String,
            tracks: Vec<Track>,
        }
        #[derive(Deserialize)]
        struct Track {
            name: String,
            animation_path: Option<String>,
        }
        let index = library.0.join("source-model-clips.json");
        if let Ok(bytes) = std::fs::read(index)
            && let Ok(entries) = serde_json::from_slice::<Vec<Model>>(&bytes)
            && let Some(model) = entries
                .into_iter()
                .find(|m| m.model == "c_zom_tomb_dempsey_fb")
        {
            for track in model.tracks {
                if HUMAN_CLIPS.iter().any(|&(_, name)| name == track.name)
                    && let Some(path) = track.animation_path
                {
                    cast.shared.insert(track.name, format!("library://{path}"));
                }
            }
        }
    }
    commands.insert_resource(cast);
}

#[derive(Component, Default)]
#[require(SceneClips)]
pub(super) struct Rig {
    paths: [Option<String>; Pose::Dead as usize + 1],
}

fn track(game: &GameDefinition, scene: &str, name: &str) -> Option<String> {
    game.scene_clip(scene, name)?.map(str::to_owned)
}

impl Rig {
    pub(super) fn human(game: &GameDefinition, cast: &Cast, path: &str) -> Self {
        let mut rig = Self::default();
        for (action, name) in HUMAN_CLIPS {
            rig.paths[action as usize] =
                track(game, path, name).or_else(|| cast.shared.get(name).cloned());
        }
        rig
    }

    pub(super) fn walker(game: &GameDefinition, enemy: &EnemyDefinition, path: &str) -> Self {
        let mut rig = Self::default();
        for (action, source) in [
            (Pose::Idle, EnemyAnimation::Idle),
            (Pose::Walk, EnemyAnimation::Walk),
            (Pose::Run, EnemyAnimation::Run),
            (Pose::Attack, EnemyAnimation::Attack),
        ] {
            if let Some(id) = enemy.animation_actions.get(&source)
                && let Some(name) = id.0.rsplit('.').next()
            {
                rig.paths[action as usize] = track(game, path, name);
            }
        }
        for (action, name) in [
            (Pose::SlideWalk, "ai_zombie_walk_slipslide"),
            (Pose::SlideRun, "ai_zombie_run_slipslide"),
            (Pose::SlideSprint, "ai_zombie_sprint_slipslide"),
            (Pose::Recover, "ai_zombie_stand_slipslide_recover"),
        ] {
            rig.paths[action as usize] =
                track(game, path, name).or_else(|| rig.paths[Pose::Idle as usize].clone());
        }
        rig
    }
}

pub(super) fn animate(
    time: Res<Time>,
    actors: Query<&Actor>,
    mut assets: ClipAssets,
    mut rigs: Query<(
        &Rig,
        &ChildOf,
        &mut SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    for (rig, parent, mut clips, mut player, mut graph) in &mut rigs {
        if !clips.ready {
            continue;
        }
        let Ok(actor) = actors.get(parent.parent()) else {
            continue;
        };
        let path = rig.paths[actor.pose as usize].as_deref();
        if path.is_none() && rig.paths.iter().all(Option::is_none) {
            continue;
        }
        let looping = !matches!(
            actor.pose,
            Pose::Attack
                | Pose::Dead
                | Pose::SlideWalk
                | Pose::SlideRun
                | Pose::SlideSprint
                | Pose::Recover
        );
        clips.sample_transition(
            path,
            actor.elapsed,
            looping,
            ClipBlend::crossfade(0.15),
            1.,
            time.delta_secs(),
            &mut player,
            &mut graph,
            &mut assets,
        );
    }
}
