use super::*;
use crate::{
    damage::{DamageApplied, DamageQueue, Impact, ImpactSource},
    gameplay::Zombie,
    life::{LifeState, Vitality},
    movement::Mobility,
    origins::content::DamageCategory,
    rounds::{Population, PopulationKind, ReplacementHealth, RoundEvidence},
    solo_revive::{PerkInventory, SoloEpisode},
    weapons::HitRegion,
};

pub(super) const SHAFT: &str = "dierise.instant_death";
const LEDGE: &str = "dierise.zombie_fell_off";

#[derive(Resource, Default)]
struct Triggers(Vec<Trap>);

struct Trap {
    pose: Transform,
    shape: Collider,
    kind: TrapKind,
}

#[derive(Clone, Copy, PartialEq)]
enum TrapKind {
    Kill,
    Pod,
    Ledge,
}

#[derive(Component)]
struct ReturnToStart(f32);

pub(super) fn install(app: &mut App) {
    app.init_resource::<Triggers>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            setup.in_set(SessionSetup::World),
        )
        .add_systems(
            FixedUpdate,
            (
                contact.in_set(GameStep::EnemyIntent),
                (consequences, relocate).chain().in_set(GameStep::Rewards),
            )
                .run_if(in_state(GameState::Playing)),
        );
}

fn setup(game: Res<GameDefinition>, mut traps: ResMut<Triggers>) {
    traps.0.clear();
    for site in &game.sites {
        let kind = match site.get("targetname") {
            "instant_death" => TrapKind::Kill,
            "instant_death_escape_pod_shaft" => TrapKind::Pod,
            "zombie_fell_off" => TrapKind::Ledge,
            _ => continue,
        };
        traps.0.push(Trap {
            pose: site.pose,
            shape: site
                .collider
                .clone()
                .unwrap_or_else(|| panic!("Missing death-trigger hull for {}", site.id)),
            kind,
        });
    }
    // zm_highrise_utility spawns these two trigger_box volumes after the map loads.
    for (origin, size, yaw) in [
        (
            Vec3::new(3328., 1480., -160.),
            Vec3::new(96., 128., 200.),
            150_f32,
        ),
        (
            Vec3::new(2512., 1488., -1824.),
            Vec3::new(140., 128., 140.),
            0.,
        ),
    ] {
        let size = size * INCH;
        traps.0.push(Trap {
            pose: Transform::from_translation(origin * INCH)
                .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
            shape: Collider::cuboid(size.x, size.y, size.z),
            kind: TrapKind::Kill,
        });
    }
}

fn contact(
    traps: Res<Triggers>,
    shafts: Query<&Shaft>,
    players: Query<(Entity, &Player, &PerkInventory)>,
    actors: Query<
        (Entity, &Transform, &Collider, &Vitality, Option<&Zombie>),
        (
            Or<(With<Zombie>, With<Player>)>,
            Without<avian3d::prelude::ColliderDisabled>,
        ),
    >,
    mut queue: ResMut<DamageQueue>,
) {
    let Ok((owner, player, perks)) = players.single() else {
        return;
    };
    let falling = shafts
        .iter()
        .any(|s| s.freight() && s.state == State::Moving);
    for (entity, pose, shape, life, zombie) in &actors {
        if !matches!(life.state(), LifeState::Standing | LifeState::ActorAlive)
            || zombie.is_some_and(|z| z.scripted_motion())
        {
            continue;
        }
        for trap in &traps.0 {
            let shaft = trap.kind == TrapKind::Pod;
            let ledge = trap.kind == TrapKind::Ledge;
            if (ledge && zombie.is_none_or(|z| z.definition.0 == "enemy.leaper"))
                || (shaft && falling)
                || (!shaft && entity == owner && !player.grounded && !whos_who::has_whos_who(perks))
            {
                continue;
            }
            if avian3d::collision::collider::contact_query::intersection_test(
                &trap.shape,
                trap.pose.translation,
                trap.pose.rotation,
                shape,
                pose.translation,
                pose.rotation,
            )
            .unwrap_or(false)
            {
                queue.0.push(Impact {
                    attacker: owner,
                    target: entity,
                    point: Some(pose.translation),
                    source: ImpactSource::Environment(if ledge { LEDGE } else { SHAFT }.into()),
                    category: DamageCategory::Crush,
                    region: HitRegion::Torso,
                    amount: if ledge {
                        life.current().unwrap_or(0).saturating_add(666)
                    } else {
                        life.maximum()
                            .saturating_add(if entity == owner { 1000 } else { 100 })
                    },
                });
                break;
            }
        }
    }
}

fn consequences(
    mut commands: Commands,
    mut hits: MessageReader<DamageApplied>,
    mut hurt: MessageReader<crate::player_health::PlayerDamage>,
    mut assembly: ResMut<Assembly>,
    mut session: ResMut<Session>,
    server: Res<AssetServer>,
    game: Res<GameDefinition>,
    population: Res<Population>,
    mut evidence: ResMut<RoundEvidence>,
    zombies: Query<(&Zombie, &Vitality, &PopulationKind)>,
    players: Query<(&Transform, Has<SoloEpisode>), With<Player>>,
) {
    let mut living = population.total();
    for hit in hits.read().filter(|hit| hit.lethal) {
        let Ok((zombie, life, kind)) = zombies.get(hit.impact.target) else {
            continue;
        };
        match hit.impact.source.id() {
            LEDGE if *kind == PopulationKind::Ordinary => {
                evidence.retired += 1;
                if living + session.pending as usize > 24 || hit.before >= life.maximum() {
                    session.pending += 1;
                    evidence.requeued += 1;
                    if hit.before < game.rounds.health(session.round) {
                        commands.spawn((
                            SessionEntity,
                            ReplacementHealth {
                                current: hit.before,
                                sequence: evidence.retired,
                            },
                        ));
                    }
                }
                living = living.saturating_sub(1);
            }
            SHAFT if !zombie.known_damage => session.pending += 1,
            _ => {}
        }
    }
    for hit in hurt.read().filter(|hit| hit.impact.source.id() == SHAFT) {
        let actor = hit.impact.target;
        if let Ok((pose, revive)) = players.get(actor) {
            for slot in &mut assembly.held {
                if let Some(item) = slot.take() {
                    assembly::return_to_spawn(&mut commands, &server, &game, item, *pose);
                }
            }
            if revive {
                commands.entity(actor).insert(ReturnToStart(0.75));
            }
        }
    }
}

fn relocate(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &mut Mobility,
        &mut ReturnToStart,
    )>,
) {
    for (entity, mut player, mut pose, mut mobility, mut timer) in &mut players {
        timer.0 -= time.delta_secs();
        if timer.0 > 0. {
            continue;
        }
        let feet = Vec3::from_array(game.spawn) + Vec3::Y * (20. * INCH);
        player.yaw = game.yaw;
        player.pitch = 0.;
        crate::portals::relocate(
            &mut commands,
            entity,
            &mut player,
            &mut pose,
            &mut mobility,
            feet,
        );
        commands.entity(entity).remove::<ReturnToStart>();
    }
}
