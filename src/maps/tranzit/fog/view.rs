use super::*;
use crate::{
    presentation::ViewModelGroup,
    rendering::{GameCamera, native_weapon_view::NativeWeaponViewOwner},
};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    world_serialization::WorldInstanceReady,
};

pub(super) fn install(app: &mut App) {
    app.add_observer(ready).add_systems(
        PostUpdate,
        update
            .before(bevy::transform::TransformSystems::Propagate)
            .run_if(in_state(GameState::Playing)),
    );
}

#[derive(Component)]
struct Arms {
    age: f32,
    removing: bool,
}

fn ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    arms: Query<(), With<Arms>>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    if !arms.contains(event.entity) {
        return;
    }
    for child in children.iter_descendants(event.entity) {
        commands
            .entity(child)
            .insert(CollisionLayers::new(LayerMask::NONE, LayerMask::NONE));
        if meshes.contains(child) {
            commands
                .entity(child)
                .insert((RenderLayers::layer(1), NoFrustumCulling));
        }
    }
}

fn update(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    game: Res<GameDefinition>,
    cameras: Query<Entity, With<GameCamera>>,
    players: Query<(Entity, Has<DenizenAttack>), With<Player>>,
    mut arms: Query<(Entity, &mut Arms, &mut ScriptAnimation)>,
    mut weapons: Query<&mut Visibility, With<ViewModelGroup>>,
) {
    let (Ok(camera), Ok((owner, attached))) = (cameras.single(), players.single()) else {
        return;
    };
    if attached && arms.is_empty() {
        let offset = Transform::from_xyz(0., 0.025, 0.)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let model = prop(
            &mut commands,
            &game,
            &server,
            "t6_wpn_zmb_screecher_arms_view",
            offset,
        );
        let mut animation = ScriptAnimation::default();
        animation.play("viewmodel_zomb_s_arms_pullout", false);
        commands.entity(model).insert((
            ChildOf(camera),
            NativeWeaponViewOwner(owner),
            animation,
            Arms {
                age: 0.,
                removing: false,
            },
            crate::hud::PlayerOverlay,
        ));
    }
    let mut hiding = attached;
    let mut restore = false;
    for (entity, mut display, mut animation) in &mut arms {
        if display.removing == attached {
            display.removing = !attached;
            display.age = 0.;
        }
        display.age += time.delta_secs();
        if display.removing && display.age >= 0.8 {
            commands.entity(entity).despawn();
            restore = true;
            continue;
        }
        hiding = true;
        if display.removing {
            animation.play("viewmodel_zomb_s_arms_putaway", false);
        } else if display.age < 0.8333 {
            animation.play("viewmodel_zomb_s_arms_pullout", false);
        } else {
            animation.play("viewmodel_zomb_s_arms_idle", true);
        }
    }
    if hiding || restore {
        for mut visibility in &mut weapons {
            visibility.set_if_neq(if hiding {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
}
