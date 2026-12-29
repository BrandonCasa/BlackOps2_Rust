import package::rendering::native_gbuffer::{NativeOutput, native_output};
import package::rendering::native_world::{NativeWorldScene, NativeWorldObject, NativeWorldVertexInput};
import package::rendering::native_world_ember::{NativeEmberMaterial,
    NativeEmberVaryings, native_ember_vertex, native_ember_fragment};

@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
@group(2) @binding(0) var diffuse_map: texture_2d<f32>;
@group(2) @binding(1) var diffuse_sampler: sampler;
@group(2) @binding(2) var normal_map: texture_2d<f32>;
@group(2) @binding(3) var normal_sampler: sampler;
@group(2) @binding(4) var lightmap: texture_2d<f32>;
@group(2) @binding(5) var lightmap_sampler: sampler;
@group(2) @binding(6) var probe: texture_cube<f32>;
@group(2) @binding(7) var probe_sampler: sampler;
@group(2) @binding(8) var super_map: texture_2d<f32>;
@group(2) @binding(9) var super_sampler: sampler;
@group(2) @binding(10) var ember_map: texture_2d<f32>;
@group(2) @binding(11) var ember_sampler: sampler;
@group(2) @binding(12) var<uniform> material: NativeEmberMaterial;

struct Input {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) lightmap_uv: vec2<f32>,
}
@vertex
fn vertex(input: Input) -> NativeEmberVaryings {
    return native_ember_vertex(NativeWorldVertexInput(input.position, input.color,
        input.uv, input.normal.xyz, input.tangent.xyz, input.lightmap_uv), scene, object, material);
}
fn shade(input: NativeEmberVaryings) -> vec4<f32> {
    return native_ember_fragment(input, scene, material,
        diffuse_map, diffuse_sampler, normal_map, normal_sampler, lightmap, lightmap_sampler,
        probe, probe_sampler, super_map, super_sampler, ember_map, ember_sampler);
}
@fragment
fn fragment(input: NativeEmberVaryings) -> NativeOutput { return native_output(shade(input)); }
