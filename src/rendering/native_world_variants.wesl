import package::rendering::native_gbuffer::{capture_primary_visibility, capture_diffuse};
import package::rendering::native_world::sample_material;
import package::rendering::native_world::{NativeWorldScene, NativeWorldObject, NativeWorldVertexInput};
import package::rendering::native_world_layers::{
    NativeWorldLayerVaryings, NativeWorldRevealMaterial, native_world_layer_normal,
    native_world_layer_reveal_weight, native_world_layer_lighting,
};
import package::rendering::native_world_plain::{
    NativeWorldGeometricVertexInput, native_world_diffuse_vertex,
    native_world_geometric_specular_vertex, native_world_plain_specular_reflection,
};
import package::rendering::native_world_three_layers::{
    NativeWorldThreeLayerVaryings, NativeWorldThreeLayerRevealMaterial,
    NativeWorldThreeLayerDoubleRevealMaterial, native_world_three_layer_normal,
    native_world_three_layer_lighting_input,
};

fn native_world_base_specular_layer_fragment(
    input: NativeWorldLayerVaryings, scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = layer_color.a * input.blend_uv.y;
    let normal = native_world_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let specular = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_layer_lighting(input, scene, normal, color_gamma, reflected,
        lightmap_secondary, lightmap_sampler);
}

fn native_world_base_specular_reveal_layer_fragment(
    input: NativeWorldLayerVaryings, scene: NativeWorldScene, material: NativeWorldRevealMaterial,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    layer_specular_map: texture_2d<f32>, layer_specular_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = native_world_layer_reveal_weight(input.blend_uv.y, layer_color.a, material);
    let normal = native_world_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let layer_specular = sample_material(scene.texture_mip_scale, layer_specular_map, layer_specular_sampler, input.blend_uv.zw);
    let base_specular = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let specular = fma(vec4<f32>(weight), layer_specular - base_specular, base_specular);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_layer_lighting(input, scene, normal, color_gamma, reflected,
        lightmap_secondary, lightmap_sampler);
}

fn native_world_base_specular_three_layer_reveal_fragment(
    input: NativeWorldThreeLayerVaryings, scene: NativeWorldScene,
    material: NativeWorldThreeLayerRevealMaterial,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    layer_color_map1: texture_2d<f32>, layer_color_sampler1: sampler,
    layer_normal_map1: texture_2d<f32>, layer_normal_sampler1: sampler,
    layer_color_map2: texture_2d<f32>, layer_color_sampler2: sampler,
    layer_normal_map2: texture_2d<f32>, layer_normal_sampler2: sampler,
    layer_specular_map2: texture_2d<f32>, layer_specular_sampler2: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal1 = sample_material(scene.texture_mip_scale, layer_normal_map1, layer_normal_sampler1, input.layer_uvs.xy);
    let normal0 = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let color1 = sample_material(scene.texture_mip_scale, layer_color_map1, layer_color_sampler1, input.layer_uvs.xy);
    let weight1 = color1.a * input.blend_color.g;
    let normal2 = sample_material(scene.texture_mip_scale, layer_normal_map2, layer_normal_sampler2, input.layer_uvs.zw);
    let color2 = sample_material(scene.texture_mip_scale, layer_color_map2, layer_color_sampler2, input.layer_uvs.zw);
    let weight2 = native_world_layer_reveal_weight(input.blend_color.b, color2.a,
        NativeWorldRevealMaterial(material.alpha_reveal_parms2));
    let normal = native_world_three_layer_normal(input, normal0.rg, normal1.rg,
        normal2.rg, vec2<f32>(weight1, weight2));
    let specular2 = sample_material(scene.texture_mip_scale, layer_specular_map2, layer_specular_sampler2, input.layer_uvs.zw);
    let specular0 = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let specular = fma(vec4<f32>(weight2), specular2 - specular0, specular0);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let color0 = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let blended1 = fma(vec3<f32>(weight1), color1.rgb - color0.rgb, color0.rgb);
    let color_gamma = fma(vec3<f32>(weight2), color2.rgb - blended1, blended1);
    return native_world_layer_lighting(native_world_three_layer_lighting_input(input),
        scene, normal, color_gamma, reflected, lightmap_secondary, lightmap_sampler);
}

fn native_world_base_specular_three_layer_double_reveal_fragment(
    input: NativeWorldThreeLayerVaryings, scene: NativeWorldScene,
    material: NativeWorldThreeLayerDoubleRevealMaterial,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    layer_color_map1: texture_2d<f32>, layer_color_sampler1: sampler,
    layer_normal_map1: texture_2d<f32>, layer_normal_sampler1: sampler,
    layer_specular_map1: texture_2d<f32>, layer_specular_sampler1: sampler,
    layer_color_map2: texture_2d<f32>, layer_color_sampler2: sampler,
    layer_normal_map2: texture_2d<f32>, layer_normal_sampler2: sampler,
    layer_specular_map2: texture_2d<f32>, layer_specular_sampler2: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal1 = sample_material(scene.texture_mip_scale, layer_normal_map1, layer_normal_sampler1, input.layer_uvs.xy);
    let normal0 = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let color1 = sample_material(scene.texture_mip_scale, layer_color_map1, layer_color_sampler1, input.layer_uvs.xy);
    let weight1 = native_world_layer_reveal_weight(input.blend_color.g, color1.a,
        NativeWorldRevealMaterial(material.alpha_reveal_parms1));
    let normal2 = sample_material(scene.texture_mip_scale, layer_normal_map2, layer_normal_sampler2, input.layer_uvs.zw);
    let color2 = sample_material(scene.texture_mip_scale, layer_color_map2, layer_color_sampler2, input.layer_uvs.zw);
    let weight2 = native_world_layer_reveal_weight(input.blend_color.b, color2.a,
        NativeWorldRevealMaterial(material.alpha_reveal_parms2));
    let normal = native_world_three_layer_normal(input, normal0.rg, normal1.rg,
        normal2.rg, vec2<f32>(weight1, weight2));
    let specular1 = sample_material(scene.texture_mip_scale, layer_specular_map1, layer_specular_sampler1, input.layer_uvs.xy);
    let specular0 = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let blended_specular1 = fma(vec4<f32>(weight1), specular1 - specular0, specular0);
    let specular2 = sample_material(scene.texture_mip_scale, layer_specular_map2, layer_specular_sampler2, input.layer_uvs.zw);
    let specular = fma(vec4<f32>(weight2), specular2 - blended_specular1, blended_specular1);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let color0 = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let blended1 = fma(vec3<f32>(weight1), color1.rgb - color0.rgb, color0.rgb);
    let color_gamma = fma(vec3<f32>(weight2), color2.rgb - blended1, blended1);
    return native_world_layer_lighting(native_world_three_layer_lighting_input(input),
        scene, normal, color_gamma, reflected, lightmap_secondary, lightmap_sampler);
}

fn native_world_no_base_gloss_reveal_layer_fragment(
    input: NativeWorldLayerVaryings, scene: NativeWorldScene, material: NativeWorldRevealMaterial,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    layer_specular_map: texture_2d<f32>, layer_specular_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = native_world_layer_reveal_weight(input.blend_uv.y, layer_color.a, material);
    let normal = native_world_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let layer_specular = sample_material(scene.texture_mip_scale, layer_specular_map, layer_specular_sampler, input.blend_uv.zw);
    let base_specular = vec4<f32>(vec3<f32>(0.20000000298023224), 0.0);
    let specular = fma(vec4<f32>(weight), layer_specular - base_specular, base_specular);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_layer_lighting(input, scene, normal, color_gamma, reflected,
        lightmap_secondary, lightmap_sampler);
}

struct NativeWorldDiffuseLayerVaryings {
    clip_position: vec4<f32>,
    uv_lightmap: vec4<f32>,
    normal_fog: vec4<f32>,
    fog_color: vec3<f32>,
    bitangent: vec3<f32>,
    tangent: vec3<f32>,
    blend_uv: vec4<f32>,
    normal_transform: vec4<f32>,
    eye_to_vertex: vec3<f32>,
}

fn native_world_diffuse_layer_vertex(
    primary: NativeWorldVertexInput, layer_uv: vec2<f32>, normal_transform: vec4<f32>,
    scene: NativeWorldScene, object: NativeWorldObject,
) -> NativeWorldDiffuseLayerVaryings {
    let world = native_world_diffuse_vertex(primary, scene, object);
    return NativeWorldDiffuseLayerVaryings(world.clip_position, world.uv_lightmap,
        world.normal_fog, world.fog_color, world.bitangent, world.tangent,
        vec4<f32>(primary.color.rg, layer_uv), normal_transform, world.eye_to_vertex);
}

fn native_world_diffuse_layer_normal(
    input: NativeWorldDiffuseLayerVaryings, base_normal: vec2<f32>,
    layer_normal: vec2<f32>, weight: f32,
) -> vec3<f32> {
    let layer_slope = fma(layer_normal, vec2<f32>(4.015748023986816), vec2<f32>(-2.0157480239868164));
    let q = fma(input.normal_transform, vec4<f32>(2.0), vec4<f32>(-1.0));
    let transformed_slope = vec2<f32>(dot(layer_slope, q.xy), dot(layer_slope, q.zw));
    let base_slope = fma(base_normal, vec2<f32>(4.015748023986816), vec2<f32>(-2.0157480239868164));
    let slope = fma(vec2<f32>(weight), transformed_slope - base_slope, base_slope);
    let mapped = fma(vec3<f32>(slope.y), input.bitangent,
        fma(vec3<f32>(slope.x), input.tangent, input.normal_fog.xyz));
    return inverseSqrt(dot(mapped, mapped)) * mapped;
}

fn native_world_diffuse_layer_lighting(
    input: NativeWorldDiffuseLayerVaryings, scene: NativeWorldScene,
    normal: vec3<f32>, color_gamma: vec3<f32>,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
) -> vec4<f32> {
    let uv = input.uv_lightmap.zw;
    let other_uv = fma(uv.xyxy, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408),
        vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    let direction_sample = textureSample(lightmap_secondary, lightmap_sampler, other_uv.zw);
    capture_primary_visibility(direction_sample.a);
    let directional_sample = textureSample(lightmap_secondary, lightmap_sampler, other_uv.xy);
    let direction = fma(direction_sample.rgb, vec3<f32>(2.0), vec3<f32>(-1.0));
    let cosine = clamp(dot(direction, normal), 0.0, 1.0);
    let directional = (1.0 / (directional_sample.a + 9.999999974752427e-07)) * directional_sample.rgb;
    let directed_light = cosine * directional;
    let ambient_sample = textureSample(lightmap_secondary, lightmap_sampler, uv * vec2<f32>(1.0, 0.3333333432674408));
    let light = fma(ambient_sample.rgb, vec3<f32>(1.0 / (ambient_sample.a + 9.999999974752427e-07)), directed_light);
    let diffuse = color_gamma * color_gamma;
    capture_diffuse(normal, diffuse);
    let fog_delta = fma(diffuse, light, -input.fog_color);
    let fogged = fma(vec3<f32>(input.normal_fog.w), fog_delta, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), 1.0);
}

fn native_world_diffuse_layer_fragment(
    input: NativeWorldDiffuseLayerVaryings, scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
) -> vec4<f32> {
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = layer_color.a * input.blend_uv.y;
    let normal = native_world_diffuse_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_diffuse_layer_lighting(input, scene, normal, color_gamma,
        lightmap_secondary, lightmap_sampler);
}

fn native_world_diffuse_reveal_layer_fragment(
    input: NativeWorldDiffuseLayerVaryings, scene: NativeWorldScene, material: NativeWorldRevealMaterial,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
) -> vec4<f32> {
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = native_world_layer_reveal_weight(input.blend_uv.y, layer_color.a, material);
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_diffuse_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_diffuse_layer_lighting(input, scene, normal, color_gamma,
        lightmap_secondary, lightmap_sampler);
}

struct NativeWorldGeometricLayerVaryings {
    clip_position: vec4<f32>,
    uv_lightmap: vec4<f32>,
    normal_fog: vec4<f32>,
    fog_color: vec3<f32>,
    eye_to_vertex: vec3<f32>,
    blend_uv: vec4<f32>,
    reflection_correction: vec3<f32>,
}

fn native_world_geometric_layer_vertex(
    primary: NativeWorldGeometricVertexInput, layer_uv: vec2<f32>,
    scene: NativeWorldScene, object: NativeWorldObject,
) -> NativeWorldGeometricLayerVaryings {
    let world = native_world_geometric_specular_vertex(primary, scene, object);
    return NativeWorldGeometricLayerVaryings(world.clip_position, world.uv_lightmap,
        world.normal_fog, world.fog_color, world.eye_to_vertex,
        vec4<f32>(primary.color.rg, layer_uv), world.reflection_correction);
}

fn native_world_geometric_layer_fragment(
    input: NativeWorldGeometricLayerVaryings, scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal = inverseSqrt(dot(input.normal_fog.xyz, input.normal_fog.xyz)) * input.normal_fog.xyz;
    let specular = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = layer_color.a * input.blend_uv.y;
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    let lighting_input = NativeWorldLayerVaryings(input.clip_position, input.uv_lightmap,
        input.normal_fog, input.fog_color, vec3<f32>(0.0), vec3<f32>(0.0),
        input.eye_to_vertex, input.blend_uv, vec4<f32>(0.0), input.reflection_correction);
    return native_world_layer_lighting(lighting_input, scene, normal, color_gamma,
        reflected, lightmap_secondary, lightmap_sampler);
}
