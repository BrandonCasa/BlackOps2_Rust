use crate::animation::{BlendGraphHandle, BlendNodeIndex};
use crate::assets::ModelLoad::RenderOnly;
use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::SessionEntity,
    hud::PlayerOverlay,
    origins::content::{
        AnimationDefinition, ContentId, WeaponAnimation, WeaponDefinition, WeaponId,
    },
    player::Player,
    rendering::GameCamera,
    weapons::{WeaponInventory, WeaponSignal},
};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use std::collections::BTreeMap;

pub(crate) mod ballistic_knife;
pub(crate) mod camo;
pub(crate) mod cues;
pub(crate) mod locomotion;
pub(crate) mod offhand;
mod scope;
mod source_units;
pub struct PresentationPlugin;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PresentationAnimation;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CameraPose;
#[derive(Component)]
pub(crate) struct ContinuousFire(pub WeaponId);
const VIEWMODEL_ORIGIN: Vec3 = Vec3::new(0., 0.025, 0.);
#[derive(Component)]
struct SocketAttachment {
    chain: Vec<Entity>,
    bind_rotation: Quat,
    offset: Transform,
    piece: bool,
}
#[derive(Component)]
struct WeaponAttachment {
    rig: Entity,
    selected: String,
    ads: bool,
}
#[derive(Component)]
struct AttachmentHidden;
#[derive(Component)]
struct FirstPerson {
    owner: Entity,
    weapon: WeaponId,
    _weapon_audio: Vec<Handle<AudioSource>>,
}
#[derive(Component)]
pub(crate) struct ViewModelGroup {
    owner: Entity,
}
#[derive(Component, Clone)]
#[require(crate::animation::SceneClips)]
pub(crate) struct Rig {
    pub(crate) owner: Entity,
    pub(crate) weapon: WeaponId,
    phase: Option<WeaponAnimation>,
    source: Handle<Gltf>,
    nodes: BTreeMap<String, BlendNodeIndex>,
    prefetched: bool,
    sockets: [Option<Entity>; 3],
    camera_chain: Vec<Entity>,
    bind_rotation: Quat,
    sequence: Option<u64>,
    pub(crate) arms: bool,
    pub(crate) attached: bool,
    pub(crate) ready: bool,
    pub(crate) knife: bool,
    ads: bool,
    pub(crate) left: bool,
    dual: bool,
    part: Option<usize>,
    part_root: Option<Box<str>>,
    playback: Option<WeaponAnimation>,
    main_node: Option<BlendNodeIndex>,
    selected_clip: Option<ContentId>,
    source_index: Option<usize>,
    audio_clip: Option<ContentId>,
    pose_scale: f32,
    audio_scale: f32,
    source_sample: Option<f32>,
    selection_sequence: u64,
    aim_blend: crate::animation::AimBlend,
    ads_nodes: [Option<BlendNodeIndex>; 2],
}
fn owns_action_audio(arms: bool, left: bool, action: WeaponAnimation) -> bool {
    // Split arms both play the one shared melee clip.
    arms && !(left && action == WeaponAnimation::Melee)
}

#[test]
fn dual_melee_plays_one_cue_while_independent_reloads_keep_both_timelines() {
    let cue_count = |action| {
        [(true, false), (true, true), (false, false), (false, true)]
            .into_iter()
            .filter(|&(arms, left)| owns_action_audio(arms, left, action))
            .count()
    };
    assert_eq!(cue_count(WeaponAnimation::Melee), 1);
    assert_eq!(cue_count(WeaponAnimation::Reload), 2);
    assert_eq!(cue_count(WeaponAnimation::ReloadEmpty), 2);
    assert!(owns_action_audio(true, false, WeaponAnimation::Melee));
}

impl Rig {
    pub(crate) fn camera_socket(&self, owner: Entity) -> Option<Entity> {
        (self.owner == owner && self.arms && !self.left && !self.knife && self.playback.is_some())
            .then(|| self.camera_chain.first().copied())
            .flatten()
    }

    fn hand_weapon<'a>(&self, game: &'a GameDefinition) -> Option<&'a WeaponDefinition> {
        let weapons = &game.content.weapons;
        let held = weapons.iter().find(|w| w.id == self.weapon)?;
        if self.left
            && let Some(id) = &held.dual_weapon
        {
            return weapons.iter().find(|w| w.id == *id);
        }
        Some(held)
    }

    pub(crate) fn action_sample<'a>(
        &'a self,
        player: &AnimationPlayer,
    ) -> Option<(Entity, bool, &'a ContentId, u64, f32, bool)> {
        let action = self.playback?;
        if !owns_action_audio(self.arms, self.left, action)
            || self.knife
            || self.phase.is_none() && action.equip_event().is_some()
        {
            return None;
        }
        let active = player.animation(self.main_node?)?;
        Some((
            self.owner,
            self.left,
            self.audio_clip.as_ref().or(self.selected_clip.as_ref())?,
            self.selection_sequence,
            self.source_sample
                .unwrap_or_else(|| active.elapsed() * self.pose_scale)
                * self.audio_scale,
            matches!(
                active.repeat_mode(),
                bevy::animation::RepeatAnimation::Forever
            ),
        ))
    }
}
impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        camo::install(app);
        scope::install(app);

        source_units::install(app);
        locomotion::install(app);
        app.add_systems(
            Update,
            (
                spawn_viewmodels,
                build_graphs,
                attach_weapons,
                attach_weapon_parts.run_if(resource_exists::<GameDefinition>),
                attachment_visuals.run_if(resource_exists::<GameDefinition>),
                animate,
                ballistic_knife::update,
                offhand::select_visible,
            )
                .chain()
                .in_set(PresentationAnimation),
        )
        .add_systems(
            PostUpdate,
            (
                hide_attachment_joints,
                ballistic_knife::hide_empty_joints,
                camera_pose.in_set(CameraPose),
                follow_sockets.after(camera_pose),
                align_workshop_sights.after(follow_sockets),
            )
                .in_set(crate::animation::AnimationPoseModifiers),
        )
        .add_observer(rig_ready);
        app.add_observer(ballistic_knife::attach);
        app.add_observer(attachment_ready);
        app.add_observer(invalidate_socket_bindings);
    }
}
pub(crate) fn viewmodel_basis() -> Quat {
    // Exported gun models already use Y up. Aim their +X barrel down camera -Z.
    Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)
}

fn spawn_viewmodels(
    mut commands: Commands,
    session: Res<crate::gameplay::Session>,
    server: Res<AssetServer>,
    definition: Option<Res<GameDefinition>>,
    state: Res<State<GameState>>,
    owners: offhand::Owners,
    cameras: Query<Entity, With<GameCamera>>,
    existing: Query<(Entity, &FirstPerson)>,
    groups: Query<(Entity, &ViewModelGroup)>,
) {
    if !matches!(**state, GameState::StartingSession | GameState::Playing) {
        return;
    }
    let (Some(definition), Ok(camera)) = (definition, cameras.single()) else {
        return;
    };
    for (owner, inventory, lethal, tactical, mines, overrides) in &owners {
        let wanted = offhand::owned(inventory, lethal, tactical, mines, overrides);
        let parent = groups
            .iter()
            .find(|(_, group)| group.owner == owner)
            .map(|(entity, _)| entity)
            .unwrap_or_else(|| {
                let entity = commands
                    .spawn((
                        ViewModelGroup { owner },
                        SessionEntity,
                        PlayerOverlay,
                        Transform::from_translation(VIEWMODEL_ORIGIN),
                        Visibility::Inherited,
                    ))
                    .id();
                commands.entity(camera).add_child(entity);
                entity
            });
        for (entity, view) in &existing {
            if view.owner == owner && !wanted.contains(&view.weapon) {
                commands.entity(entity).despawn();
            }
        }
        for id in wanted {
            if existing
                .iter()
                .any(|(_, view)| view.owner == owner && view.weapon == id)
            {
                continue;
            }
            let Some(weapon) = definition.content.weapon(&id) else {
                continue;
            };
            let Some(scene) = weapon
                .presentation
                .as_ref()
                .and_then(|id| definition.content.presentation(id))
                .and_then(|p| p.scene.as_ref())
            else {
                continue;
            };
            let character = definition.map.characters()[session.character];
            let arms =
                crate::assets::native_scene(&definition, &format!("c_zom_{character}_viewhands"));
            let root = commands
                .spawn((
                    FirstPerson {
                        owner,
                        weapon: weapon.id.clone(),
                        _weapon_audio: definition.load_weapon_audio(weapon, &server),
                    },
                    Transform::from_translation(Vec3::from_array(weapon.view_offset))
                        .with_rotation(viewmodel_basis()),
                    Visibility::Hidden,
                    Name::new("Original first-person rig"),
                ))
                .id();
            commands.entity(parent).add_child(root);
            let custom = crate::weapons::dead_air::is_custom(&weapon.id);
            let knife = (!custom && weapon.throwable.is_none() && weapon.mine.is_none())
                .then(|| {
                    definition
                        .content
                        .weapon_named("weapon.knife_zm")
                        .and_then(|w| w.presentation.as_ref())
                        .and_then(|id| definition.content.presentation(id))
                        .and_then(|p| p.scene.as_deref())
                })
                .flatten();
            let ads_scene = weapon
                .ads_presentation
                .as_ref()
                .and_then(|id| definition.content.presentation(id))
                .and_then(|p| p.scene.as_deref());
            let left_scene = weapon
                .dual_weapon
                .as_ref()
                .and_then(|id| definition.content.weapon(id))
                .and_then(|w| w.presentation.as_ref())
                .and_then(|id| definition.content.presentation(id))
                .and_then(|p| p.scene.as_deref());
            let source_ads = weapon.model_parts.iter().any(|part| part.ads);
            let scenes = [
                (true, false, false, false, arms.map(String::as_str)),
                (false, false, false, false, Some(scene.as_str())),
                (false, true, false, false, knife),
                (false, false, true, false, ads_scene.filter(|_| !source_ads)),
                (false, false, false, true, left_scene),
            ];
            for (is_arms, is_knife, is_ads, is_left, scene, part) in scenes
                .into_iter()
                .map(|(arms, knife, ads, left, scene)| (arms, knife, ads, left, scene, None))
                .chain(weapon.model_parts.iter().enumerate().map(|(index, part)| {
                    (
                        false,
                        false,
                        part.ads,
                        false,
                        Some(part.scene.as_str()),
                        Some(index),
                    )
                }))
            {
                let Some(scene) = scene else {
                    continue;
                };
                let source = if custom && !is_arms {
                    // This assembly has no skin or animation channels to look up.
                    Handle::default()
                } else {
                    RenderOnly.source(&server, scene)
                };
                let rig = commands
                    .spawn((
                        RenderOnly.root(&server, scene),
                        Rig {
                            owner,
                            weapon: weapon.id.clone(),
                            phase: None,
                            source,
                            nodes: BTreeMap::new(),
                            prefetched: false,
                            sockets: [None; 3],
                            camera_chain: Vec::new(),
                            bind_rotation: Quat::IDENTITY,
                            sequence: None,
                            arms: is_arms,
                            attached: is_arms,
                            ready: false,
                            knife: is_knife,
                            ads: is_ads,
                            left: is_left,
                            dual: weapon.dual_weapon.is_some(),
                            part,
                            part_root: None,
                            playback: None,
                            main_node: None,
                            selected_clip: None,
                            source_index: None,
                            audio_clip: None,
                            pose_scale: 1.,
                            audio_scale: 1.,
                            source_sample: None,
                            selection_sequence: 0,
                            aim_blend: default(),
                            ads_nodes: [None; 2],
                        },
                        Transform::default(),
                        if is_arms {
                            Visibility::Inherited
                        } else {
                            Visibility::Hidden
                        },
                    ))
                    .id();
                if !custom && !is_arms && !is_knife && weapon.id.0.ends_with("_upgraded_zm") {
                    commands.entity(rig).insert(camo::PackCamo);
                }
                commands.entity(root).add_child(rig);
            }
        }
    }
}
fn attach_weapons(
    mut commands: Commands,
    mut rigs: Query<(Entity, &mut Rig)>,
    parents: Query<&ChildOf>,
) {
    if !rigs
        .iter()
        .any(|(_, rig)| !rig.arms && rig.part.is_none() && rig.ready && !rig.attached)
    {
        return;
    }
    let sockets: Vec<_> = rigs
        .iter()
        .filter(|(_, rig)| rig.arms && !rig.left && rig.ready)
        .map(|(_, rig)| (rig.owner, rig.weapon.clone(), rig.sockets))
        .collect();
    for (entity, mut rig) in &mut rigs {
        if rig.arms || rig.part.is_some() || !rig.ready || rig.attached {
            continue;
        }
        let Some((_, _, sockets)) = sockets
            .iter()
            .find(|(owner, id, _)| *owner == rig.owner && *id == rig.weapon)
        else {
            continue;
        };
        let Some(socket) = sockets[if rig.knife {
            1
        } else if rig.left {
            2
        } else {
            0
        }] else {
            continue;
        };
        let root = parents.get(entity).expect("Viewmodel parent").parent();
        let mut chain = vec![socket];
        for ancestor in parents.iter_ancestors(socket) {
            if ancestor == root {
                break;
            }
            chain.push(ancestor);
        }
        commands.entity(entity).insert((
            SocketAttachment {
                chain,
                bind_rotation: rig.bind_rotation,
                offset: Transform::default(),
                piece: false,
            },
            Transform::default(),
            if rig.knife {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
        rig.attached = true;
    }
}
fn attach_weapon_parts(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    mut rigs: Query<(Entity, &mut Rig)>,
    children: Query<&Children>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
) {
    if !rigs
        .iter()
        .any(|(_, rig)| rig.part.is_some() && rig.ready && !rig.attached)
    {
        return;
    }
    let guns: Vec<_> = rigs
        .iter()
        .filter(|(_, rig)| {
            !rig.arms && !rig.knife && !rig.ads && !rig.left && rig.part.is_none() && rig.ready
        })
        .map(|(entity, rig)| (entity, rig.owner, rig.weapon.clone()))
        .collect();
    for (entity, mut rig) in &mut rigs {
        let Some(index) = rig.part.filter(|_| rig.ready && !rig.attached) else {
            continue;
        };
        let Some((gun, _, _)) = guns
            .iter()
            .find(|(_, owner, weapon)| *owner == rig.owner && *weapon == rig.weapon)
        else {
            continue;
        };
        let weapon = definition
            .content
            .weapon(&rig.weapon)
            .expect("Weapon piece owner");
        let part = &weapon.model_parts[index];
        if part.tag == "tag_crystal" && weapon.id.0.starts_with("weapon.staff_") {
            commands
                .entity(entity)
                .insert(cues::CueParameters::default());
        }
        let socket = children
            .iter_descendants(*gun)
            .find(|child| {
                names
                    .get(*child)
                    .is_ok_and(|name| name.as_str() == part.tag)
            })
            .unwrap_or_else(|| {
                panic!(
                    "{} piece {} requires socket {}",
                    weapon.id.0, part.scene, part.tag
                )
            });
        let root = parents.get(entity).expect("Weapon piece parent").parent();
        let mut chain = vec![socket];
        chain.extend(
            parents
                .iter_ancestors(socket)
                .take_while(|parent| *parent != root),
        );
        commands.entity(entity).insert(SocketAttachment {
            chain,
            bind_rotation: rig.bind_rotation,
            offset: Transform::from_translation(Vec3::from_array(part.offset)).with_rotation(
                Quat::from_euler(
                    EulerRot::ZYX,
                    part.rotation[1].to_radians(),
                    part.rotation[0].to_radians(),
                    part.rotation[2].to_radians(),
                ),
            ),
            piece: true,
        });
        rig.attached = true;
    }
}
// Socket parts have their own scene roots outside the gun's descendant tree.
fn hidden_part(weapon: &WeaponDefinition, attachment: &str, root: Option<&str>) -> bool {
    weapon
        .attachments
        .get(attachment)
        .is_some_and(|a| a.hide_tags.iter().any(|tag| Some(tag.as_str()) == root))
}

#[test]
fn iron_sights_hide_the_separate_scope_but_keep_the_magazine() {
    let dsr = crate::test_support::weapon("weapon.dsr50_upgraded_zm");
    assert!(hidden_part(dsr, "is", Some("tag_scope")));
    assert!(!hidden_part(dsr, "is", Some("tag_clip")));
    for attachment in ["defaultattachment", "vzoom", "silencer"] {
        assert!(!hidden_part(dsr, attachment, Some("tag_scope")));
    }
}

fn attachment_visuals(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    server: Res<AssetServer>,
    inventories: Query<&WeaponInventory>,
    rigs: Query<(Entity, &Rig)>,
    mut existing: Query<(Entity, &WeaponAttachment, &mut Visibility)>,
    children: Query<&Children>,
    names: Query<&Name>,
    hidden: Query<(), With<AttachmentHidden>>,
) {
    for (entity, rig) in &rigs {
        if rig.arms || rig.knife || rig.ads || rig.left || rig.part.is_some() || !rig.ready {
            continue;
        }
        let Ok(inventory) = inventories.get(rig.owner) else {
            continue;
        };
        let Some(weapon) = definition.content.weapon(&rig.weapon) else {
            continue;
        };
        let selected = if inventory
            .active()
            .is_some_and(|w| w.definition == rig.weapon)
        {
            inventory.attachment()
        } else {
            "defaultattachment"
        };
        let attachment = weapon.attachments.get(selected);
        let aimed =
            inventory.ads >= 0.99 && attachment.is_some_and(|a| a.ads_presentation.is_some());
        let visibility = |ads| {
            if aimed == ads {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            }
        };
        let mut mounted = false;
        for (holder, part, mut visible) in &mut existing {
            if part.rig != entity {
                continue;
            }
            if part.selected == selected {
                visible.set_if_neq(visibility(part.ads));
                mounted = true;
            } else {
                commands.entity(holder).despawn();
            }
        }
        if mounted {
            continue;
        }
        for child in children.iter_descendants(entity) {
            if hidden.contains(child) {
                commands
                    .entity(child)
                    .remove::<AttachmentHidden>()
                    .insert(Visibility::Inherited);
                commands
                    .entity(child)
                    .entry::<Transform>()
                    .and_modify(|mut pose| pose.scale = Vec3::ONE);
            }
            if attachment.is_some_and(|a| {
                names
                    .get(child)
                    .is_ok_and(|n| a.hide_tags.iter().any(|tag| tag == n.as_str()))
            }) {
                commands
                    .entity(child)
                    .insert((AttachmentHidden, Visibility::Hidden));
            }
        }
        // Load both optic scenes on equip. Switching at full aim should never
        // wait for an asset load or replace the rangefinder's HUD bones.
        for ads in [false, true] {
            let id = attachment.and_then(|a| {
                if ads {
                    a.ads_presentation.as_ref()
                } else {
                    a.presentation.as_ref()
                }
            });
            if ads && id.is_none() {
                continue;
            }
            let mut holder = commands.spawn((
                WeaponAttachment {
                    rig: entity,
                    selected: selected.into(),
                    ads,
                },
                crate::rendering::native_weapon_view::NativeWeaponViewOwner(rig.owner),
                Transform::default(),
                visibility(ads),
            ));
            if let Some(a) = attachment
                && let Some(scene) = id
                    .and_then(|id| definition.content.presentation(id))
                    .and_then(|p| p.scene.as_ref())
            {
                holder.insert((
                    RenderOnly.root(&server, scene),
                    Transform::from_translation(Vec3::new(a.offset[0], a.offset[2], -a.offset[1]))
                        .with_rotation(Quat::from_euler(
                            EulerRot::YXZ,
                            -a.rotation[1],
                            a.rotation[0],
                            -a.rotation[2],
                        )),
                ));
            }
            if rig.weapon.0.ends_with("_upgraded_zm") {
                holder.insert(camo::PackCamo);
            }
            let attached = holder.id();
            commands.entity(entity).add_child(attached);
        }
    }
}
fn attachment_ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    attachments: Query<(), Or<(With<WeaponAttachment>, With<ballistic_knife::LoadedBlade>)>>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    if !attachments.contains(event.entity) {
        return;
    }
    for child in children.iter_descendants(event.entity) {
        commands
            .entity(child)
            .insert(avian3d::prelude::CollisionLayers::new(
                avian3d::prelude::LayerMask::NONE,
                avian3d::prelude::LayerMask::NONE,
            ));
        if meshes.contains(child) {
            commands
                .entity(child)
                .insert((RenderLayers::layer(1), NoFrustumCulling));
        }
    }
}
fn hide_attachment_joints(mut joints: Query<&mut Transform, With<AttachmentHidden>>) {
    for mut joint in &mut joints {
        joint.scale = Vec3::ZERO;
    }
}
// Scene reload replaces the instance entities but keeps WorldAssetRoot.
fn invalidate_socket_bindings(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    mut attachments: Query<(Entity, &SocketAttachment, &mut Rig)>,
) {
    for (entity, socket, mut rig) in &mut attachments {
        if entity == event.entity || socket.chain.contains(&event.entity) {
            rig.attached = false;
            commands
                .entity(entity)
                .remove::<SocketAttachment>()
                .insert(Visibility::Hidden);
        }
    }
}

fn follow_sockets(
    attachments: Query<(Entity, &SocketAttachment)>,
    mut poses: ParamSet<(Query<&Transform>, Query<&mut Transform>)>,
) {
    for piece in [false, true] {
        for (entity, socket) in &attachments {
            if socket.piece != piece {
                continue;
            }
            let mut local = Mat4::IDENTITY;
            for &joint in &socket.chain {
                local = poses
                    .p0()
                    .get(joint)
                    .expect("Bound weapon socket joint")
                    .to_matrix()
                    * local;
            }
            let mut pose =
                Transform::from_matrix(local * socket.offset.to_matrix()).with_scale(Vec3::ONE);
            pose.rotation *= socket.bind_rotation.inverse();
            poses
                .p1()
                .get_mut(entity)
                .expect("Weapon socket transform")
                .set_if_neq(pose);
        }
    }
}

/// Move the complete hands-and-weapon assembly. The exported hand skeleton
/// supplies only a static grip. Recoil, the action and the IK hands keep
/// their physical offsets from the receiver throughout the transition.
fn align_workshop_sights(
    rigs: Query<(&Rig, &ChildOf, &Transform), With<SocketAttachment>>,
    views: Query<(&Visibility, &Transform), With<FirstPerson>>,
    inventories: Query<&WeaponInventory>,
    mut groups: Query<(&ViewModelGroup, &mut Transform), (Without<Rig>, Without<FirstPerson>)>,
) {
    for (rig, parent, socket) in &rigs {
        let Some(aim) = crate::weapons::dead_air::sight_pose(&rig.weapon) else {
            continue;
        };
        let Ok(inventory) = inventories.get(rig.owner) else {
            continue;
        };
        let fraction = inventory.ads.clamp(0., 1.);
        if fraction == 0. {
            continue;
        }
        let Ok((visible, local)) = views.get(parent.parent()) else {
            continue;
        };
        if *visible == Visibility::Hidden {
            continue;
        }
        let target = Transform::from_matrix(
            aim.to_matrix() * local.mul_transform(*socket).to_matrix().inverse(),
        );
        for (group, mut pose) in &mut groups {
            if group.owner == rig.owner {
                pose.translation = pose.translation.lerp(target.translation, fraction);
                pose.rotation = pose.rotation.slerp(target.rotation, fraction);
            }
        }
    }
}

fn rig_ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    mut rigs: Query<(&mut Rig, &mut crate::animation::SceneClips)>,
    joints: crate::animation::SceneJoints,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    players: Query<(), With<AnimationPlayer>>,
    meshes: Query<(), With<Mesh3d>>,
    names: Query<&Name>,
    poses: Query<&Transform>,
    gltfs: Res<Assets<Gltf>>,
    #[cfg(not(feature = "renzora"))] skins: Res<Assets<bevy::gltf::GltfSkin>>,
    #[cfg(not(feature = "renzora"))] nodes: Res<Assets<bevy::gltf::GltfNode>>,
) {
    let Ok((mut rig, mut clips)) = rigs.get_mut(event.entity) else {
        return;
    };
    joints.bind(event.entity, &mut commands);
    clips.ready = true;
    rig.ready = true;
    rig.playback = None;
    rig.sequence = None;
    rig.sockets = [None; 3];
    rig.camera_chain.clear();
    if !rig.arms && crate::weapons::dead_air::is_custom(&rig.weapon) {
        // The embedded socket scene can finish before an independently requested
        // glTF file. Its unskinned joint already carries the exact bind basis.
        rig.bind_rotation = children
            .iter_descendants(event.entity)
            .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == "j_gun"))
            .and_then(|e| poses.get(e).ok())
            .expect("Station 09 weapon joint")
            .rotation;
    } else {
        let source = gltfs.get(&rig.source).expect("Ready viewmodel glTF");
        #[cfg(feature = "renzora")]
        let root = source
            .skins
            .first()
            .and_then(|skin| skin.joints.first())
            .and_then(|&joint| source.nodes.get(joint))
            .or_else(|| source.nodes.first());
        #[cfg(not(feature = "renzora"))]
        let root = source
            .skins
            .first()
            .and_then(|skin| skins.get(skin))
            .and_then(|skin| skin.joints.first())
            .and_then(|joint| nodes.get(joint))
            .or_else(|| source.nodes.first().and_then(|node| nodes.get(node)));
        let root = root.expect("Viewmodel bind root");
        rig.bind_rotation = root.transform.rotation;
        rig.part_root = rig.part.map(|_| root.name.as_str().into());
    }
    commands
        .entity(event.entity)
        .insert(avian3d::prelude::CollisionLayers::new(
            avian3d::prelude::LayerMask::NONE,
            avian3d::prelude::LayerMask::NONE,
        ));
    for child in children.iter_descendants(event.entity) {
        commands
            .entity(child)
            .insert(avian3d::prelude::CollisionLayers::new(
                avian3d::prelude::LayerMask::NONE,
                avian3d::prelude::LayerMask::NONE,
            ));
        if let Ok(name) = names.get(child) {
            match name.as_str() {
                "tag_weapon" => rig.sockets[0] = Some(child),
                "tag_knife_attach" => rig.sockets[1] = Some(child),
                "tag_weapon1" => rig.sockets[2] = Some(child),
                "tag_camera" => {
                    rig.camera_chain = std::iter::once(child)
                        .chain(
                            parents
                                .iter_ancestors(child)
                                .take_while(|ancestor| *ancestor != event.entity),
                        )
                        .collect();
                }
                _ => {}
            }
        }
        if players.contains(child) {
            commands.entity(child).remove::<AnimationPlayer>();
        }
        if meshes.contains(child) {
            // First-person bones can move beyond the bind-pose bounds.
            commands
                .entity(child)
                .insert((RenderLayers::layer(1), NoFrustumCulling));
        }
    }
    if rig.arms && rig.dual && !rig.left {
        let left_player = commands.spawn_empty().id();
        let mut left_rig = rig.clone();
        left_rig.left = true;
        left_rig.nodes.clear();
        left_rig.prefetched = false;
        commands.entity(left_player).insert((
            left_rig,
            crate::animation::SceneClips::bound(),
            Transform::default(),
            Visibility::Inherited,
        ));
        // The second hand is a separate player. Wait for its pose along
        // with the other direct children of this first-person view.
        let view = parents
            .get(event.entity)
            .expect("Viewmodel parent")
            .parent();
        commands.entity(view).add_child(left_player);
        for child in children.iter_descendants(event.entity) {
            if names
                .get(child)
                .is_ok_and(|n| matches!(n.as_str(), "j_shoulder_le" | "tag_weapon1"))
            {
                commands
                    .entity(child)
                    .insert(bevy::animation::AnimatedBy(left_player));
                for bone in children.iter_descendants(child) {
                    commands
                        .entity(bone)
                        .insert(bevy::animation::AnimatedBy(left_player));
                }
            }
        }
    }
}
fn camera_tag_pose(local: Mat4) -> Transform {
    let basis = viewmodel_basis();
    let (_, rotation, translation) = local.to_scale_rotation_translation();
    Transform {
        translation: basis * translation,
        rotation: basis * rotation * basis.inverse(),
        ..default()
    }
}
fn camera_pose(
    state: Res<State<GameState>>,
    rigs: Query<&Rig>,
    owners: offhand::Owners,
    definition: Option<Res<GameDefinition>>,
    time: Res<Time<Fixed>>,
    shocks: Query<&crate::actions::ShellShock>,
    mut poses: ParamSet<(
        Query<&Transform>,
        Query<&mut Transform, With<GameCamera>>,
        Query<(&ViewModelGroup, &mut Transform)>,
    )>,
) {
    if !matches!(
        **state,
        GameState::StartingSession | GameState::Playing | GameState::Paused | GameState::GameOver
    ) {
        return;
    }
    let (Some(definition), Ok((owner, inventory, lethal, tactical, mines, overrides))) =
        (definition, owners.single())
    else {
        return;
    };
    let selected = offhand::selection(lethal, tactical, mines, overrides, &definition);
    let visible = selected
        .as_ref()
        .map(|s| &s.weapon)
        .or_else(|| inventory.active().map(|w| &w.definition));
    let weapon = visible.and_then(|id| definition.content.weapon(id));
    let ads = if selected.is_some() || visible.is_some_and(crate::weapons::dead_air::is_custom) {
        0.
    } else {
        inventory.ads
    };
    let eye = rigs
        .iter()
        .find(|rig| visible == Some(&rig.weapon) && rig.camera_socket(owner).is_some())
        .map_or(Transform::IDENTITY, |rig| {
            let transforms = poses.p0();
            let mut local = Mat4::IDENTITY;
            for &joint in &rig.camera_chain {
                local = transforms
                    .get(joint)
                    .expect("Bound viewmodel camera joint")
                    .to_matrix()
                    * local;
            }
            camera_tag_pose(local * Mat4::from_quat(rig.bind_rotation.inverse()))
        });
    let shock = shocks
        .get(owner)
        .map_or(Quat::IDENTITY, |shock| shock.rotation(&time));
    if let Ok(mut camera) = poses.p1().single_mut() {
        *camera = camera.mul_transform(eye);
        camera.rotation *= shock;
    }
    let native_pitch = weapon.and_then(|w| w.mechanics.native_ads_pitch);
    let calibration = native_pitch.map_or_else(
        || {
            weapon
                .and_then(|w| inventory.effective_ads_sight(w))
                .map_or(Quat::IDENTITY, |s| {
                    Quat::IDENTITY.slerp(Quat::from_array(s.rotation), ads)
                })
        },
        |pitch| Quat::from_rotation_x(-pitch.to_radians() * ads),
    );
    let offset = if native_pitch.is_some() {
        Vec3::ZERO
    } else {
        VIEWMODEL_ORIGIN * (1. - ads)
    };
    let inverse = Transform::from_rotation(shock.inverse())
        .mul_transform(Transform::from_matrix(eye.to_matrix().inverse()));
    for (group, mut pose) in &mut poses.p2() {
        if group.owner == owner {
            pose.set_if_neq(
                inverse
                    .mul_transform(Transform::from_rotation(calibration))
                    .mul_transform(Transform::from_translation(offset)),
            );
        }
    }
}
fn sight_nodes(
    weapon: &WeaponDefinition,
    attachment: &str,
    nodes: &BTreeMap<String, BlendNodeIndex>,
) -> [Option<BlendNodeIndex>; 2] {
    if let Some([up, down]) = weapon
        .attachments
        .get(attachment)
        .and_then(|a| a.ads_animations.as_ref())
        && let (Some(&enter), Some(&leave)) = (nodes.get(up), nodes.get(down))
    {
        return [Some(enter), Some(leave)];
    }
    [WeaponAnimation::AdsEnter, WeaponAnimation::AdsLeave].map(|action| {
        let id = weapon.animation_actions.get(&action)?;
        nodes.get(id.0.rsplit('.').next()?).copied()
    })
}

#[test]
fn sight_changes_use_a_complete_pose_pair_or_the_base_pair() {
    let mut dsr = crate::test_support::weapon("weapon.dsr50_upgraded_zm").clone();
    dsr.animation_actions
        .insert(WeaponAnimation::AdsEnter, ContentId("base.up".into()));
    dsr.animation_actions
        .insert(WeaponAnimation::AdsLeave, ContentId("base.down".into()));
    let [up, down, iron_up, iron_down] = [1, 2, 3, 4].map(BlendNodeIndex::new);
    let mut nodes = BTreeMap::from([
        ("up".into(), up),
        ("down".into(), down),
        ("viewmodel_dsr50_iron_sights_ads_up".into(), iron_up),
    ]);
    assert_eq!(sight_nodes(&dsr, "is", &nodes), [Some(up), Some(down)]);
    nodes.insert("viewmodel_dsr50_iron_sights_ads_down".into(), iron_down);
    assert_eq!(
        sight_nodes(&dsr, "is", &nodes),
        [Some(iron_up), Some(iron_down)]
    );
    assert_eq!(sight_nodes(&dsr, "vzoom", &nodes), [Some(up), Some(down)]);
}

fn build_graphs(
    mut rigs: Query<(
        &mut Rig,
        &mut crate::animation::SceneClips,
        &mut BlendGraphHandle,
    )>,
    mut assets: crate::animation::ClipAssets,
    definition: Option<Res<GameDefinition>>,
) {
    let Some(definition) = definition else { return };
    for (mut rig, mut loaded, mut graph) in &mut rigs {
        if rig.prefetched {
            continue;
        }
        let Some(weapon) = rig.hand_weapon(&definition) else {
            continue;
        };
        let mut complete = true;
        let arms = rig.arms;
        let custom = crate::weapons::dead_air::is_custom(&rig.weapon);
        if custom && !arms {
            rig.prefetched = true;
            continue;
        }
        let melee = definition
            .content
            .weapons
            .iter()
            .filter(|w| {
                !custom
                    && arms
                    && matches!(w.mechanics.delivery, crate::origins::WeaponDelivery::Melee)
            })
            .filter_map(|w| w.animation_actions.get(&WeaponAnimation::Melee));
        let actions = weapon
            .animation_actions
            .iter()
            .filter(|(action, _)| !custom || matches!(action, WeaponAnimation::Idle))
            .map(|(_, clip)| clip)
            .chain(melee)
            .filter_map(|action| action.0.rsplit('.').next());
        let sights = weapon
            .attachments
            .values()
            .filter(|_| arms && !custom)
            .filter_map(|a| a.ads_animations.as_ref())
            .flatten()
            .map(String::as_str);
        for name in actions.chain(sights) {
            let Some(path) = crate::animation::clip_path(&definition, &rig.source, name) else {
                continue;
            };
            if let Some((node, _)) = loaded.node(path, &mut graph, &mut assets) {
                if !rig.nodes.contains_key(name) {
                    rig.nodes.insert(name.to_owned(), node);
                }
            } else {
                complete = false;
            }
        }
        rig.prefetched = complete;
    }
}

// The primary movement clips key both arms and both weapon sockets. The
// partner weapon only owns the independent hand actions and gun internals.
fn movement_weapon<'a>(
    arms: bool,
    held: &WeaponId,
    hand: &'a WeaponDefinition,
    weapons: &'a [WeaponDefinition],
) -> &'a WeaponDefinition {
    if arms && *held != hand.id {
        weapons.iter().find(|w| w.id == *held).unwrap_or(hand)
    } else {
        hand
    }
}

#[test]
fn both_dual_arms_share_movement_but_the_left_gun_keeps_its_own_tracks() {
    let weapons = crate::test_support::weapons();
    for id in ["weapon.fivesevendw_zm", "weapon.fivesevendw_upgraded_zm"] {
        let right = weapons.iter().find(|w| w.id.0 == id).unwrap();
        let left = weapons
            .iter()
            .find(|w| Some(&w.id) == right.dual_weapon.as_ref())
            .unwrap();
        let arms = movement_weapon(true, &right.id, left, weapons);
        for phase in [
            WeaponAnimation::SprintLoop,
            WeaponAnimation::ProneEnter,
            WeaponAnimation::ProneLoop,
            WeaponAnimation::ProneBack,
            WeaponAnimation::ProneLeft,
            WeaponAnimation::ProneRight,
            WeaponAnimation::ProneLeave,
        ] {
            assert_eq!(
                arms.animation_actions[&phase],
                right.animation_actions[&phase]
            );
        }
        let gun = movement_weapon(false, &right.id, left, weapons);
        assert_eq!(gun.id, left.id);
        assert_ne!(
            gun.animation_actions[&WeaponAnimation::Fire],
            right.animation_actions[&WeaponAnimation::Fire]
        );
    }
}

fn shot_animation(action: WeaponAnimation) -> bool {
    matches!(
        action,
        WeaponAnimation::Fire | WeaponAnimation::FireIntro | WeaponAnimation::LastShot
    )
}

// A rig normally samples one clip for many frames. Keep an index hint only,
// so a change of action or catalog always reads the current definition.
fn source_index(
    clips: &[AnimationDefinition],
    id: &ContentId,
    hint: Option<usize>,
) -> Option<usize> {
    hint.filter(|&index| clips.get(index).is_some_and(|clip| clip.id == *id))
        .or_else(|| clips.iter().position(|clip| clip.id == *id))
}

#[test]
fn weapon_clip_hint_follows_action_changes_and_catalog_reordering() {
    let mut animations = crate::test_support::ARSENAL.animations.clone();
    let a = animations[0].id.clone();
    let b = animations[1].id.clone();
    let hint = source_index(&animations, &a, None);
    assert_eq!(hint, Some(0));
    assert_eq!(source_index(&animations, &a, hint), hint);
    assert_eq!(source_index(&animations, &b, hint), Some(1));
    animations.swap(0, 1);
    assert_eq!(source_index(&animations, &a, hint), Some(1));
    assert_eq!(source_index(&animations[..1], &a, Some(1)), None);
}

fn hand_action(
    inventory: &WeaponInventory,
    weapon: &WeaponDefinition,
    game: &GameDefinition,
    rig: &Rig,
    signal: WeaponSignal,
) -> (WeaponAnimation, Option<f32>) {
    let empty = inventory.active().is_some_and(|w| {
        if rig.left {
            w.left_magazine == Some(0)
        } else {
            w.magazine == 0
        }
    });
    let has = |action| weapon.animation_actions.contains_key(&action);
    let idle = if empty && has(WeaponAnimation::IdleEmpty) {
        WeaponAnimation::IdleEmpty
    } else {
        WeaponAnimation::Idle
    };
    let action = match signal {
        WeaponSignal::Fire | WeaponSignal::Idle => {
            let Some(age) = inventory.hand_shot_elapsed(rig.left) else {
                return (idle, None);
            };
            let fire = if signal == WeaponSignal::Fire {
                if inventory.hand_last_shot(rig.left) && has(WeaponAnimation::LastShot) {
                    WeaponAnimation::LastShot
                } else if weapon.intro_shot(inventory.shots_in_run)
                    && has(WeaponAnimation::FireIntro)
                {
                    WeaponAnimation::FireIntro
                } else {
                    WeaponAnimation::Fire
                }
            } else if let Some(shot) = rig.playback
                && shot_animation(shot)
                && rig.phase.is_none()
            {
                shot
            } else {
                return (idle, None);
            };
            if weapon.mechanics.rechamber.is_some() {
                return (
                    if signal == WeaponSignal::Fire {
                        fire
                    } else {
                        idle
                    },
                    None,
                );
            }
            let duration = weapon
                .animation_actions
                .get(&fire)
                .and_then(|id| source_index(&game.content.animations, id, rig.source_index))
                .map(|index| &game.content.animations[index])
                .map_or(0., |a| a.seconds);
            return if age < duration {
                (fire, Some(age))
            } else {
                (idle, None)
            };
        }
        WeaponSignal::Prime => WeaponAnimation::Prime,
        WeaponSignal::Rechamber => WeaponAnimation::Rechamber,
        WeaponSignal::ReloadEmpty if has(WeaponAnimation::ReloadEmpty) => {
            WeaponAnimation::ReloadEmpty
        }
        WeaponSignal::Reload | WeaponSignal::ReloadEmpty | WeaponSignal::ShellInsert => {
            WeaponAnimation::Reload
        }
        WeaponSignal::ReloadStart => WeaponAnimation::ReloadStart,
        WeaponSignal::ReloadEnd => WeaponAnimation::ReloadEnd,
        WeaponSignal::Melee => WeaponAnimation::Melee,
        _ => weapon.equip_animation(signal, empty).unwrap_or(idle),
    };
    (action, None)
}
fn melee_hides_gun(left: bool, melee: Option<&WeaponDefinition>) -> bool {
    // The knife replaces the left pistol. Its clip only animates the right
    // gun socket and the knife socket, leaving tag_weapon1 at its bind pose.
    melee.is_some_and(|attack| {
        attack.id.0.starts_with("weapon.one_inch_punch") || left && attack.id.0 == "weapon.knife_zm"
    })
}

#[test]
fn knife_frees_the_left_hand_and_punch_frees_both_hands() {
    use crate::test_support::weapon as find;
    let knife = Some(find("weapon.knife_zm"));
    assert!(!melee_hides_gun(false, knife));
    assert!(melee_hides_gun(true, knife));
    for left in [false, true] {
        assert!(melee_hides_gun(
            left,
            Some(find("weapon.one_inch_punch_zm"))
        ));
        assert!(!melee_hides_gun(left, None));
    }
}

fn animate(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<GameState>>,
    definition: Option<Res<GameDefinition>>,
    inventories: offhand::Inventories,
    locomotions: Query<&locomotion::WeaponLocomotion>,
    continuous: Query<&ContinuousFire>,
    mut rigs: Query<(
        &mut Rig,
        &mut Visibility,
        &mut AnimationPlayer,
        &mut crate::animation::SceneClips,
        &mut BlendGraphHandle,
        Option<&mut cues::CueParameters>,
    )>,
    mut assets: crate::animation::ClipAssets,
) {
    let Some(definition) = definition else {
        return;
    };
    for (mut rig, mut visibility, mut player, mut loaded, mut graph, cues) in &mut rigs {
        let Ok((inventory, lethal, tactical, mines, overrides)) = inventories.get(rig.owner) else {
            continue;
        };
        let selected = offhand::selection(lethal, tactical, mines, overrides, &definition);
        let visible = selected
            .as_ref()
            .map(|s| &s.weapon)
            .or_else(|| inventory.active().map(|w| &w.definition));
        if visible != Some(&rig.weapon) {
            loaded.stop_layers(&mut player);
            player.pause_all();
            rig.sequence = None;
            rig.phase = None;
            rig.playback = None;
            continue;
        }
        if let Some(inputs) = cues {
            inputs
                .map_unchanged(|cue| &mut cue.vectors[1].y)
                .set_if_neq(inventory.charge_level as f32);
        }
        let Some(weapon) = rig.hand_weapon(&definition) else {
            continue;
        };
        let sequence = inventory.hand_sequence(rig.left);
        let signal = inventory.hand_signal(rig.left);
        let melee = if selected.is_none() && inventory.signal == WeaponSignal::Melee {
            let weapons = &definition.content.weapons;
            inventory
                .melee_definition(weapons)
                .or_else(|| ballistic_knife::held_melee(weapon))
                .or_else(|| weapons.iter().find(|w| w.id.0 == "weapon.knife_zm"))
        } else {
            None
        };
        if rig.knife {
            *visibility = if rig.attached && melee.is_some_and(|w| w.id.0 == "weapon.knife_zm") {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            continue;
        }
        if !rig.ready {
            continue;
        }
        if crate::weapons::dead_air::is_custom(&rig.weapon) {
            // Station 09 has no weapon clips. The hand skeleton supplies one
            // static contact pose only. All movement, including the hands'
            // contact with moving parts, is authored by the mechanism system.
            if rig.arms {
                let node = |action| {
                    let id = weapon.animation_actions.get(&action)?;
                    rig.nodes.get(id.0.rsplit('.').next()?).copied()
                };
                let Some(grip) = node(WeaponAnimation::Idle) else {
                    continue;
                };
                player.play(grip).set_weight(1.).set_seek_time(0.).pause();
            } else {
                *visibility = if rig.attached {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
            rig.playback = Some(WeaponAnimation::Idle);
            rig.sequence = Some(sequence);
            continue;
        }
        let (mut action, mut shot_seek) = selected.as_ref().map_or_else(
            || hand_action(inventory, weapon, &definition, &rig, signal),
            |s| (s.action, None),
        );
        // The Jet Gun and Paralyzer drive their own firing cycles. Their
        // particle pulses must not restart a moving viewmodel every pulse.
        let sustained = selected.is_none()
            && signal == WeaponSignal::Idle
            && inventory.fire_ready()
            && continuous
                .get(rig.owner)
                .is_ok_and(|fire| fire.0 == rig.weapon);
        if sustained {
            action = WeaponAnimation::Fire;
            shot_seek = None;
        }
        let movement = movement_weapon(rig.arms, &rig.weapon, weapon, &definition.content.weapons);
        let locomotion = (!sustained
            && selected.is_none()
            && (matches!(action, WeaponAnimation::Idle | WeaponAnimation::IdleEmpty)
                || signal == WeaponSignal::Idle
                    && inventory.action == crate::weapons::WeaponAction::Ready))
            .then(|| {
                let empty = inventory.active().is_some_and(|w| {
                    if rig.left {
                        w.left_magazine == Some(0)
                    } else {
                        w.magazine == 0
                    }
                });
                locomotions.get(rig.owner).ok()?.sample(movement, empty)
            })
            .flatten();
        if let Some((phase, _, _, _)) = locomotion {
            action = phase;
            shot_seek = None;
        }
        if !rig.arms {
            let source_ads = weapon.model_parts.iter().any(|part| part.ads);
            let ads =
                selected.is_none() && inventory.ads >= 0.99 && weapon.ads_presentation.is_some();
            let visible = if let Some(index) = rig.part {
                let part = &weapon.model_parts[index];
                if selected.is_none()
                    && hidden_part(weapon, inventory.attachment(), rig.part_root.as_deref())
                {
                    false
                } else if part.ads {
                    inventory.ads >= 0.99 && selected.is_none()
                } else {
                    !(source_ads && part.slot == 1 && inventory.ads >= 0.99 && selected.is_none())
                }
            } else {
                source_ads || ads == rig.ads
            };
            *visibility = if rig.attached && visible && !melee_hides_gun(rig.left, melee) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        let animation_weapon = if locomotion.is_some() {
            movement
        } else if action == WeaponAnimation::Melee && rig.arms {
            melee.unwrap_or(weapon)
        } else {
            weapon
        };
        let holding_throwable =
            selected.is_some() && action == WeaponAnimation::Idle && weapon.throwable.is_some();
        let clip_action = if holding_throwable {
            if weapon
                .animation_actions
                .contains_key(&WeaponAnimation::HoldFire)
            {
                WeaponAnimation::HoldFire
            } else {
                WeaponAnimation::Prime
            }
        } else {
            action
        };
        let clip = animation_weapon
            .animation_actions
            .get(&clip_action)
            .or_else(|| weapon.animation_actions.get(&WeaponAnimation::Idle));
        let name = clip.and_then(|id| id.0.rsplit('.').next());
        if name.is_some_and(|name| {
            crate::animation::clip_binding(&definition, &rig.source, name) == Some(None)
        }) {
            loaded.stop_layers(&mut player);
            player.stop_all();
            rig.main_node = None;
            rig.playback = Some(action);
            rig.phase = selected.as_ref().map(|s| s.action);
            rig.sequence = Some(sequence);
            continue;
        }
        let Some((name, path)) = name.and_then(|name| {
            crate::animation::clip_path(&definition, &rig.source, name).map(|path| (name, path))
        }) else {
            if !rig.arms {
                rig.playback = Some(action);
                rig.phase = selected.as_ref().map(|s| s.action);
            }
            continue;
        };
        let Some((node, clip_duration)) = loaded.node(path, &mut graph, &mut assets) else {
            continue;
        };
        if !rig.nodes.contains_key(name) {
            rig.nodes.insert(name.to_owned(), node);
        }
        let finishing_shot =
            selected.is_none() && shot_seek.is_some() && signal == WeaponSignal::Idle;
        let changed = (selected.is_none() && rig.sequence != Some(sequence) && !finishing_shot)
            || rig.playback != Some(action)
            || rig.phase != selected.as_ref().map(|s| s.action);
        let timing = if holding_throwable {
            Some((1., 0.))
        } else if let Some(selection) = &selected {
            selection.timing
        } else {
            inventory
                .hand_reload_timing(rig.left)
                .or_else(|| inventory.presentation_timing(weapon, melee.unwrap_or(weapon)))
        };
        let animations = &definition.content.animations;
        rig.source_index = clip.and_then(|id| source_index(animations, id, rig.source_index));
        let source_animation = rig.source_index.map(|index| &animations[index]);
        let source_duration = source_animation.map_or(clip_duration, |a| a.seconds);
        rig.pose_scale = if clip_duration > 0. {
            source_duration / clip_duration
        } else {
            1.
        };
        let source_sample = (|| {
            if let Some((_, elapsed, duration, looping)) = locomotion {
                let duration = if duration > 0. {
                    duration
                } else {
                    source_duration
                };
                if duration <= 0. {
                    return None;
                }
                Some(
                    if looping {
                        elapsed
                    } else {
                        elapsed.min(duration)
                    } / duration
                        * source_duration,
                )
            } else if let Some((duration, remaining)) = timing {
                Some(
                    ((duration - remaining).max(0.) / duration * source_duration)
                        .min(source_duration),
                )
            } else if selected.is_none() && shot_seek.is_some() {
                shot_seek.map(|age| age.min(source_duration))
            } else {
                None
            }
        })();
        let firing =
            selected.is_none() && (shot_animation(action) || action == WeaponAnimation::Rechamber);
        let source_sample = if firing && !changed {
            source_sample.map(|now| now.max(rig.source_sample.unwrap_or_default()))
        } else {
            source_sample
        };
        let looping = sustained
            || !firing
                && (locomotion.is_some_and(|(_, _, _, looping)| looping)
                    || action == WeaponAnimation::SprintLoop
                    || source_animation.is_some_and(|source| source.looping));
        let ads_clip = (selected.is_none())
            .then(|| match action {
                WeaponAnimation::FireIntro
                    if weapon
                        .animation_actions
                        .contains_key(&WeaponAnimation::AdsFireIntro) =>
                {
                    Some(WeaponAnimation::AdsFireIntro)
                }
                WeaponAnimation::Fire | WeaponAnimation::FireIntro => {
                    Some(WeaponAnimation::AdsFire)
                }
                WeaponAnimation::LastShot => Some(WeaponAnimation::AdsLastShot),
                WeaponAnimation::Rechamber => Some(WeaponAnimation::AdsRechamber),
                _ => None,
            })
            .flatten()
            .and_then(|action| weapon.animation_actions.get(&action));
        let restarted = source_sample
            .zip(rig.source_sample)
            .is_some_and(|(now, previous)| now + 0.001 < previous);
        let finishing_prime = holding_throwable && rig.selected_clip.as_ref() == clip;
        let changed =
            (changed || rig.selected_clip.as_ref() != clip || restarted) && !finishing_prime;
        if changed {
            rig.selection_sequence = rig.selection_sequence.wrapping_add(1);
            rig.selected_clip = clip.cloned();
            rig.audio_clip = if inventory.ads >= 0.99 {
                ads_clip.or(clip)
            } else {
                clip
            }
            .cloned();
            rig.audio_scale = rig
                .audio_clip
                .as_ref()
                .and_then(|id| source_index(animations, id, rig.source_index))
                .map(|index| &animations[index])
                .filter(|_| source_duration > 0.)
                .map_or(1., |a| a.seconds / source_duration);
            if owns_action_audio(rig.arms, rig.left, action) {
                let event = match action {
                    WeaponAnimation::Prime => Some("prime"),
                    WeaponAnimation::Melee => Some("melee"),
                    WeaponAnimation::Fire if selected.is_some() => Some("throw"),
                    _ if selected.is_some() => action.equip_event(),
                    _ => None,
                };
                if let Some(event) = event {
                    crate::audio::binding(
                        &mut commands,
                        &definition,
                        &format!("{}.{}", animation_weapon.id.0, event),
                        crate::audio::SoundSource::attached(rig.owner),
                    );
                }
            }
            if locomotion.is_none() {
                loaded.stop_layers(&mut player);
                if let Some(previous) = rig.main_node {
                    player.stop(previous);
                }
                player.start(node);
            }
            loaded.stop_pair(&mut player);
            rig.main_node = Some(node);
        }
        let dt = if **state == GameState::Playing {
            time.delta_secs()
        } else {
            0.
        };
        if let Some((_, elapsed, duration, _)) = locomotion {
            // The ballistic knife's sprint-in and loop have different wrist
            // and offhand poses. Crossfade both rigs on the same playhead.
            let rate = if duration > 0. {
                clip_duration / duration
            } else {
                1.
            };
            loaded.blend_preloaded(
                node,
                clip_duration,
                elapsed * rate,
                looping,
                crate::animation::ClipBlend::crossfade(0.085),
                rate,
                dt,
                &mut player,
            );
            if matches!(
                action,
                WeaponAnimation::SprintLoop
                    | WeaponAnimation::SprintLoopEmpty
                    | WeaponAnimation::SprintLeave
                    | WeaponAnimation::SprintLeaveEmpty
            ) {
                loaded.sample_sprint_seam(&mut player, &graph, &assets);
            }
        } else {
            let active = player.play(node);
            active.set_weight(1.);
            if let Some(seconds) = source_sample {
                let seconds = seconds / rig.pose_scale;
                let seek = if looping && clip_duration > 0. {
                    seconds.rem_euclid(clip_duration)
                } else {
                    seconds.min(clip_duration)
                };
                active.set_seek_time(seek).pause();
            } else if **state == GameState::Playing {
                active.resume();
            } else {
                active.pause();
            }
        }
        player.play(node).set_repeat(if looping {
            bevy::animation::RepeatAnimation::Forever
        } else {
            bevy::animation::RepeatAnimation::Never
        });
        let paired = ads_clip
            .and_then(|id| id.0.rsplit('.').next())
            .and_then(|name| crate::animation::clip_path(&definition, &rig.source, name))
            .and_then(|path| loaded.node(path, &mut graph, &mut assets));
        if let Some((aim_node, aim_duration)) = paired
            .filter(|(aim_node, _)| *aim_node != node && clip_duration > 0. && source_duration > 0.)
        {
            let sample = source_sample
                .unwrap_or_else(|| player.animation(node).unwrap().seek_time() * rig.pose_scale);
            loaded.pair_action(
                &mut player,
                node,
                aim_node,
                inventory.ads,
                (sample / source_duration * aim_duration).min(aim_duration),
            );
        } else {
            loaded.stop_pair(&mut player);
        }
        if rig.arms && selected.is_none() && weapon.mechanics.native_ads_pitch.is_some() {
            let requested = inventory.native_ads_requested();
            let nodes = sight_nodes(weapon, inventory.attachment(), &rig.nodes);
            for old in rig.ads_nodes.into_iter().flatten() {
                if !nodes.contains(&Some(old)) {
                    player.stop(old);
                }
            }
            rig.ads_nodes = nodes;
            let samples = rig.aim_blend.sample(requested, inventory.ads, dt);
            for (node, (weight, fraction)) in nodes.into_iter().zip(samples) {
                let Some(node) = node else { continue };
                let Some(duration) = assets.duration(node, &graph) else {
                    continue;
                };
                player
                    .play(node)
                    .set_weight(weight)
                    .set_seek_time(fraction * duration)
                    .pause();
            }
        }
        rig.source_sample = source_sample;
        rig.sequence = Some(sequence);
        rig.phase = selected.as_ref().map(|s| s.action);
        rig.playback = Some(action);
    }
}
