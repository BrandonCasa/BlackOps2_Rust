use super::*;
use crate::{
    barriers::{BarrierActorAction, BarrierEntryDefinition, BarrierWindow, BoardState},
    rounds::Gait,
    test_support::{ACTORS, GAME},
};

fn setup<'a>(
    game: &'a GameDefinition,
    actor: Entity,
    barriers: &'a mut Barriers,
    session: &'a mut Session,
    board: BoardState,
) -> (WindowStep<'a>, Zombie, Transform) {
    let id = &game.content.barriers[0].id;
    barriers
        .windows
        .insert(id.clone(), BarrierWindow::new(vec![board], [Vec3::ZERO; 3]));
    assert_eq!(barriers.slot(id, actor, 0), Some(0));
    let enemy = &ACTORS.enemies[0];
    let step = WindowStep {
        actor,
        half_height: 1.,
        player: None,
        game,
        enemy,
        barriers,
        session,
    };
    let zombie = Zombie::new(Vec3::Y, enemy.id.clone(), Gait::Walk);
    (step, zombie, Transform::from_translation(Vec3::Y))
}

fn clip(hits: Vec<f32>) -> Arc<BarrierActorClip> {
    Arc::new(BarrierActorClip {
        name: "fixture".into(),
        seconds: 1.,
        hits,
        motion: None,
    })
}

#[test]
fn open_window_releases_the_slot_even_if_the_current_gait_has_no_clip() {
    let mut game = GAME.clone();
    game.content.barriers[0].enter = Some(Arc::new(BarrierEntryDefinition {
        standing: [("barrier_walk_m".into(), vec![clip(vec![])])].into(),
        crawler: Default::default(),
    }));
    let window = &game.content.barriers[0];
    for crawler in [false, true] {
        let mut world = World::new();
        let actor = world.spawn_empty().id();
        let mut barriers = Barriers::default();
        let mut session = Session::default();
        let (mut step, mut zombie, mut pose) = setup(
            &game,
            actor,
            &mut barriers,
            &mut session,
            BoardState::Missing,
        );
        zombie.crawler = crawler;
        let result = step.approach(
            &mut zombie,
            &mut pose,
            window,
            Vec3::X,
            &mut world.commands(),
        );
        world.flush();
        assert!(step.barriers.held_slot(&window.id, actor).is_none());
        assert_eq!(matches!(result, Approach::Clear), crawler);
        assert_eq!(world.get::<ColliderDisabled>(actor).is_some(), !crawler);
        if !crawler {
            zombie.elapsed = 1.;
            assert!(step.advance(
                &mut zombie,
                &mut pose,
                false,
                &mut world.commands(),
                &mut DamageQueue::default()
            ));
            world.flush();
            assert!(world.get::<ColliderDisabled>(actor).is_none());
        }
        assert!(!zombie.scripted_motion());
    }
}

#[test]
fn a_reach_rechecks_target_range_and_melee_at_each_hit_only_once() {
    let mut game = GAME.clone();
    let window = &mut game.content.barriers[0];
    window.repair_origin = [0.; 3];
    window.reach_through = Some(Arc::new(BarrierActorAction {
        frequency: 100,
        range: 3.,
        clips: vec![clip(vec![0.1, 0.2, 0.3, 0.4, 0.5])],
    }));
    let mut world = World::new();
    let actor = world.spawn_empty().id();
    let player = world.spawn_empty().id();
    let mut barriers = Barriers::default();
    let mut session = Session::default();
    let (mut step, mut zombie, mut pose) = setup(
        &game,
        actor,
        &mut barriers,
        &mut session,
        BoardState::Closing(0.),
    );
    let target = Some((player, Vec3::ZERO));
    step.player = target;
    step.approach(
        &mut zombie,
        &mut pose,
        &game.content.barriers[0],
        Vec3::X,
        &mut world.commands(),
    );
    assert_eq!(zombie.barrier_vocal(), Some("attack"));
    let mut hits = DamageQueue::default();
    for (elapsed, current, disabled) in [
        (0.1, None, false),
        (0.2, Some((actor, Vec3::ZERO)), false),
        (0.3, Some((player, Vec3::X * 2.)), false),
        (0.4, target, true),
        (0.5, target, false),
        (0.5, target, false),
        (1.0, target, false),
    ] {
        zombie.elapsed = elapsed;
        step.player = current;
        assert!(step.advance(
            &mut zombie,
            &mut pose,
            disabled,
            &mut world.commands(),
            &mut hits
        ));
        assert_eq!(hits.0.len(), usize::from(elapsed >= 0.5));
    }
    assert_eq!(hits.0[0].target, player);
    assert_eq!(hits.0[0].attacker, actor);
    assert_eq!(hits.0[0].amount, step.enemy.damage);
    assert_eq!(zombie.barrier_vocal(), None);
}

#[test]
fn empty_taunt_list_does_not_claim_a_window_action() {
    let mut window = GAME.content.barriers[0].clone();
    window.taunt = Some(Arc::new(BarrierActorAction {
        frequency: 100,
        range: 0.,
        clips: vec![],
    }));
    let mut zombie = Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk);
    let mut session = Session::default();
    let mut expected = session.clone();
    expected.random();
    expected.random();
    assert!(!zombie.barrier_behavior(&window, None, None, &Transform::IDENTITY, &mut session));
    assert_eq!(session.seed, expected.seed);
    assert_eq!(zombie.action, EnemyAnimation::Idle);
    assert!(!zombie.scripted_motion());
}

#[test]
fn board_collision_opens_on_the_destroy_marker_and_the_actor_finishes_the_pull() {
    let window = &GAME.content.barriers[0];
    for crawler in [false, true] {
        let mut world = World::new();
        let actor = world.spawn_empty().id();
        let mut barriers = Barriers::default();
        let mut session = Session::default();
        let (mut step, mut zombie, mut pose) = setup(
            &GAME,
            actor,
            &mut barriers,
            &mut session,
            BoardState::Closed,
        );
        zombie.crawler = crawler;
        let attack = window.boards[0].attack(0, crawler);
        pose.translation.x = 2.;
        assert!(
            matches!(step.approach(&mut zombie,&mut pose,window,Vec3::X,&mut world.commands()),Approach::WalkTo(goal) if goal==Vec3::Y)
        );
        pose.translation.x = 0.;
        step.approach(
            &mut zombie,
            &mut pose,
            window,
            Vec3::X,
            &mut world.commands(),
        );
        assert_eq!(
            step.barriers.windows[&window.id].boards[0],
            BoardState::Reserved(actor)
        );
        for (elapsed, state) in [
            (attack.grab_seconds, BoardState::Pulling(actor, 0.)),
            (attack.destroy_seconds * 0.5, BoardState::Pulling(actor, 0.)),
            (attack.destroy_seconds, BoardState::Opening(0.)),
            (attack.tear_seconds, BoardState::Opening(0.)),
        ] {
            zombie.elapsed = elapsed;
            assert!(step.advance(
                &mut zombie,
                &mut pose,
                false,
                &mut world.commands(),
                &mut DamageQueue::default()
            ));
            assert_eq!(step.barriers.windows[&window.id].boards[0], state);
        }
        assert!(!zombie.scripted_motion());
        assert_eq!(zombie.action, EnemyAnimation::Idle);
        assert_eq!(step.barriers.held_slot(&window.id, actor), Some(0));
    }
}
