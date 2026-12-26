use super::native::{NativeWorldObject, NativeWorldScene};
use bevy::{
    ecs::system::SystemParam,
    platform::collections::HashMap,
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp, render_resource::ShaderType, sync_world::MainEntity,
    },
};

#[derive(SystemParam)]
pub(crate) struct WeaponHeat<'w> {
    buried: Option<Res<'w, crate::maps::BuriedVision>>,
    jet: Option<Res<'w, crate::maps::Jet>>,
}

impl WeaponHeat<'_> {
    pub fn current(&self, weapon: &crate::weapons::OwnedWeapon) -> Option<(f32, bool)> {
        match weapon.definition.0.as_str() {
            "weapon.slowgun_zm" | "weapon.slowgun_upgraded_zm" => {
                let status = self.buried.as_deref()?;
                Some((status.heat, status.overheated))
            }
            "weapon.jetgun_zm" | "weapon.jetgun_upgraded_zm" => {
                let status = self.jet.as_deref()?;
                Some((status.heat, status.exploded))
            }
            _ => None,
        }
    }
}

#[derive(Component, Clone, Copy, Default, PartialEq)]
pub(crate) struct NativeWeaponInputs {
    pub parameter0: Vec4,
    pub heat: f32,
    pub parameter4: Vec4,
    pub ui3d_setup5: Vec4,
}
#[derive(Component)]
pub(crate) struct NativeWeaponViewOwner(pub Entity);
#[derive(Resource, Default)]
pub(crate) struct NativeWeaponOwners(pub HashMap<MainEntity, NativeWeaponInputs>);

/// Weapon depth uses a 0.1-inch near plane and the range [63/64, 1].
pub(crate) fn viewmodel_projection(mut rows: [Vec4; 4]) -> [Vec4; 4] {
    rows[2] = rows[3] * (63. / 64.) + Vec4::W * (0.1 / 64.);
    rows
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelDrawMatrices {
    pub world_view: [Vec4; 4],
    pub inverse_world_view: [Vec4; 4],
    pub clip: [Vec4; 4],
    pub inverse_transpose: [Vec4; 3],
    pub parameter0: Vec4,
    pub parameter4: Vec4,
    pub ui3d_setup5: Vec4,
    pub target_size: Vec4,
}
pub(crate) struct NativeWeaponViewPlugin;
impl Plugin for NativeWeaponViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (attach_weapon_owners, update_weapon_inputs)
                .chain()
                .after(super::native_rangefinder_ui::RangefinderUiSystems::Update),
        );
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<NativeWeaponOwners>()
            .add_systems(ExtractSchedule, extract_weapon_inputs);
    }
}
fn attach_weapon_owners(
    mut commands: Commands,
    models: Query<Entity, Added<super::animated_models::AnimatedModelInstance>>,
    parents: Query<&ChildOf>,
    owners: Query<&NativeWeaponViewOwner>,
) {
    for entity in &models {
        let source = owners.get(entity).ok().or_else(|| {
            parents
                .iter_ancestors(entity)
                .find_map(|ancestor| owners.get(ancestor).ok())
        });
        if let Some(owner) = source {
            commands
                .entity(entity)
                .insert(NativeWeaponViewOwner(owner.0));
        }
    }
}
fn update_weapon_inputs(
    mut commands: Commands,
    owners: Query<(Entity, &NativeWeaponViewOwner, Option<&NativeWeaponInputs>)>,
    inventories: Query<&crate::weapons::WeaponInventory>,
    heat: WeaponHeat,
    rangefinder: Res<super::native_rangefinder_ui::NativeRangefinderUi>,
) {
    for (entity, owner, previous) in &owners {
        let Ok(inventory) = inventories.get(owner.0) else {
            continue;
        };
        let Some(weapon) = inventory.active() else {
            continue;
        };
        let mut inputs = previous.copied().unwrap_or_default();
        inputs.heat = heat.current(weapon).map_or(0., |(amount, _)| amount * 0.01);
        inputs.parameter0.x = weapon.magazine as f32;
        inputs.parameter0.w = inventory.ads;
        if rangefinder.owner == Some(owner.0) {
            inputs.parameter0.z = if rangefinder.alternate { 1. } else { 0. };
            inputs.ui3d_setup5 = Vec4::new(1., 1., 0., 0.);
        } else {
            inputs.parameter0.z = 0.;
            inputs.ui3d_setup5 = Vec4::ZERO;
        }
        if previous != Some(&inputs) {
            commands.entity(entity).insert(inputs);
        }
    }
}
fn extract_weapon_inputs(
    mut owners: ResMut<NativeWeaponOwners>,
    source: Extract<Query<(Entity, &NativeWeaponInputs), Changed<NativeWeaponInputs>>>,
    mut removed: Extract<RemovedComponents<NativeWeaponInputs>>,
) {
    for entity in removed.read() {
        owners.0.remove(&MainEntity::from(entity));
    }
    for (entity, inputs) in &source {
        owners.0.insert(entity.into(), *inputs);
    }
}
pub(crate) fn draw_constants(
    object: &NativeWorldObject,
    scene: &NativeWorldScene,
    target_size: UVec2,
    inputs: NativeWeaponInputs,
) -> NativeModelDrawMatrices {
    let world = Mat4::from_cols(
        object.world_rows[0],
        object.world_rows[1],
        object.world_rows[2],
        object.world_rows[3],
    )
    .transpose();
    let projection = Mat4::from_cols(
        scene.view_projection_rows[0],
        scene.view_projection_rows[1],
        scene.view_projection_rows[2],
        scene.view_projection_rows[3],
    )
    .transpose();
    let rows = scene.inverse_view_rows;
    let camera = Mat4::from_cols(rows[0], rows[1], rows[2], Vec4::W).transpose();
    let world_view = camera * world;
    let inverse_world_view = world_view.inverse();
    let inverse_transpose = inverse_world_view.transpose();
    let clip = projection * world;
    NativeModelDrawMatrices {
        world_view: std::array::from_fn(|i| world_view.row(i)),
        inverse_world_view: std::array::from_fn(|i| inverse_world_view.row(i)),
        clip: std::array::from_fn(|i| clip.row(i)),
        inverse_transpose: std::array::from_fn(|i| inverse_transpose.row(i)),
        parameter0: inputs.parameter0,
        parameter4: inputs.parameter4,
        ui3d_setup5: inputs.ui3d_setup5,
        target_size: Vec4::new(target_size.x as f32, target_size.y as f32, 0., 0.),
    }
}
