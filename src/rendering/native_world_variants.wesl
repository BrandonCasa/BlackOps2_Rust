import package::rendering::native_world::{
    unit_direction, normal_slope, slope_normal, sample_material, world_lighting, NativeWorldScene,
    NativeWorldObject, NativeWorldVertexInput,
};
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
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv_lightmap: vec4<f32>,
    @location(1) normal_fog: vec4<f32>,
    @location(2) fog_color: vec3<f32>,
    @location(3) bitangent: vec3<f32>,
    @location(4) tangent: vec3<f32>,
    @location(5) blend_uv: vec4<f32>,
    @location(6) normal_transform: vec4<f32>,
    @location(7) eye_to_vertex: vec3<f32>,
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
    let layer_slope = normal_slope(layer_normal);
    let q = fma(input.normal_transform, vec4<f32>(2.0), vec4<f32>(-1.0));
    let transformed_slope = vec2<f32>(dot(layer_slope, q.xy), dot(layer_slope, q.zw));
    let base_slope = normal_slope(base_normal);
    let slope = fma(vec2<f32>(weight), transformed_slope - base_slope, base_slope);
    return slope_normal(slope, input.normal_fog.xyz, input.tangent, input.bitangent);
}

fn native_world_diffuse_layer_lighting(
    input: NativeWorldDiffuseLayerVaryings, scene: NativeWorldScene,
    normal: vec3<f32>, color_gamma: vec3<f32>,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
) -> vec4<f32> {
    let lit = world_lighting(input.uv_lightmap.zw, normal, vec3<f32>(0.0),
        normal, color_gamma * color_gamma, vec3<f32>(0.0), lightmap_secondary, lightmap_sampler);
    let fogged = mix(input.fog_color, lit, input.normal_fog.w);
    return vec4<f32>(sqrt(max(fogged * scene.hdr_control0.x, vec3<f32>(0.0))), 1.0);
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
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv_lightmap: vec4<f32>,
    @location(1) normal_fog: vec4<f32>,
    @location(2) fog_color: vec3<f32>,
    @location(3) eye_to_vertex: vec3<f32>,
    @location(4) blend_uv: vec4<f32>,
    @location(5) reflection_correction: vec3<f32>,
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
    let normal = unit_direction(input.normal_fog.xyz);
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
