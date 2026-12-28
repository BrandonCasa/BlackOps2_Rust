import package::rendering::native_world::{
    unit_direction, sample_material, parallax_ray, layered_color, NativeWorldScene,
};
import package::rendering::native_gbuffer::{capture_diffuse, capture_emission};
import package::rendering::native_world_wallbuy::{NativeWorldParallaxLayer, native_world_parallax_uv};

struct NativeLavaConstants { layers: array<NativeWorldParallaxLayer, 3> }
struct NativeLavaVaryings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) fog_color: vec3<f32>,
    @location(1) eye_fog: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: vec3<f32>,
    @location(4) tangent_sign: vec4<f32>,
    @location(5) uv: vec2<f32>,
}

fn native_lava_fragment(input: NativeLavaVaryings, scene: NativeWorldScene,
    material: NativeLavaConstants, script_vector0: vec4<f32>,
    layer1_map: texture_2d<f32>, layer1_sampler: sampler,
    layer2_map: texture_2d<f32>, layer2_sampler: sampler,
    layer3_map: texture_2d<f32>, layer3_sampler: sampler) -> vec4<f32> {
    let normal = unit_direction(input.normal);
    let bitangent = fma(normal.yzx, input.tangent_sign.zxy,
        -(normal.zxy * input.tangent_sign.yzx)) * input.tangent_sign.w;
    let ray = parallax_ray(input.eye_fog.xyz, normal, input.tangent_sign.xyz, bitangent);
    let c = material.layers;
    let uv3 = native_world_parallax_uv(input.uv, ray, c[2].depth.x, c[2], scene.game_time.w);
    let uv2 = native_world_parallax_uv(input.uv, ray, c[1].depth.x, c[1], scene.game_time.w);
    let uv1 = native_world_parallax_uv(input.uv, ray, c[0].depth.x, c[0], scene.game_time.w);
    let layer3 = sample_material(scene.texture_mip_scale, layer3_map, layer3_sampler, uv3);
    let layer2 = sample_material(scene.texture_mip_scale, layer2_map, layer2_sampler, uv2);
    let layer1 = sample_material(scene.texture_mip_scale, layer1_map, layer1_sampler, uv1);
    let weights = (1.0 - saturate(script_vector0.xy))
        * vec2<f32>(c[0].scroll_alpha_hdr.z, c[1].scroll_alpha_hdr.z);
    let colored = layered_color(layer1, layer2, layer3, weights) * input.color.rgb;
    let amount = fma(script_vector0.x, -c[0].scroll_alpha_hdr.w, c[0].scroll_alpha_hdr.w);
    let emission = amount * colored;
    capture_diffuse(normal, colored * colored);
    capture_emission(emission);
    let delta = fma(emission, emission, -input.fog_color);
    let fogged = fma(vec3<f32>(input.eye_fog.w), delta, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), 1.0);
}
