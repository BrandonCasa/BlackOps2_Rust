use super::*;
use crate::origins::content::WeaponId;

#[derive(Component)]
pub(super) struct Hands {
    body: Entity,
    weapon: Option<WeaponId>,
    models: Vec<Entity>,
}

impl Hands {
    pub(super) fn new(body: Entity) -> Self {
        Self {
            body,
            weapon: None,
            models: Vec::new(),
        }
    }
}

#[derive(Component)]
pub(super) struct Mount {
    pub(super) body: Entity,
    pub(super) socket: String,
    pub(super) root: Option<String>,
}

#[derive(Component)]
pub(super) struct JointChain(pub(super) Vec<Entity>);

impl JointChain {
    pub(super) fn new(joint: Entity, root: Entity, parents: &Query<&ChildOf>) -> Self {
        Self(
            std::iter::once(joint)
                .chain(parents.iter_ancestors(joint))
                .take_while(|&entity| entity != root)
                .collect(),
        )
    }

    pub(super) fn matrix(&self, joints: &Query<&Transform, Without<Self>>) -> Option<Mat4> {
        self.0.iter().try_fold(Mat4::IDENTITY, |pose, &joint| {
            Some(joints.get(joint).ok()?.to_matrix() * pose)
        })
    }
}

#[derive(Component)]
pub(super) struct PartialRoot;

pub(super) fn held_weapons(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    survivors: Query<&Survivor>,
    mut actors: Query<(Entity, &Actor, &mut Hands)>,
) {
    for (anchor, actor, mut hands) in &mut actors {
        let Ok(s) = survivors.get(actor.owner) else {
            continue;
        };
        let active = s.inventory.active().map(|w| &w.definition);
        if active == hands.weapon.as_ref() {
            continue;
        }
        for model in hands.models.drain(..) {
            commands.entity(model).try_despawn();
        }
        hands.weapon = active.cloned();
        let Some(weapon) = s.inventory.definition(&game.content.weapons) else {
            continue;
        };
        let Some(path) = weapon.pickup.as_ref().and_then(|id| scene(&game, id)) else {
            continue;
        };
        let tags = ["tag_weapon_right", "tag_weapon_left"];
        for socket in tags
            .iter()
            .take(1 + usize::from(weapon.mechanics.dual_wield))
        {
            let entity = commands
                .spawn((
                    ChildOf(anchor),
                    Mount {
                        body: hands.body,
                        socket: (*socket).to_owned(),
                        root: None,
                    },
                    Visibility::Hidden,
                    Transform::IDENTITY,
                ))
                .id();
            let model = commands
                .spawn((
                    ChildOf(entity),
                    RenderOnly.root(&server, path),
                    Transform::IDENTITY,
                ))
                .id();
            if grip::applies(&weapon.id.0) {
                commands.entity(entity).insert(grip::Model(model));
            }
            for part in &weapon.pickup_parts {
                commands.spawn((
                    ChildOf(entity),
                    RenderOnly.root(&server, &part.scene),
                    Transform::from_translation(Vec3::from_array(part.translation)),
                ));
            }
            hands.models.push(entity);
        }
    }
}

pub(super) fn bind(
    mut commands: Commands,
    mounts: Query<(Entity, &Mount, &ChildOf, Option<&SceneClips>)>,
    models: Query<&grip::Model>,
    clips: Query<&SceneClips>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
) {
    let find = |root, name: &str| {
        children
            .iter_descendants(root)
            .find(|&entity| names.get(entity).is_ok_and(|found| found.as_str() == name))
    };
    for (entity, mount, parent, part) in &mounts {
        if !clips.get(mount.body).is_ok_and(|body| body.ready)
            || part.is_some_and(|clips| !clips.ready)
            || models
                .get(entity)
                .is_ok_and(|model| children.get(model.0).is_err())
        {
            continue;
        }
        commands.entity(entity).remove::<Mount>();
        let Some(joint) = find(mount.body, &mount.socket) else {
            warn!("Character rig has no {} joint", mount.socket);
            continue;
        };
        if let Some(root) = &mount.root
            && let Some(source) = find(entity, root)
        {
            commands.entity(source).insert(PartialRoot);
        }
        if let Ok(model) = models.get(entity) {
            commands.entity(entity).remove::<grip::Model>();
            if let Some(grip) =
                grip::Grip::bind(mount.body, parent.parent(), model.0, entity, find, &parents)
            {
                commands.entity(entity).insert(grip);
            }
        }
        let chain = JointChain::new(joint, parent.parent(), &parents);
        commands
            .entity(entity)
            .insert((chain, Visibility::Inherited));
    }
}

pub(super) fn align_roots(mut roots: Query<&mut Transform, With<PartialRoot>>) {
    for mut transform in &mut roots {
        transform.translation = Vec3::ZERO;
        transform.rotation = Quat::from_rotation_x(-FRAC_PI_2);
    }
}

pub(super) fn follow(
    joints: Query<&Transform, Without<JointChain>>,
    mut attachments: Query<(&JointChain, &mut Transform, Option<&grip::Grip>)>,
) {
    for (chain, mut pose, grip) in &mut attachments {
        if let Some(local) = chain.matrix(&joints) {
            // Each independently loaded mesh is normalized to metres once.
            let mut mount = Transform::from_matrix(local * Mat4::from_rotation_x(FRAC_PI_2))
                .with_scale(Vec3::ONE);
            if let Some(grip) = grip {
                let _ = grip.align(&mut mount, &joints);
            }
            pose.set_if_neq(mount);
        }
    }
}
