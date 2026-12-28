use crate::rendering::{
    material::MaterialDefinition, native::NativeWorldState, native_model::NativeModelMaterial,
};
use bevy::prelude::*;
use std::collections::{BTreeSet, HashMap};

#[derive(Component)]
pub(crate) struct PackCamo;

type Material = (NativeModelMaterial, NativeWorldState);

const ORIGINS_BASE: &str = "mc/mtl_weapon_camo_3layer";
const ORIGINS_ALT: &str = "mc/mtl_weapon_camo_zmb_dlc4_alt";

#[derive(serde::Deserialize)]
struct Binding {
    material: String,
    constants: [f32; 4],
    normal: bool,
    specular: bool,
}

#[derive(Resource)]
pub(crate) struct PackMaterials {
    materials: HashMap<String, Material>,
    overrides: Option<HashMap<String, Binding>>,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, load);
}

fn load(
    mut commands: Commands,
    options: Res<crate::assets::LaunchOptions>,
    map: Res<crate::maps::MapId>,
    server: Res<AssetServer>,
) {
    let overrides: Option<HashMap<String, Binding>> = (*map != crate::maps::MapId::Origins)
        .then(|| crate::origins::read(&options.asset_root.join("pack_camos.json")));
    let names: BTreeSet<_> = match &overrides {
        None => BTreeSet::from([ORIGINS_BASE, ORIGINS_ALT]),
        Some(bindings) => bindings.values().map(|b| b.material.as_str()).collect(),
    };
    let directory = options.asset_root.join("materials");
    let mut materials = HashMap::with_capacity(names.len());
    for name in names {
        let material = MaterialDefinition::read(&directory.join(format!("{name}.json")))
            .and_then(|definition| definition.model(&server, Handle::default()))
            .unwrap_or_else(|error| {
                panic!("{} Pack-a-Punch material {name}: {error}", map.title())
            });
        materials.insert(name.to_owned(), material);
    }
    commands.insert_resource(PackMaterials {
        materials,
        overrides,
    });
}

pub(crate) fn assets_ready(server: &AssetServer, materials: &PackMaterials) -> bool {
    materials
        .materials
        .values()
        .flat_map(|m| m.0.images())
        .all(|image| image == &Handle::default() || server.is_loaded_with_dependencies(image.id()))
}

impl PackMaterials {
    pub(crate) fn bind(
        &self,
        name: &str,
        original: &MaterialDefinition,
        server: &AssetServer,
        probe: Handle<Image>,
    ) -> Result<(NativeModelMaterial, NativeWorldState), String> {
        let (key, mut params, normal, specular) = if let Some(bindings) = &self.overrides {
            let Some(binding) = bindings.get(name) else {
                return original.model(server, probe);
            };
            (
                binding.material.as_str(),
                Vec4::from_array(binding.constants),
                binding.normal,
                binding.specular,
            )
        } else {
            let Some((alternate, params)) = parameters(name) else {
                return original.model(server, probe);
            };
            let key = if alternate { ORIGINS_ALT } else { ORIGINS_BASE };
            (key, params, true, alternate)
        };
        let (mut material, state) = self.materials[key].clone();
        let NativeModelMaterial::Camo3Layer {
            textures,
            weapon_normal_map,
            weapon_normal_sampler,
            weapon_param6,
            ..
        } = &mut material
        else {
            unreachable!("Pack-a-Punch material selection")
        };
        textures.reflection_probe = probe;
        if normal {
            (*weapon_normal_map, *weapon_normal_sampler) =
                original.texture(server, "normalMap", "normalMap")?;
        }
        if specular {
            (textures.layer3_map, textures.layer3_sampler) =
                original.texture(server, "specularMap", "specularMap")?;
        }
        params.w += 10.;
        *weapon_param6 = params;
        Ok((material, state))
    }
}

fn parameters(name: &str) -> Option<(bool, Vec4)> {
    Some(match name.strip_prefix("mc/mtl_t6_")? {
        "wpn_shotty_870mcs_camo3"
        | "wpn_shotty_870mcs"
        | "wpn_shotgun_shells"
        | "wpn_shotgun_shells_red" => (false, Vec4::new(1.92, 1.67, 0.36, 0.55)),
        "wpn_shotty_870mcs_camo1" | "wpn_shotty_870mcs_camo2" => {
            (true, Vec4::new(4.72, 4.1, 0.0, 1.0))
        }
        "attach_optic_acog_camo1" | "attach_optic_acog_camo2" => {
            (false, Vec4::new(2.0, 2.0, 0.0, 1.0))
        }
        "attach_optic_acog"
        | "attach_optic_reflex"
        | "attach_optic_reflex_camo2"
        | "attach_optic_rangefinder_camo2" => (true, Vec4::new(6.0, 6.0, 0.0, 1.0)),
        "attach_optic_aimpoint"
        | "wpn_pistol_fiveseven_camo2"
        | "wpn_pistol_fiveseven_camo3"
        | "attach_optic_kobra"
        | "attach_optic_mms"
        | "attach_optic_rangefinder_camo1"
        | "attach_optic_rangefinder_ads" => (false, Vec4::new(1.0, 1.0, 0.0, 1.0)),
        "wpn_smg_ak74u_camo1" => (false, Vec4::new(1.19, 2.51, 0.0, 0.2)),
        "wpn_smg_ak74u_camo2" | "attach_mag_ak" => (true, Vec4::new(3.71, 3.52, 0.0, 1.0)),
        "wpn_pistol_b2023r" | "wpn_pistol_b2023r_camo1" | "wpn_pistol_b2023r_camo2" => {
            (false, Vec4::new(0.89, 1.0, 0.0, 0.2))
        }
        "wpn_pistol_b2023r_camo3" => (true, Vec4::new(4.64, 4.77, 0.0, 1.0)),
        "wpn_sniper_ballista_camo3" | "wpn_sniper_ballista_scope_camo1" => {
            (false, Vec4::new(1.41, 1.89, 0.0, 0.2))
        }
        "wpn_sniper_ballista_camo1"
        | "wpn_sniper_ballista_camo2"
        | "wpn_sniper_ballista_scope_camo2" => (true, Vec4::new(5.66, 6.92, 0.0, 1.0)),
        "wpn_smg_chicom_camo1" | "wpn_smg_chicom_camo4" => (false, Vec4::new(1.2, 1.28, 1.0, 0.98)),
        "wpn_smg_chicom_camo2" | "wpn_smg_chicom_camo3" => (true, Vec4::new(5.16, 5.96, 0.0, 1.0)),
        "wpn_sniper_dsr50" | "wpn_sniper_dsr50_scope" => (false, Vec4::new(1.4, 2.35, 0.0, 0.24)),
        "wpn_sniper_dsr50_camo2" | "wpn_sniper_dsr50_scope_camo2" => {
            (true, Vec4::new(4.0, 4.25, 0.0, 1.0))
        }
        "wpn_ar_fal_camo1" => (false, Vec4::new(1.31, 1.0, 0.0, 0.5)),
        "wpn_ar_fal_camo2" | "wpn_ar_fal_camo3" => (true, Vec4::new(5.16, 5.49, 0.0, 1.0)),
        "wpn_pistol_fiveseven_camo1" => (true, Vec4::new(2.68, 6.32, 0.0, 1.0)),
        "wpn_ar_galil_camo1" | "wpn_ar_galil_camo3" => (false, Vec4::new(1.95, 2.27, 0.0, 0.39)),
        "wpn_ar_galil_camo2" | "attach_rail_ak" => (true, Vec4::new(4.14, 5.17, 0.0, 0.5)),
        "wpn_lmg_hamr_camo2" | "wpn_lmg_hamr_camo3" | "wpn_lmg_hamr_camo4"
        | "wpn_lmg_hamr_parts" => (false, Vec4::new(2.64, 2.62, 0.0, 0.5)),
        "wpn_lmg_hamr_camo1" | "wpn_lmg_hamr_strap" => (true, Vec4::new(2.38, 2.16, 0.0, 1.0)),
        "wpn_pistol_kard" | "wpn_pistol_kard_camo1" => (false, Vec4::new(1.23, 2.2, 0.0, 1.0)),
        "wpn_pistol_kard_camo2" | "wpn_pistol_kard_camo3" => {
            (true, Vec4::new(2.09, 2.53, 0.0, 1.0))
        }
        "wpn_shotty_ksg_camo1" | "wpn_shotty_ksg_camo3" => (false, Vec4::new(1.07, 0.99, 0.0, 0.0)),
        "wpn_shotty_ksg_camo2" | "wpn_shotty_ksg_camo4" => (true, Vec4::new(5.961, 7.41, 0.0, 1.0)),
        "wpn_ar_m14" => (false, Vec4::new(1.56, 3.24, 0.0, 0.24)),
        "wpn_ar_m14_2" | "wpn_ar_m14_3" => (true, Vec4::new(6.12, 6.39, 0.0, 1.0)),
        "wpn_launch_m32" => (false, Vec4::new(2.21, 2.46, 0.0, 0.18)),
        "wpn_zmb_mc96_camo" | "attach_zmb_mc96_camo" => (false, Vec4::new(1.37, 1.0, 0.0, 0.25)),
        "wpn_zmb_mc96_camo2" | "attach_zmb_mc96_camo2" => (true, Vec4::new(5.55, 5.97, 0.0, 1.0)),
        "wpn_zmb_mg08_camo" | "wpn_zmb_mg08_mag_camo" => (false, Vec4::new(2.79, 2.96, 0.0, 0.17)),
        "wpn_zmb_mg08" | "wpn_zmb_mg08_mag" => (true, Vec4::new(10.0, 9.23, 0.0, 1.0)),
        "attach_optic_mms_camo1" => (true, Vec4::new(3.56, 7.3, 0.0, 1.0)),
        "wpn_smg_mp40_camo1" => (false, Vec4::new(2.71, 1.78, 0.0, 0.2)),
        "wpn_smg_mp40_camo2" => (true, Vec4::new(5.13, 5.12, 0.0, 1.0)),
        "wpn_smg_pdw57_camo1" | "wpn_smg_pdw57_camo3" | "wpn_smg_pdw57_camo4" => {
            (false, Vec4::new(0.74, 1.23, 0.0, 0.21))
        }
        "wpn_smg_pdw57_camo2" => (true, Vec4::new(9.6, 7.16, 0.0, 1.0)),
        "wpn_pistol_python" => (false, Vec4::new(1.0, 1.0, 0.0, 0.38)),
        "wpn_zmb_raygun_camo" => (false, Vec4::new(3.72, 0.94, 0.0, 1.0)),
        "wpn_zmb_raygun" => (true, Vec4::new(4.32, 4.09, 0.0, 1.0)),
        "wpn_zmb_raygun2_1_camo" => (false, Vec4::new(1.24, 1.35, 0.0, 1.0)),
        "attach_optic_reflex_camo1" => (false, Vec4::new(0.34, 0.6, 0.0, 1.0)),
        "wpn_ar_scarh_camo1" | "wpn_ar_scarh_camo4" => (false, Vec4::new(1.14, 1.54, 0.0, 0.13)),
        "wpn_ar_scarh_camo2" | "wpn_ar_scarh_camo3" => (true, Vec4::new(10.0, 8.0, 0.0, 1.0)),
        "wpn_smg_scorpion_camo1" => (false, Vec4::new(1.79, 2.0, 0.0, 0.1)),
        "wpn_smg_scorpion_camo3" | "wpn_smg_scorpion_camo4" | "wpn_smg_scorpion_camo2" => {
            (true, Vec4::new(5.8, 5.46, 0.0, 1.0))
        }
        "wpn_shotty_srm1216_camo1" | "wpn_shotty_srm1216_camo3" => {
            (false, Vec4::new(1.88, 2.38, 0.0, 0.0))
        }
        "wpn_shotty_srm1216_camo2" | "wpn_shotty_srm1216_camo4" => {
            (true, Vec4::new(5.52, 5.73, 0.0, 1.0))
        }
        "wpn_ar_stg44" => (false, Vec4::new(0.96, 2.17, 0.0, 0.0)),
        "wpn_ar_stg44_camo2" => (true, Vec4::new(6.06, 6.15, 0.0, 1.0)),
        "wpn_zmb_thompson" => (false, Vec4::new(0.68, 1.26, 0.0, 0.2)),
        "wpn_zmb_thompson_camo1" => (true, Vec4::new(9.01, 8.73, 0.0, 1.0)),
        "wpn_ar_type95" | "wpn_ar_type95_camo2" | "wpn_ar_type95_camo3" => {
            (false, Vec4::new(0.77, 1.21, 0.0, 0.13))
        }
        "wpn_ar_type95_camo1" => (true, Vec4::new(5.32, 5.75, 0.0, 1.0)),
        _ => return None,
    })
}

#[test]
fn unmodified_weapons_do_not_use_pack_materials() {
    assert!(parameters("unpainted").is_none());
    assert_eq!(
        parameters("mc/mtl_t6_wpn_ar_scarh_camo1"),
        Some((false, Vec4::new(1.14, 1.54, 0.0, 0.13)))
    );
}
