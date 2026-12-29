import package::rendering::native_world::{
    normal_slope, slope_normal, reveal_weight, gloss_probe, sample_material, surface_probe,
    world_lighting, NativeWorldScene, NativeWorldObject, NativeWorldVertexInput, native_world_vertex,
};

struct NativeWorldLayerVaryings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv_lightmap: vec4<f32>,
    @location(1) normal_fog: vec4<f32>,
    @location(2) fog_color: vec3<f32>,
    @location(3) bitangent: vec3<f32>,
    @location(4) tangent: vec3<f32>,
    @location(5) eye_to_vertex: vec3<f32>,
    @location(6) blend_uv: vec4<f32>,
    @location(7) normal_transform: vec4<f32>,
    @location(8) reflection_correction: vec3<f32>,
}

struct NativeWorldRevealMaterial {
    alpha_reveal_parms1: vec4<f32>,
}

fn native_world_layer_vertex(
    primary: NativeWorldVertexInput,
    layer_uv: vec2<f32>,
    normal_transform: vec4<f32>,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldLayerVaryings {
    let world = native_world_vertex(primary, scene, object);
    return NativeWorldLayerVaryings(
        world.clip_position, world.uv_lightmap, world.normal_fog,
        world.fog_color, world.bitangent, world.tangent, world.eye_to_vertex,
        vec4<f32>(primary.color.rg, layer_uv), normal_transform,
        world.reflection_correction,
    );
}

fn native_world_layer_normal(
    input: NativeWorldLayerVaryings,
    base_normal: vec2<f32>,
    layer_normal: vec2<f32>,
    weight: f32,
) -> vec3<f32> {
    let layer_slope = normal_slope(layer_normal);
    // Q transforms slopes and must be decoded after interpolation.
    let q = fma(input.normal_transform, vec4<f32>(2.0), vec4<f32>(-1.0));
    let transformed_slope = vec2<f32>(dot(layer_slope, q.xy), dot(layer_slope, q.zw));
    let base_slope = normal_slope(base_normal);
    let slope = fma(vec2<f32>(weight), transformed_slope - base_slope, base_slope);
    return slope_normal(slope, input.normal_fog.xyz, input.tangent, input.bitangent);
}

fn native_world_layer_lighting(
    input: NativeWorldLayerVaryings,
    scene: NativeWorldScene,
    normal: vec3<f32>,
    color_gamma: vec3<f32>,
    reflected: vec3<f32>,
    lightmap_secondary: texture_2d<f32>,
    lightmap_sampler: sampler,
) -> vec4<f32> {
    let lit = world_lighting(input.uv_lightmap.zw, input.normal_fog.xyz, input.reflection_correction,
        normal, color_gamma * color_gamma, reflected, lightmap_secondary, lightmap_sampler);
    let fogged = fma(vec3<f32>(input.normal_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), 1.0);
}

fn native_world_layer_fragment(
    input: NativeWorldLayerVaryings,
    scene: NativeWorldScene,
    hard_select: bool,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = layer_color.a * input.blend_uv.y;
    let selected = weight >= 0.5;
    var normal: vec3<f32>;
    if hard_select {
        let base_slope = normal_slope(base_normal.rg);
        let layer_slope = normal_slope(layer_normal.rg);
        let q = fma(input.normal_transform, vec4<f32>(2.0), vec4<f32>(-1.0));
        let transformed = vec2<f32>(dot(layer_slope, q.xy), dot(layer_slope, q.zw));
        let slope = select(base_slope, transformed, selected);
        normal = slope_normal(slope, input.normal_fog.xyz, input.tangent, input.bitangent);
    } else {
        normal = native_world_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    }
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let gloss = base_color.a;
    let probe = gloss_probe(input.eye_to_vertex, normal, gloss, reflection_probe, reflection_sampler);
    var color_gamma: vec3<f32>;
    if hard_select { color_gamma = select(base_color.rgb, layer_color.rgb, selected); }
    else { color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb); }
    var result = native_world_layer_lighting(input, scene, normal, color_gamma,
        probe, lightmap_secondary, lightmap_sampler);
    if hard_select { result.a = select(1.0, weight, selected); }
    return result;
}

fn native_world_layer_reveal_weight(
    blend: f32,
    layer_alpha: f32,
    material: NativeWorldRevealMaterial,
) -> f32 {
    return reveal_weight(blend, layer_alpha, material.alpha_reveal_parms1.xy);
}

fn native_world_reveal_layer_fragment(
    input: NativeWorldLayerVaryings,
    scene: NativeWorldScene,
    material: NativeWorldRevealMaterial,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let layer_color = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = native_world_layer_reveal_weight(input.blend_uv.y, layer_color.a, material);
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let gloss = base_color.a;
    let probe = gloss_probe(input.eye_to_vertex, normal, gloss, reflection_probe, reflection_sampler);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_layer_lighting(input, scene, normal, color_gamma,
        probe, lightmap_secondary, lightmap_sampler);
}

fn native_world_specular_layer_fragment(
    input: NativeWorldLayerVaryings,
    scene: NativeWorldScene,
    layer_color: vec4<f32>,
    weight: f32,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_normal_map: texture_2d<f32>, layer_normal_sampler: sampler,
    layer_specular_map: texture_2d<f32>, layer_specular_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let layer_normal = sample_material(scene.texture_mip_scale, layer_normal_map, layer_normal_sampler, input.blend_uv.zw);
    let base_normal = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_layer_normal(input, base_normal.rg, layer_normal.rg, weight);
    let layer_specular = sample_material(scene.texture_mip_scale, layer_specular_map, layer_specular_sampler, input.blend_uv.zw);
    let base_color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let base_specular = vec4<f32>(vec3<f32>(0.20000000298023224), base_color.a);
    let specular_gloss = fma(vec4<f32>(weight), layer_specular - base_specular, base_specular);
    let reflected = surface_probe(input.eye_to_vertex, normal, specular_gloss.a,
        specular_gloss.rgb * specular_gloss.rgb, reflection_probe, reflection_sampler);
    let color_gamma = fma(vec3<f32>(weight), layer_color.rgb - base_color.rgb, base_color.rgb);
    return native_world_layer_lighting(input, scene, normal, color_gamma,
        reflected, lightmap_secondary, lightmap_sampler);
}
