use super::{CLIENT_PHYSICS_LAYER, Limb};
use crate::{assets, origins::content::RagdollBone};
use avian3d::dynamics::solver::{constraint_graph::ConstraintGraph, solver_body::SolverBodies};
use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

// The tank, door blockers, boards and props share the default layer with
// actors. Swept CCD checks layer masks but bypasses pair hooks. Exclude
// actors here without changing their memberships (used by aim and movement).
pub(super) fn exclude_actor<T: Component>(
    event: On<Add<T>>,
    mut commands: Commands,
    actors: Query<&CollisionLayers>,
) {
    let mut layers = actors.get(event.entity).copied().unwrap_or_default();
    layers.filters.remove(CLIENT_PHYSICS_LAYER);
    commands.entity(event.entity).insert(layers);
}

#[derive(Clone, Copy)]
enum Region {
    Core,
    Distal,
    Proximal,
    Detached,
}

#[derive(Component)]
struct Part {
    owner: Entity,
    region: Region,
}

#[derive(SystemParam)]
pub(crate) struct RagdollCollisionHooks<'w, 's> {
    parts: Query<'w, 's, &'static Part>,
    actors: Query<'w, 's, (), Or<(With<super::Zombie>, With<crate::player::Player>)>>,
    colliders: Query<'w, 's, &'static ColliderOf>,
}

impl CollisionHooks for RagdollCollisionHooks<'_, '_> {
    fn filter_pairs(&self, a: Entity, b: Entity, _: &mut Commands) -> bool {
        let (Ok(a), Ok(b)) = (self.parts.get(a), self.parts.get(b)) else {
            // A child collider can have different layers from the kinematic
            // actor it belongs to. Never let that actor push a falling limb.
            return ![a, b].into_iter().any(|entity| {
                let body = self.colliders.get(entity).map_or(entity, |c| c.body);
                self.actors.contains(body)
            });
        };
        // The authored shoulder, hip and spine capsules overlap their
        // neighbours. Keep those pairs out of narrow phase, while allowing
        // forearms and shins to catch the torso, head and one another.
        use Region::{Core, Distal};
        a.owner != b.owner
            || matches!(
                (a.region, b.region),
                (Distal, Core | Distal) | (Core, Distal)
            )
    }

    fn modify_contacts(&self, pair: &mut ContactPair, _: &mut Commands) -> bool {
        // Avian sets TOUCHING after this hook. Preserve established contacts
        // and always let the floor, walls and moving platforms support bodies.
        if pair.is_touching() {
            return true;
        }
        let (Ok(a), Ok(b)) = (self.parts.get(pair.collider1), self.parts.get(pair.collider2)) else {
            return true;
        };
        if a.owner == b.owner
            || matches!(a.region, Region::Detached)
            || matches!(b.region, Region::Detached)
        {
            return true;
        }
        // Two animated poses can already overlap when they become physical.
        // Defer just that capsule pair until the overlap clears, so a timer
        // cannot suddenly force deeply embedded limbs apart. Penetration
        // includes both 3 mm collision margins.
        pair.find_deepest_contact()
            .is_none_or(|point| point.penetration <= 2. * LIMB_MARGIN + 0.01)
    }
}

const LIMB_MARGIN: f32 = 0.003;

pub(super) fn limb(owner: Entity, bone: &RagdollBone) -> impl Bundle {
    let region = match bone.joint.as_str() {
        "j_elbow_le" | "j_elbow_ri" | "j_knee_le" | "j_knee_ri" => Region::Distal,
        "j_shoulder_le" | "j_shoulder_ri" | "j_hip_le" | "j_hip_ri" => Region::Proximal,
        _ => Region::Core,
    };
    (
        Part { owner, region },
        ActiveCollisionHooks::FILTER_PAIRS | ActiveCollisionHooks::MODIFY_CONTACTS,
        CollisionLayers::new(
            CLIENT_PHYSICS_LAYER,
            assets::RAGDOLL_WORLD_LAYER | LayerMask::DEFAULT.0 | CLIENT_PHYSICS_LAYER,
        ),
        // A small skin for triangle seams, plus velocity-expanded contacts
        // capped at one radius to limit candidate pairs in a pile. Keep
        // rotation-aware sweeps for fast limbs against solid geometry only:
        // sweeping other dynamics would also hit the overlapping neighbours.
        CollisionMargin(LIMB_MARGIN),
        SpeculativeCcd::new(bone.radius),
        SweptCcd::new().with_filter(CcdFilter::DEFAULT | CcdFilter::STANDALONE),
    )
}

// XPBD projects joint corrections into velocity after point friction.
// Resist residual drift and rolling before writeback and island sleep.
pub(super) fn ground_resistance(
    graph: Res<ConstraintGraph>,
    mut bodies: ResMut<SolverBodies>,
    limbs: Query<(&Limb, &ComputedMass), Without<Sleeping>>,
) {
    if limbs.is_empty() {
        return;
    }
    for contact in graph.colors.iter().flat_map(|c| &c.contact_constraints) {
        // Static terrain has no solver body. Keep moving platforms and
        // other ragdolls under the ordinary two-body contact solver.
        let (index, normal) = if !contact.body_index1.is_valid() {
            (contact.body_index2, contact.normal)
        } else if !contact.body_index2.is_valid() {
            (contact.body_index1, -contact.normal)
        } else {
            continue;
        };
        if normal.y <= 0.5 {
            continue;
        }
        let Some(entity) = bodies.get_entity(index) else {
            continue;
        };
        let Ok((limb, mass)) = limbs.get(entity) else {
            continue;
        };
        // Avian accumulates both the bias and relaxation passes each
        // substep. Average them, retaining the load of every contact.
        let impulse: f32 = contact
            .points
            .iter()
            .map(|p| p.normal_part.total_impulse)
            .sum();
        let brake = 0.5 * contact.friction * impulse * mass.inverse();
        if brake <= 0. {
            continue;
        }
        let Some(body) = bodies.get_mut(index) else {
            continue;
        };
        let tangent = body.linear_velocity.reject_from_normalized(normal);
        body.linear_velocity -= tangent.clamp_length_max(brake);
        body.angular_velocity = body
            .angular_velocity
            .move_towards(Vec3::ZERO, brake / limb.radius);
    }
}

pub(crate) fn dynamic_piece(owner: Entity) -> impl Bundle {
    (
        Part {
            owner,
            region: Region::Detached,
        },
        CollisionLayers::new(
            CLIENT_PHYSICS_LAYER,
            assets::DYNENT_WORLD_LAYER | CLIENT_PHYSICS_LAYER,
        ),
        ActiveCollisionHooks::FILTER_PAIRS,
    )
}
