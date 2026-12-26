//! Synchronize native draws before Bevy propagates the scene transforms.
use super::*;

/// The eye is independent of Visibility. Alpha8 enforces it on the authored
/// hierarchy after propagation, but native draws have a different parent.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Hierarchy<'w, 's> {
    session: Option<Res<'w, renzora_project_api::EditorSession>>,
    project: Option<Res<'w, renzora_project_api::CurrentProject>>,
    eyes_active: Local<'s, bool>,
    ancestors: Local<'s, EntityHashSet>,
    parents: Query<
        'w,
        's,
        (
            Option<&'static Transform>,
            Option<&'static Visibility>,
            Option<&'static ChildOf>,
        ),
    >,
    marked: Query<'w, 's, (Entity, Ref<'static, renzora_scene_api::EditorHidden>)>,
    unmarked: RemovedComponents<'w, 's, renzora_scene_api::EditorHidden>,
}

struct Placement {
    pose: Transform,
    hidden: bool,
    scaled_parent: Option<GlobalTransform>,
}

impl Draw {
    pub(super) fn hide(self, commands: &mut Commands) {
        self.apply(
            commands,
            Placement {
                pose: self.original,
                hidden: true,
                scaled_parent: None,
            },
            true,
        );
    }

    fn apply(self, commands: &mut Commands, placement: Placement, edited: bool) {
        let mut entity = commands.entity(self.entity);
        entity.try_insert((
            self.native_pose(placement.pose),
            if placement.hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
        if let Some(parent) = placement.scaled_parent {
            entity.try_insert(ScaledParent(parent));
        } else {
            entity.try_remove::<ScaledParent>();
        }
        if edited {
            entity.try_insert(EditedPlacement);
        } else {
            entity.try_remove::<EditedPlacement>();
        }
    }
}

impl Hierarchy<'_, '_> {
    // Before propagation, derive the same pose as the picking mesh from
    // the current local transforms. This includes ordinary scene parents.
    fn placement(
        &mut self,
        entity: Entity,
        transform: Transform,
        mut visibility: Visibility,
        parent: Option<&ChildOf>,
    ) -> Option<Placement> {
        let invalid = |t: &Transform| !t.is_finite() || t.scale.abs().min_element() == 0.;
        if invalid(&transform) {
            return None;
        }
        let mut world = GlobalTransform::IDENTITY;
        let mut nonuniform = false;
        let mut eye_hidden = *self.eyes_active && self.marked.contains(entity);
        let mut next = parent.map(ChildOf::parent);
        while let Some(cursor) = next {
            let (local, vis, ancestor) = self.parents.get(cursor).ok()?;
            self.ancestors.insert(cursor);
            eye_hidden |= *self.eyes_active && self.marked.contains(cursor);
            if let Some(local) = local.filter(|t| **t != Transform::IDENTITY) {
                if invalid(local) {
                    return None;
                }
                let scale = local.scale;
                nonuniform |= scale.x != scale.y || scale.y != scale.z;
                world = GlobalTransform::from(*local) * world;
            }
            if visibility == Visibility::Inherited {
                visibility = vis.copied().unwrap_or_default();
            }
            next = ancestor.map(ChildOf::parent);
        }

        // Preserve exact source poses for untouched placements. Keep
        // nonuniform parents separate to avoid decomposing away shear.
        let (pose, scaled_parent) = if world == GlobalTransform::IDENTITY {
            (transform, None)
        } else if nonuniform {
            (transform, Some(world))
        } else {
            ((world * transform).compute_transform(), None)
        };
        Some(Placement {
            pose,
            hidden: eye_hidden || visibility == Visibility::Hidden,
            scaled_parent,
        })
    }
}

// Both hosts follow the authored transform. This includes ordinary parents,
// physics-driven movement, and changing visibility after a match starts.
pub(super) fn update_draws(
    mut commands: Commands,
    items: Query<(
        &Bound,
        Option<&Transform>,
        Option<&Visibility>,
        Option<&ChildOf>,
    )>,
    direct: Query<
        Entity,
        (
            With<Bound>,
            Or<(Added<Bound>, Changed<Transform>, Changed<ChildOf>)>,
        ),
    >,
    // Visibility has no table summary tick in alpha8. Keep its change scan
    // separate so the transform query can skip untouched tables altogether.
    visibility_changes: Query<Entity, (With<Bound>, Changed<Visibility>)>,
    changed: Query<(), Or<(Changed<Transform>, Changed<Visibility>, Changed<ChildOf>)>>,
    children: Query<&Children>,
    mut detached: RemovedComponents<ChildOf>,
    mut removed_pose: RemovedComponents<Transform>,
    mut removed_visibility: RemovedComponents<Visibility>,
    mut indirect: Local<EntityHashSet>,
    native: Query<(&Visibility, Has<EditedPlacement>)>,
    mut hierarchy: Hierarchy,
) {
    // GlobalTransform and InheritedVisibility still describe the previous
    // frame here. Watch the small set of actual ancestors instead. Look up
    // their current children on demand, so an undo or reparent cannot reuse
    // a stale list of placements.
    let hide = hierarchy.session.as_ref().is_some_and(|s| s.is_editor())
        || hierarchy
            .project
            .as_ref()
            .is_some_and(|p| p.config.editor_hidden_in_game);
    let mode_changed = hide != *hierarchy.eyes_active;
    *hierarchy.eyes_active = hide;
    let marked = hierarchy.marked.iter().filter_map(|(entity, marker)| {
        (mode_changed || (hide && marker.is_added())).then_some(entity)
    });
    let mut affected_parents = EntityHashSet::default();
    for entity in detached
        .read()
        .chain(removed_pose.read())
        .chain(removed_visibility.read())
        .chain(hierarchy.unmarked.read().filter(|_| hide || mode_changed))
        .chain(marked)
    {
        if items.contains(entity) {
            indirect.insert(entity);
        }
        if hierarchy.ancestors.contains(&entity) {
            affected_parents.insert(entity);
        }
    }
    hierarchy.ancestors.retain(|&ancestor| {
        if !children.contains(ancestor) {
            return false;
        }
        if !changed.contains(ancestor) && !affected_parents.contains(&ancestor) {
            return true;
        }
        let mut live = false;
        for child in children.iter_descendants(ancestor) {
            if items.contains(child) {
                indirect.insert(child);
                live = true;
            }
        }
        live
    });
    let toggles = visibility_changes.iter().filter(|&e| !direct.contains(e));
    let affected = indirect
        .drain()
        .filter(|&e| !direct.contains(e) && !visibility_changes.contains(e));
    for entity in direct.iter().chain(toggles).chain(affected) {
        let Ok((binding, transform, visibility, parent)) = items.get(entity) else {
            continue;
        };
        // Removed components also arrive through the indirect path. Revert
        // their overrides instead of leaving the last edited draw on screen.
        let draw = binding.draw;
        let Some(placement) = hierarchy.placement(
            entity,
            transform.copied().unwrap_or(draw.original),
            visibility.copied().unwrap_or_default(),
            parent,
        ) else {
            // A collapsed axis has no usable inverse for normals or RT.
            draw.hide(&mut commands);
            continue;
        };
        let edited = binding.is_copy()
            || placement.hidden
            || placement.scaled_parent.is_some()
            || placement.pose != draw.original;
        // The untouched majority already has the native pose and visibility.
        if edited || !matches!(native.get(draw.entity), Ok((Visibility::Inherited, false))) {
            draw.apply(&mut commands, placement, edited);
        }
    }
}
