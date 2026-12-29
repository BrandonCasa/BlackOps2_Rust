use super::super::{Limb, collision, tick};
use super::*;
use std::time::Duration;

fn axis() -> Axis {
    Axis {
        local: Vec3::Y,
        min: -1.5,
        max: 1.5,
        neutral: 0.8,
        damping: 1.,
        inv_width: 3.,
    }
}

#[test]
fn relaxed_joint_dissipates_motion_and_still_recovers_outside_limits() {
    let axis = axis();
    for hz in [30., 60., 120.] {
        let dt = 1. / hz;
        assert_eq!(axis.delta_speed(0., 0., dt, 0., 1.), 0.);
        assert!(axis.delta_speed(1.6, 0., dt, 0., 1.) < 0.);
        for speed in [-0.1, 0.1] {
            let next = speed + axis.delta_speed(0., speed, dt, 0., 1.);
            assert!(next.abs() < speed.abs() && next * speed > 0.);
        }
    }
}

fn limb(owner: Entity) -> Limb {
    Limb {
        owner,
        radius: 0.08,
        length: 0.3,
        carried_mass: 1.,
        head: false,
    }
}

fn actor(parts: [Entity; 2]) -> PhysicalRagdoll {
    PhysicalRagdoll {
        bodies: parts.map(Some).to_vec(),
        seconds: 2.,
        active_seconds: 2.,
        supported: false,
        quiet_seconds: 0.,
    }
}

#[test]
fn settling_needs_continuous_support_and_releases_on_either_limb() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    world.insert_resource(ClientPhysicsClock {
        delta: Duration::from_millis(20),
        ..default()
    });
    let owner = world.spawn_empty().id();
    let [a, b] = [(); 2].map(|_| {
        world
            .spawn((limb(owner), LinearVelocity::ZERO, AngularVelocity::ZERO))
            .id()
    });
    let step = |world: &mut World, supported| {
        world.get_mut::<PhysicalRagdoll>(owner).unwrap().supported = supported;
        world.run_system_once(settle).unwrap();
        world.get::<PhysicalRagdoll>(owner).unwrap().settling()
    };
    let relax = |world: &mut World| {
        world.entity_mut(owner).insert(actor([a, b]));
        for _ in 0..5 {
            assert_eq!(step(world, true), 0.);
        }
        for _ in 0..9 {
            step(world, true);
        }
        assert!((0.6..0.7).contains(&step(world, true)));
        for _ in 0..5 {
            step(world, true);
        }
        assert_eq!(step(world, true), 1.);
    };
    relax(&mut world);
    assert_eq!(step(&mut world, false), 0.);
    relax(&mut world);
    world.entity_mut(a).insert(LinearVelocity(Vec3::X * 0.3));
    assert_eq!(step(&mut world, true), 0.);
    world.entity_mut(a).insert(LinearVelocity::ZERO);
    relax(&mut world);
    world.entity_mut(b).insert(AngularVelocity(Vec3::Z * 2.));
    assert_eq!(step(&mut world, true), 0.);
    world.entity_mut(b).insert(AngularVelocity::ZERO);
    relax(&mut world);
    world
        .get_mut::<PhysicalRagdoll>(owner)
        .unwrap()
        .active_seconds = 0.;
    assert_eq!(step(&mut world, true), 0.);
    relax(&mut world);
    world
        .entity_mut(owner)
        .insert(crate::staff_fields::VortexVictim::new(a));
    assert_eq!(step(&mut world, true), 0.);
}

#[test]
fn supported_hinge_sleeps_wakes_and_resettles() {
    for hz in [30, 60, 120] {
        let baseline = measure(false, hz);
        let drift = measure(true, hz);
        assert!(
            drift < 0.001 && drift < baseline,
            "{hz} Hz: {drift} m vs {baseline} m"
        );
    }
}

fn measure(enabled: bool, hz: usize) -> f32 {
    let dt = Duration::from_secs_f64(1. / hz as f64);
    let mut app = crate::test_support::physics_app();
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(dt))
        .insert_resource(ClientPhysicsClock {
            delta: dt,
            ..default()
        })
        .add_systems(
            PhysicsSchedule,
            (settle.run_if(move || enabled), resist)
                .chain()
                .after(PhysicsStepSystems::NarrowPhase)
                .before(PhysicsStepSystems::Solver),
        )
        .add_systems(
            PhysicsSchedule,
            collision::ground_resistance
                .after(SolverSystems::PostSubstep)
                .before(SolverSystems::Restitution),
        )
        .add_systems(PostUpdate, tick.after(PhysicsSystems::Writeback));
    // Two limbs run through thousands of solver steps. Dispatching each
    // step to the task pool costs more than solving this tiny island.
    let serial = |schedule: &mut Schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    };
    app.edit_schedule(PhysicsSchedule, serial)
        .edit_schedule(SubstepSchedule, serial)
        .edit_schedule(PostUpdate, serial);
    app.finish();
    let world = app.world_mut();
    world.spawn((
        RigidBody::Static,
        Collider::cuboid(20., 1., 20.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    let owner = world.spawn_empty().id();
    let parts = [-0.25, 0.25].map(|x| {
        world
            .spawn((
                limb(owner),
                RigidBody::Dynamic,
                Collider::capsule_endpoints(0.08, -Vec3::X * 0.15, Vec3::X * 0.15),
                Transform::from_xyz(x, 0.35, 0.),
                SleepThreshold {
                    linear: 0.075,
                    angular: 0.30,
                },
            ))
            .id()
    });
    world.entity_mut(owner).insert(actor(parts));
    world.spawn((
        RagdollEntity(owner),
        RevoluteJoint::new(parts[0], parts[1])
            .with_local_anchor1(Vec3::X * 0.25)
            .with_local_anchor2(-Vec3::X * 0.25)
            .with_hinge_axis(Vec3::Y),
        JointDrive {
            bodies: parts,
            basis: Quat::IDENTITY,
            count: 1,
            axes: [axis(), axis(), axis()],
        },
    ));
    // Model an island kept awake by another body. Sleeping alone would hide creep.
    world.insert_resource(TimeToSleep(30.));
    for _ in 0..3 * hz {
        app.update();
    }
    let position = |app: &App| app.world().get::<Position>(parts[1]).unwrap().0;
    let start = position(&app);
    let mut drift = 0.0_f32;

    for _ in 0..10 * hz {
        app.update();
        drift = drift.max(position(&app).distance(start));
    }
    if !enabled {
        return drift;
    }
    assert_eq!(
        app.world()
            .get::<PhysicalRagdoll>(owner)
            .unwrap()
            .settling(),
        1.
    );
    app.insert_resource(TimeToSleep::default());
    for _ in 0..60 {
        app.update();
    }
    let sleeping = |app: &App| {
        parts
            .iter()
            .all(|&p| app.world().get::<Sleeping>(p).is_some())
    };
    assert!(sleeping(&app));
    let rest = position(&app);
    for _ in 0..10 * hz {
        app.update();
    }
    assert_eq!(position(&app), rest);
    app.world_mut()
        .get_mut::<LinearVelocity>(parts[1])
        .unwrap()
        .0 = Vec3::new(1., 3., 0.);
    for _ in 0..(hz / 12 + 1) {
        app.update();
    }
    assert!(!sleeping(&app));
    assert!(position(&app).y > rest.y + 0.05);
    for _ in 0..5 * hz {
        app.update();
    }
    assert!(sleeping(&app));
    drift
}
