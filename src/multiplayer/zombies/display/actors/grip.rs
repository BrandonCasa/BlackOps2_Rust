//! The workshop gun has a rear cap in the standard rifle hand position.
//! The actual grip is on the throttle, well below and forward of the cap.
use super::{parts::JointChain, *};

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
    #[cfg(feature = "dev-tools")]
    muzzle: Entity,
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
        Some(Self {
            middle: [finger("j_mid_ri_1")?, finger("j_mid_ri_3")?],
            index: finger("j_index_ri_3")?,
            throttle: JointChain::new(find(model.0, socket)?, mount, parents),
            shaft,
            lever,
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
            Some((
                actor.owner,
                serde_json::json!({
                    "weapon":weapon.definition.0.trim_start_matches("weapon."),
                    "grip_error_m":shaft.distance(throttle.transform_point(grip.shaft)),
                    "trigger_error_m":lever.distance(throttle.transform_point(grip.lever)),
                    "socket_angle_deg":angle,
                    "muzzle":muzzle.translation().to_array(),
                }),
            ))
        })
        .collect()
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
