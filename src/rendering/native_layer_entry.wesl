import package::rendering::native_gbuffer::{NativeOutput, primary_output};
import package::rendering::native_world::{
    sample_material, NativeWorldScene, NativeWorldObject, NativeWorldVertexInput,
};
import package::rendering::native_world_layers::{
    NativeWorldLayerVaryings, NativeWorldRevealMaterial,
    native_world_layer_vertex, native_world_layer_fragment,
    native_world_reveal_layer_fragment,
    native_world_specular_layer_fragment, native_world_layer_reveal_weight,
};

@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
@group(2) @binding(0) var color_map: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;
@group(2) @binding(2) var normal_map: texture_2d<f32>;
@group(2) @binding(3) var normal_sampler: sampler;
@group(2) @binding(4) var lightmap_secondary: texture_2d<f32>;
@group(2) @binding(5) var lightmap_sampler: sampler;
@group(2) @binding(6) var reflection_probe: texture_cube<f32>;
@group(2) @binding(7) var reflection_sampler: sampler;
@group(2) @binding(8) var layer_color_map: texture_2d<f32>;
@group(2) @binding(9) var layer_color_sampler: sampler;
@group(2) @binding(10) var layer_normal_map: texture_2d<f32>;
@group(2) @binding(11) var layer_normal_sampler: sampler;
@group(2) @binding(12) var layer_specular_map: texture_2d<f32>;
@group(2) @binding(13) var layer_specular_sampler: sampler;
@group(2) @binding(14) var<uniform> reveal: NativeWorldRevealMaterial;

struct VertexInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) packed_normal: vec4<f32>,
    @location(4) packed_tangent: vec4<f32>,
    @location(5) lightmap_uv: vec2<f32>,
    @location(6) layer_uv: vec2<f32>,
    @location(7) normal_transform: vec4<f32>,
}

@vertex
fn vertex(input: VertexInput) -> NativeWorldLayerVaryings {
    let primary = NativeWorldVertexInput(input.position, input.color, input.uv,
        input.packed_normal.xyz, input.packed_tangent.xyz, input.lightmap_uv);
    return native_world_layer_vertex(primary, input.layer_uv,
        input.normal_transform, scene, object);
}

fn shade(input: NativeWorldLayerVaryings, hard_select: bool) -> vec4<f32> {
    return native_world_layer_fragment(input, scene, hard_select,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_color_map, layer_color_sampler, layer_normal_map, layer_normal_sampler,
        lightmap_secondary, lightmap_sampler, reflection_probe, reflection_sampler);
}

fn shade_reveal(input: NativeWorldLayerVaryings) -> vec4<f32> {
    return native_world_reveal_layer_fragment(input, scene, reveal,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_color_map, layer_color_sampler, layer_normal_map, layer_normal_sampler,
        lightmap_secondary, lightmap_sampler, reflection_probe, reflection_sampler);
}

fn shade_reveal_specular(input: NativeWorldLayerVaryings) -> vec4<f32> {
    let color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = native_world_layer_reveal_weight(input.blend_uv.y, color.a, reveal);
    return native_world_specular_layer_fragment(input, scene, color, weight,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_normal_map, layer_normal_sampler,
        layer_specular_map, layer_specular_sampler, lightmap_secondary, lightmap_sampler,
        reflection_probe, reflection_sampler);
}

fn shade_specular(input: NativeWorldLayerVaryings) -> vec4<f32> {
    let color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    return native_world_specular_layer_fragment(input, scene,
        color, color.a * input.blend_uv.y,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_normal_map, layer_normal_sampler,
        layer_specular_map, layer_specular_sampler, lightmap_secondary, lightmap_sampler,
        reflection_probe, reflection_sampler);
}

@fragment
fn fragment(input: NativeWorldLayerVaryings) -> NativeOutput {
    return primary_output(shade(input, false),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}

@fragment
fn fragment_reveal(input: NativeWorldLayerVaryings) -> NativeOutput {
    return primary_output(shade_reveal(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}

@fragment
fn fragment_reveal_specular(input: NativeWorldLayerVaryings) -> NativeOutput {
    return primary_output(shade_reveal_specular(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}

@fragment
fn fragment_specular(input: NativeWorldLayerVaryings) -> NativeOutput {
    return primary_output(shade_specular(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}

@fragment
fn fragment_selected(input: NativeWorldLayerVaryings) -> NativeOutput { return primary_output(shade(input, true),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x); }
