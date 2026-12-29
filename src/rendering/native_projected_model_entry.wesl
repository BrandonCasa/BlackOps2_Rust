import package::rendering::native_world::{unit_direction, sample_material};
import package::rendering::native_fx::NativeFxFrame;
import package::rendering::native_model::{NativeModelObject, NativeModelScene};
import package::rendering::native_model_draw::{NativeModelDrawMatrices, draw_transform};
import package::rendering::native_model_variants::native_model_atlas_irradiance;
@group(0) @binding(0) var<uniform> frame: NativeFxFrame;
@group(0) @binding(1) var float_z: texture_2d<f32>;
@group(0) @binding(2) var float_z_sampler: sampler;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
@group(1) @binding(2) var<uniform> matrices: NativeModelDrawMatrices;
@group(2) @binding(0) var color_map: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;
@group(3) @binding(0) var atlas: texture_3d<f32>;
@group(3) @binding(1) var atlas_sampler: sampler;
struct Input { @location(0) position: vec3<f32> }
struct Varyings { @builtin(position) position: vec4<f32>, @location(0) view_position: vec3<f32> }
@vertex fn vertex_projected(input: Input) -> Varyings {
    let p = vec4<f32>(input.position, 1.0);
    let world = draw_transform(p, object.world_rows);
    let clip = draw_transform(world, frame.scene.view_projection_rows);
    let view_position = draw_transform(p, matrices.world_view).xyz;
    return Varyings(clip, view_position);
}
fn shade_projected(input: Varyings) -> vec4<f32> {
    let depth_uv = input.position.xy * frame.render_target_size.zw;
    let stored_z = textureSampleLevel(float_z, float_z_sampler, depth_uv, 0.0).r;
    let depth = frame.z_near.x / max(abs(stored_z), 1e-8);
    let ray = input.view_position.xy / input.view_position.z;
    let view_position = vec4<f32>(depth * ray, depth, 1.0);
    let local = draw_transform(view_position, matrices.inverse_world_view).xyz;
    let uv = fma(local, vec3<f32>(0.5), vec3<f32>(0.5));
    let color = sample_material(frame.scene.texture_mip_scale, color_map, color_sampler, uv.yz);
    let alpha = (1.0 - abs(local.x)) * color.a;
    let raw_normal = vec3<f32>(object.world_rows[0].x, object.world_rows[1].x, object.world_rows[2].x);
    let normal = unit_direction(raw_normal);
    let lookup_scale = vec3<f32>(1.5) / vec3<f32>(textureDimensions(atlas));
    let scene = NativeModelScene(frame.scene, vec4<f32>(lookup_scale, 0.0), frame.render_target_size);
    let irradiance = native_model_atlas_irradiance(normal, object.grid_lighting_coords_and_vis.xyz, scene, atlas, atlas_sampler);
    if any(abs(local) > vec3<f32>(1.0)) || !(alpha > 0.0) { discard; }
    let linear = ((color.rgb * color.rgb) * irradiance) * frame.scene.hdr_control0.x;
    return vec4<f32>(sqrt(linear * 32.0), alpha);
}
@fragment fn fragment_projected(input: Varyings) -> @location(0) vec4<f32> { return shade_projected(input); }
