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

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct GoalWeight {
    pub weight: f32,
    pub target: f32,
    time: f32,
}

impl GoalWeight {
    pub fn set(&mut self, target: f32, seconds: f32) {
        let old = std::mem::replace(&mut self.target, target);
        if seconds == 0. {
            self.time = 0.;
            self.weight = target;
            return;
        }
        if self.weight == 0. {
            self.weight = 0.001 * target
        }
        let delta = target - self.weight;
        self.time = if delta == 0. || delta * (target - old) > 0. {
            seconds
        } else {
            seconds.min(self.time)
        };
        if target != 0. {
            let fraction = if delta > 0. {
                delta / target
            } else {
                -delta / self.weight
            };
            self.time = self.time.max(seconds * fraction);
        }
    }
    pub fn advance(&mut self, dt: f32) -> f32 {
        if self.time > dt {
            let next = self.weight + ((self.target - self.weight) * dt) / self.time;
            self.time -= dt;
            self.weight = if next < 1.0000001e-6 {
                0.001 * self.target
            } else {
                next
            };
        } else {
            self.time = 0.;
            self.weight = self.target;
        }
        self.weight
    }
}

#[derive(Copy, Clone)]
pub(crate) struct ClipBlend {
    pub incoming: f32,
    pub outgoing: f32,
}

impl ClipBlend {
    pub const fn crossfade(seconds: f32) -> Self {
        Self {
            outgoing: seconds,
            incoming: seconds,
        }
    }
    pub const CUT: Self = Self::crossfade(0.);
}

pub(crate) fn clip_binding<'a>(
    game: &'a GameDefinition,
    source: &Handle<Gltf>,
    name: &str,
) -> Option<Option<&'a str>> {
    let table = game.scene_animations.get(source.path()?.path().to_str()?)?;
    table.get(name).map(|s| s.as_deref())
}
pub(crate) fn clip_path<'a>(
    game: &'a GameDefinition,
    source: &Handle<Gltf>,
    name: &str,
) -> Option<&'a str> {
    clip_binding(game, source, name)?
}

#[derive(SystemParam)]
pub(crate) struct ClipAssets<'w> {
    pub clips: Res<'w, Assets<AnimationClip>>,
    pub graphs: ResMut<'w, Assets<BlendGraph>>,
    pub server: Res<'w, AssetServer>,
}

impl ClipAssets<'_> {
    pub fn duration(&self, node: BlendNodeIndex, graph: &BlendGraphHandle) -> Option<f32> {
        let g = self.graphs.get(&graph.0)?;
        match &g[node].node_type {
            BlendNodeType::Clip(h) => self.clips.get(h).map(AnimationClip::duration),
            _ => None,
        }
    }
    fn ensure(&mut self, h: &mut BlendGraphHandle) {
        if !self.graphs.contains(&h.0) {
            h.0 = self.graphs.add(BlendGraph::new())
        }
    }
}

struct Track {
    key: BlendNodeIndex,
    length: f32,
    clock: f32,
    speed: f32,
    repeat: bool,
    gain: GoalWeight,
}

impl Track {
    fn position(&self, offset: f32) -> f32 {
        let t = self.clock + self.speed * offset;
        if self.repeat && self.length > 0. {
            t.rem_euclid(self.length)
        } else {
            t.min(self.length)
        }
    }
}

#[derive(Default, Component)]
#[require(AnimationPlayer, BlendGraphHandle)]
pub(crate) struct SceneClips {
    pub ready: bool,
    current: Option<BlendNodeIndex>,
    neutral: Option<BlendNodeIndex>,
    paths: BTreeMap<String, BlendNodeIndex>,
    tracks: Vec<Track>,
}

impl SceneClips {
    pub fn bound() -> Self {
        Self {
            ready: true,
            ..default()
        }
    }
    pub(crate) fn handoff(&self, player: &mut AnimationPlayer, dt: f32) -> bool {
        if !self.ready {
            return false;
        }
        for t in &self.tracks {
            if let Some(a) = player.animation_mut(t.key) {
                a.set_seek_time(t.position(dt));
            }
        }
        !self.tracks.is_empty()
    }
    pub fn node(
        &mut self,
        path: &str,
        graph: &mut BlendGraphHandle,
        assets: &mut ClipAssets,
    ) -> Option<(BlendNodeIndex, f32)> {
        let id = match self.paths.get(path) {
            Some(&id) => id,
            None => {
                assets.ensure(graph);
                let mut g = assets.graphs.get_mut(&graph.0).unwrap();
                let root = g.root;
                let clip = assets.server.load(path.to_string());
                let hole = g.nodes().find(|&i| {
                    i != root
                        && Some(i) != self.neutral
                        && matches!(g[i].node_type, BlendNodeType::Blend)
                });
                let id = match hole {
                    Some(i) => {
                        g[i].node_type = BlendNodeType::Clip(clip);
                        i
                    }
                    None => g.add_clip(clip, 1., root),
                };
                self.paths.insert(path.into(), id);
                id
            }
        };
        assets.duration(id, graph).map(|time| (id, time))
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
        let (key, length) = match path {
            Some(p) => match self.node(p, graph, assets) {
                Some(pair) => pair,
                None => return false,
            },
            None => {
                let rest = self.neutral.get_or_insert_with(|| {
                    assets.ensure(graph);
                    let mut g = assets.graphs.get_mut(&graph.0).unwrap();
                    let parent = g.root;
                    g.add_blend(1., parent)
                });
                (*rest, 0.)
            }
        };
        if !self.ready {
            return false;
        }
        let switch = self.current != Some(key) || player.animation(key).is_none();
        if switch {
            self.current = Some(key);
            let reset = self.tracks.is_empty() || player.playing_animations().next().is_none();
            if reset {
                player.stop_all();
                self.tracks.clear();
            }
            let mut reused = false;
            for t in &mut self.tracks {
                t.gain.set(0., blend.outgoing);
                if t.key == key {
                    t.gain.set(1., blend.incoming);
                    reused = true;
                }
            }
            if !reused {
                let mut gain = GoalWeight::default();
                gain.set(1., if reset { 0. } else { blend.incoming });
                self.tracks.push(Track {
                    gain,
                    key,
                    length,
                    clock: seconds,
                    speed: rate,
                    repeat: looping,
                });
            }
        }
        let before = self.tracks.len();
        self.tracks.retain_mut(|t| {
            let gain = t.gain.advance(dt);
            if t.key == key {
                t.clock = seconds;
                t.speed = rate;
                t.repeat = looping;
            } else if gain == 0. {
                player.stop(t.key);
                return false;
            } else {
                t.clock += t.speed * dt;
            }
            let active = player.play(t.key);
            active
                .set_weight(gain)
                .set_seek_time(t.position(0.))
                .pause();
            true
        });
        if switch || before != self.tracks.len() {
            if let Some(mut g) = assets.graphs.get_mut(&graph.0) {
                self.paths.retain(|_, id| {
                    let keep = self.tracks.iter().any(|t| t.key == *id);
                    if !keep {
                        g[*id].node_type = BlendNodeType::Blend
                    }
                    keep
                });
            }
        }
        true
    }
}

#[derive(Component)]
pub(crate) struct RestPose(pub(crate) Transform);
#[derive(SystemParam)]
pub(crate) struct SceneJoints<'w, 's> {
    links: Query<'w, 's, &'static ChildOf>,
    tree: Query<'w, 's, &'static Children>,
    nested: Query<'w, 's, (), With<WorldAssetRoot>>,
    playback: Query<'w, 's, (), With<AnimationPlayer>>,
    skin: Query<'w, 's, &'static SkinnedMesh>,
    labels: Query<'w, 's, &'static Name>,
    local: Query<'w, 's, &'static Transform>,
}

impl SceneJoints<'_, '_> {
    pub fn bind(&self, owner: Entity, commands: &mut Commands) {
        let mut pending = vec![owner];
        let mut bones = HashSet::<Entity>::new();
        while let Some(id) = pending.pop() {
            if id != owner {
                if self.nested.contains(id) {
                    continue;
                }
                if self.playback.contains(id) {
                    commands.entity(id).remove::<AnimationPlayer>();
                }
                if let Ok(mesh) = self.skin.get(id) {
                    bones.extend(mesh.joints.iter().copied())
                }
            }
            if let Ok(children) = self.tree.get(id) {
                pending.extend(children.iter());
            }
        }
        let mut chain = Vec::new();
        for &bone in &bones {
            chain.clear();
            for parent in std::iter::once(bone).chain(self.links.iter_ancestors(bone)) {
                if !bones.contains(&parent) {
                    break;
                }
                chain.push(self.labels.get(parent).expect("Exported joint name"));
            }
            let key = AnimationTargetId::from_names(chain.iter().rev().copied());
            let rest = *self.local.get(bone).expect("Exported joint bind transform");
            commands
                .entity(bone)
                .insert((AnimatedBy(owner), RestPose(rest), key));
        }
    }
}

#[derive(SystemSet, Debug, Copy, Clone, Hash, Eq, PartialEq)]
pub(crate) struct AnimationPoseModifiers;
pub(crate) struct GameAnimationPlugin;
impl Plugin for GameAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            PostUpdate,
            AnimationPoseModifiers.before(bevy::transform::TransformSystems::Propagate),
        )
        .add_observer(attach);
        #[cfg(not(feature = "renzora"))]
        app.add_systems(
            PostUpdate,
            (
                reset.before(bevy::app::AnimationSystems),
                complete
                    .before(AnimationPoseModifiers)
                    .after(bevy::app::AnimationSystems),
            ),
        );
        #[cfg(feature = "renzora")]
        app.add_systems(
            AnimationApply,
            (
                reset.before(AnimationApplySystems::Apply),
                complete.after(AnimationApplySystems::Apply),
            ),
        );
    }
}

fn attach(
    event: On<WorldInstanceReady>,
    joints: SceneJoints,
    mut cmd: Commands,
    mut scenes: Query<&mut SceneClips, Without<crate::presentation::Rig>>,
) {
    let id = event.entity;
    let Ok(mut scene) = scenes.get_mut(id) else {
        return;
    };
    joints.bind(id, &mut cmd);
    scene.ready = true;
}

fn reset(mut bones: Query<(&mut Transform, &RestPose)>) {
    for (mut current, base) in &mut bones {
        current.set_if_neq(base.0);
    }
}

// Each channel gets bind-pose weight from tracks that have no key for it.
fn complete(
    scenes: Query<(&SceneClips, &BlendGraphHandle)>,
    graphs: Res<Assets<BlendGraph>>,
    clips: Res<Assets<AnimationClip>>,
    mut bones: Query<
        (&AnimatedBy, &AnimationTargetId, &RestPose, &mut Transform),
        Changed<Transform>,
    >,
) {
    if scenes.iter().all(|(s, _)| s.tracks.len() < 2) {
        return;
    }
    let pos = animated_field!(Transform::translation);
    let rot = animated_field!(Transform::rotation);
    let size = animated_field!(Transform::scale);
    let keys = [pos.evaluator_id(), rot.evaluator_id(), size.evaluator_id()];
    for (parent, id, base, mut current) in &mut bones {
        let Ok((scene, handle)) = scenes.get(parent.0) else {
            continue;
        };
        if scene.tracks.len() < 2 {
            continue;
        }
        let g = graphs.get(&handle.0).expect("Sampled scene graph");
        let mut sum = 0.;
        let mut coverage = [0.; 3];
        for t in &scene.tracks {
            sum += t.gain.weight;
            let BlendNodeType::Clip(h) = &g[t.key].node_type else {
                continue;
            };
            let Some(clip) = clips.get(h) else { continue };
            let Some(curves) = clip.curves_for_target(*id) else {
                continue;
            };
            let mut seen = [false; 3];
            for curve in curves {
                let channel = curve.0.evaluator_id();
                for k in 0..3 {
                    if channel == keys[k] {
                        if !seen[k] {
                            coverage[k] += t.gain.weight;
                        }
                        seen[k] = true;
                        break;
                    }
                }
            }
        }
        if sum > 0. {
            let [p, r, s] = coverage.map(|x| (x / sum).min(1.));
            current.translation = base.0.translation.lerp(current.translation, p);
            current.rotation = base.0.rotation.slerp(current.rotation, r);
            current.scale = base.0.scale.lerp(current.scale, s);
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
