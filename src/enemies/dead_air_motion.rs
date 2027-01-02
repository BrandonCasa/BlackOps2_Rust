//! Layer the watch's Blender IK performances onto the actor's gait clock.
//! Both single player and co-op use these same keyed actions.
use super::{
    ActorRig, ClientRagdollRequested, EnemyAnimation, GameDefinition, LifeState, ScriptMotion,
    Vitality, Zombie, ragdoll::PhysicalRagdoll,
};
use crate::{
    animation::RestPose,
    combat_effects::Wounds,
    maps::{MapId, dead_air::crew::Crew},
    origins::content::AnimationDefinition,
};
use bevy::prelude::*;

// Blender actions in art/dead_air/actions/watch.blend are evaluated in the
// native parent-relative joint basis. Two contacts drive a full gait cycle.
// The source animation still owns pelvis, turn, planted feet and traversal.
const JOINTS: [&str; 33] = [
    "j_spinelower",
    "j_spineupper",
    "j_spine4",
    "j_neck",
    "j_head",
    "j_clavicle_le",
    "j_shoulder_le",
    "j_elbow_le",
    "j_wrist_le",
    "j_thumb_le_1",
    "j_thumb_le_2",
    "j_index_le_1",
    "j_index_le_2",
    "j_mid_le_1",
    "j_mid_le_2",
    "j_ring_le_1",
    "j_ring_le_2",
    "j_pinky_le_1",
    "j_pinky_le_2",
    "j_clavicle_ri",
    "j_shoulder_ri",
    "j_elbow_ri",
    "j_wrist_ri",
    "j_thumb_ri_1",
    "j_thumb_ri_2",
    "j_index_ri_1",
    "j_index_ri_2",
    "j_mid_ri_1",
    "j_mid_ri_2",
    "j_ring_ri_1",
    "j_ring_ri_2",
    "j_pinky_ri_1",
    "j_pinky_ri_2",
];
const STRIDE: usize = 8 * JOINTS.len();
const FRAMES: usize = 973;
const DATA: &[u8; STRIDE * 3 * FRAMES] = include_bytes!("dead_air_motion/watch.pose");

pub(crate) fn tracked(name: &str) -> bool {
    JOINTS.contains(&name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    Stand,
    Stride,
    Pursuit,
    Lunge,
    Hook,
}

struct Performance {
    offset: usize,
    weight: f32,
}

impl Performance {
    fn sample(crew: Crew, take: Take, phase: f32) -> Self {
        let (start, length) = match take {
            Take::Stand => (0, 288),
            Take::Stride => (289, 216),
            Take::Pursuit => (506, 128),
            Take::Lunge => (635, 168),
            Take::Hook => (804, 168),
        };
        let role = match crew {
            Crew::Diver => 0,
            Crew::Rigger => 1,
            Crew::Signalman => 2,
        };
        let position = phase.clamp(0., 1.) * length as f32;
        let frame = (position as usize).min(length - 1);
        Self {
            offset: (3 * start + role * (length + 1) + frame) * STRIDE,
            weight: position - frame as f32,
        }
    }

    fn joint(&self, index: usize) -> Quat {
        // Normalized four-component, signed 16-bit XYZW. Sign continuity is
        // established at bake time before the runtime spherical interpolation.
        let decode = |offset: usize| {
            let i = self.offset + index * 8 + offset;
            let component = |j: usize| i16::from_le_bytes([DATA[i + j], DATA[i + j + 1]]) as f32;
            Quat::from_xyzw(component(0), component(2), component(4), component(6)).normalize()
        };
        decode(0).slerp(decode(STRIDE), self.weight)
    }
}

// Find the surrounding planted feet on the looping source clock. A long
// shamble has uneven intervals. A time-based secondary oscillator drifts
// out of phase, particularly where the last foot crosses the clip seam.
fn gait(clip: &AnimationDefinition, elapsed: f32) -> (Take, f32) {
    let take = if clip.id.0.contains("sprint") || clip.id.0.contains("run") {
        Take::Pursuit
    } else {
        Take::Stride
    };
    if clip.seconds <= 0. {
        return (take, 0.);
    }
    let local = elapsed.rem_euclid(clip.seconds);
    let mut previous: Option<(f32, f32)> = None;
    let mut next = f32::INFINITY;
    for marker in &clip.notifications {
        let phase = if marker.event.starts_with("footstep_left") {
            0.
        } else if marker.event.starts_with("footstep_right") {
            0.5
        } else {
            continue;
        };
        let age = (local - marker.seconds).rem_euclid(clip.seconds);
        if previous.is_none_or(|(best, _)| age < best) {
            previous = Some((age, phase));
        }
        next = next.min(clip.seconds - age);
    }
    let Some((age, phase)) = previous else {
        return (take, local / clip.seconds);
    };
    (take, phase + 0.5 * age / (age + next).max(0.001))
}

// Both strike takes share an impact key, but have opposite leads. Fit each
// side of the key to its available time. A short second swipe can then start
// immediately after the first hand recovers without losing the hit marker.
const IMPACT: f32 = 27. / 56.;

fn attack(crew: Crew, hits: &[f32], elapsed: f32) -> (Take, f32) {
    let n = hits
        .windows(2)
        .take_while(|w| elapsed > (w[0] + w[1]) * 0.5)
        .count();
    let hit = hits[n];
    let lead = if n == 0 {
        hit
    } else {
        (hit - hits[n - 1]) * 0.5
    };
    let follow = hits.get(n + 1).map_or(0.49, |t| (t - hit) * 0.5);
    let phase = if elapsed < hit {
        IMPACT * (1. - (hit - elapsed) / lead.clamp(0.001, 0.45))
    } else {
        IMPACT + (1. - IMPACT) * (elapsed - hit) / follow.clamp(0.001, 0.49)
    };
    let take = if (n % 2 == 0) != (crew == Crew::Signalman) {
        Take::Lunge
    } else {
        Take::Hook
    };
    (take, phase.clamp(0., 1.))
}

pub(super) fn pose(
    game: Res<GameDefinition>,
    rigs: Query<&ActorRig>,
    actors: Query<
        (&Zombie, &Wounds, &Vitality),
        (Without<PhysicalRagdoll>, Without<ClientRagdollRequested>),
    >,
    mut joints: Query<&mut Transform, With<RestPose>>,
) {
    if game.map != MapId::DeadAir {
        return;
    }
    for rig in &rigs {
        // The head is a second skin rooted at the body's j_spine4. Keep its
        // neck and head identical to the body sockets used by hats and eyes.
        if !rig.ready
            || !rig.attached
            || (!rig.primary && rig.socket.as_deref() != Some("j_spine4"))
        {
            continue;
        }
        let Ok((zombie, wounds, life)) = actors.get(rig.owner) else {
            continue;
        };
        if life.state() != LifeState::ActorAlive
            || zombie.crawler
            || !matches!(zombie.motion, ScriptMotion::Free)
            || wounds.wind_pull.is_some()
            || wounds.shattered
        {
            continue;
        }
        let Some(enemy) = game.content.enemy(&zombie.definition) else {
            continue;
        };
        if enemy.family != "german" {
            continue;
        }
        let (stride, hits) = match zombie.action {
            EnemyAnimation::Walk | EnemyAnimation::Run | EnemyAnimation::Sprint => (
                zombie
                    .motion_clip
                    .and_then(|i| game.content.animations.get(i)),
                None,
            ),
            EnemyAnimation::Idle => (None, None),
            EnemyAnimation::Attack => (
                None,
                Some(
                    zombie
                        .combat_clip(enemy)
                        .map_or(enemy.attack_hits.as_slice(), |clip| clip.hits.as_slice()),
                ),
            ),
            _ => continue,
        };
        perform(
            Crew::for_owner(rig.owner),
            zombie.elapsed,
            stride,
            hits,
            rig.primary,
            &rig.sockets,
            &mut joints,
        );
    }
}

// Solo actors and replicated walkers use distinct rig components but the
// same clips and joint space. Each passes its own current playback time.
pub(crate) fn perform(
    crew: Crew,
    elapsed: f32,
    stride: Option<&AnimationDefinition>,
    hits: Option<&[f32]>,
    primary: bool,
    sockets: &std::collections::HashMap<String, Entity>,
    joints: &mut Query<&mut Transform, With<RestPose>>,
) {
    let (take, phase) = if let Some(hits) = hits.filter(|markers| !markers.is_empty()) {
        attack(crew, hits, elapsed)
    } else if let Some(clip) = stride {
        gait(clip, elapsed)
    } else {
        (Take::Stand, (elapsed / 2.4).rem_euclid(1.))
    };
    let pose = Performance::sample(crew, take, phase);
    // Ease from the previous native pose on entry. Never write translations,
    // root offsets, wound scales or the stationary lower chain.
    let t = (elapsed / 0.135).clamp(0., 1.);
    let weight = t * t * (3. - 2. * t);
    for (i, name) in JOINTS.iter().copied().enumerate() {
        if !primary && !matches!(name, "j_neck" | "j_head") {
            continue;
        }
        if let Some(&id) = sockets.get(name)
            && let Ok(mut joint) = joints.get_mut(id)
        {
            joint.rotation = joint.rotation.slerp(pose.joint(i), weight);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rounds::Gait,
        test_support::{ACTORS, GAME},
    };

    #[test]
    fn dense_takes_close_and_respect_elbow_limits_and_planted_feet() {
        use Take::*;
        for name in [
            "j_mainroot",
            "j_hip_le",
            "j_knee_le",
            "j_ankle_le",
            "j_ball_ri",
        ] {
            assert!(!tracked(name));
        }
        for crew in [Crew::Diver, Crew::Rigger, Crew::Signalman] {
            for (take, samples) in [
                (Stand, 288),
                (Stride, 216),
                (Pursuit, 128),
                (Lunge, 168),
                (Hook, 168),
            ] {
                let start = Performance::sample(crew, take, 0.);
                let end = Performance::sample(crew, take, 1.);
                for i in 0..JOINTS.len() {
                    assert!(start.joint(i).dot(end.joint(i)).abs() > 0.99999);
                }
                for k in 0..=samples {
                    let pose = Performance::sample(crew, take, k as f32 / samples as f32);
                    for i in [7, 21] {
                        let q = pose.joint(i);
                        assert!(q.is_normalized());
                        let angle = (q * Vec3::X).x.clamp(-1., 1.).acos().to_degrees();
                        assert!(angle <= 145., "{crew:?} {take:?} key {k}: {angle}");
                    }
                }
            }
        }
    }

    #[test]
    fn uneven_footfalls_and_alternating_impacts_match_the_game_clock() {
        let clip = ACTORS
            .animations
            .iter()
            .find(|clip| clip.id.0.ends_with("body_1a.ai_zombie_walk_v1"))
            .unwrap();
        for t in [0., 0.27, 1.11, clip.seconds - 0.01] {
            assert!((gait(clip, t).1 - gait(clip, t + clip.seconds).1).abs() < 1e-4);
        }
        assert!((gait(clip, 0.266667).1 - 0.5).abs() < 0.001);
        assert!(gait(clip, 1.10001).1 < 0.001);
        let hits = [0.5, 1.3, 1.67, 2.6];
        for (i, hit) in hits.into_iter().enumerate() {
            let (take, phase) = attack(Crew::Diver, &hits, hit);
            assert_eq!(phase, IMPACT);
            assert_eq!(take == Take::Lunge, i % 2 == 0);
            assert_ne!(attack(Crew::Signalman, &hits, hit).0, take);
            assert!(attack(Crew::Diver, &hits, hit - 0.1).1 < IMPACT);
            assert!(attack(Crew::Diver, &hits, hit + 0.1).1 > IMPACT);
        }
    }

    #[test]
    fn crew_pose_moves_only_active_dead_air_rigs_and_preserves_joint_offsets() {
        let mut game = GAME.clone();
        let enemy = ACTORS
            .enemies
            .iter()
            .find(|enemy| enemy.id.0 == "enemy.zombie")
            .unwrap();
        game.content.enemies = vec![enemy.clone()];
        let mut app = App::new();
        app.insert_resource(game).add_systems(Update, pose);
        let mut zombie = Zombie::new(Vec3::ZERO, enemy.id.clone(), Gait::Walk);
        zombie.elapsed = 1.1;
        let owner = app
            .world_mut()
            .spawn((zombie, Vitality::ordinary_actor(150, 150).unwrap()))
            .id();
        let rest = Transform::from_xyz(0.1, 0.35, 0.);
        let joint = app.world_mut().spawn((rest, RestPose(rest))).id();
        app.world_mut().spawn(ActorRig::fixture(
            owner,
            enemy.presentation.clone().unwrap(),
            [("j_spineupper".into(), joint)].into(),
        ));
        app.update();
        assert_eq!(app.world().get::<Transform>(joint), Some(&rest));
        app.world_mut().resource_mut::<GameDefinition>().map = MapId::DeadAir;
        app.update();
        let animated = *app.world().get::<Transform>(joint).unwrap();
        assert_ne!(animated.rotation, rest.rotation);
        assert_eq!(animated.translation, rest.translation);
        app.world_mut()
            .entity_mut(owner)
            .insert(ClientRagdollRequested);
        app.update();
        assert_eq!(app.world().get::<Transform>(joint), Some(&animated));
    }
}
