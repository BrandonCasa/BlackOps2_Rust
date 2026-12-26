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
use bevy::{prelude::*, world_serialization::WorldInstanceReady};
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
    attached: usize,
    releases: Vec<(Entity, Entity)>,
}

// Keep the component through reassignment so luring never reshuffles actor archetypes.
#[derive(Component, Default)]
pub(crate) struct LureTarget(pub Option<Attraction>);

struct LureField {
    bomb: Entity,
    center: Vec3,
    range: f32,
    capacity: u32,
    slots: Vec<Vec3>,
    used: u32,
}

#[derive(Resource, Default)]
pub struct LureEvidence {
    pub activated: u32,
    pub acquired: u32,
    pub released: u32,
    pub detonation: u32,
    pub frames: u32,
    pub maximum_attached: usize,
    pub events: Vec<serde_json::Value>,
}
impl LureEvidence {
    pub fn record(&mut self, event: serde_json::Value) {
        if self.events.len() < 128 {
            self.events.push(event)
        }
    }
}
#[derive(Component)]
#[require(crate::animation::SceneClips)]
pub struct LureRig {
    pub owner: Entity,
    pub clip: Handle<AnimationClip>,
    ready: bool,
}
impl LureRig {
    pub fn new(owner: Entity, clip: Handle<AnimationClip>) -> Self {
        Self {
            owner,
            clip,
            ready: false,
        }
    }
}
pub fn install(app: &mut App) {
    app.init_resource::<Attractions>()
        .init_resource::<LureEvidence>()
        .add_observer(ready)
        .add_observer(retire_target)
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
    enemies: Query<(Entity, &Transform, &Vitality, &PopulationKind), With<crate::enemies::Zombie>>,
    query: SpatialQuery,
    players: Query<(), With<crate::player::Player>>,
    mut attractions: ResMut<Attractions>,
) {
    attractions.fields.clear();
    for (entity, grenade, pose, beacon_accepted) in &bombs {
        if grenade.definition.0 == "weapon.beacon_zm" && !beacon_accepted {
            continue;
        }
        if !grenade.lure_active {
            continue;
        }
        let weapons = &definition.content.weapons;
        let (range, capacity, spacing) = match weapons
            .iter()
            .find(|w| w.id == grenade.definition)
            .and_then(|w| w.lure.as_ref())
        {
            Some(profile) => (profile.range, profile.capacity, profile.spacing),
            // Origins uses the beacon as a large lure once the tablet accepts it.
            None if grenade.definition.0 == "weapon.beacon_zm"
                && weapons.iter().any(|w| w.lure.is_some()) =>
            {
                (39.0144, 96, 1.143)
            }
            None => continue,
        };
        let mut slots = Vec::new();
        for dir in [Vec3::X, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z] {
            let probe = pose.translation + dir * spacing;
            let hit = query.cast_ray_predicate(
                probe + Vec3::Y,
                Dir3::NEG_Y,
                2.,
                false,
                &crate::environment::actor_solids([]),
                &|e| enemies.get(e).is_err() && !players.contains(e),
            );
            if let Some(hit) = hit
                && hit.normal.y > 0.65
            {
                slots.push(probe + Vec3::Y * (1. - hit.distance + 0.85));
            }
        }
        if slots.is_empty() {
            slots.push(pose.translation + Vec3::Y * 0.8);
        }
        attractions.fields.push(LureField {
            bomb: entity,
            center: pose.translation,
            range,
            capacity,
            slots,
            used: 0,
        });
    }
}

// A despawn ends the assignment even when the actor disappears between ticks.
fn retire_target(
    event: On<Remove<LureTarget>>,
    targets: Query<&LureTarget>,
    mut attractions: ResMut<Attractions>,
) {
    if let Ok(LureTarget(Some(old))) = targets.get(event.entity) {
        attractions.releases.push((event.entity, old.bomb));
    }
}

fn assign(
    mut attractions: ResMut<Attractions>,
    mut evidence: ResMut<LureEvidence>,
    mut enemies: Query<(
        Entity,
        Option<&Transform>,
        Option<&Vitality>,
        Option<&PopulationKind>,
        &mut LureTarget,
    )>,
    mut candidates: Local<Vec<(Entity, Vec3)>>,
) {
    let Attractions {
        fields,
        attached,
        releases,
    } = &mut *attractions;
    if fields.is_empty() && *attached == 0 && releases.is_empty() {
        return;
    }
    fields.sort_unstable_by_key(|field| field.bomb.to_bits());
    *attached = 0;
    for (entity, pose, health, kind, mut target) in &mut enemies {
        if !fields.is_empty()
            && let (Some(pose), Some(health), Some(kind)) = (pose, health, kind)
            && health.state() == LifeState::ActorAlive
            && *kind != PopulationKind::Special
        {
            candidates.push((entity, pose.translation));
        } else if let Some(old) = target.0 {
            releases.push((entity, old.bomb));
            target.0 = None;
        }
    }
    candidates.sort_unstable_by_key(|(entity, _)| entity.to_bits());
    for (entity, position) in candidates.drain(..) {
        let (_, _, _, _, mut target) = enemies.get_mut(entity).unwrap();
        let Some(field) = fields
            .iter_mut()
            .filter(|field| {
                field.used < field.capacity && position.distance(field.center) <= field.range
            })
            .min_by(|a, b| {
                position
                    .distance_squared(a.center)
                    .total_cmp(&position.distance_squared(b.center))
            })
        else {
            if let Some(old) = target.0 {
                releases.push((entity, old.bomb));
                target.0 = None;
            }
            continue;
        };
        let next = Attraction {
            bomb: field.bomb,
            position: field.slots[field.used as usize % field.slots.len()],
        };
        field.used += 1;
        *attached += 1;
        if target.0.is_none_or(|old| old.bomb != next.bomb) {
            evidence.acquired += 1;
            evidence.record(serde_json::json!({"event":"acquire","actor":entity.to_bits(),"bomb":next.bomb.to_bits(),"position":next.position.to_array(),"distance":position.distance(field.center)}));
        }
        if target.0 != Some(next) {
            target.0 = Some(next);
        }
    }
    releases.sort_unstable_by_key(|(actor, _)| *actor);
    for (entity, bomb) in releases.drain(..) {
        evidence.released += 1;
        evidence.record(
            serde_json::json!({"event":"release","actor":entity.to_bits(),"bomb":bomb.to_bits()}),
        );
    }
    evidence.maximum_attached = evidence.maximum_attached.max(*attached);
}
fn ready(event: On<WorldInstanceReady>, mut rigs: Query<&mut LureRig>) {
    let Ok(mut rig) = rigs.get_mut(event.entity) else {
        return;
    };
    rig.ready = true;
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
        if !rig.ready || !clips.ready {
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
        .init_resource::<LureEvidence>()
        .add_observer(retire_target)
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
        slots: vec![center],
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
    world.despawn(first);
    world.entity_mut(last).remove::<PopulationKind>();
    world.resource_mut::<Attractions>().fields.clear();
    app.update();
    let evidence = app.world().resource::<LureEvidence>();
    assert_eq!(
        (
            evidence.acquired,
            evidence.released,
            evidence.maximum_attached
        ),
        (2, 2, 2)
    );
    assert!(app.world().get::<LureTarget>(last).unwrap().0.is_none());
}
