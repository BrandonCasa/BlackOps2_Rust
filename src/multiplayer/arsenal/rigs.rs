use super::{
    Gun,
    models::{Actors, Assembly, Library, Piece, scene_path},
};
use crate::{
    animation::{AnimationPoseModifiers, SceneClips},
    assets::SOURCE_UNIT_METERS,
    life::Vitality,
    movement::MotionFeedback,
    multiplayer::{
        MatchConfig,
        combat::{self, CombatCamera, CombatSet, LocalPlayer, Soldier, Throw},
    },
    player::Player,
    presentation::viewmodel_basis,
    weapons::WeaponInventory,
};
use bevy::{
    animation::AnimatedBy,
    camera::visibility::{NoFrustumCulling, RenderLayers},
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
use std::{collections::BTreeMap, f32::consts::FRAC_PI_2, sync::Arc};

mod grip;
mod rounds;

pub(super) fn install(app: &mut App) {
    #[cfg(feature = "dev-tools")]
    super::sound::movement::install_trace(app);
    app.add_observer(ready)
        .add_systems(
            Update,
            (
                synchronize,
                split_hands,
                position,
                super::scope::update,
                super::playback::sample,
                super::sound::movement::queue,
                super::sound::play,
            )
                .chain()
                .run_if(resource_exists::<Library>)
                .after(CombatSet::Presentation),
        )
        .add_systems(
            PostUpdate,
            (hide_tags, rounds::update, grip::position).in_set(AnimationPoseModifiers),
        );
}

#[derive(Component)]
struct Worn {
    root: Entity,
    id: String,
    team: u8,
    local: bool,
    selection: Option<Gun>,
}

#[derive(Component)]
struct Avatar {
    owner: Entity,
    local: bool,
    #[cfg(feature = "dev-tools")]
    hidden_for_capture: bool,
}

#[derive(Component)]
struct HiddenTag;

struct Mount {
    child: Entity,
    socket: String,
    offset: Transform,
    round: bool,
}

#[derive(Component)]
struct Model {
    mounts: Vec<Mount>,
    muzzle: Option<combat::Muzzle>,
    hidden: Vec<String>,
    local: bool,
    camo: String,
}

#[derive(Component)]
struct SplitHands(Entity);

#[derive(Component, Default)]
pub(super) struct KnifeGrip {
    pub(super) idle: Option<crate::animation::BlendNodeIndex>,
    joints: Option<[Entity; 6]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Body,
    Hands,
    Gun,
    Part,
    Round,
}

#[derive(Component)]
pub(super) struct Playback {
    pub owner: Entity,
    pub role: Role,
    pub left: bool,
    pub actions: Arc<BTreeMap<String, String>>,
    pub clock: super::playback::Clock,
}

struct Build<'a> {
    server: &'a AssetServer,
    library: &'a Library,
    parent: Entity,
    owner: Entity,
    local: bool,
}

impl Build<'_> {
    fn model(
        &self,
        commands: &mut Commands,
        name: &str,
        role: Role,
        left: bool,
        mut model: Model,
        actions: &Arc<BTreeMap<String, String>>,
    ) -> Entity {
        let scene = self.server.load(scene_path(name));
        model.local = self.local;
        let mut entity = commands.spawn((
            Name::new(name.to_owned()),
            WorldAssetRoot(scene),
            Transform::default(),
            Visibility::Hidden,
            ChildOf(self.parent),
            model,
        ));
        if matches!(role, Role::Body | Role::Hands)
            || self.local && role != Role::Round && self.library.roots.contains_key(name)
        {
            entity.insert((
                Playback {
                    owner: self.owner,
                    actions: actions.clone(),
                    left,
                    role,
                    clock: default(),
                },
                SceneClips::default(),
            ));
        }
        entity.id()
    }

    fn mount(&self, child: Entity, name: &str, socket: &str, part: Option<&Piece>) -> Mount {
        let bind = self
            .library
            .roots
            .get(name)
            .map(|root| Quat::from_array(root.rotation).normalize())
            .unwrap_or_else(|| Quat::from_rotation_x(-FRAC_PI_2));
        let mut offset = Transform::default();
        if let Some(part) = part {
            offset.translation = Vec3::from_array(part.offset);
            let [pitch, yaw, roll] = part.angles.map(f32::to_radians);
            offset.rotation = Quat::from_euler(EulerRot::ZYX, yaw, pitch, roll);
        }
        offset.rotation *= bind.inverse();
        Mount {
            child,
            socket: socket.into(),
            offset,
            round: part.is_some_and(|p| p.round),
        }
    }

    fn gun(
        &self,
        commands: &mut Commands,
        item: Assembly,
        camo: &str,
        left: bool,
        actions: &Arc<BTreeMap<String, String>>,
    ) -> Option<Mount> {
        if item.body.is_empty() {
            return None;
        }
        let mut mounts = Vec::new();
        for part in &item.parts {
            if self
                .library
                .roots
                .get(&part.model)
                .is_some_and(|root| item.hidden.contains(&root.name))
            {
                continue;
            }
            let entity = self.model(
                commands,
                &part.model,
                if part.round { Role::Round } else { Role::Part },
                left,
                Model {
                    mounts: vec![],
                    muzzle: None,
                    hidden: item.hidden.clone(),
                    local: self.local,
                    camo: camo.into(),
                },
                actions,
            );
            let socket = if !self.local && part.tag == "j_gun" {
                "tag_weapon"
            } else {
                &part.tag
            };
            mounts.push(self.mount(entity, &part.model, socket, Some(part)));
        }
        let entity = self.model(
            commands,
            &item.body,
            Role::Gun,
            left,
            Model {
                mounts,
                hidden: item.hidden,
                muzzle: Some(combat::Muzzle {
                    owner: self.owner,
                    left,
                }),
                local: self.local,
                camo: camo.into(),
            },
            actions,
        );
        let socket = match (self.local, left) {
            (true, false) => "tag_weapon",
            (true, true) => "tag_weapon1",
            (false, false) => "tag_weapon_right",
            (false, true) => "tag_weapon_left",
        };
        Some(self.mount(entity, &item.body, socket, None))
    }

    fn equip(&self, commands: &mut Commands, avatar: &str, id: &str, gun: Option<&Gun>) {
        let (mods, camo) = gun.map_or((&[][..], "none"), |g| {
            (g.attachments.as_slice(), g.camo.as_str())
        });
        let mut item = self.library.weapons[id].assemble(self.local, mods);
        let actions = Arc::new(std::mem::take(&mut item.actions));
        let mut mounts = Vec::new();
        mounts.extend(self.gun(commands, item, camo, false, &actions));
        let mut extra = None;
        if let Some(base) = id.strip_suffix("_dw_mp")
            && let Some(left) = self.library.weapons.get(&format!("{base}_lh_mp"))
        {
            let mut item = left.assemble(self.local, &[]);
            let tracks = std::mem::take(&mut item.actions)
                .into_iter()
                .map(|(k, v)| (k.trim_end_matches("Left").to_owned(), v))
                .collect();
            let clips = Arc::new(tracks);
            mounts.extend(self.gun(commands, item, camo, true, &clips));
            if self.local {
                extra = Some(
                    commands
                        .spawn((
                            ChildOf(self.parent),
                            SceneClips::bound(),
                            Playback {
                                owner: self.owner,
                                role: Role::Hands,
                                left: true,
                                actions: clips,
                                clock: default(),
                            },
                        ))
                        .id(),
                );
            }
        }
        let role = if self.local { Role::Hands } else { Role::Body };
        let root = self.model(
            commands,
            avatar,
            role,
            false,
            Model {
                mounts,
                hidden: vec![],
                muzzle: None,
                local: self.local,
                camo: "none".into(),
            },
            &actions,
        );
        if self.local && id == "knife_ballistic_mp" {
            commands.entity(root).insert(KnifeGrip::default());
        }
        if let Some(extra) = extra {
            commands.entity(root).insert(SplitHands(extra));
        }
    }
}

fn selected<'a>(soldier: &'a Soldier, id: &str) -> Option<&'a Gun> {
    let base = id
        .strip_prefix("sf_")
        .or_else(|| id.strip_prefix("gl_"))
        .unwrap_or(id);
    soldier
        .loadout
        .primary
        .iter()
        .chain(&soldier.loadout.secondary)
        .find(|gun| {
            gun.weapon == base
                || base
                    .strip_suffix("_dw_mp")
                    .is_some_and(|stem| gun.weapon.strip_suffix("_mp") == Some(stem))
        })
}

fn synchronize(
    mut commands: Commands,
    server: Res<AssetServer>,
    catalog: Res<Library>,
    actors: Res<Actors>,
    config: Res<MatchConfig>,
    camera: Query<Entity, With<CombatCamera>>,
    soldiers: Query<(
        Entity,
        &Soldier,
        &WeaponInventory,
        &Vitality,
        Has<LocalPlayer>,
        Option<&Throw>,
        Option<&Worn>,
    )>,
) {
    for (owner, soldier, inventory, health, local, throwing, previous) in &soldiers {
        let current = throwing
            .and_then(Throw::visual)
            .map(|(id, _)| id)
            .or_else(|| {
                inventory
                    .active()
                    .map(|weapon| weapon.definition.0.trim_start_matches("weapon."))
            });
        let Some(id) = current.filter(|id| {
            combat::health(health) > 0
                && !(local && soldier.remote_camera())
                && catalog.weapons.contains_key(*id)
        }) else {
            if let Some(previous) = previous {
                commands.entity(previous.root).try_despawn();
                commands.entity(owner).remove::<Worn>();
            }
            continue;
        };
        let selection = selected(soldier, id);
        if let Some(previous) = previous {
            if previous.id == id
                && previous.team == soldier.team
                && previous.local == local
                && previous.selection.as_ref() == selection
            {
                continue;
            }
            commands.entity(previous.root).try_despawn();
        }
        let parent = if local {
            let Ok(camera) = camera.single() else {
                continue;
            };
            camera
        } else {
            owner
        };
        let root = commands
            .spawn((
                Avatar {
                    owner,
                    local,
                    #[cfg(feature = "dev-tools")]
                    hidden_for_capture: false,
                },
                Name::new(if local {
                    "First-person weapon"
                } else {
                    "Soldier"
                }),
                ChildOf(parent),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let primary = soldier
            .loadout
            .primary
            .as_ref()
            .map_or(id, |gun| gun.weapon.as_str());
        let uniform = actors.uniform(&config.map, soldier.team, primary);
        let avatar = if local { &uniform.hands } else { &uniform.body };
        Build {
            server: &server,
            library: &catalog,
            parent: root,
            owner,
            local,
        }
        .equip(&mut commands, avatar, id, selection);
        commands.entity(owner).insert(Worn {
            root,
            team: soldier.team,
            local,
            id: id.to_owned(),
            selection: selection.cloned(),
        });
    }
}

fn ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    models: Query<&Model>,
    names: Query<&Name>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    worn: Query<&Worn>,
) {
    let Ok(model) = models.get(event.entity) else {
        return;
    };
    let gun = model
        .muzzle
        .and_then(|m| worn.get(m.owner).ok().map(|weapon| (m.owner, weapon)));
    for child in children.iter_descendants(event.entity) {
        if meshes.contains(child) {
            if model.local {
                commands.entity(child).insert((
                    NoFrustumCulling,
                    RenderLayers::layer(1),
                    bevy::mesh::MeshTag::new(1),
                ));
            }
            if model.camo != "none" {
                commands
                    .entity(child)
                    .insert(super::camo::Apply(model.camo.clone()));
            }
        }
        if let Ok(name) = names.get(child) {
            if let Some(muzzle) = model.muzzle
                && (name.as_str() == "tag_flash" || (muzzle.left && name.as_str() == "tag_flash1"))
            {
                commands.entity(child).insert(muzzle);
            }
            if model.hidden.iter().any(|tag| tag == name.as_str()) {
                commands.entity(child).insert(HiddenTag);
            } else if let Some((owner, weapon)) = gun
                && model.local
                && rounds::skinned(&weapon.id, name.as_str())
            {
                commands
                    .entity(child)
                    .insert(rounds::Round { owner, local: true });
            }
        }
    }
    for mount in &model.mounts {
        let socket = children
            .iter_descendants(event.entity)
            .find(|&entity| names.get(entity).is_ok_and(|n| n.as_str() == mount.socket));
        if mount.round
            && let Some((owner, _)) = gun
        {
            commands.entity(mount.child).insert(rounds::Round {
                owner,
                local: model.local,
            });
        }
        if let Some(socket) = socket {
            commands.entity(mount.child).insert((
                ChildOf(socket),
                mount.offset,
                Visibility::Inherited,
            ));
        } else {
            // Single-bone static meshes are baked directly in glTF coordinates.
            let basis = Quat::from_rotation_x(-FRAC_PI_2);
            let mut offset = mount.offset;
            offset.translation = basis * offset.translation;
            offset.rotation = basis * offset.rotation;
            commands.entity(mount.child).insert((
                ChildOf(event.entity),
                offset,
                Visibility::Inherited,
            ));
        }
    }
}

fn split_hands(
    mut commands: Commands,
    arms: Query<(Entity, &SceneClips, &SplitHands)>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    for (owner, clips, driver) in &arms {
        if !clips.ready {
            continue;
        }
        for entity in children.iter_descendants(owner) {
            if names
                .get(entity)
                .is_ok_and(|n| matches!(n.as_str(), "j_shoulder_le" | "tag_weapon1"))
            {
                commands.entity(entity).insert(AnimatedBy(driver.0));
                for bone in children.iter_descendants(entity) {
                    commands.entity(bone).insert(AnimatedBy(driver.0));
                }
            }
        }
        commands.entity(owner).remove::<SplitHands>();
    }
}

fn position(
    mut commands: Commands,
    camera: Query<&Transform, (With<CombatCamera>, Without<Avatar>)>,
    actors: Query<(
        &Player,
        &MotionFeedback,
        &Soldier,
        &WeaponInventory,
        Option<&Throw>,
    )>,
    mut views: Query<(Entity, &Avatar, &mut Transform, &mut Visibility)>,
    fixed: Res<Time<Fixed>>,
) {
    for (entity, avatar, mut transform, mut visible) in &mut views {
        let Ok((player, motion, soldier, inventory, throwing)) = actors.get(avatar.owner) else {
            commands.entity(entity).try_despawn();
            continue;
        };
        let mut pose = if avatar.local {
            let Ok(view) = camera.single() else { continue };
            let using_scope =
                !throwing.is_some_and(Throw::busy) && super::scope::scoped(inventory, soldier);
            #[cfg(feature = "dev-tools")]
            let hidden = using_scope || avatar.hidden_for_capture;
            #[cfg(not(feature = "dev-tools"))]
            let hidden = using_scope;
            visible.set_if_neq(if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
            let mut pose = motion.weapon_pose(fixed.overstep_fraction(), view.rotation);
            if let Some(pitch) = inventory
                .definition(&soldier.weapons)
                .and_then(|weapon| weapon.mechanics.native_ads_pitch)
            {
                pose.rotation *= Quat::from_rotation_x(-pitch.to_radians() * inventory.ads);
            }
            pose
        } else {
            Transform::from_translation(Vec3::NEG_Y * (player.height * 0.5))
                .with_rotation(Quat::from_rotation_y(player.yaw))
        };
        pose.rotation *= viewmodel_basis();
        pose.scale = Vec3::splat(SOURCE_UNIT_METERS);
        transform.set_if_neq(pose);
    }
}

fn hide_tags(mut tags: Query<&mut Transform, With<HiddenTag>>) {
    for mut pose in &mut tags {
        pose.scale = Vec3::ZERO;
    }
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn set_blade_visible(world: &mut World, visible: bool) -> bool {
    // Suppress only the local projectile for a same-pose framebuffer comparison.
    // The normal ammo and reload visibility on the parent remains authoritative.
    #[derive(Component)]
    struct Suppressed(Visibility);
    let mut rounds = world.query_filtered::<(Entity, &rounds::Round), With<Model>>();
    let Some((entity, _)) = rounds.iter(world).find(|(_, round)| {
        round.local
            && world
                .get::<Worn>(round.owner)
                .is_some_and(|worn| worn.local && worn.id == "knife_ballistic_mp")
    }) else {
        return false;
    };
    let mut stack = vec![entity];
    let mut found = false;
    while let Some(mesh) = stack.pop() {
        if let Some(children) = world.get::<Children>(mesh) {
            stack.extend(children.iter());
        }
        if world.get::<Mesh3d>(mesh).is_none() {
            continue;
        }
        found = true;
        let mut child = world.entity_mut(mesh);
        if visible {
            if let Some(old) = child.take::<Suppressed>() {
                child.insert(old.0);
            }
        } else if !child.contains::<Suppressed>()
            && let Some(&old) = child.get::<Visibility>()
        {
            child.insert((Suppressed(old), Visibility::Hidden));
        }
    }
    found
}

#[cfg(all(test, feature = "dev-tools"))]
#[test]
fn paired_capture_suppresses_only_the_local_knife_meshes_and_restores_visibility() {
    let mut world = World::new();
    assert!(!set_blade_visible(&mut world, false));
    let [local, remote] = [true, false].map(|local| {
        let root = world.spawn_empty().id();
        let owner = world
            .spawn(Worn {
                root,
                local,
                id: "knife_ballistic_mp".into(),
                team: 0,
                selection: None,
            })
            .id();
        let part = world
            .spawn((
                ChildOf(root),
                rounds::Round { owner, local },
                Model {
                    mounts: vec![],
                    muzzle: None,
                    hidden: vec![],
                    local,
                    camo: "none".into(),
                },
            ))
            .id();
        [Visibility::Inherited, Visibility::Hidden].map(|visibility| {
            world
                .spawn((ChildOf(part), Mesh3d::default(), visibility))
                .id()
        })
    });
    for _ in 0..2 {
        assert!(set_blade_visible(&mut world, false));
        for mesh in local {
            assert_eq!(world.get::<Visibility>(mesh), Some(&Visibility::Hidden));
        }
        assert_eq!(
            world.get::<Visibility>(remote[0]),
            Some(&Visibility::Inherited)
        );
    }
    assert!(set_blade_visible(&mut world, true));
    assert_eq!(
        world.get::<Visibility>(local[0]),
        Some(&Visibility::Inherited)
    );
    assert_eq!(world.get::<Visibility>(local[1]), Some(&Visibility::Hidden));
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn set_viewmodel_visible(world: &mut World, visible: bool) -> bool {
    let mut avatars = world.query::<&mut Avatar>();
    let Some(mut avatar) = avatars.iter_mut(world).find(|a| a.local) else {
        return false;
    };
    avatar.hidden_for_capture = !visible;
    true
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::{Value, json};
    if !world.contains_resource::<Library>() {
        return Value::Null;
    }
    let scoped = world
        .query_filtered::<&Visibility, With<super::scope::Scope>>()
        .iter(world)
        .any(|v| *v != Visibility::Hidden);
    let mut actors = vec![];
    let mut stack = vec![];
    for (soldier, worn) in world.query::<(&Soldier, &Worn)>().iter(world) {
        let mut models = vec![];
        let mut visible = 0;
        let mut meshes = 0;
        let mut coated = 0;
        let mut channels = worn.local.then(super::camo::ChannelCounts::default);
        let mut ready = 0;
        let mut players = 0;
        let mut sockets = serde_json::Map::new();
        let mut hands = vec![];
        let mut parts = vec![];
        stack.push(worn.root);
        while let Some(child) = stack.pop() {
            if let Some(children) = world.get::<Children>(child) {
                stack.extend(children.iter());
            }
            if let Some(clips) = world.get::<SceneClips>(child) {
                players += 1;
                ready += usize::from(clips.ready);
                if let Some(rig) = world.get::<Playback>(child)
                    && rig.role == Role::Hands
                    && !rig.left
                    && let Some(player) = world.get::<AnimationPlayer>(child)
                {
                    // Inspect the blended player, not the requested action. A clip
                    // can still be loading or have negligible weight during a fade.
                    let library = world.resource::<Library>();
                    for (path, seek, weight) in clips.playing(player) {
                        if let Some((action, clip)) = rig.actions.iter().find(|(_, name)| {
                            library.clips.get(*name).is_some_and(|c| c.path == path)
                        }) {
                            hands.push(json!({
                                "action": action, "clip": clip, "seek": seek, "weight": weight
                            }));
                        }
                    }
                }
            }
            if world.get::<Mesh3d>(child).is_some() {
                meshes += 1;
                visible += usize::from(
                    world
                        .get::<InheritedVisibility>(child)
                        .is_some_and(|v| v.get()),
                );
                coated += usize::from(super::camo::applied(world, child));
                if let Some(counts) = &mut channels {
                    counts.observe(world, child);
                }
            }
            if let Some(name) = world.get::<Name>(child) {
                if let Some(part) = rounds::inspect(world, child, name.as_str(), worn) {
                    parts.push(part);
                }
                if world.get::<Model>(child).is_some() {
                    models.push(name.as_str());
                } else if let Some(socket) = world.get::<combat::Muzzle>(child)
                    && let Some(pose) = world.get::<GlobalTransform>(child)
                {
                    let key = if socket.left {
                        "tag_flash_left"
                    } else {
                        "tag_flash"
                    };
                    sockets.insert(key.into(), json!(pose.translation().to_array()));
                } else if matches!(
                    name.as_str(),
                    "tag_weapon" | "tag_weapon_right" | "tag_knife_fx" | "tag_knife_fx1"
                ) && let Some(pose) = world.get::<GlobalTransform>(child)
                {
                    sockets.insert(name.to_string(), json!(pose.translation().to_array()));
                }
            }
        }
        actors.push(json!({
            "id": soldier.id, "local": worn.local, "weapon": worn.id, "gun": worn.selection,
            "models": models, "meshes": meshes, "visible": visible, "coated": coated,
            "channels": channels,
            "players": players, "ready": ready, "sockets": sockets, "hands": hands, "parts": parts,
        }));
    }
    json!({
        "scope": scoped, "actors": actors,
        "movement_audio": super::sound::movement::inspect(world),
        "mix": super::sound::trace::inspect(world)
    })
}
