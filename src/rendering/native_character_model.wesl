import package::rendering::native_world::{unit_direction, sample_material, ember_flicker};
import package::rendering::native_model_variants::native_model_atlas_irradiance;
import package::rendering::native_model::NativeModelScene;
import package::rendering::native_scripted_model::{NativeModelScriptedScene,
    NativeModelScriptInputs, NativeScriptedVaryings, NativeSkin, native_model_phong_shade, native_model_phong_shade_samples, native_scripted_bitangent};

struct NativeSourceCharacterConstants { source: array<vec4<f32>, 5> }

fn native_character_hair(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, material: NativeSourceCharacterConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let color = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv) * input.color;
    var lighting_input = input;
    lighting_input.color.a = 1.0;
    let result = native_model_phong_shade(lighting_input, scene, view, 0.0,
        vec3<f32>(material.source[0].x, 1.0, 1.0), false, false, color.rgb * color.rgb,
        1.0, vec3<f32>(0.0), normal_map, normal_sampler, specular_map, specular_sampler,
        atlas, atlas_sampler, probe, probe_sampler);
    let root = sqrt(sqrt(color.a));
    let alpha = root + root;
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(result.rgb, alpha);
}

fn native_character_fritz(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, scripts: NativeModelScriptInputs, material: NativeSourceCharacterConstants, cutout: bool,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    glow_map: texture_2d<f32>, glow_sampler: sampler,
    warp_map: texture_2d<f32>, warp_sampler: sampler,
    sparkle_map: texture_2d<f32>, sparkle_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv).rg;
    let original = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    var diffuse = original;
    var specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    var glow: vec4<f32>;
    if scripts.vectors[0].x > 0.0 {
        let warp_sample = sample_material(scene.world.texture_mip_scale, warp_map, warp_sampler, input.uv * material.source[2].x).rg;
        let warp = fma(warp_sample, vec2<f32>(2.0), vec2<f32>(-1.0));
        let warped_uv = fma(vec2<f32>(material.source[1].w), warp, input.uv);
        let warped_color = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, warped_uv);
        let luma = dot(warped_color.rgb, vec3<f32>(0.30000001192092896, 0.5899999737739563, 0.10999999940395355));
        let luma_boost = (luma * luma) * material.source[2].y;
        diffuse = vec4<f32>(fma(vec3<f32>(scripts.vectors[0].x), vec3<f32>(luma_boost) - original.rgb, original.rgb), warped_color.a);
        let glow_sample = sample_material(scene.world.texture_mip_scale, glow_map, glow_sampler, warped_uv);
        let offsets = fract((view.game_time.w * material.source[1].xy) * material.source[1].z);
        let sparkle_uv = fma(vec2<f32>(material.source[1].w), warp,
            fma(input.uv, vec2<f32>(material.source[1].z), offsets));
        let sparkle = sample_material(scene.world.texture_mip_scale, sparkle_map, sparkle_sampler, sparkle_uv);
        let sparkle_amount = ((input.uv.y * input.uv.y) * input.uv.y) * sparkle.a;
        let sparkled = fma(vec3<f32>(sparkle_amount), sparkle.rgb - vec3<f32>(luma_boost), vec3<f32>(luma_boost));
        glow = vec4<f32>(fma(vec3<f32>(scripts.vectors[0].x), sparkled - original.rgb, original.rgb), glow_sample.a);
        let warped_specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, warped_uv);
        let specular_luma = dot(warped_specular.rgb, vec3<f32>(0.30000001192092896, 0.5899999737739563, 0.10999999940395355));
        specular = vec4<f32>(fma(vec3<f32>(scripts.vectors[0].x), vec3<f32>(specular_luma) - specular.rgb, specular.rgb), specular.a);
    } else {
        glow = sample_material(scene.world.texture_mip_scale, glow_map, glow_sampler, input.uv);
    }
    let colored = diffuse * input.color;
    let emission = ((glow.a * glow.rgb) * (material.source[0].z * scripts.vectors[0].y));
    var lighting_input = input;
    lighting_input.color.a = 1.0;
    let result = native_model_phong_shade_samples(lighting_input, scene, view, 0.0,
        vec3<f32>(material.source[0].xy, 1.0), false, false,
        colored.rgb * colored.rgb, 1.0, emission * emission,
        normal_sample, specular, NativeSkin(false, 0.0), atlas, atlas_sampler, probe, probe_sampler);
    if cutout && fma(diffuse.a, input.color.a, -0.501960813999176) < 0.0 { discard; }
    return vec4<f32>(result.rgb, select(1.0, colored.a, cutout));
}

fn native_character_fill(direction: vec3<f32>, scene: NativeModelScene) -> vec3<f32> {
    let fill = vec3<f32>(dot(direction, scene.world.inverse_view_rows[0].xyz),
        dot(direction, scene.world.inverse_view_rows[1].xyz), dot(direction, scene.world.inverse_view_rows[2].xyz));
    return -fill * inverseSqrt(max(dot(fill, fill), 1e-12));
}
fn native_character_highlight(normal: vec3<f32>, eye_vector: vec3<f32>, fill_vector: vec3<f32>, size: f32, sharpness: f32) -> f32 {
    let fill = fill_vector * inverseSqrt(max(dot(fill_vector, fill_vector), 1e-12));
    let eye = eye_vector * inverseSqrt(max(dot(eye_vector, eye_vector), 1e-12));
    let h = -eye - fill;
    let half_vector = h * inverseSqrt(max(dot(h, h), 1e-12));
    let power = pow(saturate(dot(normal, half_vector)), 1.0 / max(size, 1e-5));
    // Keep the filter within the softest authored falloff so small glints stay bright.
    let width = max(0.18 * (1.0 - sharpness), clamp(0.5 * fwidth(power), 1e-4, 0.18));
    let spot = smoothstep(0.72 - width, 0.72 + width, power);
    return smoothstep(-0.2, 0.0, dot(normal, -fill)) * spot;
}

fn native_character_cornea(input: NativeScriptedVaryings, fill1: vec3<f32>, fill2: vec3<f32>,
    scene: NativeModelScene, view: NativeModelScriptedScene, material: NativeSourceCharacterConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler, mask_map: texture_2d<f32>, mask_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler) -> vec4<f32> {
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let slopes = fma(sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv).rg,
        vec2<f32>(4.015748023986816), vec2<f32>(-2.0157480239868164));
    let mapped = fma(vec3<f32>(slopes.x), input.tangent_sign.xyz, slopes.y * bitangent);
    let normal = normalize(geometric + mapped);
    let h1 = native_character_highlight(normal, input.eye_fog.xyz, fill1, material.source[0].w, material.source[1].x) * material.source[1].y;
    let h2 = native_character_highlight(normal, input.eye_fog.xyz, fill2, material.source[2].w, material.source[3].x);
    let highlight = clamp(fma(h2, material.source[3].y, h1) - 0.05000000074505806, 0.0, 1.0);
    let alpha = sqrt(highlight * sample_material(scene.world.texture_mip_scale, mask_map, mask_sampler, input.uv).r);
    let irradiance = native_model_atlas_irradiance(geometric, input.grid_coords_and_vis.xyz, scene, atlas, atlas_sampler) * 32.0;
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    let lit = fma(vec3<f32>(clamp(dot(view.sun_position.xyz, geometric), 0.0, 1.0)), sun, irradiance);
    let intensity = material.source[3].z * material.source[3].z;
    let delta = fma(vec3<f32>(intensity), lit, -input.fog_color);
    let fogged = fma(vec3<f32>(input.eye_fog.w), delta, input.fog_color);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}

fn native_character_skin(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, scripts: NativeModelScriptInputs, material: NativeSourceCharacterConstants,
    cutout: bool, emission: vec3<f32>,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    rim_map: texture_2d<f32>, rim_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let vertex = input.color * input.color;
    let color = sample * vertex;
    let rim = sample_material(scene.world.texture_mip_scale, rim_map, rim_sampler, input.uv).r;
    var specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    if input.clip_position.z > 63.0 / 64.0 && material.source[0].w == 0.0 {
        // The arm rim mask is solid white. Gloss picks out the wet streaks.
        // Keep a sharper highlight there with a lower wet-film reflectance.
        let film = smoothstep(0.25, 0.5, specular.a);
        let peak = max(specular.r, max(specular.g, specular.b));
        let ratio = peak * peak / mix(0.05, 0.024, film);
        let tint = specular.rgb * inverseSqrt(sqrt(1.0 + ratio * ratio));
        // Broaden sharp lobes before both probe sampling and traced roughness capture.
        let exponent = exp2(13.0 * specular.a);
        let gloss = max(0.0, log2(exponent / (1.0 + exponent / 96.0)) / 13.0);
        specular = vec4<f32>(tint, gloss);
    }
    let result = native_model_phong_shade_samples(input, scene, view, scripts.vectors[0].x,
        material.source[0].xyz, false, true, color.rgb * color.rgb, 1.0, emission,
        sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv).rg,
        specular, NativeSkin(true, rim), atlas, atlas_sampler, probe, probe_sampler);
    if cutout && color.a < 0.501960813999176 { discard; }
    return vec4<f32>(result.rgb, select(1.0, color.a, cutout));
}

fn native_character_emission(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, scripts: NativeModelScriptInputs, material: NativeSourceCharacterConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    emission_map: texture_2d<f32>, emission_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let diffuse = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv).rgb * (input.color.rgb * input.color.rgb);
    let sample = sample_material(scene.world.texture_mip_scale, emission_map, emission_sampler, input.uv) * input.color;
    let emission = (sample.a * sample.rgb) * material.source[0].w;
    return native_model_phong_shade(input, scene, view, scripts.vectors[0].x,
        material.source[0].xyz, false, true, diffuse * diffuse, 1.0,
        (emission * emission) * input.color.a, normal_map, normal_sampler,
        specular_map, specular_sampler, atlas, atlas_sampler, probe, probe_sampler);
}

fn native_character_reveal_emission(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, scripts: NativeModelScriptInputs, material: NativeSourceCharacterConstants, cutout: bool,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    emission_map: texture_2d<f32>, emission_sampler: sampler,
    temporal_map: texture_2d<f32>, temporal_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let temporal = sample_material(scene.world.texture_mip_scale, temporal_map, temporal_sampler, input.uv).r;
    let delta = temporal - scripts.vectors[3].x;
    let curves = vec2<f32>(1.0 - smoothstep(-0.06, 0.06, delta), smoothstep(-0.03, 0.03, delta));
    let sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let base = sample * input.color;
    let state1 = base.r * material.source[2].rgb;
    let altered = fma(vec3<f32>(scripts.vectors[3].y), fma(vec3<f32>(base.r), material.source[3].rgb, -state1), state1);
    let blended = fma(vec4<f32>(curves.x), fma(-sample, input.color, vec4<f32>(altered, base.a)), base);
    let colored = blended.rgb * input.color.rgb;
    let pulse = fma(sin(view.game_time.w * material.source[4].x), 0.5, 0.5);
    let pulse_scale = fma(pulse, material.source[3].w - 1.0, 1.0);
    let emissive = sample_material(scene.world.texture_mip_scale, emission_map, emission_sampler, input.uv).rgb;
    let diffuse_emission = (pulse_scale * base.rgb) * emissive * curves.y;
    let edge_color = fma(vec3<f32>(scripts.vectors[3].y), material.source[1].rgb - material.source[0].yzw, material.source[0].yzw);
    let edge = fma(vec3<f32>(curves.y * curves.x), edge_color, diffuse_emission) * material.source[0].x;
    let result = native_model_phong_shade(input, scene, view, scripts.vectors[0].x,
        vec3<f32>(1.0, material.source[4].y, 1.0), false, true, colored * colored, 1.0,
        (edge * edge) * input.color.a, normal_map, normal_sampler, specular_map, specular_sampler,
        atlas, atlas_sampler, probe, probe_sampler);
    let alpha = blended.a * input.color.a;
    if cutout && fma(blended.a, input.color.a, -0.501960813999176) < 0.0 { discard; }
    return vec4<f32>(result.rgb, select(1.0, alpha, cutout));
}

fn native_character_ember_flicker(seconds: f32, material: NativeSourceCharacterConstants) -> f32 {
    let controls = material.source[2];
    return ember_flicker(seconds, controls.w, controls.z, controls.y);
}

fn native_character_ember(input: NativeScriptedVaryings, flicker: f32,
    scene: NativeModelScene, view: NativeModelScriptedScene, scripts: NativeModelScriptInputs,
    material: NativeSourceCharacterConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    heat_map: texture_2d<f32>, heat_sampler: sampler,
    ember_map: texture_2d<f32>, ember_sampler: sampler,
    reveal_map: texture_2d<f32>, reveal_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    var offsets = view.game_time.w * material.source[1];
    offsets = vec4<f32>(offsets.xy * material.source[0].w, offsets.zw * material.source[2].x);
    offsets = fract(offsets);
    let ember_uv = fma(input.uv, vec2<f32>(material.source[2].x), offsets.zw);
    let ember_sample = sample_material(scene.world.texture_mip_scale, ember_map, ember_sampler, ember_uv);
    let ember = ember_sample.rgb;
    let heat_uv = fma(input.uv, vec2<f32>(material.source[0].w), offsets.xy);
    let heat = sample_material(scene.world.texture_mip_scale, heat_map, heat_sampler, heat_uv);
    let heated = (heat.rgb * flicker) * 6.0;
    let base = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv).rgb * input.color.rgb;
    let reveal_sample = sample_material(scene.world.texture_mip_scale, reveal_map, reveal_sampler, input.uv);
    let amount = clamp(reveal_sample.r * input.color.r, 0.0, 1.0);
    let reveal = reveal_sample * input.color;
    let diffuse = fma(vec3<f32>(amount), fma(heated, ember, -base), base) * input.color.rgb;
    let heat_emission = (heat * vec4<f32>(flicker, flicker, flicker, 1.0))
        * vec4<f32>(ember, flicker) * vec4<f32>(6.0, 6.0, 6.0, ember_sample.a) * reveal;
    let emission = (heat_emission.a * heat_emission.rgb) * material.source[3].x;
    return native_model_phong_shade(input, scene, view, scripts.vectors[0].x,
        material.source[0].xyz, false, true, diffuse * diffuse, 1.0,
        (emission * emission) * input.color.a, normal_map, normal_sampler,
        specular_map, specular_sampler, atlas, atlas_sampler, probe, probe_sampler);
}

fn native_character_glass(input: NativeScriptedVaryings, emission_uv: vec2<f32>,
    scene: NativeModelScene, view: NativeModelScriptedScene, material: NativeSourceCharacterConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler, probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let color = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv) * input.color;
    let sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, emission_uv);
    let emission = (sample.a * sample.rgb) * material.source[0].w;
    var lighting_input = input;
    lighting_input.color.a = 1.0;
    let result = native_model_phong_shade(lighting_input, scene, view, 0.0,
        vec3<f32>(material.source[0].xy, 1.0), false, false, color.rgb * color.rgb, 1.0,
        emission * emission, normal_map, normal_sampler, specular_map, specular_sampler,
        atlas, atlas_sampler, probe, probe_sampler);
    let alpha = sqrt(color.a);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(result.rgb, alpha);
}
