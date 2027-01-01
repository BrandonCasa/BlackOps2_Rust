//! Add the crew's upper-body performance to the sampled skeleton. The source
//! clip still owns the feet, root motion, and the actual melee contact times.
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

// C1 rise and release, with independently timed anticipation and recovery.
fn beat(offset: f32, lead: f32, trail: f32) -> f32 {
    let x = (1. - offset.abs() / if offset < 0. { lead } else { trail }).max(0.);
    x * x * (3. - 2. * x)
}

// Strides vary even within one limping walk cycle. Use the planted foot
// markers rather than a second clock that would drift on long approaches.
fn footfall(clip: &AnimationDefinition, elapsed: f32) -> f32 {
    if clip.seconds <= 0. {
        return 0.;
    }
    let mut weight = 0.;
    let half = 0.5 * clip.seconds;
    let local = elapsed.rem_euclid(clip.seconds);
    for marker in &clip.notifications {
        let side = if marker.event.starts_with("footstep_left") {
            1.
        } else if marker.event.starts_with("footstep_right") {
            -1.
        } else {
            continue;
        };
        let mut phase = local - marker.seconds;
        if phase > half {
            phase -= clip.seconds;
        } else if phase < -half {
            phase += clip.seconds;
        }
        weight += side * beat(phase, 0.14, 0.28);
    }
    weight.clamp(-1., 1.)
}

// Time the shoulder check just before each hit, then let the head and hands
// carry through. A multi-swipe clip gets a full wind-up per damage marker.
fn strike(hits: &[f32], elapsed: f32) -> (f32, f32) {
    let mut drive = 0.;
    let mut follow = 0.;
    for hit in hits {
        let t = elapsed - hit;
        drive += beat(t, 0.15, 0.19) - 0.7 * beat(t + 0.17, 0.16, 0.12);
        follow += beat(t - 0.085, 0.12, 0.22);
    }
    (drive.clamp(-1., 1.), follow.min(1.))
}

#[derive(Default)]
struct Pose {
    // On these rigs the spine's local X is up and Y points forward.
    // Components are yaw, side bend and forward pitch in degrees.
    torso: Vec3,
    head: Vec3,
    // Shoulder lift, elbow flexion and wrist curl on each arm.
    left: Vec3,
    right: Vec3,
}

impl Pose {
    fn sample(crew: Crew, elapsed: f32, step: f32, attack: Option<&[f32]>) -> Self {
        let mut pose = Self::default();
        match crew {
            Crew::Diver => {
                // A heavy helmet keeps moving after the shoulder harness
                // settles. The diver throws both arms up for a short gasp.
                let cycle = elapsed % 3.3;
                let heave = beat(cycle - 1.25, 1.1, 0.47);
                let drop = beat(cycle - 1.74, 0.39, 0.86);
                pose.torso = Vec3::new(-4. * step, -6. * step, 9. - 8. * heave + 4. * drop);
                pose.head = Vec3::new(3. * step, 4. * step, -5. - 6. * heave + 9. * drop);
                pose.left = Vec3::new(6. + 8. * heave, 7. + 8. * heave, 9. * drop);
                pose.right = pose.left;
            }
            Crew::Signalman => {
                // Cock the head to the left receiver, pause, then snap back
                // towards the sound. The hand drops a beat after the head.
                let cycle = elapsed % 2.7;
                let listen = beat(cycle - 0.95, 0.64, 0.74);
                let snap = beat(cycle - 1.66, 0.16, 0.39);
                let lift = beat(cycle - 1.14, 0.77, 0.81);
                pose.torso = Vec3::new(6. * listen, -3. * step, 3. + 4. * snap);
                pose.head = Vec3::new(15. * listen - 11. * snap, -16. * listen, 7. * snap);
                pose.left = Vec3::new(16. * lift, 43. * lift, -12. * listen);
                pose.right = Vec3::new(-4. * step, 4., 6. * snap);
            }
            Crew::Rigger => {
                // Haul an imaginary line, bracing the opposite arm as the
                // right shoulder takes up the slack.
                let cycle = elapsed % 2.25;
                let reach = beat(cycle - 0.61, 0.54, 0.39);
                let pull = beat(cycle - 1.07, 0.4, 0.87);
                pose.torso = Vec3::new(10. * reach - 12. * pull, 5. * step, 9. * reach - 4. * pull);
                pose.head = Vec3::new(-7. * reach + 9. * pull, 6. * pull, 3. * step);
                pose.left = Vec3::new(13. * pull, 5. * reach, 7. * pull);
                pose.right = Vec3::new(14. * reach, 28. * pull, 14. * pull - 7. * reach);
            }
        }
        if let Some(hits) = attack {
            let (drive, follow) = strike(hits, elapsed);
            // Never pull the attacking hand away from its authored target.
            let (lean, recoil) = match crew {
                Crew::Diver => (10., 8.),
                Crew::Signalman => (5., 15.),
                Crew::Rigger => (8., 10.),
            };
            pose.torso = pose.torso * 0.25 + Vec3::Z * (lean * drive);
            pose.head = pose.head * 0.25 + Vec3::Z * (recoil * follow - lean * drive);
            pose.left = Vec3::new(0., 8. * (-drive).max(0.), 14. * follow);
            pose.right = pose.left;
        }
        pose
    }
}

// The left elbow reaches 140 degrees in one fast walk. Both forearms run
// along local X and hinge about -Z. Only spend the remaining arc on a pull.
fn elbow_turn(rotation: Quat, requested: f32) -> Quat {
    let bend = (rotation * Vec3::X).x.clamp(-1., 1.).acos();
    let available = (145_f32.to_radians() - bend).max(0.);
    Quat::from_rotation_z(-requested.min(available))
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
    let step = stride.map_or(0., |clip| footfall(clip, elapsed));
    let pose = Pose::sample(crew, elapsed, step, hits);
    // All deltas are relative to this frame's freshly sampled rest/clip
    // blend. Never move a root, a foot, a wound scale or a ragdoll joint.
    let fade = 1. - beat(elapsed, 0.16, 0.16);
    let degrees = fade * std::f32::consts::PI / 180.;
    let mut rotate = |joint: &str, rotation: Quat| {
        if let Some(&id) = sockets.get(joint)
            && let Ok(mut transform) = joints.get_mut(id)
        {
            transform.rotation *= rotation;
        }
    };
    let turn = |angles: Vec3| {
        let a = angles * degrees;
        Quat::from_euler(EulerRot::XYZ, a.x, a.y, a.z)
    };
    rotate("j_neck", turn(pose.head * 0.42));
    rotate("j_head", turn(pose.head * 0.58));
    if primary {
        rotate("j_spinelower", turn(pose.torso * 0.36));
        rotate("j_spineupper", turn(pose.torso * 0.64));
        rotate(
            "j_shoulder_le",
            Quat::from_rotation_y(-degrees * pose.left.x),
        );
        rotate(
            "j_shoulder_ri",
            Quat::from_rotation_y(-degrees * pose.right.x),
        );
        rotate("j_wrist_le", Quat::from_rotation_z(degrees * pose.left.z));
        rotate("j_wrist_ri", Quat::from_rotation_z(degrees * pose.right.z));
        for (elbow, flex) in [("j_elbow_le", pose.left.y), ("j_elbow_ri", pose.right.y)] {
            if flex > 0.
                && let Some(&id) = sockets.get(elbow)
                && let Ok(mut joint) = joints.get_mut(id)
            {
                let delta = elbow_turn(joint.rotation, degrees * flex);
                joint.rotation *= delta;
            }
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
    fn signalman_cannot_overflex_a_bent_elbow() {
        let bent = Quat::from_rotation_z(-140_f32.to_radians());
        let turn = elbow_turn(bent, 43_f32.to_radians());
        let total = ((bent * turn) * Vec3::X).x.acos().to_degrees();
        assert!((total - 145.).abs() < 0.001);
    }

    #[test]
    fn limp_wraps_and_attack_follows_each_hit() {
        let clip = ACTORS
            .animations
            .iter()
            .find(|clip| clip.id.0.ends_with("body_1a.ai_zombie_walk_v1"))
            .unwrap();
        for t in [0., 0.27, 1.1, clip.seconds - 0.01] {
            assert!((footfall(clip, t) - footfall(clip, t + clip.seconds)).abs() < 1e-4);
        }
        assert!(footfall(clip, 0.27) < -0.95);
        assert!(footfall(clip, 1.1) > 0.95);

        let hits = [0.5, 1.3];
        for hit in hits {
            assert!(strike(&hits, hit - 0.17).0 < 0.);
            assert_eq!(strike(&hits, hit).0, 1.);
            assert!(strike(&hits, hit + 0.085).1 > 0.99);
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
