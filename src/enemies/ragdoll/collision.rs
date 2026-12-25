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
struct BoneLink {
    index: usize,
    parent: Option<usize>,
}

#[derive(Component)]
struct Part {
    owner: Entity,
    bone: Option<BoneLink>,
}

#[derive(SystemParam)]
pub(crate) struct RagdollCollisionHooks<'w, 's> {
    parts: Query<'w, 's, &'static Part>,
    limbs: Query<'w, 's, (&'static Limb, &'static Rotation)>,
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
        if a.owner != b.owner {
            return true;
        }
        let (Some(a), Some(b)) = (a.bone, b.bone) else {
            return false;
        };
        // A joint's limits govern its two overlapping capsules. All other
        // bones can brace against each other, including upper arms and legs.
        a.index != b.index && a.parent != Some(b.index) && b.parent != Some(a.index)
    }

    fn modify_contacts(&self, pair: &mut ContactPair, _: &mut Commands) -> bool {
        let (Ok(a), Ok(b)) = (self.parts.get(pair.collider1), self.parts.get(pair.collider2)) else {
            return true;
        };
        let (Some(first), Some(second)) = (a.bone, b.bone) else {
            return true;
        };
        if a.owner == b.owner {
            let (Ok(a), Ok(b)) = (self.limbs.get(pair.collider1), self.limbs.get(pair.collider2))
            else {
                return true;
            };
            let siblings = first.parent.is_some() && first.parent == second.parent;
            // A folded pose can start deeply interlocked. Bound the depth
            // sent to the solver without discarding the closing velocity.
            let max_depth = 0.1 * a.0.radius.min(b.0.radius);
            pair.manifolds.retain_mut(|manifold| {
                manifold.points.retain_mut(|point| {
                    // Ignore only the two crowded ends at a common parent.
                    // Keep contacts farther down either shaft in this manifold.
                    if siblings && at_socket(a, point.anchor1) && at_socket(b, point.anchor2) {
                        return false;
                    }
                    point.penetration = point.penetration.min(max_depth);
                    true
                });
                !manifold.points.is_empty()
            });
            return !pair.manifolds.is_empty();
        }
        // Avian sets TOUCHING after this hook. Preserve established contacts
        // between separate ragdolls.
        if pair.is_touching() {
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

fn at_socket((limb, rotation): (&Limb, &Rotation), anchor: Vec3) -> bool {
    // Avian anchors are world-space offsets from the capsule midpoint.
    // Local +X already includes the mirror applied at handoff.
    let along = anchor.dot(rotation.0 * Vec3::X) + 0.5 * limb.length;
    along <= limb.radius.min(0.25 * limb.length)
}

pub(super) fn limb(owner: Entity, index: usize, bone: &RagdollBone) -> impl Bundle {
    (
        Part {
            owner,
            bone: Some(BoneLink {
                index,
                parent: bone.parent,
            }),
        },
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
        Part { owner, bone: None },
        CollisionLayers::new(
            CLIENT_PHYSICS_LAYER,
            assets::DYNENT_WORLD_LAYER | CLIENT_PHYSICS_LAYER,
        ),
        ActiveCollisionHooks::FILTER_PAIRS,
    )
}
