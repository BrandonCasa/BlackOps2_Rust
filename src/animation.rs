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
pub(crate) use transition::{AimBlend, ClipBlend, GoalWeight};

struct SceneLayer {
    node: BlendNodeIndex,
    seconds: f32,
    duration: f32,
    looping: bool,
    rate: f32,
    goal: GoalWeight,
    sprint_seam: Option<bool>,
}

// The 30 Hz sprint tracks normally move the socket at most 4.54 inches
// per frame. The ballistic knife and some pistols close the stride in a
// single 5–17 inch step, or start sprint-out with it.
const SPRINT_FRAME: f32 = 1. / 30.;

fn sprint_seam(clip: &AnimationClip, looping: bool) -> bool {
    let socket = AnimationTargetId::from_iter(["tag_view", "tag_ads", "tag_torso", "tag_weapon"]);
    let endpoint = if looping { clip.duration() } else { 0. };
    let inner = if looping {
        endpoint - SPRINT_FRAME
    } else {
        SPRINT_FRAME
    };
    let position = |t| clip.sample_clamped(animated_field!(Transform::translation), socket, t);
    position(endpoint)
        .zip(position(inner))
        .is_some_and(|(a, b)| a.distance_squared(b) > 5. * 5.)
}

impl SceneLayer {
    fn seek(&self, seconds: f32) -> f32 {
        let at = if self.looping && self.duration > 0. {
            seconds.rem_euclid(self.duration)
        } else {
            seconds.min(self.duration)
        };
        if self.sprint_seam != Some(true) {
            return at;
        }
        // Give the one-frame step the usual movement blend interval while
        // retaining the complete pose sequence and the original stride time.
        let span = (0.085 * self.rate).min(self.duration * 0.5);
        let (split, key) = if self.looping {
            (self.duration - span, self.duration - SPRINT_FRAME)
        } else {
            (span, SPRINT_FRAME)
        };
        if at < split {
            at / split * key
        } else {
            key + (at - split) / (self.duration - split) * (self.duration - key)
        }
    }
}

#[cfg(all(test, not(feature = "renzora")))]
#[test]
fn knife_wrap_keeps_the_stride_time_and_continuous_sprints_keep_their_keys() {
    use bevy::animation::animation_curves::{AnimatableCurve, AnimatableKeyframeCurve};
    let curve = |last: f32| {
        let mut clip = AnimationClip::default();
        clip.add_curve_to_target(
            AnimationTargetId::from_iter(["tag_view", "tag_ads", "tag_torso", "tag_weapon"]),
            AnimatableCurve::new(
                animated_field!(Transform::translation),
                AnimatableKeyframeCurve::new([
                    (0., Vec3::X * 8.67),
                    (29. / 30., Vec3::X * last),
                    (1., Vec3::X * 8.67),
                ])
                .unwrap(),
            ),
        );
        clip
    };
    let mut layer = SceneLayer {
        node: BlendNodeIndex::new(1),
        duration: 1.,
        seconds: 0.,
        looping: true,
        rate: 1. / 0.6,
        goal: default(),
        sprint_seam: Some(sprint_seam(&curve(23.46), true)),
    };
    assert_eq!(layer.seek(0.), 0.);
    assert_eq!(layer.seek(0.6 * layer.rate), 0.);
    assert!((layer.seek((0.6 - 0.085) * layer.rate) - 29. / 30.).abs() < 1e-5);
    assert!((layer.seek((0.6 - 0.0425) * layer.rate) - 29.5 / 30.).abs() < 1e-5);
    layer.sprint_seam = Some(sprint_seam(&curve(13.21), true));
    assert_eq!(layer.seek(0.98), 0.98);
    layer.sprint_seam = Some(true);
    layer.looping = false;
    layer.duration = 1. / 3.;
    assert!((layer.seek(0.085 * layer.rate) - SPRINT_FRAME).abs() < 1e-5);
    assert_eq!(layer.seek(layer.duration), layer.duration);
}

#[derive(Component, Default)]
#[require(AnimationPlayer, BlendGraphHandle)]
pub(crate) struct SceneClips {
    nodes: BTreeMap<String, BlendNodeIndex>,
    main: Option<BlendNodeIndex>,
    rest_node: Option<BlendNodeIndex>,
    layers: Vec<SceneLayer>,
    action_pair: Option<[(BlendNodeIndex, f32); 2]>,
    pub ready: bool,
}

#[derive(SystemParam)]
pub(crate) struct ClipAssets<'w> {
    pub server: Res<'w, AssetServer>,
    pub clips: Res<'w, Assets<AnimationClip>>,
    pub graphs: ResMut<'w, Assets<BlendGraph>>,
}
impl ClipAssets<'_> {
    fn clip(&self, node: BlendNodeIndex, graph: &BlendGraphHandle) -> Option<&AnimationClip> {
        let BlendNodeType::Clip(clip) = &self.graphs.get(&graph.0)?[node].node_type else {
            return None;
        };
        self.clips.get(clip)
    }
    pub fn duration(&self, node: BlendNodeIndex, graph: &BlendGraphHandle) -> Option<f32> {
        Some(self.clip(node, graph)?.duration())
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
    pub(crate) fn sample_sprint_seam(
        &mut self,
        player: &mut AnimationPlayer,
        graph: &BlendGraphHandle,
        assets: &ClipAssets,
    ) {
        let Some(layer) = self
            .layers
            .iter_mut()
            .find(|layer| Some(layer.node) == self.main)
        else {
            return;
        };
        if layer.sprint_seam.is_some() || layer.duration <= 2. * SPRINT_FRAME || layer.rate <= 0. {
            return;
        }
        let Some(clip) = assets.clip(layer.node, graph) else {
            return;
        };
        let discontinuous = sprint_seam(clip, layer.looping);
        layer.sprint_seam = Some(discontinuous);
        if discontinuous {
            player
                .play(layer.node)
                .set_seek_time(layer.seek(layer.seconds));
        }
    }

    /// A graph index can be recycled as soon as a layer finishes fading.
    pub(crate) fn layer_node(&self, path: &str) -> Option<BlendNodeIndex> {
        let node = *self.nodes.get(path)?;
        self.layers
            .iter()
            .any(|layer| layer.node == node)
            .then_some(node)
    }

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
        if self.blend_preloaded(node, duration, seconds, looping, blend, rate, dt, player) {
            self.retire_unused(graph, assets);
        }
        true
    }

    /// Blend nodes without evicting the other clips pinned by a viewmodel.
    /// Dynamic scenes can release unused nodes when the active set changed.
    pub(crate) fn blend_preloaded(
        &mut self,
        node: BlendNodeIndex,
        duration: f32,
        seconds: f32,
        looping: bool,
        blend: ClipBlend,
        rate: f32,
        dt: f32,
        player: &mut AnimationPlayer,
    ) -> bool {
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
                    sprint_seam: None,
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
        changed || retired
    }

    pub(crate) fn stop_layers(&mut self, player: &mut AnimationPlayer) {
        self.stop_pair(player);
        self.main = None;
        for layer in self.layers.drain(..) {
            player.stop(layer.node);
        }
    }
}

#[test]
fn sprint_crossfade_advances_the_old_pose_without_releasing_prefetched_tracks() {
    let mut scene = SceneClips::bound();
    let mut player = AnimationPlayer::default();
    let [enter, cycle, sights] = [1, 2, 3].map(BlendNodeIndex::new);
    scene.nodes.insert("sights".into(), sights);
    let blend = ClipBlend::crossfade(0.1);
    scene.blend_preloaded(enter, 0.5, 0.45, false, blend, 2., 0.05, &mut player);
    player.play(sights);
    scene.blend_preloaded(cycle, 1., 0.08, true, blend, 1., 0.05, &mut player);
    let outgoing = player.animation(enter).unwrap();
    assert_eq!(outgoing.seek_time(), 0.5);
    assert_eq!(outgoing.weight(), 0.5);
    assert_eq!(player.animation(cycle).unwrap().seek_time(), 0.08);
    scene.stop_layers(&mut player);
    assert!(player.animation(enter).is_none() && player.animation(cycle).is_none());
    assert!(player.animation(sights).is_some());
    assert_eq!(scene.nodes["sights"], sights);
}

#[derive(Component)]
pub(crate) struct RestPose(pub(crate) Transform);

impl SceneClips {
    /// A hip/ADS action pair shares one timeline and one incoming blend weight.
    pub(crate) fn pair_action(
        &mut self,
        player: &mut AnimationPlayer,
        main: BlendNodeIndex,
        aimed: BlendNodeIndex,
        ads: f32,
        seek: f32,
    ) {
        let base = player.play(main);
        let weight = base.weight();
        let hip = weight * (1. - ads);
        let aiming = weight * ads;
        base.set_weight(hip);
        player
            .play(aimed)
            .set_weight(aiming)
            .set_seek_time(seek)
            .pause();
        self.action_pair = Some([(main, hip), (aimed, aiming)]);
    }

    pub(crate) fn stop_pair(&mut self, player: &mut AnimationPlayer) {
        if let Some([_, (aimed, _)]) = self.action_pair.take() {
            player.stop(aimed);
        }
    }

    fn blending(&self) -> bool {
        self.layers.len() > 1
            || self
                .action_pair
                .is_some_and(|[(_, hip), (_, ads)]| hip > 0. && ads > 0.)
    }

    // A paired shot replaces its base layer in MP. Solo plays it directly.
    // Include each half once: the AN-94's ADS intro, for instance, leaves
    // tag_weapon rotation at rest while the hip intro keys that channel.
    fn contributors(&self) -> impl Iterator<Item = (BlendNodeIndex, f32)> {
        self.layers
            .iter()
            .filter(|layer| {
                self.action_pair
                    .is_none_or(|[(hip, _), _]| hip != layer.node)
            })
            .map(|layer| (layer.node, layer.goal.weight))
            .chain(self.action_pair.into_iter().flatten())
    }
}

#[test]
fn aiming_keeps_the_incoming_fire_weight_during_a_crossfade() {
    let mut player = AnimationPlayer::default();
    let mut scene = SceneClips::bound();
    let [hip, ads] = [1, 2].map(BlendNodeIndex::new);
    for position in [0., 0.25, 0.5, 0.75, 1.] {
        player.play(hip).set_weight(0.5);
        scene.pair_action(&mut player, hip, ads, position, 0.0625);
        let aimed = player.animation(ads).unwrap();
        assert_eq!(aimed.weight(), 0.5 * position);
        assert_eq!(
            player.animation(hip).unwrap().weight() + aimed.weight(),
            0.5
        );
        assert_eq!(aimed.seek_time(), 0.0625);
        assert_eq!(scene.blending(), position > 0. && position < 1.);
    }
    scene.stop_pair(&mut player);
    assert!(player.animation(ads).is_none());
    assert!(!scene.blending());
}

#[test]
fn an94_intro_rotation_blends_to_rest_without_counting_the_hip_layer_twice() {
    let mut scene = SceneClips::bound();
    let mut player = AnimationPlayer::default();
    let [hip, ads] = [1, 2].map(BlendNodeIndex::new);
    scene.blend_preloaded(hip, 0.2, 0.033, false, ClipBlend::CUT, 1., 0., &mut player);
    scene.pair_action(&mut player, hip, ads, 0.75, 0.033);
    let mut total = 0.;
    let mut keyed = 0.;
    for (node, weight) in scene.contributors() {
        total += weight;
        if node == hip {
            keyed += weight;
        }
    }
    assert_eq!((total, keyed), (1., 0.25));
    let mut pose = Transform::from_rotation(Quat::from_rotation_y(0.05));
    blend_rest_channels(&mut pose, &Transform::IDENTITY, [total, keyed, 0.], total);
    assert!(
        pose.rotation
            .abs_diff_eq(Quat::from_rotation_y(0.0125), 1e-5)
    );
}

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
    if !owners.iter().any(|(owner, _)| owner.blending()) {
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
        if !owner.blending() {
            continue;
        }
        let graph = graphs.get(&graph.0).expect("Sampled scene graph");
        let mut total = 0.;
        let mut weights = [0.; 3];
        for (node, weight) in owner.contributors() {
            total += weight;
            let BlendNodeType::Clip(clip) = &graph[node].node_type else {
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
                    contribution[index] = weight;
                }
            }
            for (weight, value) in weights.iter_mut().zip(contribution) {
                *weight += value;
            }
        }
        blend_rest_channels(&mut pose, &rest.0, weights, total);
    }
}

// Independent tracks such as ADS on tag_torso have no base keys.
// restore_rest_pose already handled any truly unanimated channels.
fn blend_rest_channels(pose: &mut Transform, rest: &Transform, weights: [f32; 3], total: f32) {
    if weights[0] > 0. && weights[0] < total {
        pose.translation = rest.translation.lerp(pose.translation, weights[0] / total);
    }
    if weights[1] > 0. && weights[1] < total {
        pose.rotation = rest.rotation.slerp(pose.rotation, weights[1] / total);
    }
    if weights[2] > 0. && weights[2] < total {
        pose.scale = rest.scale.lerp(pose.scale, weights[2] / total);
    }
}

#[test]
fn crossfading_actions_preserve_the_independent_sight_pose() {
    let sight = Transform::from_xyz(1., 0., 0.).with_rotation(Quat::from_rotation_y(0.1));
    let mut pose = sight;
    blend_rest_channels(&mut pose, &Transform::IDENTITY, [0.; 3], 1.);
    assert_eq!(pose, sight);
    blend_rest_channels(&mut pose, &Transform::IDENTITY, [0.25, 0., 1.], 1.);
    assert_eq!(pose.translation, Vec3::X * 0.25);
    assert_eq!(pose.rotation, sight.rotation);
}
