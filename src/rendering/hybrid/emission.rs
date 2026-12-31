//! Integrate live emissive materials independently of TLAS participation.
//! A translucent portal, for example, emits light but must not stop rays.
mod gpu;
pub(in crate::rendering) use gpu::Radiance;

use super::{Fixture, Light, materials::MaterialKey};
use crate::{
    presentation::cues::CueParameters,
    rendering::{
        animated_models::AnimatedModel,
        material::MaterialTexture,
        native::{
            NativeUnlitProgram, NativeWorldGeometry, NativeWorldMaterial, NativeWorldScene,
            NativeWorldSurface,
        },
        native_map,
        native_model::{
            EmissiveProgram, ModelGeometry, NativeEffectModelProgram, NativeModelMaterial,
            NativeModelSurface, NativeModelUnlitProgram,
        },
    },
};
use bevy::{
    camera::{primitives::Aabb, visibility::RenderLayers},
    platform::collections::HashMap,
    prelude::*,
    render::{Extract, ExtractSchedule, RenderApp, render_asset::RenderAssets, texture::GpuImage},
};

#[derive(SystemSet, Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct ExtractEmission;

pub(super) fn install(app: &mut App) {
    app.add_systems(Last, bind.run_if(super::enabled));
    let render = app.sub_app_mut(RenderApp);
    render.init_resource::<Sources>().add_systems(
        ExtractSchedule,
        extract
            .in_set(ExtractEmission)
            .after(crate::rendering::extract_graphics)
            .run_if(super::enabled),
    );
    gpu::install(render);
}

// A material and its local extent together identify the surface contributing
// to a ray hit. Store the tag in the unused high bits of the alpha cutoff.
pub(super) fn tag(key: MaterialKey) -> u32 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    (hash.finish() as u32 & 0x00ff_ffff).max(1)
}

#[cfg(feature = "dev-tools")]
#[derive(Default, serde::Serialize)]
pub(super) struct Stats {
    enabled: bool,
    lights: usize,
    materials: usize,
    animated: usize,
    integrated: u64,
}

#[cfg(feature = "dev-tools")]
fn record(sources: &Sources, updated: usize) {
    let mut state = super::TRACES.lock().unwrap();
    let stats = &mut state.emissive_lights;
    stats.enabled = sources.enabled;
    stats.lights = sources.lights.len();
    stats.materials = sources.recipes.len();
    stats.animated = sources
        .recipes
        .iter()
        .filter(|(m, _)| m.program.animated())
        .count();
    stats.integrated += updated as u64;
}

fn enabled() -> bool {
    crate::rendering::live_graphics().emissive_lights
        && crate::rendering::RenderFeature::EmissiveLights.enabled()
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Program {
    Color,
    Masked,
    Flicker,
    Crystal,
    Plinth,
    Ember,
    Lava,
    ScriptedGlow,
    ScriptMulti,
    Neon,
    Flipbook,
    SingleLayer,
    Orb,
    Portal,
    Sphere,
    Disc,
    Scroll,
    Tendril,
    Staff,
    CharacterEmber,
    CharacterReveal,
    Fritz,
    Eyes,
}

impl Program {
    fn animated(self) -> bool {
        !matches!(
            self,
            Self::Color | Self::Masked | Self::ScriptedGlow | Self::ScriptMulti | Self::Eyes
        )
    }
}

#[derive(Clone, Copy)]
pub(in crate::rendering) struct Material {
    program: Program,
    layers: [AssetId<Image>; 3],
    source: [Vec4; 11],
    staff_off: Option<AssetId<Image>>,
}

impl Material {
    fn at_cues(mut self, cues: &[Vec4; 4]) -> Self {
        if self.program == Program::Eyes {
            self.source[0].x = cues[2].y;
        }
        if let Some(off) = self.staff_off {
            if cues[1].y >= self.source[10].w {
                self.source[9].z = self.source[10].x;
            } else {
                self.layers[2] = off;
            }
        }
        self
    }

    fn single(texture: &MaterialTexture, scale: f32, masked: bool) -> Self {
        let mut source = [Vec4::ZERO; 11];
        source[0].x = scale;
        Self {
            program: if masked {
                Program::Masked
            } else {
                Program::Color
            },
            layers: [texture.0.id(); 3],
            source,
            staff_off: None,
        }
    }

    fn layers(layers: &[MaterialTexture; 3], source: [Vec4; 11], program: Program) -> Self {
        Self {
            program,
            layers: std::array::from_fn(|i| layers[i].0.id()),
            source,
            staff_off: None,
        }
    }

    /// Translated map programs keep their semantic names at load time only.
    /// Select actual glow images here, before probes and feedback textures can
    /// be mistaken for color. A material's draw bucket alone is insufficient
    /// since it also contains multiply decals, objective markers and clouds.
    pub(in crate::rendering) fn mapped(
        family: &str,
        program: &native_map::Program,
        textures: &[MaterialTexture],
        constants: &native_map::Constants,
    ) -> Option<Box<Self>> {
        let texture = |name: &str| {
            let index = program
                .textures
                .iter()
                .position(|s| s.eq_ignore_ascii_case(name))?;
            textures.get(index)
        };
        let value = |name: &str| {
            program
                .constants
                .iter()
                .zip(constants.values)
                .find_map(|(register, value)| {
                    let field = register.iter().find(|b| b.name == name)?;
                    field.scalar(value)
                })
        };
        let gain = value("hdrAmount").unwrap_or(1.).max(0.);
        let material = if let Some(glow) = texture("emissiveMap").or_else(|| texture("glowMap")) {
            Self::single(glow, gain, true)
        } else if family.contains("_neon_sign_") {
            let mut result = Self::single(texture("colorMap")?, gain, false);
            result.program = Program::Neon;
            result.source[1] = Vec4::new(
                value("Flicker_Min")?,
                value("Flicker_Max")?,
                value("Flicker_Speed")?,
                value("Flicker_Seed")?,
            );
            result
        } else if family.contains("_animated_unlit_") {
            let mut result = Self::single(texture("colorMap")?, gain, false);
            result.program = Program::Flipbook;
            result.source[1] = constants.values[0];
            result.source[2].x = value("Padding")?;
            result
        } else if family.contains("_unlit_3layer_") {
            let source = std::array::from_fn(|i| constants.values[i]);
            Self::layers(
                &[
                    texture("Layer1Map")?.clone(),
                    texture("Layer2Map")?.clone(),
                    texture("Layer3Map")?.clone(),
                ],
                source,
                Program::Crystal,
            )
        } else if family.contains("_unlit_1layer_") {
            let mut result = Self::single(texture("Layer1Map")?, gain, false);
            result.program = Program::SingleLayer;
            result.source[..3].copy_from_slice(&constants.values[..3]);
            result.source[1].z = 1.;
            result.source[1].w = gain;
            result
        } else if family.contains("_model_unlit_screen_") {
            Self::single(texture("colorMap")?, gain, false)
        } else if family.contains("_unlit_alphatest_") || family.contains("_unlit_add_") {
            Self::single(
                texture("colorMap")?,
                value("scaleRGB")?.max(0.).sqrt(),
                true,
            )
        } else {
            return None;
        };
        Some(Box::new(material))
    }

    fn world(material: &NativeWorldMaterial) -> Option<Self> {
        use NativeWorldMaterial::*;
        Some(match material {
            Map(map) => *map.emission.as_deref()?,
            Ember {
                super_map,
                ember_map,
                constants,
                ..
            } => {
                let mut result = Self::single(ember_map, 6., false);
                result.program = Program::Ember;
                result.layers[1] = super_map.0.id();
                result.source[0] = constants.scale_direction_max;
                result.source[1] = constants.min_seed;
                result
            }
            Lava { layers, constants } => {
                let [a, b, c] = constants.layers;
                let mut source = [Vec4::ZERO; 11];
                for (i, layer) in [a, b, c].into_iter().enumerate() {
                    source[3 * i] = layer.scale_offset;
                    source[3 * i + 1] = layer.scroll_alpha_hdr;
                    source[3 * i + 2] = layer.rotation_origin;
                }
                Self::layers(layers, source, Program::Lava)
            }
            Unlit {
                program: NativeUnlitProgram::Add,
                color_map,
                scale_rgb,
            } => Self::single(
                color_map,
                scale_rgb.map_or(1., |s| s.x.max(0.).sqrt()),
                false,
            ),
            _ => return None,
        })
    }

    fn model(material: &NativeModelMaterial) -> Option<Self> {
        use NativeModelMaterial::*;
        Some(match material {
            Map(map) => *map.emission.as_deref()?,
            SingleLayer {
                layer, constants, ..
            } => {
                let mut result = Self::single(layer, 1., false);
                result.program = Program::SingleLayer;
                result.source[..4].copy_from_slice(&constants.source);
                result
            }
            Staff3Layer {
                textures,
                constants,
                off,
                emission_on,
            } => {
                let mut result = Self::layers(&textures.layers, constants.source, Program::Staff);
                result.staff_off = Some(off.0.id());
                result.source[10].x = emission_on.x;
                result
            }
            Crystal3Layer {
                textures,
                constants,
                ..
            } => Self::layers(&textures.layers, constants.source, Program::Crystal),
            Feather3Layer { layers, constants } => {
                Self::layers(layers, constants.source, Program::Plinth)
            }
            Unlit3Layer {
                layers, constants, ..
            } => Self::layers(layers, constants.source, Program::Crystal),
            Flicker {
                flicker_map,
                emissive_map,
                constants,
                ..
            } => {
                let mut result = Self::single(emissive_map, constants.controls.x, true);
                result.layers[1] = flicker_map.0.id();
                result.program = Program::Flicker;
                result.source[0] = constants.controls;
                result.source[1] = constants.map_column;
                result
            }
            PhongEmissive {
                program,
                glow_map,
                constants,
                ..
            } => {
                let mut result = Self::single(glow_map, constants.controls.z, true);
                match program {
                    EmissiveProgram::ScriptedGlow => result.program = Program::ScriptedGlow,
                    EmissiveProgram::ScriptMulti { .. } => {
                        result.program = Program::ScriptMulti;
                        result.source[0].w = constants.controls.w;
                    }
                    _ => {}
                }
                result
            }
            SourceCharacter {
                base,
                emission,
                mask,
                reveal,
                program,
                constants,
                ..
            } => {
                use crate::rendering::native_model::SourceCharacterProgram::*;
                let source = constants.source;
                let texture = |layer: &Option<MaterialTexture>| Some(layer.as_ref()?.0.id());
                let diffuse = base.color_map.0.id();
                let (program, middle, back) = match program {
                    SkinEmissive | ClothEmissive => {
                        return Some(Self::single(emission.as_ref()?, source[0].w, true));
                    }
                    Glass => return Some(Self::single(&base.color_map, source[0].w, true)),
                    Ember => (Program::CharacterEmber, texture(mask)?, texture(reveal)?),
                    RevealEmissive { .. } => (Program::CharacterReveal, diffuse, texture(mask)?),
                    Fritz { .. } => (Program::Fritz, diffuse, texture(reveal)?),
                    Hair | Skin { .. } => return None,
                };
                let mut result = Self::single(emission.as_ref()?, 1., false);
                result.program = program;
                result.layers[1] = middle;
                result.layers[2] = back;
                result.source[..source.len()].copy_from_slice(&source);
                result
            }
            Unlit {
                base,
                program: NativeModelUnlitProgram::Add,
                scale_rgb,
            } => Self::single(base, scale_rgb.x.max(0.).sqrt(), false),
            ZombieEyes(texture) => {
                let mut result = Self::single(texture, 0., false);
                result.program = Program::Eyes;
                result
            }
            Effect {
                program,
                textures,
                constants,
                ..
            } => {
                use NativeEffectModelProgram::*;
                let (program, layers) = match program {
                    Portal => (Program::Portal, [0, 2, 3]),
                    ElectricDisc => (Program::Disc, [3, 4, 1]),
                    ElectricSphere | ElectricSphereAlpha => (Program::Sphere, [0, 1, 2]),
                    OrbScroll => (Program::Orb, [0, 1, 0]),
                    ScrollingFeather | ScrollingFalloff => (Program::Scroll, [0, 0, 0]),
                    Tendril => (Program::Tendril, [0, 1, 2]),
                    _ => return None,
                };
                let mut result = Self::single(textures.first()?, 1., false);
                for (id, slot) in result.layers.iter_mut().zip(layers) {
                    *id = textures.get(slot)?.0.id();
                }
                result.program = program;
                result.source.copy_from_slice(&constants.source[..11]);
                result
            }
            _ => return None,
        })
    }
}

#[derive(Component)]
struct Emitter {
    key: MaterialKey,
    owner: Entity,
    bounds: Aabb,
    material: Material,
}

// The draw's AABB can enclose the whole soldier or building. Restrict the
// light to the indexed material surface while source vertices are resident.
fn bounds(
    vertices: &[u8],
    indices: &[u8],
    start: u64,
    first: u32,
    count: u32,
    stride: usize,
) -> Option<Aabb> {
    let indices = indices.get(first as usize * 2..first.checked_add(count)? as usize * 2)?;
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for word in indices.chunks_exact(2) {
        let index = u16::from_le_bytes([word[0], word[1]]) as usize;
        let offset = (start as usize).checked_add(index.checked_mul(stride)?)?;
        let pos = vertices.get(offset..offset.checked_add(12)?)?;
        let p = Vec3::from_array(std::array::from_fn(|i| {
            f32::from_le_bytes(pos[i * 4..i * 4 + 4].try_into().unwrap())
        }));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo.is_finite() && hi.is_finite()).then(|| Aabb::from_min_max(lo, hi))
}

fn bind(
    mut commands: Commands,
    world: Res<Assets<NativeWorldMaterial>>,
    models: Res<Assets<NativeModelMaterial>>,
    vertices: Res<Assets<NativeWorldGeometry>>,
    actors: Res<Assets<AnimatedModel>>,
    bsp: Query<(Entity, &NativeWorldSurface, &Aabb), Changed<NativeWorldSurface>>,
    surfaces: Query<
        (
            Entity,
            &NativeModelSurface,
            &Aabb,
            Option<&RenderLayers>,
            Has<Emitter>,
        ),
        Changed<NativeModelSurface>,
    >,
    fixtures: Query<(), With<Fixture>>,
) {
    for (entity, surface, aabb) in &bsp {
        if let Some(material) = world.get(&surface.material).and_then(Material::world) {
            commands.entity(entity).insert(Emitter {
                owner: entity,
                key: MaterialKey::World(surface.material.id(), surface.state.alpha_cutoff),
                bounds: *aabb,
                material,
            });
        }
    }
    for (entity, surface, aabb, layers, emitting) in &surfaces {
        let material = (surface.index_count > 0
            && !layers.is_some_and(|layers| layers.intersects(&RenderLayers::layer(1)))
            && !fixtures.contains(surface.placement))
        .then(|| models.get(&surface.material).and_then(Material::model))
        .flatten();
        let Some(material) = material else {
            if emitting {
                commands.entity(entity).remove::<Emitter>();
            }
            continue;
        };
        let shape = match &surface.geometry {
            ModelGeometry::Static(handle) => vertices.get(handle).and_then(|v| {
                bounds(
                    &v.primary,
                    &v.indices,
                    surface.primary_byte_offset,
                    surface.first_index,
                    surface.index_count,
                    v.vertex_stride as usize,
                )
            }),
            ModelGeometry::Animated {
                model,
                lod,
                surface,
                ..
            } => actors.get(model).and_then(|v| {
                let part = v.definition.lods.get(*lod)?.surfaces.get(*surface)?;
                bounds(
                    &v.vertices,
                    &v.indices,
                    part.vertex_byte_offset,
                    part.first_index,
                    part.tri_count * 3,
                    32,
                )
            }),
        };
        commands.entity(entity).insert(Emitter {
            owner: surface.placement,
            key: MaterialKey::Model(surface.material.id(), surface.state.alpha_cutoff),
            bounds: shape.unwrap_or(*aabb),
            material,
        });
    }
}

impl Emitter {
    fn light(&self, pose: &GlobalTransform, slot: u32) -> Option<Light> {
        let center = pose.transform_point(self.bounds.center.into());
        let mut extents = (Vec3::from(self.bounds.half_extents) * pose.scale().abs()).to_array();
        extents.sort_unstable_by(f32::total_cmp);
        // Match a disc to the broadest emitting cross section. The enclosing
        // thickness stops visibility rays just before the lamp's own geometry.
        let radius = (extents[1] * extents[2]).sqrt().min(1.5);
        if !center.is_finite() || !radius.is_finite() || radius < 0.005 {
            return None;
        }
        Some(Light {
            position_radius: center.extend((radius * 10.).clamp(0.4, 12.)),
            // A cone cosine below -1 identifies a textured area emitter.
            direction_outer: Vec4::new(0., 0., 0., -2.),
            projector: Vec4::X * tag(self.key) as f32,
            rgb_inner: Vec4::W * slot as f32,
            shell: extents[0].min(radius) + 0.004,
            emitter_radius: radius,
            ..default()
        })
    }
}

#[derive(Resource, Default)]
pub(super) struct Sources {
    pub enabled: bool,
    pub lights: Vec<Light>,
    recipes: Vec<(Material, [Vec4; 4])>,
    seconds: f32,
}

fn extract(
    mut sources: ResMut<Sources>,
    surfaces: Extract<Query<(&Emitter, &GlobalTransform, &InheritedVisibility)>>,
    scripts: Extract<Query<&CueParameters>>,
    scenes: Extract<Query<&NativeWorldScene>>,
    images: Res<RenderAssets<GpuImage>>,
    mut slots: Local<HashMap<(MaterialKey, [[u32; 4]; 4]), u32>>,
) {
    slots.clear();
    sources.lights.clear();
    sources.recipes.clear();
    sources.enabled = enabled();
    if !sources.enabled {
        return;
    }
    let Ok(scene) = scenes.single() else {
        return;
    };
    sources.seconds = scene.game_time.w;
    for (emitter, pose, visible) in &surfaces {
        if !visible.get() {
            continue;
        }
        let cues = scripts
            .get(emitter.owner)
            .map_or([Vec4::ZERO; 4], |c| c.vectors);
        let material = emitter.material.at_cues(&cues);
        if !material.layers.iter().all(|id| images.get(*id).is_some()) {
            continue;
        }
        let key = (emitter.key, cues.map(|v| v.to_array().map(f32::to_bits)));
        if sources.recipes.len() >= 256 * 256 && !slots.contains_key(&key) {
            continue;
        }
        let slot = *slots.entry(key).or_insert_with(|| {
            let slot = sources.recipes.len() as u32;
            sources.recipes.push((material, cues));
            slot
        });
        if let Some(light) = emitter.light(pose, slot) {
            sources.lights.push(light);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::native_model::NativeModelParallaxConstants;

    #[test]
    fn light_fits_one_indexed_surface_in_world_meters() {
        let mut vertices = vec![0; 32];
        for point in [
            [900_f32, 400., 0.],
            [0., 0., 0.],
            [4., 0., 0.],
            [0., 1., 0.],
        ] {
            vertices.extend(point.into_iter().flat_map(f32::to_le_bytes));
            vertices.extend([0; 20]);
        }
        let indices: Vec<_> = [0u16, 1, 2, 3]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        let surface = bounds(&vertices, &indices, 32, 1, 3, 32).unwrap();
        assert!(bounds(&vertices, &indices, 32, 1, 4, 32).is_none());
        assert!(bounds(&vertices, &indices, 64, 1, 3, 32).is_none());
        let emitter = Emitter {
            key: MaterialKey::Model(default(), 1),
            material: Material::single(&default(), 1., false),
            owner: Entity::PLACEHOLDER,
            bounds: surface,
        };
        let pose = GlobalTransform::from(
            Transform::from_xyz(270., -10., 193.).with_scale(Vec3::splat(0.25)),
        );
        let light = emitter.light(&pose, 261).unwrap();
        assert_eq!(light.position_radius, Vec4::new(270.5, -9.875, 193., 2.5));
        assert_eq!(light.emitter_radius, 0.25);
        assert_eq!(light.shell, 0.004);
        assert_eq!(light.rgb_inner.w, 261.);
        assert!(light.direction_outer.w < -1.);
        assert_eq!(light.projector.x as u32, tag(emitter.key));
        assert!(
            emitter
                .light(&GlobalTransform::from_scale(Vec3::ZERO), 0)
                .is_none()
        );
    }

    #[test]
    fn additive_world_and_translucent_plinth_keep_distinct_power_and_clock() {
        let world = NativeWorldMaterial::Unlit {
            program: NativeUnlitProgram::Add,
            color_map: default(),
            scale_rgb: Some(Vec4::splat(9.)),
        };
        let lamp = Material::world(&world).unwrap();
        assert!(!lamp.program.animated());
        assert_eq!(lamp.source[0].x, 3.);
        let mut source = [Vec4::ZERO; 11];
        source[1].x = 0.4;
        source[9].y = 4.;
        let plinth = NativeModelMaterial::Feather3Layer {
            layers: default(),
            constants: NativeModelParallaxConstants { source },
        };
        let glow = Material::model(&plinth).unwrap();
        assert!(glow.program == Program::Plinth && glow.program.animated());
        assert_eq!(glow.source, source);
    }

    #[test]
    fn animated_characters_keep_their_own_texture_roles_and_script_controls() {
        use crate::rendering::native_model::{
            NativeModelTextures, NativeSourceCharacterConstants, SourceCharacterProgram,
        };
        let mut images = Assets::<Image>::default();
        let [glow, diffuse, mask, reveal] = std::array::from_fn(|_| images.add(Image::default()));
        let mut source = [Vec4::ZERO; 5];
        source[4].x = 1.2;
        let model = |program| NativeModelMaterial::SourceCharacter {
            base: NativeModelTextures {
                color_map: (diffuse.clone(), default()),
                normal_map: default(),
                reflection_probe: default(),
            },
            program,
            emission: Some((glow.clone(), default())),
            mask: Some((mask.clone(), default())),
            reveal: Some((reveal.clone(), default())),
            constants: NativeSourceCharacterConstants { source },
            specular: default(),
        };
        for (program, expected, middle, back) in [
            (
                SourceCharacterProgram::Ember,
                Program::CharacterEmber,
                mask.id(),
                reveal.id(),
            ),
            (
                SourceCharacterProgram::RevealEmissive { cutout: false },
                Program::CharacterReveal,
                diffuse.id(),
                mask.id(),
            ),
            (
                SourceCharacterProgram::Fritz { cutout: true },
                Program::Fritz,
                diffuse.id(),
                reveal.id(),
            ),
        ] {
            let lamp = Material::model(&model(program)).unwrap();
            assert!(lamp.program == expected && lamp.program.animated());
            assert_eq!(lamp.layers, [glow.id(), middle, back]);
            assert_eq!(lamp.source[4].x, 1.2);
        }
        let eyes = Material::model(&NativeModelMaterial::ZombieEyes((glow, default()))).unwrap();
        let mut cues = [Vec4::ZERO; 4];
        assert_eq!(eyes.at_cues(&cues).source[0].x, 0.);
        cues[2].y = 3.;
        assert_eq!(eyes.at_cues(&cues).source[0].x, 3.);
    }

    #[test]
    fn script_charge_switches_both_staff_texture_and_power() {
        let mut images = Assets::<Image>::default();
        let crystal = images.add(Image::default());
        let off = images.add(Image::default());
        let mut material = Material::single(&(crystal.clone(), default()), 1., true);
        material.program = Program::Staff;
        material.source[9].z = 0.5;
        material.source[10] = Vec4::new(8., 0., 0., 0.7);
        material.staff_off = Some(off.id());
        let mut cues = [Vec4::ZERO; 4];
        let inactive = material.at_cues(&cues);
        assert_eq!(inactive.layers[2], off.id());
        assert_eq!(inactive.source[9].z, 0.5);
        cues[1].y = 0.7;
        let charged = material.at_cues(&cues);
        assert_eq!(charged.layers[2], crystal.id());
        assert_eq!(charged.source[9].z, 8.);
    }
}
