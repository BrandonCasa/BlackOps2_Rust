import package::rendering::native_gbuffer::{
    capture_emission, capture_specular_occlusion, direct_color, guide_emission, primary_visibility,
};
import package::rendering::native_world::{
    NativeWorldScene, NativeWorldObject, NativeWorldVertexInput, native_world_vertex,
    sample_material, ember_flicker, surface_probe, world_lighting,
};

struct NativeEmberMaterial {
    scale_direction_max: vec4<f32>, // Ember_Scale, Ember_Direction.xy, Flicker_Max
    min_seed: vec4<f32>,            // Flicker_Min, Seed_Value
}
struct NativeEmberVaryings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) fog_flicker: vec4<f32>,
    @location(1) eye_fog: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: vec3<f32>,
    @location(4) tangent_sign: vec4<f32>,
    @location(5) uv_lightmap: vec4<f32>,
    @location(6) reflection_correction: vec3<f32>,
}

fn native_ember_vertex(input: NativeWorldVertexInput, scene: NativeWorldScene,
    object: NativeWorldObject, material: NativeEmberMaterial) -> NativeEmberVaryings {
    let flicker = ember_flicker(scene.game_time.w, material.min_seed.y,
        material.min_seed.x, material.scale_direction_max.w);
    let output = native_world_vertex(input, scene, object);
    return NativeEmberVaryings(output.clip_position, vec4<f32>(output.fog_color, flicker),
        vec4<f32>(output.eye_to_vertex, output.normal_fog.w), input.color,
        output.normal_fog.xyz, vec4<f32>(output.tangent, sign(input.position.w)),
        output.uv_lightmap, output.reflection_correction);
}

fn native_ember_fragment(input: NativeEmberVaryings, scene: NativeWorldScene,
    material: NativeEmberMaterial,
    diffuse_map: texture_2d<f32>, diffuse_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    probe: texture_cube<f32>, probe_sampler: sampler,
    super_map: texture_2d<f32>, super_sampler: sampler,
    ember_map: texture_2d<f32>, ember_sampler: sampler) -> vec4<f32> {
    let n = normalize(input.normal);
    let b = cross(n, input.tangent_sign.xyz) * input.tangent_sign.w;
    let uv = input.uv_lightmap.xy;
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, uv);
    let slopes = 4.015748 * normal_sample.rg - 2.015748;
    let normal = normalize(n + slopes.x * input.tangent_sign.xyz + slopes.y * b);

    // Super-map channels control the glow mask, blend and reflectance respectively.
    let control = sample_material(scene.texture_mip_scale, super_map, super_sampler, uv);
    let base = sample_material(scene.texture_mip_scale, diffuse_map, diffuse_sampler, uv);
    let scale = material.scale_direction_max.x;
    let offset = fract((scene.game_time.w * material.scale_direction_max.yz) * scale);
    let ember = sample_material(scene.texture_mip_scale, ember_map, ember_sampler, uv * scale + offset);
    let fire = ember * (input.fog_flicker.w * control.r) * vec4<f32>(6.0, 6.0, 6.0, 1.0);
    let color = mix(base, fire, control.g) * input.color;
    // Charred surfaces use the broadest probe even where the blue channel
    // is bright. That channel controls reflection strength.
    let probe_light = surface_probe(input.eye_fog.xyz, normal, 0.0,
        vec3<f32>(control.b * control.b), probe, probe_sampler);
    let diffuse = color.rgb * color.rgb;
    var lit = world_lighting(input.uv_lightmap.zw, n, input.reflection_correction, normal,
        diffuse, probe_light * 0.2, lightmap, lightmap_sampler);
    capture_emission(fire.rgb * control.g);
    @if(HYBRID) {
        // The ray resolve adds direct light only to the non-emissive
        // fraction. Keep the source's sun response in the hot filaments.
        let sun = primary_visibility * saturate(dot(normal, scene.sun_position.xyz));
        lit += diffuse * scene.sun_diffuse.rgb * (sun * guide_emission);
    }
    let fogged = mix(input.fog_flicker.rgb, color.a * lit, input.eye_fog.w);
    let encoded = sqrt(max(vec4<f32>(fogged * scene.hdr_control0.x, saturate(color.a)), vec4<f32>(0.0)));
    @if(!HYBRID && !TRACED_MATERIAL) {
        capture_specular_occlusion(0.25);
        return direct_color(encoded, input.eye_fog.xyz, scene.sun_position.xyz, scene.sun_diffuse.rgb,
            primary_visibility * input.eye_fog.w * scene.hdr_control0.x);
    }
    @else { return encoded; }
}
