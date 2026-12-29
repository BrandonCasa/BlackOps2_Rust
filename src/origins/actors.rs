use super::{
    AnimationDefinition, AnimationNotification, AnimationRootMotion, ContentId, GameDefinition,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
#[derive(Deserialize)]
pub(super) struct Scene {
    pub(super) model: String,
    pub(super) machine: String,
    pub(super) scene: String,
    pub(super) tracks: Vec<SceneClip>,
}
#[derive(Deserialize)]
pub(super) struct SceneClip {
    pub(super) name: String,
    pub(super) animation_path: Option<String>,
}
#[derive(Deserialize)]
pub(super) struct ClipTrack {
    pub(super) fps: f32,
    pub(super) frames: u32,
    pub(super) notetracks: Vec<(String, f32)>,
    #[serde(default)]
    looped: bool,
    delta_translation: Option<DeltaTrack>,
    delta_rotation: Option<DeltaTrack>,
}

#[derive(Deserialize)]
struct DeltaTrack {
    indices: Vec<f32>,
    values: Vec<Vec<f32>>,
}

impl ClipTrack {
    pub(super) fn motion(&self) -> Result<Option<AnimationRootMotion>, String> {
        let keys = |indices: &[f32], values: &[Vec<f32>], width: usize| {
            indices.len() == values.len()
                && indices.iter().all(|v| v.is_finite())
                && indices.windows(2).all(|p| p[0] < p[1])
                && values
                    .iter()
                    .all(|v| v.len() == width && v.iter().all(|v| v.is_finite()))
        };
        let mut translation = Vec::new();
        if let Some(track) = &self.delta_translation {
            if !keys(&track.indices, &track.values, 3) {
                return Err("invalid source delta translation keys".into());
            }
            translation.extend(track.indices.iter().zip(&track.values).map(|(frame, v)| {
                [
                    frame / self.fps,
                    v[0] * 0.0254,
                    v[2] * 0.0254,
                    -v[1] * 0.0254,
                ]
            }));
        }
        let mut rotation = Vec::new();
        if let Some(track) = &self.delta_rotation {
            if !keys(&track.indices, &track.values, 4) {
                return Err("invalid source delta rotation keys".into());
            }
            rotation.extend(
                track
                    .indices
                    .iter()
                    .zip(&track.values)
                    .map(|(frame, v)| [frame / self.fps, v[0], v[2], -v[1], v[3]]),
            );
        }
        Ok(
            (!translation.is_empty() || !rotation.is_empty()).then_some(AnimationRootMotion {
                seconds: self.frames as f32 / self.fps,
                translation,
                rotation,
            }),
        )
    }
}

#[derive(Deserialize)]
pub(crate) struct ActorCatalog {
    pub(crate) enemies: Vec<super::EnemyDefinition>,
    presentations: Vec<super::PresentationDefinition>,
    pub(crate) animations: Vec<super::AnimationDefinition>,
}
#[derive(Deserialize)]
struct SourceState {
    clips: Vec<(Option<String>, String)>,
}

// All Origins German and Crusader bodies use the same two rigid pieces.
// Bind the exported root joint and bounds once, even for no-hat variants.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegModel {
    bounds: [[f32; 3]; 2],
    bone_names: [String; 1],
}

fn leg_piece(name: &str, model: LegModel) -> super::EnemyGibPiece {
    let [low, high] = model.bounds;
    let [joint] = model.bone_names;
    let point = |x: f32, y: f32, z: f32| [x, z, -y].map(|n| n * crate::assets::SOURCE_UNIT_METERS);
    let mut hull = Vec::with_capacity(8);
    for x in [low[0], high[0]] {
        for y in [low[1], high[1]] {
            for z in [low[2], high[2]] {
                hull.push(point(x, y, z));
            }
        }
    }
    let [x, y, z] = std::array::from_fn(|i| (low[i] + high[i]) * 0.5);
    super::EnemyGibPiece {
        presentation: ContentId(format!("actor.{name}")),
        joint,
        // Both XModels reference the map's "gib" physics preset.
        physics: super::NativeModelPhysics {
            mass: 3.,
            bounce: 0.4,
            friction: 0.,
            bullet_force_scale: 1.,
            explosive_force_scale: 1.,
            gravity_scale: 1.,
            center: point(x, y, z),
            shapes: vec![hull],
        },
    }
}

#[test]
fn detached_leg_binding_uses_the_rigid_models_joint_and_native_bounds() {
    let model: LegModel = serde_json::from_value(serde_json::json!({
        "boneNames": ["j_knee_le"],
        "bounds": [[6., -4., -3.], [20., 10., 3.]]
    }))
    .unwrap();
    let piece = leg_piece("c_zom_buried_g_llegspawn", model);
    assert_eq!(piece.joint, "j_knee_le");
    assert_eq!(piece.presentation.0, "actor.c_zom_buried_g_llegspawn");
    let scale = crate::assets::SOURCE_UNIT_METERS;
    let hull = &piece.physics.shapes[0];
    assert_eq!(hull.len(), 8);
    assert!(hull.contains(&[6. * scale, -3. * scale, 4. * scale]));
    assert!(hull.contains(&[20. * scale, 3. * scale, -10. * scale]));
    assert_eq!(piece.physics.center, [13. * scale, 0., -3. * scale]);
}

pub(crate) fn bind(game: &mut GameDefinition, root: &Path) -> Result<(), String> {
    let catalog: ActorCatalog = super::read(&root.join("enemies.json"));
    game.content.enemies = catalog.enemies;
    game.content.presentations.extend(catalog.presentations);
    game.content.animations.extend(catalog.animations);
    if game
        .content
        .enemies
        .iter()
        .any(|enemy| enemy.gibs.is_none() && matches!(enemy.family.as_str(), "german" | "crusader"))
    {
        game.leg_pieces = Some(
            ["c_zom_buried_g_rlegspawn", "c_zom_buried_g_llegspawn"].map(|name| {
                let path = root.join(format!("model_export/{name}.native_model"));
                leg_piece(name, super::read(&path))
            }),
        );
    }
    let path = root.join("source-actor-clips.json");
    let scenes: Vec<Scene> =
        serde_json::from_slice(&std::fs::read(&path).map_err(|error| {
            format!("Required actor scene bindings {}: {error}", path.display())
        })?)
        .map_err(|error| format!("Invalid actor scene bindings {}: {error}", path.display()))?;
    let owned: BTreeSet<_> = game
        .content
        .enemies
        .iter()
        .flat_map(|enemy| {
            enemy
                .presentation
                .iter()
                .chain(enemy.parts.iter().map(|part| &part.presentation))
        })
        .cloned()
        .collect();
    for presentation in game
        .content
        .presentations
        .iter_mut()
        .filter(|presentation| owned.contains(&presentation.id))
    {
        let model = presentation.id.0.strip_prefix("actor.").ok_or_else(|| {
            format!(
                "Actor presentation {} has no explicit source model identity",
                presentation.id.0
            )
        })?;
        let source = if let Some(source) = scenes.iter().find(|scene| scene.model == model) {
            source
        } else if presentation.animations.is_empty() {
            continue;
        } else {
            return Err(format!(
                "Actor presentation {} has no exact exported animated source binding",
                presentation.id.0
            ));
        };

        let tracks_path = root.join(format!("actors/{}/source-tracks.json", source.machine));
        let tracks: BTreeMap<String, ClipTrack> =
            serde_json::from_slice(&std::fs::read(&tracks_path).map_err(|error| {
                format!(
                    "Required actor source tracks {}: {error}",
                    tracks_path.display()
                )
            })?)
            .map_err(|error| {
                format!(
                    "Invalid actor source tracks {}: {error}",
                    tracks_path.display()
                )
            })?;
        presentation.scene = Some(format!("{}#Scene0", source.scene));
        let states: BTreeMap<String, SourceState> =
            super::read(&root.join(format!("actors/{}/source-states.json", source.machine)));
        for (state, name) in [
            (super::EnemyCombat::FreezeDeath, "zm_death_freeze"),
            (
                super::EnemyCombat::FreezeDeathCrawl,
                "zm_death_freeze_crawl",
            ),
            (super::EnemyCombat::LightningDeath, "zm_death_tesla"),
            (
                super::EnemyCombat::LightningDeathCrawl,
                "zm_death_tesla_crawl",
            ),
            (super::EnemyCombat::ElectricStun, "zm_electric_stun"),
        ] {
            let Some(authored) = states.get(name) else {
                continue;
            };
            let mut clips = Vec::new();
            for (_, clip_name) in &authored.clips {
                let track = tracks
                    .get(clip_name)
                    .ok_or_else(|| format!("{model} lacks source {name} clip {clip_name}"))?;
                let path = source
                    .tracks
                    .iter()
                    .find(|clip| clip.name == *clip_name)
                    .and_then(|clip| clip.animation_path.as_ref())
                    .ok_or_else(|| format!("{model} lacks exported {name} clip {clip_name}"))?;
                let duration = track.frames as f32 / track.fps;
                let id = ContentId(format!("animation.{model}.{clip_name}"));
                let seconds = track
                    .notetracks
                    .iter()
                    .find(|(event, _)| event == "end")
                    .map_or(duration, |(_, frame)| frame / track.fps);
                if !game
                    .content
                    .animations
                    .iter()
                    .any(|animation| animation.id == id)
                {
                    game.content.animations.push(AnimationDefinition {
                        id: id.clone(),
                        path: path.clone(),
                        skeleton: presentation.id.clone(),
                        seconds: duration,
                        looping: track.looped,
                        notifications: track
                            .notetracks
                            .iter()
                            .map(|(event, frame)| AnimationNotification {
                                event: event.clone(),
                                seconds: frame / track.fps,
                            })
                            .collect(),
                        root_motion: track.motion()?,
                    });
                }
                if !presentation.animations.contains(&id) {
                    presentation.animations.push(id.clone());
                }
                clips.push(super::EnemyCombatClip {
                    animation: id,
                    seconds,
                    duration: Some(duration),
                    hits: Vec::new(),
                    stops: Vec::new(),
                });
            }
            for enemy in game
                .content
                .enemies
                .iter_mut()
                .filter(|enemy| enemy.presentation.as_ref() == Some(&presentation.id))
            {
                enemy.combat_states.insert(state, clips.clone());
            }
        }
        for animation in game
            .content
            .animations
            .iter_mut()
            .filter(|animation| animation.skeleton == presentation.id)
        {
            let name = animation.id.0.rsplit('.').next().unwrap_or("");
            let source_clip = source
                .tracks
                .iter()
                .find(|clip| clip.name == name)
                .ok_or_else(|| {
                    format!("Actor {} source clip {name} was not exported", source.model)
                })?;
            let label = source_clip.animation_path.as_ref().ok_or_else(|| {
                format!(
                    "Actor {} source clip {name} has no animated scene channels",
                    source.model
                )
            })?;

            let track = tracks.get(name).ok_or_else(|| {
                format!(
                    "Actor {} source clip {name} lacks timing/notifies",
                    source.model
                )
            })?;

            let seconds = track.frames as f32 / track.fps;

            let notifications = track
                .notetracks
                .iter()
                .map(|(event, frame)| {
                    let seconds = *frame / track.fps;

                    AnimationNotification {
                        seconds,
                        event: event.clone(),
                    }
                })
                .collect::<Vec<_>>();
            animation.path = label.clone();
            animation.seconds = seconds;
            animation.notifications = notifications;
            if game.map != crate::maps::MapId::Origins {
                animation.root_motion = track.motion()?;
            }
        }
    }
    bind_scripted(game, root)?;
    super::barriers::bind(game, root)
}

fn bind_scripted(game: &mut GameDefinition, root: &Path) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Model {
        model: String,
        tracks: Vec<Track>,
    }
    #[derive(Deserialize)]
    struct Track {
        name: String,
        animation_path: Option<String>,
        source: Option<ClipTrack>,
    }
    let models: Vec<Model> = super::read(&root.join("source-model-clips.json"));
    let origins = [
        "veh_t6_dlc_zm_robot_0",
        "veh_t6_dlc_zm_robot_1",
        "veh_t6_dlc_zm_robot_2",
        "veh_t6_dlc_zm_robot_foot_hatch",
        "c_zom_mech_body",
        "c_zom_mech_claw",
        "p6_anim_zm_barricade_board_01",
        "p6_anim_zm_barricade_board_02",
        "p6_anim_zm_barricade_board_03",
        "p6_anim_zm_barricade_board_04",
        "p6_anim_zm_barricade_board_05",
        "p6_anim_zm_barricade_board_06",
    ];
    let required: Vec<_> = if game.map == crate::maps::MapId::Origins {
        origins.to_vec()
    } else {
        models
            .iter()
            .filter(|m| {
                !m.tracks.is_empty()
                    && (m.model.starts_with("p6_anim_zm_") || m.model == "veh_t6_civ_bus_zombie")
            })
            .map(|m| m.model.as_str())
            .collect()
    };
    for model in required {
        let source = models
            .iter()
            .find(|entry| entry.model == model)
            .ok_or_else(|| {
                format!("Required scripted actor {model} has no exported clip bindings")
            })?;
        let skeleton = ContentId(format!("actor.{model}"));
        let presentation = game
            .content
            .presentations
            .iter_mut()
            .find(|p| p.id == skeleton)
            .ok_or_else(|| format!("Required scripted actor {model} has no presentation"))?;
        for clip in &source.tracks {
            let Some(path) = &clip.animation_path else {
                continue;
            };
            let track = clip.source.as_ref().ok_or_else(|| format!(
                "Scripted actor {model} clip {} lacks source timing; rerun export_animations.py", clip.name
            ))?;
            if !track.fps.is_finite() || track.fps <= 0. || track.frames == 0 {
                return Err(format!(
                    "Scripted actor {model} clip {} has invalid duration",
                    clip.name
                ));
            }
            if !root.join(path.split('#').next().unwrap()).is_file() {
                return Err(format!(
                    "Scripted actor {model} clip {} is missing: {path}",
                    clip.name
                ));
            }
            let id = ContentId(format!("animation.{model}.{}", clip.name));
            let animation = AnimationDefinition {
                id: id.clone(),
                path: path.clone(),
                skeleton: skeleton.clone(),
                seconds: track.frames as f32 / track.fps,
                notifications: track
                    .notetracks
                    .iter()
                    .map(|(event, frame)| AnimationNotification {
                        event: event.clone(),
                        seconds: frame / track.fps,
                    })
                    .collect(),
                looping: track.looped,
                root_motion: track
                    .motion()
                    .map_err(|e| format!("{model} {}: {e}", clip.name))?,
            };
            if let Some(existing) = game.content.animations.iter_mut().find(|a| a.id == id) {
                *existing = animation;
            } else {
                game.content.animations.push(animation);
            }
            if !presentation.animations.contains(&id) {
                presentation.animations.push(id);
            }
        }
    }
    Ok(())
}
