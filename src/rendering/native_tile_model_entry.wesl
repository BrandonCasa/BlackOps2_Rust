import package::rendering::native_world::{unit_direction, sample_material, surface_probe};
import package::rendering::native_gbuffer::{
    NativeOutput, native_output, capture_diffuse, guide_roughness,
};
import package::rendering::native_brdf::direct_specular;
import package::rendering::native_model::{NativeModelScene, NativeModelObject, NativeModelVertexInput};
import package::rendering::native_scripted_model::{
    NativeModelScriptedScene, native_lit_view, native_scripted_model_vertex_lighting,
    native_scripted_bitangent,
};
import package::rendering::native_model_variants::{native_model_atlas_irradiance};

struct NativeModelTileConstants {
    scales: vec4<f32>,
    heights_ao: vec4<f32>, // micro1, macro, AO adjustment, micro2.
    reflection: vec4<f32>,
}
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(0) @binding(1) var<uniform> view: NativeModelScriptedScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
@group(2) @binding(0) var macro_mix: texture_2d<f32>;
@group(2) @binding(1) var macro_mix_sampler: sampler;
@group(2) @binding(2) var macro_normal: texture_2d<f32>;
@group(2) @binding(3) var macro_normal_sampler: sampler;
@group(2) @binding(4) var micro_normal1: texture_2d<f32>;
@group(2) @binding(5) var micro_normal1_sampler: sampler;
@group(2) @binding(6) var micro_normal2: texture_2d<f32>;
@group(2) @binding(7) var micro_normal2_sampler: sampler;
@group(2) @binding(8) var micro_color1: texture_2d<f32>;
@group(2) @binding(9) var micro_color1_sampler: sampler;
@group(2) @binding(10) var micro_color2: texture_2d<f32>;
@group(2) @binding(11) var micro_color2_sampler: sampler;
@group(2) @binding(12) var micro_specular1: texture_2d<f32>;
@group(2) @binding(13) var micro_specular1_sampler: sampler;
@group(2) @binding(14) var micro_specular2: texture_2d<f32>;
@group(2) @binding(15) var micro_specular2_sampler: sampler;
@group(2) @binding(16) var probe: texture_cube<f32>;
@group(2) @binding(17) var probe_sampler: sampler;
@group(2) @binding(18) var<uniform> material: NativeModelTileConstants;
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;

struct VertexInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) packed_normal: vec4<f32>,
    @location(4) packed_tangent: vec4<f32>,
}
struct VertexLitInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) packed_normal: vec4<f32>,
    @location(4) packed_tangent: vec4<f32>,
    @location(5) lighting: vec4<f32>,
}
struct Varyings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) fog_color: vec3<f32>,
    @location(1) eye_fog: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: vec3<f32>,
    @location(4) tangent_sign: vec4<f32>,
    @location(5) uv: vec2<f32>,
    @location(6) grid_coords_and_vis: vec4<f32>,
    @location(7) reflection_correction: vec3<f32>,
    @location(8) grid_correction: vec3<f32>,
    @location(9) micro_uv: vec4<f32>,
}
fn tile_vertex(input: NativeModelVertexInput, lighting: vec4<f32>, baked: bool) -> Varyings {
    let result = native_scripted_model_vertex_lighting(input, scene, object, lighting, baked);
    return Varyings(result.clip_position, result.fog_color, result.eye_fog, result.color,
        result.normal, result.tangent_sign, result.uv, result.grid_coords_and_vis,
        result.reflection_correction, result.grid_correction, input.uv.xyxy * material.scales);
}
@vertex
fn vertex_scripted(input: VertexInput) -> Varyings {
    return tile_vertex(NativeModelVertexInput(input.position, input.color, input.uv,
        input.packed_normal.xyz, input.packed_tangent.xyz), vec4<f32>(0.0), false);
}
@vertex
fn vertex_scripted_mlv(input: VertexLitInput) -> Varyings {
    return tile_vertex(NativeModelVertexInput(input.position, input.color, input.uv,
        input.packed_normal.xyz, input.packed_tangent.xyz), input.lighting, true);
}
struct TileSurface {
    normal: vec3<f32>,
    color_squared: vec3<f32>,
    layer_weight: f32,
    ao: f32,
}
fn tile_surface(input: Varyings) -> TileSurface {
    let macro_sample = sample_material(scene.world.texture_mip_scale, macro_mix, macro_mix_sampler, input.uv);
    let weight = macro_sample.g * macro_sample.g;
    let ao = clamp(fma(macro_sample.r, macro_sample.r, material.heights_ao.z), 0.0, 1.0);
    let normal_scale = vec2<f32>(4.015748023986816);
    let normal_bias = vec2<f32>(-2.0157480239868164);
    let macro_slope = fma(sample_material(scene.world.texture_mip_scale, macro_normal, macro_normal_sampler, input.uv).xy, normal_scale, normal_bias);
    let slope1 = fma(sample_material(scene.world.texture_mip_scale, micro_normal1, micro_normal1_sampler, input.micro_uv.xy).xy, normal_scale, normal_bias);
    let slope2 = fma(sample_material(scene.world.texture_mip_scale, micro_normal2, micro_normal2_sampler, input.micro_uv.zw).xy, normal_scale, normal_bias);
    let weight1 = fma(-macro_sample.g, macro_sample.g, 1.0) * material.heights_ao.x;
    let slope = fma(vec2<f32>(material.heights_ao.y), macro_slope,
        fma(vec2<f32>(weight1), slope1, slope2 * (weight * material.heights_ao.w)));
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let displaced = fma(vec3<f32>(slope.y), bitangent,
        fma(vec3<f32>(slope.x), input.tangent_sign.xyz, geometric));
    let normal = unit_direction(displaced);
    let color1 = sample_material(scene.world.texture_mip_scale, micro_color1, micro_color1_sampler, input.micro_uv.xy).rgb;
    let color2 = sample_material(scene.world.texture_mip_scale, micro_color2, micro_color2_sampler, input.micro_uv.zw).rgb;
    let colored = fma(vec3<f32>(weight), color2 - color1, color1) * input.color.rgb;
    capture_diffuse(normal, colored * colored);
    return TileSurface(normal, colored * colored, weight, ao);
}
fn tile_diffuse_light(input: Varyings, surface: TileSurface, lighting: NativeModelScriptedScene) -> vec3<f32> {
    let atlas = native_model_atlas_irradiance(surface.normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler);
    let ambient = ((atlas * surface.ao) * input.grid_correction) * 32.0;
    let ndotl = clamp(dot(lighting.sun_position.xyz, surface.normal), 0.0, 1.0);
    let sun = input.grid_coords_and_vis.w * lighting.sun_diffuse.rgb;
    return fma(vec3<f32>(ndotl), sun, ambient);
}
fn tile_specular(input: Varyings, surface: TileSurface, lighting: NativeModelScriptedScene) -> vec3<f32> {
    let sample1 = sample_material(scene.world.texture_mip_scale, micro_specular1, micro_specular1_sampler, input.micro_uv.xy);
    let sample2 = sample_material(scene.world.texture_mip_scale, micro_specular2, micro_specular2_sampler, input.micro_uv.zw);
    let specular = fma(vec4<f32>(surface.layer_weight), sample2 - sample1, sample1);
    let gloss = specular.r;
    let f0 = specular.gba * specular.gba;
    let reflected = surface_probe(input.eye_fog.xyz, surface.normal, gloss, f0, probe, probe_sampler);
    var light = reflected * (input.reflection_correction * material.reflection.x);
    @if(!HYBRID && !TRACED_MATERIAL) {
        let v = -unit_direction(input.eye_fog.xyz);
        let l = lighting.sun_position.xyz;
        let sun = lighting.sun_diffuse.rgb * (input.grid_coords_and_vis.w * saturate(dot(surface.normal, l)));
        light += sun * direct_specular(surface.normal, v, l, guide_roughness, f0);
    }
    return surface.ao * light;
}
fn shade_diffuse(input: Varyings) -> vec4<f32> {
    let surface = tile_surface(input);
    let lighting = native_lit_view(view, object.primary, input.eye_fog.xyz);
    let delta = fma(surface.color_squared, tile_diffuse_light(input, surface, lighting), -input.fog_color);
    let fogged = fma(vec3<f32>(input.eye_fog.w), delta, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), 1.0);
}
fn shade_specular(input: Varyings) -> vec4<f32> {
    let surface = tile_surface(input);
    let lighting = native_lit_view(view, object.primary, input.eye_fog.xyz);
    let lit = fma(surface.color_squared, tile_diffuse_light(input, surface, lighting), tile_specular(input, surface, lighting));
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), 1.0);
}
@fragment
fn fragment_diffuse(input: Varyings) -> NativeOutput { return native_output(shade_diffuse(input)); }
@fragment
fn fragment_specular(input: Varyings) -> NativeOutput { return native_output(shade_specular(input)); }
