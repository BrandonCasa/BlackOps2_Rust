import package::rendering::native_gbuffer::{NativeOutput, primary_output};
import package::rendering::native_world::{
    NativeWorldScene, NativeWorldObject, NativeWorldVertexInput,
};
import package::rendering::native_world_color_layers::{
    NativeWorldColorLayerVaryings, native_world_color_layer_vertex,
    native_world_color_multiply_fragment, native_world_color_blend_fragment,
    native_world_color_add_fragment,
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

struct VertexInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) packed_normal: vec4<f32>,
    @location(4) packed_tangent: vec4<f32>,
    @location(5) lightmap_uv: vec2<f32>,
    @location(6) layer_uv: vec2<f32>,
}

@vertex
fn vertex(input: VertexInput) -> NativeWorldColorLayerVaryings {
    let primary = NativeWorldVertexInput(input.position, input.color, input.uv,
        input.packed_normal.xyz, input.packed_tangent.xyz, input.lightmap_uv);
    return native_world_color_layer_vertex(primary, input.layer_uv, scene, object);
}

fn shade_multiply(input: NativeWorldColorLayerVaryings) -> vec4<f32> {
    return native_world_color_multiply_fragment(input, scene,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_color_map, layer_color_sampler, lightmap_secondary,
        lightmap_sampler, reflection_probe, reflection_sampler);
}

fn shade_blend(input: NativeWorldColorLayerVaryings) -> vec4<f32> {
    return native_world_color_blend_fragment(input, scene,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_color_map, layer_color_sampler, lightmap_secondary,
        lightmap_sampler, reflection_probe, reflection_sampler);
}

fn shade_add(input: NativeWorldColorLayerVaryings) -> vec4<f32> {
    return native_world_color_add_fragment(input, scene,
        color_map, color_sampler, normal_map, normal_sampler,
        layer_color_map, layer_color_sampler, lightmap_secondary,
        lightmap_sampler, reflection_probe, reflection_sampler);
}

@fragment
fn fragment_multiply(input: NativeWorldColorLayerVaryings) -> NativeOutput {
    return primary_output(shade_multiply(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}

@fragment
fn fragment_blend(input: NativeWorldColorLayerVaryings) -> NativeOutput {
    return primary_output(shade_blend(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}

@fragment
fn fragment_add(input: NativeWorldColorLayerVaryings) -> NativeOutput {
    return primary_output(shade_add(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}
