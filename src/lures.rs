use crate::animation::BlendGraphHandle;
use crate::{
    GameState,
    assets::GameDefinition,
    equipment::Grenade,
    gameplay::GameStep,
    life::{LifeState, Vitality},
    origins::content::ContentId,
    rounds::PopulationKind,
};
use avian3d::prelude::*;
use bevy::prelude::*;
#[derive(Clone, serde::Deserialize)]
pub struct LureDefinition {
    pub range: f32,
    pub capacity: u32,
    pub spacing: f32,
    pub animation: ContentId,
}
#[derive(Clone, Copy, PartialEq)]
pub struct Attraction {
    pub bomb: Entity,
    pub position: Vec3,
}
#[derive(Resource, Default)]
pub struct Attractions {
    fields: Vec<LureField>,
    attached: bool,
}

// Keep the component through reassignment so luring never reshuffles actor archetypes.
#[derive(Component, Default)]
pub(crate) struct LureTarget(pub Option<Attraction>);

/// A stationary sound that draws ordinary zombies to a single point.
#[derive(Component)]
pub(crate) struct Signal {
    pub range: f32,
}

struct LureField {
    bomb: Entity,
    center: Vec3,
    range: f32,
    capacity: u32,
    slots: [Vec3; 4],
    slot_count: usize,
    used: u32,
}

#[derive(Component)]
#[require(crate::animation::SceneClips)]
pub struct LureRig {
    pub owner: Entity,
    pub clip: Handle<AnimationClip>,
}
impl LureRig {
    pub fn new(owner: Entity, clip: Handle<AnimationClip>) -> Self {
        Self { owner, clip }
    }
}
pub fn install(app: &mut App) {
    app.init_resource::<Attractions>()
        .add_systems(
            FixedUpdate,
            (project_lures, assign)
                .chain()
                .before(crate::enemies::lifecycle)
                .in_set(GameStep::EnemyIntent)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(Update, animate);
}
fn project_lures(
    definition: Res<GameDefinition>,
    bombs: Query<(
        Entity,
        &Grenade,
        &Transform,
        Has<crate::tablets::BeaconAccepted>,
    )>,
    signals: Query<(Entity, &Transform, &Signal)>,
    enemies: Query<(Entity, &Transform, &Vitality, &PopulationKind), With<crate::enemies::Zombie>>,
    query: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    players: Query<(), With<crate::player::Player>>,
    mut attractions: ResMut<Attractions>,
) {
    attractions.fields.clear();
    for (bomb, pose, signal) in &signals {
        attractions.fields.push(LureField {
            bomb,
            center: pose.translation,
            range: signal.range,
            capacity: u32::MAX,
            slots: [pose.translation; 4],
            slot_count: 1,
            used: 0,
        });
    }
    let filter = crate::environment::actor_solids([]);
    for (entity, grenade, pose, beacon_accepted) in &bombs {
        if grenade.definition.0 == "weapon.beacon_zm" && !beacon_accepted {
            continue;
        }
        if !grenade.lure_active {
            continue;
        }
        let (range, capacity, spacing) = match definition
            .content
            .weapon(&grenade.definition)
            .and_then(|w| w.lure.as_ref())
        {
            Some(profile) => (profile.range, profile.capacity, profile.spacing),
            // Origins uses the beacon as a large lure once the tablet accepts it.
            None if grenade.definition.0 == "weapon.beacon_zm"
                && definition.content.weapons.iter().any(|w| w.lure.is_some()) =>
            {
                (39.0144, 96, 1.143)
            }
            None => continue,
        };
        let mut slots = [pose.translation + Vec3::Y * 0.8; 4];
        let mut slot_count = 0;
        for dir in [Vec3::X, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z] {
            let probe = pose.translation + dir * spacing;
            let hit =
                query.cast_ray_predicate(probe + Vec3::Y, Dir3::NEG_Y, 2., false, &filter, &|e| {
                    !enemies.contains(e) && !players.contains(e) && !sensors.contains(e)
                });
            if let Some(hit) = hit
                && hit.normal.y > 0.65
            {
                slots[slot_count] = probe + Vec3::Y * (1. - hit.distance + 0.85);
                slot_count += 1;
            }
        }
        attractions.fields.push(LureField {
            bomb: entity,
            center: pose.translation,
            range,
            capacity,
            slots,
            slot_count: slot_count.max(1),
            used: 0,
        });
    }
}

fn assign(
    mut attractions: ResMut<Attractions>,
    mut enemies: Query<(
        Entity,
        Option<&Transform>,
        Option<&Vitality>,
        Option<&PopulationKind>,
        &mut LureTarget,
    )>,
    mut candidates: Local<Vec<(Entity, Vec3)>>,
) {
    let Attractions { fields, attached } = &mut *attractions;
    // After the last lure disappears, clear assignments once. Despawning
    // an actor already drops its LureTarget, so there is no release queue.
    if fields.is_empty() && !*attached {
        return;
    }
    fields.sort_unstable_by_key(|field| field.bomb.to_bits());
    *attached = false;
    for (entity, pose, health, kind, mut target) in &mut enemies {
        if !fields.is_empty()
            && let (Some(pose), Some(health), Some(kind)) = (pose, health, kind)
            && health.state() == LifeState::ActorAlive
            && *kind != PopulationKind::Special
        {
            candidates.push((entity, pose.translation));
        } else if target.0.is_some() {
            target.0 = None;
        }
    }
    candidates.sort_unstable_by_key(|(entity, _)| entity.to_bits());
    for (entity, position) in candidates.drain(..) {
        let (_, _, _, _, mut target) = enemies.get_mut(entity).unwrap();
        let next = fields
            .iter_mut()
            .filter(|field| {
                field.used < field.capacity && position.distance(field.center) <= field.range
            })
            .min_by(|a, b| {
                position
                    .distance_squared(a.center)
                    .total_cmp(&position.distance_squared(b.center))
            })
            .map(|field| {
                let position = field.slots[field.used as usize % field.slot_count];
                field.used += 1;
                *attached = true;
                Attraction {
                    bomb: field.bomb,
                    position,
                }
            });
        if target.0 != next {
            target.0 = next;
        }
    }
}
fn animate(
    state: Res<State<GameState>>,
    mut rigs: Query<(
        &LureRig,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
    grenades: Query<&Grenade>,
    mut assets: crate::animation::ClipAssets,
) {
    for (rig, mut clips, mut player, mut graph) in &mut rigs {
        if !clips.ready {
            continue;
        }
        let Ok(grenade) = grenades.get(rig.owner) else {
            continue;
        };
        if !grenade.lure_active {
            continue;
        }
        let path = rig.clip.path().expect("Source lure clip path").to_string();
        let Some((node, _)) = clips.node(&path, &mut graph, &mut assets) else {
            continue;
        };
        let active = player.play(node);
        active.repeat();
        if *state == GameState::Playing {
            active.resume();
        } else {
            active.pause();
        }
    }
}

#[test]
fn lure_assignment_respects_capacity_and_releases_removed_actors() {
    let mut app = App::new();
    app.init_resource::<Attractions>()
        .add_systems(Update, assign);
    let world = app.world_mut();
    let bomb = world.spawn_empty().id();
    let other = world.spawn_empty().id();
    let [a, b] = [bomb, other].map(|_| {
        world
            .spawn((
                LureTarget::default(),
                Transform::default(),
                Vitality::ordinary_actor(1, 1).unwrap(),
                PopulationKind::Ordinary,
            ))
            .id()
    });
    let (first, last) = if a.to_bits() < b.to_bits() {
        (a, b)
    } else {
        (b, a)
    };
    let field = |bomb, center| LureField {
        bomb,
        center,
        range: 4.,
        capacity: 1,
        used: 0,
        slots: [center; 4],
        slot_count: 1,
    };
    world.resource_mut::<Attractions>().fields =
        vec![field(other, Vec3::X), field(bomb, Vec3::ZERO)];
    app.update();
    let world = app.world_mut();
    assert_eq!(
        world.get::<LureTarget>(first).unwrap().0.unwrap().bomb,
        bomb
    );
    assert_eq!(
        world.get::<LureTarget>(last).unwrap().0.unwrap().bomb,
        other
    );
    // A new actor can occupy the vacated slot without waiting for teardown.
    world.despawn(first);
    world.resource_mut::<Attractions>().fields = vec![field(bomb, Vec3::ZERO)];
    app.update();
    let world = app.world_mut();
    assert_eq!(world.get::<LureTarget>(last).unwrap().0.unwrap().bomb, bomb);
    world.entity_mut(last).remove::<PopulationKind>();
    world.resource_mut::<Attractions>().fields = vec![field(bomb, Vec3::ZERO)];
    app.update();
    let world = app.world_mut();
    assert!(world.get::<LureTarget>(last).unwrap().0.is_none());
    world.entity_mut(last).insert(PopulationKind::Ordinary);
    app.update();
    assert!(app.world().resource::<Attractions>().attached);
    app.world_mut().resource_mut::<Attractions>().fields.clear();
    app.update();
    assert!(app.world().get::<LureTarget>(last).unwrap().0.is_none());
    assert!(!app.world().resource::<Attractions>().attached);
}
