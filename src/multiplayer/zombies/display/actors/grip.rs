//! The workshop gun has a rear cap in the standard rifle hand position.
//! The actual grip is on the throttle, well below and forward of the cap.
use super::{parts::JointChain, *};
use crate::weapons::dead_air::{Carried, bend_arm};

pub(super) fn applies(id: &str) -> bool {
    matches!(id, "weapon.slipgun_zm" | "weapon.slipgun_upgraded_zm")
}

// Shaft centre and upper lever contact measured in the throttle joint's
// own frame (Z-up inches). Never apply these to an unbound or generic gun.
const SHAFT: Vec3 = Vec3::new(-4.05, 0., -5.10);
const LEVER: Vec3 = Vec3::new(-1.85, 0., -4.02);

#[derive(Component)]
pub(super) struct Model(pub Entity, pub Option<(Vec3, Vec3)>);

#[derive(Component)]
pub(super) struct Grip {
    middle: [JointChain; 2],
    index: JointChain,
    throttle: JointChain,
    shaft: Vec3,
    lever: Vec3,
    support: Option<Support>,
    #[cfg(feature = "dev-tools")]
    muzzle: Entity,
}

struct Support {
    shoulder: JointChain,
    elbow: JointChain,
    wrist: JointChain,
    knuckle: JointChain,
    pad: JointChain,
}

impl Grip {
    pub(super) fn bind(
        body: Entity,
        actor: Entity,
        model: &Model,
        mount: Entity,
        find: impl Fn(Entity, &str) -> Option<Entity>,
        parents: &Query<&ChildOf>,
    ) -> Option<Self> {
        let finger = |name: &str| Some(JointChain::new(find(body, name)?, actor, parents));
        let socket = if model.1.is_some() {
            "mechanism"
        } else {
            "tag_throttle"
        };
        let (shaft, lever) = model.1.unwrap_or((SHAFT, LEVER));
        // Only Station 09 actions expose a moving second-hand contact.
        let support = model.1.and_then(|_| {
            Some(Support {
                shoulder: finger("j_shoulder_le")?,
                elbow: finger("j_elbow_le")?,
                wrist: finger("j_wrist_le")?,
                knuckle: finger("j_mid_le_1")?,
                pad: finger("j_mid_le_3")?,
            })
        });
        Some(Self {
            middle: [finger("j_mid_ri_1")?, finger("j_mid_ri_3")?],
            index: finger("j_index_ri_3")?,
            throttle: JointChain::new(find(model.0, socket)?, mount, parents),
            shaft,
            lever,
            support,
            #[cfg(feature = "dev-tools")]
            muzzle: find(model.0, "tag_flash")?,
        })
    }

    pub(super) fn align(
        &self,
        pose: &mut Transform,
        joints: &Query<&Transform, Without<JointChain>>,
    ) -> Option<()> {
        // All matrices are current animated locals, before propagation. Hand
        // points are in actor space and the throttle is in the mounted gun's
        // space. Preserve the animated wrist rotation and the muzzle axis.
        let tip = |chain: &JointChain| Some(chain.matrix(joints)?.w_axis.truncate());
        let [knuckle, fingertip] = &self.middle;
        let shaft = tip(knuckle)?.lerp(tip(fingertip)?, 0.5);
        let lever = tip(&self.index)?;
        let throttle = self.throttle.matrix(joints)?;
        // Favour the closed hand over the mobile index finger.
        let palm = shaft.lerp(lever, 1. / 3.);
        let handle = throttle.transform_point3(self.shaft.lerp(self.lever, 1. / 3.));
        pose.translation = palm - pose.rotation * handle;
        Some(())
    }
}

impl Support {
    // Solve in actor space using this frame's local animation, not the last
    // frame's propagated globals. Keep the wrist's animated orientation so
    // the same palm contact works through a yaw or a change in stance.
    fn solve(
        &self,
        target: Vec3,
        joints: &Query<&Transform, Without<JointChain>>,
    ) -> Option<[(Entity, Quat); 3]> {
        let frame = |chain: &JointChain| {
            let (_, rotation, pos) = chain.matrix(joints)?.to_scale_rotation_translation();
            Some((rotation, pos))
        };
        let (shoulder, a) = frame(&self.shoulder)?;
        let (elbow, b) = frame(&self.elbow)?;
        let (wrist, c) = frame(&self.wrist)?;
        let palm = frame(&self.knuckle)?.1.lerp(frame(&self.pad)?.1, 0.5);
        let (swing, fold) = bend_arm(b - a, c - b, target + (c - palm) - a);
        // Conjugate each world-space delta into its local joint basis. The
        // elbow cancels the shoulder turn, the wrist cancels the forearm.
        let local = |joint: &JointChain, world: Quat, delta: Quat| {
            let entity = joint.0[0];
            let old = joints.get(entity).ok()?.rotation;
            Some((entity, (old * world.inverse() * delta * world).normalize()))
        };
        Some([
            local(&self.shoulder, shoulder, swing)?,
            local(&self.elbow, elbow, swing.inverse() * fold)?,
            local(&self.wrist, wrist, fold.inverse())?,
        ])
    }
}

pub(super) fn reach(
    mounts: Query<(&Grip, &Transform, &ChildOf), With<JointChain>>,
    actors: Query<&Actor>,
    mechanisms: Query<&Carried>,
    mut bones: ParamSet<(
        Query<&Transform, Without<JointChain>>,
        Query<&mut Transform, Without<JointChain>>,
    )>,
) {
    for (grip, mount, parent) in &mounts {
        let Some(arm) = &grip.support else { continue };
        let Ok(actor) = actors.get(parent.parent()) else {
            continue;
        };
        if matches!(actor.pose, Pose::Dead | Pose::Down | Pose::Attack) {
            continue;
        }
        let Some(pin) = mechanisms
            .get(grip.throttle.0[0])
            .ok()
            .and_then(|m| m.support)
        else {
            continue;
        };
        let rotations = {
            let joints = bones.p0();
            let Some(action) = grip.throttle.matrix(&joints) else {
                continue;
            };
            let target = mount.transform_point(action.transform_point3(pin));
            arm.solve(target, &joints)
        };
        if let Some(rotations) = rotations {
            let mut joints = bones.p1();
            for (bone, rotation) in rotations {
                if let Ok(mut local) = joints.get_mut(bone) {
                    local.rotation = rotation;
                }
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer::zombies) fn inspect_grips(
    world: &mut World,
) -> std::collections::HashMap<Entity, serde_json::Value> {
    let mut mounts = world.query::<(&Grip, &JointChain, &ChildOf)>();
    mounts
        .iter(world)
        .filter_map(|(grip, socket, parent)| {
            let actor = world.get::<Actor>(parent.parent())?;
            let weapon = world.get::<Survivor>(actor.owner)?.inventory.active()?;
            let pose = |chain: &JointChain| world.get::<GlobalTransform>(chain.0[0]);
            let [knuckle, fingertip] = &grip.middle;
            let shaft = pose(knuckle)?
                .translation()
                .lerp(pose(fingertip)?.translation(), 0.5);
            let lever = pose(&grip.index)?.translation();
            let throttle = pose(&grip.throttle)?;
            let muzzle = world.get::<GlobalTransform>(grip.muzzle)?;
            let direction = *pose(socket)?.right();
            let angle = direction.angle_between(*muzzle.right()).to_degrees();
            let support_error = grip.support.as_ref().and_then(|arm| {
                let pin = world.get::<Carried>(grip.throttle.0[0])?.support?;
                let palm = pose(&arm.knuckle)?
                    .translation()
                    .lerp(pose(&arm.pad)?.translation(), 0.5);
                Some(palm.distance(throttle.transform_point(pin)))
            });
            Some((
                actor.owner,
                serde_json::json!({
                    "weapon":weapon.definition.0.trim_start_matches("weapon."),
                    "grip_error_m":shaft.distance(throttle.transform_point(grip.shaft)),
                    "trigger_error_m":lever.distance(throttle.transform_point(grip.lever)),
                    "support_error_m":support_error,
                    "socket_angle_deg":angle,
                    "muzzle":muzzle.translation().to_array(),
                }),
            ))
        })
        .collect()
}

#[test]
fn support_follows_the_moving_feed_on_the_current_animation_frame() {
    use crate::origins::WeaponId;
    let mut world = World::new();
    let actor = world.spawn_empty().id();
    world
        .entity_mut(actor)
        .insert(Actor::new(actor, &Transform::IDENTITY, 0));
    let chest = world
        .spawn(Transform::from_rotation(Quat::from_rotation_y(0.33)))
        .id();
    let shoulder = world
        .spawn(Transform::from_rotation(Quat::from_rotation_z(-0.4)))
        .id();
    let elbow = world
        .spawn(Transform::from_xyz(0.31, 0., 0.).with_rotation(Quat::from_rotation_z(1.22)))
        .id();
    let wrist = world
        .spawn(Transform::from_xyz(0.29, 0., 0.).with_rotation(Quat::from_rotation_z(-0.82)))
        .id();
    let knuckle = world.spawn(Transform::from_xyz(0.07, 0., 0.)).id();
    let pad = world.spawn(Transform::from_xyz(0.09, 0., 0.)).id();
    let pin = world
        .spawn((
            Transform::from_scale(Vec3::splat(0.001)),
            Carried {
                owner: actor,
                weapon: WeaponId(crate::weapons::dead_air::RIPTIDE.into()),
                support: None,
            },
        ))
        .id();
    let holder = Transform::from_xyz(0.28, 0.05, 0.04);
    world.spawn((
        ChildOf(actor),
        JointChain(vec![]),
        holder,
        Grip {
            middle: [JointChain(vec![]), JointChain(vec![])],
            index: JointChain(vec![]),
            throttle: JointChain(vec![pin]),
            shaft: Vec3::ZERO,
            lever: Vec3::ZERO,
            #[cfg(feature = "dev-tools")]
            muzzle: pin,
            support: Some(Support {
                shoulder: JointChain(vec![shoulder, chest]),
                elbow: JointChain(vec![elbow, shoulder, chest]),
                wrist: JointChain(vec![wrist, elbow, shoulder, chest]),
                knuckle: JointChain(vec![knuckle, wrist, elbow, shoulder, chest]),
                pad: JointChain(vec![pad, wrist, elbow, shoulder, chest]),
            }),
        },
    ));
    let hand = |world: &World| {
        [chest, shoulder, elbow, wrist]
            .into_iter()
            .fold(Transform::IDENTITY, |out, entity| {
                out.mul_transform(*world.get::<Transform>(entity).unwrap())
            })
    };
    let direction = hand(&world).rotation;
    for contact in [Vec3::new(170., -70., -40.), Vec3::new(84., -216., -125.)] {
        world.get_mut::<Carried>(pin).unwrap().support = Some(contact);
        world.run_system_cached(reach).unwrap();
        let wrist = hand(&world);
        assert!(wrist.rotation.angle_between(direction) < 0.001);
        let palm = wrist.transform_point(Vec3::X * 0.08);
        assert!(palm.distance(holder.transform_point(contact * 0.001)) < 0.0001);
    }
    let before = hand(&world);
    world.get_mut::<Actor>(actor).unwrap().pose = Pose::Down;
    world.get_mut::<Carried>(pin).unwrap().support = Some(Vec3::ZERO);
    world.run_system_cached(reach).unwrap();
    assert_eq!(before, hand(&world));
}

#[test]
fn the_throttle_moves_with_the_fingers_and_carries_its_muzzle() {
    use crate::rendering::world::source_frame;
    assert!(applies("weapon.slipgun_zm"));
    assert!(applies("weapon.slipgun_upgraded_zm"));
    assert!(!applies("weapon.m1911_zm"));
    assert!(!applies("weapon.slip_bolt_zm"));
    let mut world = World::new();
    let actor = world.spawn(Transform::IDENTITY).id();
    let frame = Transform::from_matrix(source_frame());
    let body = world
        .spawn((ChildOf(actor), SceneClips::bound(), frame))
        .id();
    let wrist = world.spawn((ChildOf(body), Transform::IDENTITY)).id();
    let joint = |world: &mut World, parent, name: &'static str, p| {
        world
            .spawn((
                ChildOf(parent),
                Name::new(name),
                Transform::from_translation(p),
            ))
            .id()
    };
    joint(&mut world, wrist, "tag_weapon_right", Vec3::ZERO);
    let a = Vec3::new(-9.73, -1.13, -3.82);
    let b = Vec3::new(-10.97, 0.85, -4.03);
    let t = Vec3::new(-8.11, 0.62, -2.65);
    joint(&mut world, wrist, "j_mid_ri_1", a);
    joint(&mut world, wrist, "j_mid_ri_3", b);
    joint(&mut world, wrist, "j_index_ri_3", t);
    let [gun, pistol] = [(); 2].map(|_| {
        world
            .spawn((
                ChildOf(actor),
                Transform::IDENTITY,
                parts::Mount {
                    body,
                    socket: "tag_weapon_right".into(),
                    root: None,
                },
            ))
            .id()
    });
    let mesh = world.spawn((ChildOf(gun), frame)).id();
    world.entity_mut(gun).insert(Model(mesh, None));
    world.run_system_cached(parts::bind).unwrap();
    assert!(world.get::<parts::Mount>(gun).is_some());
    let throttle = Vec3::new(-3., 0., -2.1543);
    let flash = Vec3::new(12.2, 0., 0.45);
    joint(&mut world, mesh, "tag_throttle", throttle);
    joint(&mut world, mesh, "tag_flash", flash);
    world.run_system_cached(parts::bind).unwrap();
    assert!(world.get::<Grip>(gun).is_some());
    assert!(world.get::<Grip>(pistol).is_none());
    for turn in [0., 1.17, -0.2] {
        let wrist_pose = Transform::from_xyz(8., -4., 39.).with_rotation(Quat::from_euler(
            EulerRot::ZYX,
            turn,
            0.35,
            turn * 0.5,
        ));
        world.entity_mut(wrist).insert(wrist_pose);
        world.run_system_cached(parts::follow).unwrap();
        let expected = source_frame() * wrist_pose.to_matrix();
        let matrix = |entity| world.get::<Transform>(entity).unwrap().to_matrix() * source_frame();
        let weapon = matrix(gun);
        assert!(matrix(pistol).abs_diff_eq(expected, 1e-5));
        let shaft = weapon.transform_point3(throttle + SHAFT);
        let lever = weapon.transform_point3(throttle + LEVER);
        assert!(shaft.distance(expected.transform_point3((a + b) * 0.5)) < 0.018);
        assert!(lever.distance(expected.transform_point3(t)) < 0.04);
        assert!(
            weapon
                .transform_vector3(Vec3::X)
                .abs_diff_eq(expected.transform_vector3(Vec3::X), 1e-5)
        );
        let muzzle_shift = weapon.transform_point3(flash) - expected.transform_point3(flash);
        assert!(muzzle_shift.length() > 0.09);
        assert!(
            (muzzle_shift - (shaft - expected.transform_point3(throttle + SHAFT))).length() < 1e-5
        );
    }
}
