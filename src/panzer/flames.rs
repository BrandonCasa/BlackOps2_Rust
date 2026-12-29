//! Overlapping flamethrowers ignite each actor at most once.
use super::{
    DamageCategory, DamageQueue, FlameVolume, HitRegion, Impact, ImpactSource, LifeState, Panzer,
    Player, Vitality, WeaponId, Zombie,
};
use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

#[derive(Component)]
pub(super) struct FlameIgnited {
    remaining: f32,
    pulse: f32,
    sound: Option<Entity>,
}

fn ignite(commands: &mut Commands, target: Entity) {
    commands.entity(target).try_insert_if_new(FlameIgnited {
        remaining: 12.,
        pulse: 0.,
        sound: None,
    });
}

#[derive(SystemParam)]
pub(super) struct Flames<'w, 's> {
    actors: Query<
        'w,
        's,
        (Entity, &'static Vitality, Has<crate::tank::TankMotion>),
        (
            With<Zombie>,
            Without<Player>,
            Without<Panzer>,
            Without<FlameIgnited>,
        ),
    >,
    volumes: Query<
        'w,
        's,
        (&'static FlameVolume, &'static Collider, &'static Transform),
        (Without<Panzer>, Without<Player>),
    >,
}

impl Flames<'_, '_> {
    /// Only a sweep on a stationary tank also affects riders outside the collider.
    pub fn touch(
        &self,
        commands: &mut Commands,
        spatial: &SpatialQuery,
        source: Entity,
        player: Entity,
        sweep: bool,
    ) -> bool {
        if sweep {
            for (target, life, riding) in &self.actors {
                if riding && life.state() == LifeState::ActorAlive {
                    ignite(commands, target);
                }
            }
        }
        let Some((_, shape, pose)) = self
            .volumes
            .iter()
            .find(|(volume, ..)| volume.owner == Some(source))
        else {
            return false;
        };
        let mut hit_player = false;
        spatial.shape_intersections_callback(
            shape,
            pose.translation,
            pose.rotation,
            &SpatialQueryFilter::default(),
            |target| {
                if target == player {
                    hit_player = true;
                } else if let Ok((_, life, riding)) = self.actors.get(target)
                    && !(riding && sweep)
                    && life.state() == LifeState::ActorAlive
                {
                    ignite(commands, target);
                }
                true
            },
        );
        hit_player
    }
}

pub(super) fn burning(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut burning: Query<(Entity, &Zombie, &Transform, &Vitality, &mut FlameIgnited)>,
    players: Query<(Entity, &Transform, &Vitality), With<Player>>,
    mut damage: ResMut<DamageQueue>,
    mut blasts: ResMut<crate::equipment::BlastQueue>,
    session: Res<crate::session::SessionId>,
) {
    for (entity, zombie, pose, health, mut burn) in &mut burning {
        burn.remaining -= time.delta_secs();
        let dead = health.state() == LifeState::ActorDead;
        if dead {
            blasts.0.push(crate::equipment::BlastRequest {
                session: *session,
                owner: entity,
                definition: WeaponId("weapon.panzer_ignited_zombie".into()),
                center: pose.translation,
                radius: 3.2512,
                inner_radius: 0.,
                inner_damage: 30,
                outer_damage: 15,
                direction: None,
                category: Some(DamageCategory::Explosive),
                player_damage: None,
                source: Some(ImpactSource::Enemy(zombie.definition.clone())),
            });
            commands.entity(entity).insert(Visibility::Hidden);
        }
        if dead || burn.remaining <= 0. {
            if let Some(sound) = burn.sound {
                commands.entity(sound).try_despawn();
            }
            commands.entity(entity).remove::<FlameIgnited>();
            continue;
        }
        // Start the loop only after concurrent ignitions have been coalesced.
        burn.sound.get_or_insert_with(|| {
            crate::audio::emit_loop(
                &mut commands,
                "zmb_fire_loop",
                crate::audio::SoundSource::attached(entity),
            )
        });
        burn.pulse -= time.delta_secs();
        if burn.pulse <= 0. {
            burn.pulse += 1.;
            for (target, body, vitality) in &players {
                if vitality.state() == LifeState::Standing
                    && body.translation.distance_squared(pose.translation) < 0.635_f32.powi(2)
                {
                    damage.0.push(Impact {
                        point: None,
                        attacker: entity,
                        target,
                        source: ImpactSource::Enemy(zombie.definition.clone()),
                        category: DamageCategory::Fire,
                        region: HitRegion::Torso,
                        amount: 2,
                    });
                }
            }
        }
    }
}

#[test]
fn overlapping_ignitions_share_one_loop_and_expiry_stops_it() {
    use crate::{audio::SoundRequest, origins::ContentId, rounds::Gait};
    let mut world = World::new();
    world.init_resource::<Time<Fixed>>();
    world.init_resource::<crate::session::SessionId>();
    world.init_resource::<DamageQueue>();
    world.init_resource::<crate::equipment::BlastQueue>();
    let target = world
        .spawn((
            Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk),
            Transform::IDENTITY,
            Vitality::ordinary_actor(100, 100).unwrap(),
        ))
        .id();
    let mut loops = world.query::<&SoundRequest>();
    for tick in 1..=12 {
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs(1));
        ignite(&mut world.commands(), target);
        ignite(&mut world.commands(), target);
        world.flush();
        world.run_system_cached(burning).unwrap();
        assert_eq!(loops.iter(&world).count(), usize::from(tick < 12));
        assert_eq!(world.get::<FlameIgnited>(target).is_some(), tick < 12);
    }
}
