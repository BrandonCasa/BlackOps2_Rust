use super::{CLIENT_PHYSICS_LAYER, Limb};
use crate::{assets, origins::content::RagdollBone};
use avian3d::dynamics::solver::{constraint_graph::ConstraintGraph, solver_body::SolverBodies};
use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*};

// Swept CCD bypasses pair hooks. Actors share the default layer with props.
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
    collides_with: u32,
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
        a.collides_with & (1 << b.index) != 0
    }

    fn modify_contacts(&self, pair: &mut ContactPair, _: &mut Commands) -> bool {
        let (Ok(a), Ok(b)) = (
            self.parts.get(pair.collider1),
            self.parts.get(pair.collider2),
        ) else {
            return true;
        };
        let (Some(first), Some(second)) = (a.bone, b.bone) else {
            return true;
        };
        if a.owner == b.owner {
            let (Ok(a), Ok(b)) = (
                self.limbs.get(pair.collider1),
                self.limbs.get(pair.collider2),
            ) else {
                return true;
            };
            let siblings = first.parent.is_some() && first.parent == second.parent;
            let max_depth = 0.1 * a.0.radius.min(b.0.radius);
            pair.manifolds.retain_mut(|manifold| {
                manifold.points.retain_mut(|point| {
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
        // Avian sets TOUCHING after this hook.
        if pair.is_touching() {
            return true;
        }
        // Initial overlap includes both 3 mm margins. A timer can expire with limbs still interlocked.
        pair.find_deepest_contact()
            .is_none_or(|point| point.penetration <= 2. * LIMB_MARGIN + 0.01)
    }
}

const LIMB_MARGIN: f32 = 0.003;

fn at_socket((limb, rotation): (&Limb, &Rotation), anchor: Vec3) -> bool {
    // Avian anchors are world-space offsets from the capsule midpoint.
    let along = anchor.dot(rotation.0 * Vec3::X) + 0.5 * limb.length;
    along <= limb.radius.min(0.25 * limb.length)
}

pub(super) fn limb(
    owner: Entity,
    index: usize,
    bone: &RagdollBone,
    collides_with: u32,
) -> impl Bundle {
    (
        Part {
            owner,
            bone: Some(BoneLink {
                index,
                collides_with,
                parent: bone.parent,
            }),
        },
        ActiveCollisionHooks::FILTER_PAIRS | ActiveCollisionHooks::MODIFY_CONTACTS,
        CollisionLayers::new(
            CLIENT_PHYSICS_LAYER,
            assets::RAGDOLL_WORLD_LAYER | LayerMask::DEFAULT.0 | CLIENT_PHYSICS_LAYER,
        ),
        CollisionMargin(LIMB_MARGIN),
        SpeculativeCcd::new(bone.radius),
        SweptCcd::new().with_filter(CcdFilter::DEFAULT | CcdFilter::STANDALONE),
    )
}

pub(super) fn ground_resistance(
    clock: Res<super::ClientPhysicsClock>,
    graph: Res<ConstraintGraph>,
    mut bodies: ResMut<SolverBodies>,
    limbs: Query<(&Limb, &ComputedMass), Without<Sleeping>>,
    mut actors: Query<&mut super::PhysicalRagdoll>,
) {
    if limbs.is_empty() {
        return;
    }
    for contact in graph.colors.iter().flat_map(|c| &c.contact_constraints) {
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
        // Each substep contributes both bias and relaxation impulses.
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
        if let Ok(mut actor) = actors.get_mut(limb.owner) {
            actor.supported = true;
            // Braking velocity alone leaves the slip integrated during substeps.
            // Cancel only tiny tangential creep within the spare friction budget.
            let settling = actor.settling();
            if settling > 0.
                && limb.motion_squared(body.linear_velocity, body.angular_velocity)
                    < super::RELEASE_SPEED_SQUARED
            {
                let dt = clock.delta.as_secs_f32();
                let slip = body.delta_position.reject_from_normalized(normal);
                let grip = (brake - tangent.length()).max(0.);
                if slip.length_squared() < (0.005 * dt).powi(2) {
                    body.delta_position -= slip.clamp_length_max(grip * dt) * settling;
                }
            }
        }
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
