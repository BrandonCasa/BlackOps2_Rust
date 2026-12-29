import package::rendering::native_world::{normal_slope, slope_normal, sample_material, layered_color};
import package::rendering::native_model_variants::native_model_atlas_irradiance;
import package::rendering::native_gbuffer::capture_diffuse;
import package::rendering::native_model::{NativeModelScene};
import package::rendering::native_scripted_model::{
    NativeModelScriptedScene, NativeModelParallaxConstants, NativeScriptedVaryings,
    native_scripted_parallax_basis, native_scripted_three_layer_uvs,
    native_scripted_reflection_finish, scripted_specular,
};

struct NativeModelCamoParameters {
    weapon_param6: vec4<f32>,
    metal: u32,
}

fn native_model_camo_fragment(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    material: NativeModelParallaxConstants, camo: NativeModelCamoParameters,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer1_map: texture_2d<f32>, layer1_sampler: sampler,
    layer2_map: texture_2d<f32>, layer2_sampler: sampler,
    layer3_map: texture_2d<f32>, layer3_sampler: sampler,
    weapon_normal_map: texture_2d<f32>, weapon_normal_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec4<f32> {
    let basis = native_scripted_parallax_basis(input);
    let c = material.source;
    let p = camo.weapon_param6;
    let normal_uv = (input.uv * p.xy) * c[10].xy;
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, normal_uv);
    let camo_slope = normal_slope(normal_sample.rg);
    var weapon_slope = vec2<f32>(0.0);
    if p.w >= 10.0 {
        let weapon_sample = sample_material(scene.world.texture_mip_scale, weapon_normal_map, weapon_normal_sampler, input.uv);
        weapon_slope = normal_slope(weapon_sample.rg);
    }
    let camo_weight = p.w + select(-0.0, -10.0, p.w >= 4.0);
    let slope = fma(vec2<f32>(camo_weight), camo_slope, weapon_slope) * c[10].z;
    let normal = slope_normal(slope, basis.normal, input.tangent_sign.xyz, basis.bitangent);
    if camo.metal != 0u {
        let color = sample_material(scene.world.texture_mip_scale, layer1_map, layer1_sampler, normal_uv).rgb * input.color.rgb;
        let spec = sample_material(scene.world.texture_mip_scale, layer2_map, layer2_sampler, normal_uv);
        let original = sample_material(scene.world.texture_mip_scale, layer3_map, layer3_sampler, input.uv);
        let gloss = mix(spec.a, original.a, p.z);
        let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
            scene, model_lighting, model_lighting_sampler);
        let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
        let nl = saturate(dot(normal, view.sun_position.xyz));
        let specular = scripted_specular(input, normal, gloss, spec.rgb * spec.rgb, c[0].xy,
            sun, view.sun_position.xyz, reflection_probe, reflection_sampler);
        let lit = specular + color * color * (32.0 * irradiance + nl * sun);
        capture_diffuse(normal, color * color);
        return vec4<f32>(sqrt(mix(input.fog_color, lit, input.eye_fog.w) * scene.world.hdr_control0.x), 1.0);
    }
    let uv = native_scripted_three_layer_uvs(input.uv, basis.ray, material, view.game_time.w);
    let layer3 = sample_material(scene.world.texture_mip_scale, layer3_map, layer3_sampler, uv.layer3 * p.xy);
    let layer2 = sample_material(scene.world.texture_mip_scale, layer2_map, layer2_sampler, uv.layer2 * p.xy);
    let layer1 = sample_material(scene.world.texture_mip_scale, layer1_map, layer1_sampler, uv.layer1 * p.xy);
    let composed = layered_color(layer1, layer2, layer3, c[4].zw);
    let gamma_emission = (composed * input.color.rgb) * c[9].z;
    let emission = gamma_emission * gamma_emission;
    return native_scripted_reflection_finish(input, scene, normal, emission, c[9].y, c[9].w,
        reflection_probe, reflection_sampler);
}
