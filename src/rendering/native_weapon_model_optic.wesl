import package::rendering::native_world::{unit_direction, normal_slope, slope_normal, sample_material};
import package::rendering::native_model::NativeModelScene;
import package::rendering::native_scripted_model::{NativeScriptedVaryings, NativeModelScriptedScene, native_scripted_bitangent, scripted_specular};
import package::rendering::native_model_variants::native_model_atlas_irradiance;
fn native_optic_fragment(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, controls: vec4<f32>,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    gloss_map: texture_2d<f32>, gloss_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let incident = unit_direction(input.eye_fog.xyz);
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let slopes = normal_slope(normal_sample.rg);
    let normal = slope_normal(slopes, geometric, input.tangent_sign.xyz, bitangent);
    let gloss = sample_material(scene.world.texture_mip_scale, gloss_map, gloss_sampler, input.uv).r;
    let specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv).rgb;
    let facing = dot(geometric, -incident);
    let decay = smoothstep(0.0, max(controls.z, 1e-6), 1.0 - facing);
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    let reflection = scripted_specular(input, normal, gloss, specular * specular, decay * controls.yx,
        sun, view.sun_position.xyz, probe, probe_sampler);
    let color = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv) * input.color;
    let specular_lit = reflection / max(color.a, 1.0 / 255.0);
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz, scene, model_lighting, model_lighting_sampler) * 32.0;
    let light = fma(vec3<f32>(clamp(dot(view.sun_position.xyz, normal), 0.0, 1.0)), sun, irradiance);
    let lit = fma(color.rgb * color.rgb, light, specular_lit);
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    let alpha = sqrt(color.a);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}
