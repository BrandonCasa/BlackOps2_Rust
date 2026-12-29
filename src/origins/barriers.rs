use super::{
    AnimationDefinition, ContentId, GameDefinition,
    actors::{Machine, Scene},
};
use crate::barriers::{BarrierActorAction, BarrierActorClip, BarrierClips, BarrierEntryDefinition};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) fn bind(
    game: &mut GameDefinition,
    scenes: &[Scene],
    machine: &str,
    source: &Machine,
) -> Result<(), String> {
    let action = |name: &str| -> Result<Arc<BarrierActorClip>, String> {
        let track = source.track(name)?;
        Ok(Arc::new(BarrierActorClip {
            name: name.into(),
            seconds: track.duration(name)?,
            hits: track
                .notetracks
                .iter()
                .filter(|(event, _)| event == "fire")
                .map(|(_, frame)| frame / track.fps)
                .collect(),
            motion: track.motion()?,
        }))
    };
    let state = |name: &str| {
        source
            .states
            .get(name)
            .ok_or_else(|| format!("Required window source state {name}"))
    };
    let clips = |name: &str| -> Result<BarrierClips, String> {
        state(name)?
            .clips
            .iter()
            .map(|(_, name)| action(name))
            .collect()
    };
    let entries = |name: &str| -> Result<BTreeMap<String, BarrierClips>, String> {
        let mut result: BTreeMap<String, BarrierClips> = BTreeMap::new();
        for (alias, name) in &state(name)?.clips {
            let alias = alias
                .as_ref()
                .ok_or_else(|| format!("Window entry {name} lacks source alias"))?;
            result.entry(alias.clone()).or_default().push(action(name)?);
        }
        Ok(result)
    };
    let enter = Arc::new(BarrierEntryDefinition {
        standing: entries("zm_barricade_enter")?,
        crawler: entries("zm_barricade_enter_crawl")?,
    });
    let reach = Arc::new(BarrierActorAction {
        frequency: 50,
        range: 109.8 * 0.0254,
        clips: clips("zm_window_melee")?,
    });
    let taunt = Arc::new(BarrierActorAction {
        frequency: 5,
        range: 0.,
        clips: clips("zm_taunt")?,
    });
    let required: BTreeSet<_> = source
        .states
        .iter()
        .filter(|(name, _)| {
            name.starts_with("zm_zbarrier_board_tear_")
                || name.starts_with("zm_barricade_enter")
                || matches!(name.as_str(), "zm_window_melee" | "zm_taunt")
        })
        .flat_map(|(_, state)| state.clips.iter().map(|(_, name)| name.as_str()))
        .collect();
    for scene in scenes.iter().filter(|s| s.machine == machine) {
        let skeleton = ContentId(format!("actor.{}", scene.model));
        for name in &required {
            let path = scene.path(name)?;
            let id = ContentId(format!("animation.{}.{name}", scene.model));
            if game.content.animations.iter().any(|a| a.id == id) {
                continue;
            }
            let track = source.track(name)?;
            game.content.animations.push(AnimationDefinition {
                id: id.clone(),
                path: path.clone(),
                skeleton: skeleton.clone(),
                seconds: track.duration(name)?,
                looping: false,
                root_motion: None,
                notifications: track.notifications(),
            });
            if let Some(p) = game
                .content
                .presentations
                .iter_mut()
                .find(|p| p.id == skeleton)
            {
                p.animations.push(id);
            }
        }
    }
    for window in &mut game.content.barriers {
        window.enter = Some(enter.clone());
        window.reach_through = Some(reach.clone());
        window.taunt = Some(taunt.clone());
    }
    Ok(())
}

#[test]
fn window_bindings_share_clips_and_preserve_motion_hits_and_notifications() {
    use crate::rounds::Gait;
    let mut game = crate::test_support::GAME.clone();
    let scenes: Vec<Scene> = serde_json::from_str(
        r#"[{
        "model":"fixture","machine":"test","scene":"body.glb",
        "tracks":[{"name":"jump","animation_path":"jump.glb#Animation0"},
                  {"name":"tear","animation_path":"tear.glb#Animation0"}]
    }]"#,
    )
    .unwrap();
    let mut machine = Machine {
        states: serde_json::from_str(
            r#"{
            "zm_barricade_enter":{"clips":[["barrier_walk_m","jump"]]},
            "zm_barricade_enter_crawl":{"clips":[]},
            "zm_window_melee":{"clips":[[null,"jump"]]},
            "zm_taunt":{"clips":[]}
        }"#,
        )
        .unwrap(),
        tracks: serde_json::from_str(
            r#"{
            "jump":{"frames":40,"fps":20,"notetracks":[["fire",8],["step",12]],
                "delta_translation":{"indices":[0,20],"values":[[0,0,0],[20,40,10]]}}
        }"#,
        )
        .unwrap(),
    };
    bind(&mut game, &scenes, "test", &machine).unwrap();
    let clip = game.content.barriers[0]
        .entry_clip(Gait::Walk, 0, false, 99)
        .unwrap();
    assert_eq!(clip.seconds, 2.);
    assert_eq!(clip.hits, [0.4]);
    assert_eq!(
        clip.motion.as_ref().unwrap().translation_at(0.5),
        [0.254, 0.127, -0.508]
    );
    for window in &game.content.barriers {
        assert!(Arc::ptr_eq(
            clip,
            window.entry_clip(Gait::Walk, 0, false, 0).unwrap()
        ));
        assert!(window.entry_clip(Gait::Walk, 0, true, 0).is_none());
    }
    let animation = game
        .content
        .animations
        .iter()
        .find(|a| a.id.0 == "animation.fixture.jump")
        .unwrap();
    let notes: Vec<_> = animation
        .notifications
        .iter()
        .map(|n| (n.event.as_str(), n.seconds))
        .collect();
    assert_eq!(notes, [("fire", 0.4), ("step", 0.6)]);
    machine.states.insert(
        "zm_zbarrier_board_tear_m".into(),
        super::actors::SourceState {
            clips: vec![(None, "tear".into())],
        },
    );
    assert!(
        bind(&mut game, &scenes, "test", &machine)
            .unwrap_err()
            .contains("tear")
    );
}
