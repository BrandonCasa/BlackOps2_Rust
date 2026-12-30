use crate::assets::GameDefinition;
#[cfg(not(feature = "renzora"))]
pub(crate) use bevy::animation::graph::{
    AnimationGraphHandle as BlendGraphHandle, AnimationNodeIndex as BlendNodeIndex,
};
#[cfg(feature = "renzora")]
pub(crate) use bevy::animation::graph::{BlendGraphHandle, BlendNodeIndex};
#[cfg(not(feature = "renzora"))]
use bevy::animation::{
    animation_curves::AnimatableProperty,
    graph::{AnimationGraph as BlendGraph, AnimationNodeType as BlendNodeType},
};
#[cfg(feature = "renzora")]
use bevy::animation::{
    animation_curves::BlendableProperty,
    graph::{BlendGraph, BlendNodeType},
};
use bevy::{
    animation::{AnimatedBy, AnimationTargetId, animated_field},
    ecs::system::SystemParam,
    mesh::skinning::SkinnedMesh,
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
use std::collections::{BTreeMap, HashSet};

mod transition;
pub(crate) use transition::{ClipBlend, GoalWeight};

struct SceneLayer {
    node: BlendNodeIndex,
    seconds: f32,
    duration: f32,
    looping: bool,
    rate: f32,
    goal: GoalWeight,
}

impl SceneLayer {
    fn seek(&self, seconds: f32) -> f32 {
        if self.looping && self.duration > 0. {
            seconds.rem_euclid(self.duration)
        } else {
            seconds.min(self.duration)
        }
    }
}

#[derive(Component, Default)]
#[require(AnimationPlayer, BlendGraphHandle)]
pub(crate) struct SceneClips {
    nodes: BTreeMap<String, BlendNodeIndex>,
    main: Option<BlendNodeIndex>,
    rest_node: Option<BlendNodeIndex>,
    layers: Vec<SceneLayer>,
    pub ready: bool,
}

#[derive(SystemParam)]
pub(crate) struct ClipAssets<'w> {
    pub server: Res<'w, AssetServer>,
    pub clips: Res<'w, Assets<AnimationClip>>,
    pub graphs: ResMut<'w, Assets<BlendGraph>>,
}
impl ClipAssets<'_> {
    pub fn duration(&self, node: BlendNodeIndex, graph: &BlendGraphHandle) -> Option<f32> {
        let BlendNodeType::Clip(clip) = &self.graphs.get(&graph.0)?[node].node_type else {
            return None;
        };
        Some(self.clips.get(clip)?.duration())
    }
}

pub(crate) fn clip_path<'a>(
    game: &'a GameDefinition,
    source: &Handle<Gltf>,
    name: &str,
) -> Option<&'a str> {
    clip_binding(game, source, name).flatten()
}

/// None means missing data. Some(None) means a bind-only pose.
pub(crate) fn clip_binding<'a>(
    game: &'a GameDefinition,
    source: &Handle<Gltf>,
    name: &str,
) -> Option<Option<&'a str>> {
    let scene = source.path()?.path().to_str()?;
    game.scene_clip(scene, name)
}

impl SceneClips {
    #[cfg(feature = "dev-tools")]
    pub(crate) fn playing<'a>(
        &'a self,
        player: &'a AnimationPlayer,
    ) -> impl Iterator<Item = (&'a str, f32, f32)> + 'a {
        self.nodes.iter().filter_map(move |(path, &node)| {
            let active = player.animation(node)?;
            Some((path.as_str(), active.seek_time(), active.weight()))
        })
    }

    // Physics needs two consecutive poses to estimate velocity.
    pub(crate) fn handoff(&self, player: &mut AnimationPlayer, dt: f32) -> bool {
        if !self.ready || self.layers.is_empty() {
            return false;
        }
        for layer in &self.layers {
            if let Some(active) = player.animation_mut(layer.node) {
                active.set_seek_time(layer.seek(layer.seconds + layer.rate * dt));
            }
        }
        true
    }

    pub fn bound() -> Self {
        Self {
            ready: true,
            ..Default::default()
        }
    }
    pub fn node(
        &mut self,
        path: &str,
        graph: &mut BlendGraphHandle,
        assets: &mut ClipAssets,
    ) -> Option<(BlendNodeIndex, f32)> {
        if let Some(&node) = self.nodes.get(path) {
            return Some((node, assets.duration(node, graph)?));
        }
        if !assets.graphs.contains(&graph.0) {
            graph.0 = assets.graphs.add(BlendGraph::new());
        }
        let mut owned = assets.graphs.get_mut(&graph.0).unwrap();
        let rest_node = self.rest_node;
        let node = *self.nodes.entry(path.to_owned()).or_insert_with(|| {
            let clip = assets.server.load(path.to_owned());
            let empty = owned.nodes().find(|&node| {
                node != owned.root
                    && Some(node) != rest_node
                    && matches!(owned[node].node_type, BlendNodeType::Blend)
            });
            if let Some(node) = empty {
                owned[node].node_type = BlendNodeType::Clip(clip);
                node
            } else {
                let root = owned.root;
                owned.add_clip(clip, 1., root)
            }
        });
        let BlendNodeType::Clip(clip) = &owned[node].node_type else {
            unreachable!()
        };
        Some((node, assets.clips.get(clip)?.duration()))
    }

    fn retire_unused(&mut self, graph: &BlendGraphHandle, assets: &mut ClipAssets) {
        let Some(mut owned) = assets.graphs.get_mut(&graph.0) else {
            return;
        };
        self.nodes.retain(|_, node| {
            if self.layers.iter().any(|layer| layer.node == *node) {
                return true;
            }
            owned[*node].node_type = BlendNodeType::Blend;
            false
        });
    }

    pub fn sample(
        &mut self,
        path: &str,
        seconds: f32,
        looping: bool,
        player: &mut AnimationPlayer,
        graph: &mut BlendGraphHandle,
        assets: &mut ClipAssets,
    ) -> bool {
        self.sample_transition(
            Some(path),
            seconds,
            looping,
            ClipBlend::CUT,
            1.,
            0.,
            player,
            graph,
            assets,
        )
    }

    /// Bevy's AnimationTransitions skips paused clips and overwrites their weights.
    pub fn sample_transition(
        &mut self,
        path: Option<&str>,
        seconds: f32,
        looping: bool,
        blend: ClipBlend,
        rate: f32,
        dt: f32,
        player: &mut AnimationPlayer,
        graph: &mut BlendGraphHandle,
        assets: &mut ClipAssets,
    ) -> bool {
        let (node, duration) = if let Some(path) = path {
            let Some(sample) = self.node(path, graph, assets) else {
                return false;
            };
            sample
        } else if let Some(node) = self.rest_node {
            (node, 0.)
        } else {
            if !assets.graphs.contains(&graph.0) {
                graph.0 = assets.graphs.add(BlendGraph::new());
            }
            let mut owned = assets.graphs.get_mut(&graph.0).unwrap();
            let root = owned.root;
            let node = owned.add_blend(1., root);
            self.rest_node = Some(node);
            (node, 0.)
        };
        if !self.ready {
            return false;
        }
        let changed = self.main != Some(node) || player.animation(node).is_none();
        if changed {
            let initial = self.layers.is_empty() || player.playing_animations().next().is_none();
            if initial {
                self.layers.clear();
                player.stop_all();
            }
            for layer in &mut self.layers {
                layer.goal.set(0., blend.outgoing);
            }
            if let Some(layer) = self.layers.iter_mut().find(|layer| layer.node == node) {
                layer.goal.set(1., blend.incoming);
            } else {
                let mut goal = GoalWeight::default();
                goal.set(1., if initial { 0. } else { blend.incoming });
                self.layers.push(SceneLayer {
                    node,
                    seconds,
                    duration,
                    looping,
                    rate,
                    goal,
                });
            }
            self.main = Some(node);
        }
        let mut retired = false;
        self.layers.retain_mut(|layer| {
            let weight = layer.goal.advance(dt);
            if layer.node != node && weight == 0. {
                player.stop(layer.node);
                retired = true;
                return false;
            }
            if layer.node == node {
                layer.seconds = seconds;
                layer.looping = looping;
                layer.rate = rate;
            } else {
                layer.seconds += dt * layer.rate;
            }
            player
                .play(layer.node)
                .set_weight(weight)
                .set_seek_time(layer.seek(layer.seconds))
                .pause();
            true
        });
        if changed || retired {
            self.retire_unused(graph, assets);
        }
        true
    }
}

#[derive(Component)]
pub(crate) struct RestPose(pub(crate) Transform);

#[derive(SystemParam)]
pub(crate) struct SceneJoints<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    parents: Query<'w, 's, &'static ChildOf>,
    names: Query<'w, 's, &'static Name>,
    poses: Query<'w, 's, &'static Transform>,
    skins: Query<'w, 's, &'static SkinnedMesh>,
    players: Query<'w, 's, (), With<AnimationPlayer>>,
    roots: Query<'w, 's, (), With<WorldAssetRoot>>,
}
impl SceneJoints<'_, '_> {
    pub fn bind(&self, owner: Entity, commands: &mut Commands) {
        let mut joints = HashSet::new();
        let mut stack = vec![owner];
        while let Some(root) = stack.pop() {
            let Ok(children) = self.children.get(root) else {
                continue;
            };
            for entity in children.iter() {
                // Models fitted to a vehicle own their own skeleton and playback clock.
                if self.roots.contains(entity) {
                    continue;
                }
                stack.push(entity);
                if let Ok(skin) = self.skins.get(entity) {
                    joints.extend(skin.joints.iter().copied());
                }
                if self.players.contains(entity) {
                    commands.entity(entity).remove::<AnimationPlayer>();
                }
            }
        }
        let mut path = Vec::new();
        for &joint in &joints {
            path.extend(
                std::iter::once(joint)
                    .chain(self.parents.iter_ancestors(joint))
                    .take_while(|entity| joints.contains(entity))
                    .map(|entity| self.names.get(entity).expect("Exported joint name")),
            );
            commands.entity(joint).insert((
                AnimationTargetId::from_names(path.drain(..).rev()),
                AnimatedBy(owner),
                RestPose(
                    *self
                        .poses
                        .get(joint)
                        .expect("Exported joint bind transform"),
                ),
            ));
        }
    }
}

#[test]
fn binding_a_parent_leaves_nested_model_players_intact() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let bus = world.spawn(SceneClips::default()).id();
    let imported = world.spawn((ChildOf(bus), AnimationPlayer::default())).id();
    let driver = world
        .spawn((
            ChildOf(imported),
            WorldAssetRoot(default()),
            SceneClips::default(),
        ))
        .id();
    let driver_node = world
        .spawn((ChildOf(driver), AnimationPlayer::default()))
        .id();
    world
        .run_system_once(move |mut commands: Commands, joints: SceneJoints| {
            joints.bind(bus, &mut commands);
        })
        .unwrap();
    assert!(world.get::<AnimationPlayer>(imported).is_none());
    assert!(world.get::<AnimationPlayer>(driver).is_some());
    assert!(world.get::<AnimationPlayer>(driver_node).is_some());
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AnimationPoseModifiers;

pub(crate) struct GameAnimationPlugin;
impl Plugin for GameAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(bind_scene).configure_sets(
            PostUpdate,
            AnimationPoseModifiers.before(bevy::transform::TransformSystems::Propagate),
        );
        #[cfg(feature = "renzora")]
        app.add_systems(
            AnimationApply,
            (
                restore_rest_pose.before(AnimationApplySystems::Apply),
                blend_scene_rest.after(AnimationApplySystems::Apply),
            ),
        );
        #[cfg(not(feature = "renzora"))]
        app.add_systems(
            PostUpdate,
            (
                restore_rest_pose.before(bevy::app::AnimationSystems),
                blend_scene_rest
                    .after(bevy::app::AnimationSystems)
                    .before(AnimationPoseModifiers),
            ),
        );
    }
}
fn bind_scene(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    mut owners: Query<&mut SceneClips, Without<crate::presentation::Rig>>,
    joints: SceneJoints,
) {
    if let Ok(mut owner) = owners.get_mut(event.entity) {
        joints.bind(event.entity, &mut commands);
        owner.ready = true;
    }
}
fn restore_rest_pose(mut targets: Query<(&RestPose, &mut Transform)>) {
    for (rest, mut pose) in &mut targets {
        pose.set_if_neq(rest.0);
    }
}

// Bevy normalizes only keyed curves. Missing channels still need their share of the rest pose.
fn blend_scene_rest(
    owners: Query<(&SceneClips, &BlendGraphHandle)>,
    graphs: Res<Assets<BlendGraph>>,
    clips: Res<Assets<AnimationClip>>,
    mut targets: Query<
        (&RestPose, &AnimatedBy, &AnimationTargetId, &mut Transform),
        Changed<Transform>,
    >,
) {
    if !owners.iter().any(|(owner, _)| owner.layers.len() > 1) {
        return;
    }
    let translation = animated_field!(Transform::translation);
    let rotation = animated_field!(Transform::rotation);
    let scale = animated_field!(Transform::scale);
    let properties = [
        translation.evaluator_id(),
        rotation.evaluator_id(),
        scale.evaluator_id(),
    ];
    for (rest, animated, target, mut pose) in &mut targets {
        let Ok((owner, graph)) = owners.get(animated.0) else {
            continue;
        };
        if owner.layers.len() < 2 {
            continue;
        }
        let graph = graphs.get(&graph.0).expect("Sampled scene graph");
        let total: f32 = owner.layers.iter().map(|layer| layer.goal.weight).sum();
        let mut weights = [0.; 3];
        for layer in &owner.layers {
            let BlendNodeType::Clip(clip) = &graph[layer.node].node_type else {
                continue;
            };
            let Some(curves) = clips
                .get(clip)
                .and_then(|clip| clip.curves_for_target(*target))
            else {
                continue;
            };
            let mut contribution = [0.; 3];
            for curve in curves {
                let id = curve.0.evaluator_id();
                if let Some(index) = properties.iter().position(|property| *property == id) {
                    contribution[index] = layer.goal.weight;
                }
            }
            for (weight, value) in weights.iter_mut().zip(contribution) {
                *weight += value;
            }
        }
        if total > 0. {
            pose.translation = rest
                .0
                .translation
                .lerp(pose.translation, (weights[0] / total).min(1.));
            pose.rotation = rest
                .0
                .rotation
                .slerp(pose.rotation, (weights[1] / total).min(1.));
            pose.scale = rest.0.scale.lerp(pose.scale, (weights[2] / total).min(1.));
        }
    }
}
