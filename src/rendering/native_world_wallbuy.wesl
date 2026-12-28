import package::rendering::native_world::{
    world_direction, sample_material, parallax_ray, layer_uv, NativeWorldScene, NativeWorldObject,
    native_world_unpack_direction,
};
import package::rendering::native_world_plain::{NativeWorldGeometricVertexInput,
    native_world_position_fog};

struct NativeWorldParallaxLayer {
    scale_offset: vec4<f32>,
    scroll_alpha_hdr: vec4<f32>,
    rotation_origin: vec4<f32>,
    depth: vec4<f32>,
}

struct NativeWallbuyInput {
    position: vec4<f32>,
    uv: vec2<f32>,
    packed_normal: vec3<f32>,
    packed_tangent: vec3<f32>,
}

struct NativeWallbuyVaryings {
    clip_position: vec4<f32>,
    uv: vec2<f32>,
    fog_transmittance: f32,
    fog_color: vec3<f32>,
}

fn native_wallbuy_vertex(
    input: NativeWallbuyInput,
    scene: NativeWorldScene,
    object: NativeWorldObject,
    material: NativeWorldParallaxLayer,
    game_time_seconds: f32,
) -> NativeWallbuyVaryings {
    let position = native_world_position_fog(NativeWorldGeometricVertexInput(
        input.position.xyz, vec4<f32>(0.0), input.uv, vec3<f32>(0.0), vec2<f32>(0.0)),
        scene, object);
    let decoded_normal = native_world_unpack_direction(input.packed_normal);
    let decoded_tangent = native_world_unpack_direction(input.packed_tangent);
    let normal = world_direction(decoded_normal, object);
    let tangent = world_direction(decoded_tangent, object);
    let bitangent = -sign(input.position.w) * cross(normal, tangent);
    let parallax = parallax_ray(position.eye_to_vertex, normal, tangent, bitangent);
    let uv = native_world_parallax_uv(input.uv, parallax,
        material.depth.x + 9.999999747378752e-06, material, game_time_seconds);
    return NativeWallbuyVaryings(position.clip_position, uv,
        position.normal_fog.w, position.fog_color);
}

fn native_world_parallax_uv(source_uv: vec2<f32>, ray: vec2<f32>, depth: f32,
    material: NativeWorldParallaxLayer, game_time_seconds: f32) -> vec2<f32> {
    return layer_uv(source_uv, ray, material.scale_offset.xy, material.scale_offset.zw,
        material.scroll_alpha_hdr.xy, material.rotation_origin.zw, material.rotation_origin.xy,
        depth, game_time_seconds);
}

fn native_wallbuy_fragment(
    input: NativeWallbuyVaryings,
    scene: NativeWorldScene,
    material: NativeWorldParallaxLayer,
    script_vector0: vec4<f32>,
    layer_map: texture_2d<f32>, layer_sampler: sampler,
) -> vec4<f32> {
    let sample = sample_material(scene.texture_mip_scale, layer_map, layer_sampler, input.uv);
    let color = (sample.a * sample.rgb) * material.scroll_alpha_hdr.w;
    let delta = fma(color, color, -input.fog_color);
    let fogged = fma(vec3<f32>(input.fog_transmittance), delta, input.fog_color);
    let alpha = ((1.0 - clamp(script_vector0.x, 0.0, 1.0)) * material.scroll_alpha_hdr.z) * sample.a;
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), sqrt(alpha));
}
