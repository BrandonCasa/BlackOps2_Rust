//! Keep the original wound and face meshes. The headgear inherits visibility
//! from the face, but its skin uses the active body's head and neck bind pose.
use super::{Crew, Watch};
use crate::{
    assets::GameDefinition,
    enemies::{ActorRig, Zombie},
    hit_regions::SkeletalReady,
    maps::dead_air::stage::{
        Surface, asset_surface,
        exports::{Garment, Models},
    },
};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::{
    camera::visibility::NoFrustumCulling,
    ecs::system::SystemParam,
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
};
use bevy_pbr::MeshMaterial3d;
use std::collections::HashMap;

#[derive(Component)]
pub(super) struct Worn {
    body: Entity,
    face: Entity,
    parts: Vec<Entity>,
}

#[cfg(feature = "dev-tools")]
pub(super) fn visible(world: &World, owner: Entity) -> bool {
    world.get::<Worn>(owner).is_some_and(|worn| {
        !worn.parts.is_empty()
            && worn.parts.iter().all(|&entity| {
                world
                    .get::<InheritedVisibility>(entity)
                    .is_some_and(|v| v.get())
            })
    })
}

#[derive(SystemParam)]
pub(super) struct Fitter<'w, 's> {
    commands: Commands<'w, 's>,
    server: Res<'w, AssetServer>,
    models: Models<'w>,
    files: Local<'s, HashMap<Crew, Handle<Gltf>>>,
    joints: Query<'w, 's, &'static Name>,
    children: Query<'w, 's, &'static Children>,
    skins: Query<'w, 's, &'static SkinnedMesh, Without<Garment>>,
    inverse: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    materials: ResMut<'w, Assets<Surface>>,
    paints: Local<'s, HashMap<AssetId<bevy::gltf::GltfMaterial>, Handle<Surface>>>,
}

impl Fitter<'_, '_> {
    fn fit(&mut self, role: Crew, owner: Entity, body: Entity, face: Entity, worn: Option<&Worn>) {
        if worn.is_some_and(|w| w.body == body && w.face == face) {
            return;
        }
        let file = match self.files.entry(role) {
            std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let Some(handle) = super::outfit(&self.server, role) else {
                    return;
                };
                slot.insert(handle)
            }
        };
        if !self.server.is_loaded_with_dependencies(file.id()) {
            return;
        }
        let Some(parts) = self.models.read(file) else {
            return;
        };
        let Some(palette) = self
            .children
            .iter_descendants(body)
            .filter_map(|e| self.skins.get(e).ok())
            .find_map(|skin| parts[0].bind(skin, &self.joints, &mut self.inverse))
        else {
            return;
        };
        // A limb loss may swap the active body rig while the face persists.
        // Replace the old binding only after the replacement palette is ready.
        if let Some(previous) = worn {
            for &piece in &previous.parts {
                self.commands.entity(piece).try_despawn();
            }
        }
        let mut pieces = Vec::with_capacity(parts.len());
        for part in parts {
            let paint = self
                .paints
                .entry(part.source.id())
                .or_insert_with(|| self.materials.add(asset_surface(part.material, false)));
            let piece = self
                .commands
                .spawn((
                    ChildOf(face),
                    Name::new(part.name),
                    Garment,
                    palette.clone(),
                    part.mesh,
                    MeshMaterial3d(paint.clone()),
                    part.bounds,
                    NoFrustumCulling,
                    part.transform,
                ))
                .id();
            pieces.push(piece);
        }
        self.commands.entity(owner).insert(Worn {
            body,
            face,
            parts: pieces,
        });
    }
}

pub(super) fn solo(
    actors: Query<(Entity, &Zombie, &Children, Option<&Worn>), With<SkeletalReady>>,
    rigs: Query<&ActorRig>,
    game: Res<GameDefinition>,
    mut fitter: Fitter,
) {
    for (owner, zombie, children, worn) in &actors {
        if !game
            .content
            .enemy(&zombie.definition)
            .is_some_and(|e| e.family == "german")
        {
            continue;
        }
        let Some(body) = children
            .iter()
            .find(|&e| rigs.get(e).is_ok_and(|r| r.ready_for(owner)))
        else {
            continue;
        };
        let Some(face) = children.iter().find(|&e| {
            rigs.get(e)
                .is_ok_and(|r| r.joint(owner, "j_eyeball_ri").is_some())
        }) else {
            continue;
        };
        fitter.fit(Crew::for_owner(owner), owner, body, face, worn);
    }
}

pub(super) fn replicated(
    rigs: Query<(Entity, &Watch, &ChildOf)>,
    anchors: Query<(&Children, Option<&Worn>)>,
    mut fitter: Fitter,
) {
    for (body, rig, parent) in &rigs {
        if !rig.primary || rig.sockets.is_empty() {
            continue;
        }
        let owner = parent.parent();
        let Ok((children, worn)) = anchors.get(owner) else {
            continue;
        };
        let Some(face) = children.iter().find(|&e| {
            rigs.get(e)
                .is_ok_and(|(_, r, _)| !r.primary && !r.sockets.is_empty())
        }) else {
            continue;
        };
        fitter.fit(rig.crew, owner, body, face, worn);
    }
}
