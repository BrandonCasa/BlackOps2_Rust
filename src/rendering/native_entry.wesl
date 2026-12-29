import package::rendering::native_gbuffer::{NativeOutput, primary_output};
import package::rendering::native_world::{
    NativeWorldScene, NativeWorldObject, NativeWorldVertexInput,
    NativeWorldVaryings, native_world_vertex, native_world_fragment,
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

struct VertexInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) packed_normal: vec4<f32>,
    @location(4) packed_tangent: vec4<f32>,
    @location(5) lightmap_uv: vec2<f32>,
}

@vertex
fn vertex(input: VertexInput) -> NativeWorldVaryings {
    let source = NativeWorldVertexInput(input.position, input.color, input.uv,
        input.packed_normal.xyz, input.packed_tangent.xyz, input.lightmap_uv);
    return native_world_vertex(source, scene, object);
}

fn shade(input: NativeWorldVaryings) -> vec4<f32> {
    return native_world_fragment(input, scene, color_map, color_sampler,
        normal_map, normal_sampler, lightmap_secondary, lightmap_sampler,
        reflection_probe, reflection_sampler);
}

@fragment
fn fragment(input: NativeWorldVaryings) -> NativeOutput {
    return primary_output(shade(input),
        object.primary, input.eye_to_vertex.xyz, input.normal_fog.w, 1.0, scene.hdr_control0.x);
}
