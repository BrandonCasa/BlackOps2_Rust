import package::rendering::native_world::{
    unit_direction, normal_slope, slope_normal, sample_material, scene_fog, surface_probe,
    parallax_ray, layer_uv, layered_color,
};
import package::rendering::native_gbuffer::{
    capture_diffuse, capture_emission, primary_direction, probe_mip, guide_roughness,
};
import package::rendering::native_brdf::direct_specular;
import package::rendering::native_model::{
    NativeModelScene, NativeModelObject, NativeModelVertexInput, native_model_vertex_lighting,
};
import package::rendering::native_model_variants::{native_model_atlas_irradiance};

struct NativeModelScriptedScene {
    sun_position: vec4<f32>,
    sun_diffuse: vec4<f32>,
    game_time: vec4<f32>,
    hero_lighting: array<vec4<f32>, 3>,
}

// Grid visibility belongs to the selected light. For traced opaque surfaces,
// only the resolve may add direct light after it has tested the shadow rays.
fn native_lit_view(view: NativeModelScriptedScene, primary: array<vec4<f32>, 4>,
    vertex: vec3<f32>) -> NativeModelScriptedScene {
    var lighting = view;
    @if(!HYBRID && !TRACED_MATERIAL) {
        if primary[0].w > 0.0 {
            let direct = primary_direction(primary, vertex);
            lighting.sun_position = vec4<f32>(direct.direction, 0.0);
            lighting.sun_diffuse = vec4<f32>(primary[1].rgb * direct.weight, 0.0);
        }
    }
    @else {
        lighting.sun_diffuse = vec4<f32>(0.0);
    }
    return lighting;
}

struct NativeModelScriptInputs {
    vectors: array<vec4<f32>, 4>,
    weapon3: vec4<f32>,
}

struct NativeModelParallaxConstants {
    source: array<vec4<f32>, 11>,
}

struct NativeModelEmissiveConstants {
    controls: vec4<f32>, // Reflection, specular, HDR, specular push (threshold for script-multi)
    gloss_push: vec4<f32>, // Gloss X, emission Y (Alcatraz uses cb2[6].x for emission)
}

struct NativeFlickerConstants {
    controls: vec4<f32>, // hdrAmount, FlickerSpeed, FlickerMin, FlickerMax
    map_column: vec4<f32>, // FlickerMapCol in X
}

// Scripted materials separately scale the baked probe and the primary
// highlight. Both use the same specular map and pixel footprint as world draws.
fn scripted_specular(input: NativeScriptedVaryings, normal: vec3<f32>, gloss: f32,
    f0: vec3<f32>, controls: vec2<f32>, sun: vec3<f32>, direction: vec3<f32>,
    probe: texture_cube<f32>, probe_sampler: sampler) -> vec3<f32> {
    let eye = input.eye_fog.xyz;
    let reflected = surface_probe(eye, normal, gloss, f0, probe, probe_sampler);
    var lit = reflected * input.reflection_correction * controls.x;
    @if(!HYBRID && !TRACED_MATERIAL) {
        let specular = direct_specular(normal, -unit_direction(eye), direction, guide_roughness, f0);
        lit += sun * specular * (controls.y * saturate(dot(normal, direction)));
    }
    return lit;
}

fn native_model_flicker_fragment(
    input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, scripts: NativeModelScriptInputs,
    material: NativeFlickerConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    diffuse_map: texture_2d<f32>, diffuse_sampler: sampler,
    flicker_map: texture_2d<f32>, flicker_sampler: sampler,
    emissive_map: texture_2d<f32>, emissive_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let slopes = normal_slope(normal_sample.rg);
    let normal = slope_normal(slopes, geometric, input.tangent_sign.xyz, bitangent);
    let diffuse_sample = sample_material(scene.world.texture_mip_scale, diffuse_map, diffuse_sampler, input.uv);
    let ndotsun = saturate(dot(view.sun_position.xyz, normal));
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    var lit = scripted_specular(input, normal, diffuse_sample.a, vec3<f32>(0.04), vec2<f32>(1.0),
        sun, view.sun_position.xyz, reflection_probe, reflection_sampler);
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * 32.0;
    let colored = diffuse_sample.rgb * input.color.rgb;
    capture_diffuse(normal, colored * colored);
    lit = fma(colored * colored, fma(vec3<f32>(ndotsun), sun, irradiance), lit);
    let flicker_uv = vec2<f32>(material.map_column.x, view.game_time.w * material.controls.y);
    let flicker_sample = sample_material(scene.world.texture_mip_scale, flicker_map, flicker_sampler, flicker_uv).r;
    let flicker = fma(flicker_sample, material.controls.w - material.controls.z, material.controls.z);
    let emission_scale = (flicker * clamp(1.0 - scripts.vectors[1].x, 0.0, 1.0)) * material.controls.x;
    let emission = sample_material(scene.world.texture_mip_scale, emissive_map, emissive_sampler, input.uv);
    let gamma_emission = emission_scale * (emission.a * emission.rgb);
    capture_emission(gamma_emission * gamma_emission);
    lit = fma(gamma_emission, gamma_emission, lit);
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), 1.0);
}

struct NativeScriptedVaryings {
    clip_position: vec4<f32>,
    fog_color: vec3<f32>,
    eye_fog: vec4<f32>,
    color: vec4<f32>,
    normal: vec3<f32>,
    tangent_sign: vec4<f32>,
    uv: vec2<f32>,
    grid_coords_and_vis: vec4<f32>,
    reflection_correction: vec3<f32>,
    grid_correction: vec3<f32>,
}

fn native_scripted_model_vertex(
    input: NativeModelVertexInput,
    scene: NativeModelScene,
    object: NativeModelObject,
) -> NativeScriptedVaryings {
    return native_scripted_model_vertex_lighting(input, scene, object, vec4<f32>(0.0), false);
}

fn native_scripted_model_vertex_lighting(
    input: NativeModelVertexInput, scene: NativeModelScene,
    object: NativeModelObject, vertex_light: vec4<f32>, baked: bool,
) -> NativeScriptedVaryings {
    let model = native_model_vertex_lighting(input, scene, object, vertex_light, baked);
    return NativeScriptedVaryings(model.clip_position, model.fog_color,
        vec4<f32>(model.eye_to_vertex.xyz, model.normal_fog.w), model.color,
        model.normal_fog.xyz, vec4<f32>(model.tangent, sign(input.position.w)),
        model.uv, model.grid_coords_and_vis, model.reflection_correction, model.grid_correction);
}

struct NativeParallaxBasis {
    normal: vec3<f32>,
    bitangent: vec3<f32>,
    ray: vec2<f32>,
}

fn native_scripted_bitangent(normal: vec3<f32>, tangent_sign: vec4<f32>) -> vec3<f32> {
    return fma(normal.yzx, tangent_sign.zxy, -(normal.zxy * tangent_sign.yzx)) * tangent_sign.w;
}

fn native_scripted_parallax_basis(input: NativeScriptedVaryings) -> NativeParallaxBasis {
    let normal = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(normal, input.tangent_sign);
    let ray = parallax_ray(input.eye_fog.xyz, normal, input.tangent_sign.xyz, bitangent);
    return NativeParallaxBasis(normal, bitangent, ray);
}

struct NativeThreeLayerUvs {
    layer1: vec2<f32>,
    layer2: vec2<f32>,
    layer3: vec2<f32>,
}

fn native_scripted_three_layer_uvs(
    uv: vec2<f32>, ray: vec2<f32>,
    material: NativeModelParallaxConstants, seconds: f32,
) -> NativeThreeLayerUvs {
    let c = material.source;
    return NativeThreeLayerUvs(
        layer_uv(uv, ray, c[0].xy, c[0].zw, c[1].xy,
            c[8].xy, c[5].yz, c[8].z, seconds),
        layer_uv(uv, ray, c[1].zw, c[2].zw, c[2].xy,
            c[7].zw, c[6].xy, c[8].w, seconds),
        layer_uv(uv, ray, c[3].xy, c[3].zw, c[4].xy,
            c[7].xy, c[6].zw, c[9].x, seconds),
    );
}

// Additive and emissive materials carry their own probe strength, without
// the dielectric Fresnel response used for lit diffuse materials.
fn emissive_probe(eye: vec3<f32>, normal: vec3<f32>, gloss: f32,
    probe: texture_cube<f32>, probe_sampler: sampler) -> vec3<f32> {
    let direction = reflect(eye, normal);
    let mip = probe_mip(normal, 4.0 * (1.0 - gloss));
    let sample = textureSampleLevel(probe, probe_sampler, direction, mip);
    return sample.rgb * (saturate(0.75 + 0.25 * gloss) / (sample.a + 1e-6));
}

fn native_scripted_reflection_finish(
    input: NativeScriptedVaryings,
    scene: NativeModelScene,
    normal: vec3<f32>, emission: vec3<f32>, gloss: f32, reflection_amount: f32,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let reflected = emissive_probe(input.eye_fog.xyz, normal, gloss,
        reflection_probe, reflection_sampler) * reflection_amount;
    let lit = fma(reflected, input.reflection_correction, emission);
    capture_diffuse(normal, vec3<f32>(0.0));
    capture_emission(emission);
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), 1.0);
}

fn native_model_crystal_fragment(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    scripts: NativeModelScriptInputs, material: NativeModelParallaxConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer1_map: texture_2d<f32>, layer1_sampler: sampler,
    layer2_map: texture_2d<f32>, layer2_sampler: sampler,
    layer3_map: texture_2d<f32>, layer3_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let basis = native_scripted_parallax_basis(input);
    let c = material.source;
    let uv = native_scripted_three_layer_uvs(input.uv, basis.ray, material, view.game_time.w);
    let layer3 = sample_material(scene.world.texture_mip_scale, layer3_map, layer3_sampler, uv.layer3);
    let layer2 = sample_material(scene.world.texture_mip_scale, layer2_map, layer2_sampler, uv.layer2);
    let layer1 = sample_material(scene.world.texture_mip_scale, layer1_map, layer1_sampler, uv.layer1);
    let weights = (1.0 - saturate(scripts.vectors[0].xy)) * c[4].zw;
    let colored = layered_color(layer1, layer2, layer3, weights) * input.color.rgb;
    let amount = fma(scripts.vectors[0].x, -c[9].z, c[9].z);
    let gamma_emission = amount * colored;
    let emission = gamma_emission * gamma_emission;
    let sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv * c[10].xy);
    let slope = normal_slope(sample.rg) * c[10].z;
    let normal = slope_normal(slope, basis.normal, input.tangent_sign.xyz, basis.bitangent);
    return native_scripted_reflection_finish(input, scene, normal, emission, c[9].y, c[9].w,
        reflection_probe, reflection_sampler);
}

fn native_model_phong_emissive_fragment(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    glow_multiplier: vec4<f32>, material: NativeModelEmissiveConstants, transparent: bool,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    glow_map: texture_2d<f32>, glow_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let slopes = normal_slope(normal_sample.rg);
    let normal = slope_normal(slopes, geometric, input.tangent_sign.xyz, bitangent);
    let specular_sample = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    let gloss = specular_sample.a * material.gloss_push.x;
    let specular_gamma = specular_sample.rgb * material.controls.w;
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    var lit = scripted_specular(input, normal, gloss, specular_gamma * specular_gamma, material.controls.xy,
        sun, view.sun_position.xyz, reflection_probe, reflection_sampler);
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let colored = color_sample.rgb * input.color.rgb;
    let diffuse = colored * colored;
    capture_diffuse(normal, diffuse);
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * input.grid_correction * 32.0;
    let diffuse_light = fma(vec3<f32>(clamp(dot(view.sun_position.xyz, normal), 0.0, 1.0)), sun, irradiance);
    lit = fma(diffuse, diffuse_light, lit);
    let glow = sample_material(scene.world.texture_mip_scale, glow_map, glow_sampler, input.uv) * glow_multiplier;
    let gamma_emission = (glow.a * glow.rgb) * material.controls.z;
    capture_emission(gamma_emission * gamma_emission);
    lit = fma(gamma_emission, gamma_emission, lit);
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    let alpha = select(1.0, sqrt(color_sample.a * input.color.a), transparent);
    if transparent && !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}

struct NativeEyeVaryings {
    clip_position: vec4<f32>,
    fog_color: vec3<f32>,
    eye_fog: vec4<f32>,
    uv: vec2<f32>,
}

fn native_model_eye_vertex(
    position_xyz: vec3<f32>, uv: vec2<f32>, scene: NativeModelScene, object: NativeModelObject,
) -> NativeEyeVaryings {
    let position = vec4<f32>(position_xyz, 1.0);
    let world = vec4<f32>(dot(position, object.world_rows[0]),
        dot(position, object.world_rows[1]), dot(position, object.world_rows[2]),
        dot(position, object.world_rows[3]));
    let fog = scene_fog(world.xyz, scene.world);
    let clip = vec4<f32>(dot(world, scene.world.view_projection_rows[0]),
        dot(world, scene.world.view_projection_rows[1]), dot(world, scene.world.view_projection_rows[2]),
        dot(world, scene.world.view_projection_rows[3]));
    return NativeEyeVaryings(clip, fog.xyz, vec4<f32>(world.xyz, 1.0 - fog.a), uv);
}

fn native_model_eye_fragment(
    input: NativeEyeVaryings, scene: NativeModelScene, scripts: NativeModelScriptInputs,
    color_map: texture_2d<f32>, color_sampler: sampler,
) -> vec4<f32> {
    let sample = textureSampleLevel(color_map, color_sampler, input.uv, 0.0);
    let colored = sample.rgb * scripts.vectors[2].y;
    let fog_delta = fma(colored, colored, -input.fog_color);
    let fogged = fma(vec3<f32>(input.eye_fog.w), fog_delta, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), 1.0);
}

fn native_model_phong_fragment(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    specular_suppression: f32, controls: vec3<f32>, transparent: bool,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let vertex_color = select(input.color.rgb * input.color.rgb, input.color.rgb, transparent);
    let colored = color_sample.rgb * vertex_color;
    return native_model_phong_shade(input, scene, view, specular_suppression, controls,
        transparent, true, colored * colored, color_sample.a * input.color.a, vec3<f32>(0.0),
        normal_map, normal_sampler, specular_map, specular_sampler,
        model_lighting, model_lighting_sampler, reflection_probe, reflection_sampler);
}

fn native_model_phong_shade(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    specular_suppression: f32, controls: vec3<f32>, transparent: bool, hero: bool,
    diffuse: vec3<f32>, raw_alpha: f32, emission: vec3<f32>,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    return native_model_phong_shade_samples(input, scene, view, specular_suppression,
        controls, transparent, hero, diffuse, raw_alpha, emission,
        sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv).rg,
        sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv),
        NativeSkin(false, 0.0), model_lighting, model_lighting_sampler, reflection_probe, reflection_sampler);
}

struct NativeSkin { enabled: bool, rim: f32 }

fn native_model_phong_shade_samples(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    specular_suppression: f32, controls: vec3<f32>, transparent: bool, hero: bool,
    diffuse: vec3<f32>, raw_alpha: f32, emission: vec3<f32>,
    normal_sample: vec2<f32>, specular_sample: vec4<f32>, skin: NativeSkin,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let incident = inverseSqrt(max(dot(input.eye_fog.xyz, input.eye_fog.xyz), 1e-12)) * input.eye_fog.xyz;
    let geometric = inverseSqrt(max(dot(input.normal, input.normal), 1e-12)) * input.normal;
    // Skinning and interpolation can bend the tangent into the normal at a fold.
    let orthogonal = input.tangent_sign.xyz - geometric * dot(geometric, input.tangent_sign.xyz);
    let tangent = orthogonal * inverseSqrt(max(dot(orthogonal, orthogonal), 1e-8));
    let bitangent = cross(geometric, tangent) * input.tangent_sign.w;
    let slopes = normal_slope(normal_sample);
    let detail = slopes.x * tangent + slopes.y * bitangent;
    let mapped = geometric + detail;
    let normal = inverseSqrt(max(dot(mapped, mapped), 1e-12)) * mapped;
    let gloss = specular_sample.a;
    let rim = 1.0 - saturate(abs(dot(geometric, incident)));
    let grazing = rim * rim * rim;
    // The authored rim mask is black on undead faces and white on exposed arms.
    // Keep sheen in the incident lighting so unlit silhouettes never glow.
    let sheen = select(vec3<f32>(0.22 * (1.0 - gloss)), vec3<f32>(0.44, 0.21, 0.12) * skin.rim, skin.enabled);
    let albedo = select(diffuse, saturate(diffuse * (vec3<f32>(1.0) + grazing * sheen)), hero && !transparent);
    capture_diffuse(normal, albedo);
    capture_emission(emission);
    let specular = specular_sample.rgb * (1.0 - saturate(specular_suppression));
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    let scales = vec2<f32>(select(input.color.a, 1.0, transparent) * controls.x, controls.y);
    var lit = scripted_specular(input, normal, gloss, specular * specular, scales,
        sun, view.sun_position.xyz, reflection_probe, reflection_sampler);
    if transparent { lit /= max(raw_alpha, 1.0 / 255.0); }
    let diffuse_mapped = geometric + detail * controls.z;
    let diffuse_normal = diffuse_mapped * inverseSqrt(max(dot(diffuse_mapped, diffuse_mapped), 1e-12));
    let irradiance = native_model_atlas_irradiance(diffuse_normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * select(input.color.a, 1.0, transparent) * 32.0;
    let cosine = dot(view.sun_position.xyz, diffuse_normal);
    // Warm channels scatter farther across the terminator than blue.
    let wrap = vec3<f32>(0.24, 0.10, 0.05) * skin.rim;
    let diffuse_light = fma(saturate((vec3<f32>(cosine) + wrap) / (vec3<f32>(1.0) + wrap)), sun, irradiance);
    lit = fma(albedo, diffuse_light, lit) + emission;
    if hero && !transparent {
        let hero_input = vec4<f32>(lit, 1.0);
        lit = vec3<f32>(dot(hero_input, view.hero_lighting[0]),
            dot(hero_input, view.hero_lighting[1]), dot(hero_input, view.hero_lighting[2]));
    }
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    let alpha = select(1.0, sqrt(raw_alpha), transparent);
    if transparent && !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(max(fogged * scene.world.hdr_control0.x, vec3<f32>(0.0))), alpha);
}

struct NativeClothRevealConstants { source: array<vec4<f32>, 4> }

fn native_model_cloth_reveal_fragment(
    input: NativeScriptedVaryings, scene: NativeModelScene, view: NativeModelScriptedScene,
    scripts: NativeModelScriptInputs, material: NativeClothRevealConstants, alpha_test: bool,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    temporal_map: texture_2d<f32>, temporal_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let temporal = sample_material(scene.world.texture_mip_scale, temporal_map, temporal_sampler, input.uv).r;
    let thresholds = vec2<f32>(scripts.vectors[3].x) + vec2<f32>(0.05999999865889549, -0.029999999329447746);
    let ramps = clamp((vec2<f32>(temporal) - thresholds)
        * vec2<f32>(-8.333333015441895, 16.66666603088379), vec2<f32>(0.0), vec2<f32>(1.0));
    let curves = (ramps * ramps) * fma(ramps, vec2<f32>(-2.0), vec2<f32>(3.0));
    let sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let base = sample * input.color;
    let state1 = base.r * material.source[2].rgb;
    let altered = fma(vec3<f32>(scripts.vectors[3].y),
        fma(vec3<f32>(base.r), material.source[3].rgb, -state1), state1);
    let blended = fma(vec4<f32>(curves.x), fma(-sample, input.color, vec4<f32>(altered, base.a)), base);
    let colored = blended.rgb * input.color.rgb;
    let alpha = blended.a * input.color.a;
    if alpha_test && fma(blended.a, input.color.a, -0.501960813999176) < 0.0 { discard; }
    let edge_color = fma(vec3<f32>(scripts.vectors[3].y),
        material.source[1].rgb - material.source[0].yzw, material.source[0].yzw);
    let edge = (edge_color * (curves.y * curves.x)) * material.source[0].x;
    let result = native_model_phong_shade(input, scene, view, scripts.vectors[0].x,
        vec3<f32>(1.0, material.source[3].w, 1.0), false, true, colored * colored, 1.0,
        (edge * edge) * input.color.a, normal_map, normal_sampler,
        specular_map, specular_sampler, model_lighting, model_lighting_sampler,
        reflection_probe, reflection_sampler);
    return vec4<f32>(result.rgb, select(1.0, alpha, alpha_test));
}

fn native_model_emissive_multi_fragment(
    input: NativeScriptedVaryings,
    scene: NativeModelScene, view: NativeModelScriptedScene,
    scripts: NativeModelScriptInputs, material: NativeModelEmissiveConstants, alpha_test: bool,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    glow_map: texture_2d<f32>, glow_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    if alpha_test && fma(color_sample.a, input.color.a, -0.501960813999176) < 0.0 { discard; }
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let slopes = normal_slope(normal_sample.rg);
    let normal = slope_normal(slopes, geometric, input.tangent_sign.xyz, bitangent);
    let specular_sample = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    let gloss = specular_sample.r;
    let specular_gamma = specular_sample.rgb;
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    var lit = scripted_specular(input, normal, gloss, specular_gamma * specular_gamma, material.controls.xy,
        sun, view.sun_position.xyz, reflection_probe, reflection_sampler);
    let colored = color_sample.rgb * input.color.rgb;
    let diffuse = colored * colored;
    capture_diffuse(normal, diffuse);
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * 32.0;
    let diffuse_light = fma(vec3<f32>(clamp(dot(view.sun_position.xyz, normal), 0.0, 1.0)), sun, irradiance);
    lit = fma(diffuse, diffuse_light, lit);
    if scripts.vectors[0].z >= material.controls.w && material.controls.z != 0.0 {
        let glow = sample_material(scene.world.texture_mip_scale, glow_map, glow_sampler, input.uv);
        let gamma_emission = material.controls.z * (glow.a * glow.rgb);
        capture_emission(gamma_emission * gamma_emission);
        lit = fma(gamma_emission, gamma_emission, lit);
    }
    let fogged = fma(vec3<f32>(input.eye_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), select(1.0, color_sample.a * input.color.a, alpha_test));
}

struct NativeClanTagConstants {
    controls: vec4<f32>, // reflection, detail tiling, specular, row count
    atlas: vec4<f32>, // character dimensions, derivative scales
    characters: vec4<f32>,
}

fn native_model_player_icon_fragment(
    input: NativeScriptedVaryings, scene: NativeModelScene, view: NativeModelScriptedScene,
    controls: vec3<f32>, normal_map: texture_2d<f32>, normal_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv * controls.z);
    let slopes = normal_slope(normal_sample.rg);
    let normal = slope_normal(slopes, geometric, input.tangent_sign.xyz, bitangent);
    let specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv).rgb;
    let ndotsun = saturate(dot(view.sun_position.xyz, normal));
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    let lit_specular = scripted_specular(input, normal, 1.0, specular * specular, controls.xy,
        sun, view.sun_position.xyz, reflection_probe, reflection_sampler);
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * 32.0;
    let diffuse_light = fma(vec3<f32>(ndotsun), sun, irradiance);
    let color = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv) * input.color;
    let lit = fma(color.rgb * color.rgb, diffuse_light, lit_specular);
    capture_diffuse(normal, color.rgb * color.rgb);
    let hero_input = vec4<f32>(lit, 1.0);
    let hero = vec3<f32>(dot(hero_input, view.hero_lighting[0]),
        dot(hero_input, view.hero_lighting[1]), dot(hero_input, view.hero_lighting[2]));
    let fogged = fma(vec3<f32>(input.eye_fog.w), hero - input.fog_color, input.fog_color);
    let alpha = sqrt(color.a);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}

fn native_model_clan_tag_fragment(
    input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, material: NativeClanTagConstants,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    detail_map: texture_2d<f32>, detail_sampler: sampler,
    color_map: texture_2d<f32>, color_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let c = material.controls;
    let a = material.atlas;
    let x = input.uv.x;
    let local_x = select(input.uv.x, select(x - 0.25, select(x - 0.5, x - 0.75, x >= 0.75), x >= 0.5), x >= 0.25);
    let glyph = select(material.characters.x, select(material.characters.y,
        select(material.characters.z, material.characters.w, x >= 0.75), x >= 0.5), x >= 0.25);
    let row = floor(glyph / c.w + 0.0010000000474974513);
    let column = fma(-row, c.w, glyph);
    let uv = vec2<f32>(fma(column, a.x, (local_x * a.x) * 4.0), fma(row, a.y, input.uv.y * a.y));
    let detail_sample = sample_material(scene.world.texture_mip_scale, detail_map, detail_sampler, uv * c.y);
    let dx = dpdx(input.uv) * ((a.x * a.z) * scene.world.texture_mip_scale);
    let dy = ((dpdy(input.uv) * a.w) * a.y) * scene.world.texture_mip_scale;
    let normal_sample = textureSampleGrad(normal_map, normal_sampler, uv, dx, dy);
    let color = textureSampleGrad(color_map, color_sampler, uv, dx, dy) * input.color;
    let base_slope = normal_slope(normal_sample.rg);
    let slope = fma(detail_sample.rg, vec2<f32>(4.015748023986816), base_slope) + vec2<f32>(-2.0157480239868164);
    let geometric = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(geometric, input.tangent_sign);
    let normal = slope_normal(slope, geometric, input.tangent_sign.xyz, bitangent);
    let inverse_eye = inverseSqrt(dot(input.eye_fog.xyz, input.eye_fog.xyz));
    let incident = input.eye_fog.xyz * inverse_eye;
    let half_raw = fma(-input.eye_fog.xyz, vec3<f32>(inverse_eye), view.sun_position.xyz);
    let direction = fma(normal, vec3<f32>(-2.0 * dot(incident, normal)), incident);
    let probe = textureSampleLevel(reflection_probe, reflection_sampler, direction, 4.0);
    let reflected = ((1.0 / (probe.a + 9.999999974752427e-07)) * probe.rgb * c.x) * input.reflection_correction;
    let half_vector = unit_direction(half_raw);
    let ndoth = clamp(dot(normal, half_vector), 0.0, 1.0);
    let hdotsun = clamp(dot(half_vector, view.sun_position.xyz), 0.0, 1.0);
    let ndotsun = clamp(dot(view.sun_position.xyz, normal), 0.0, 1.0);
    let fresnel = fma(exp2(hdotsun * -10.0), 0.75, 0.25);
    let attenuation = ndotsun / fma(hdotsun * hdotsun, 0.5450000166893005, 0.4650000035762787);
    let specular = ((ndoth * 0.375) * attenuation) * fresnel * c.z;
    let sun = input.grid_coords_and_vis.w * view.sun_diffuse.xyz;
    let reflection_and_sun = fma(reflected, vec3<f32>(0.17578125), specular * sun);
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * 32.0;
    let diffuse_light = fma(vec3<f32>(ndotsun), sun, irradiance);
    let lit = vec4<f32>(fma(color.rgb * color.rgb, diffuse_light, reflection_and_sun), 1.0);
    let hero = vec3<f32>(dot(lit, view.hero_lighting[0]), dot(lit, view.hero_lighting[1]), dot(lit, view.hero_lighting[2]));
    let fogged = fma(vec3<f32>(input.eye_fog.w), hero - input.fog_color, input.fog_color);
    let alpha = sqrt(color.a);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}
