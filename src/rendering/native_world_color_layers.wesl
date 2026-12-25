import package::rendering::native_world::sample_material;
import package::rendering::native_world::{
    NativeWorldScene, NativeWorldObject, NativeWorldVertexInput, native_world_vertex,
};
import package::rendering::native_world_layers::{
    NativeWorldLayerVaryings, native_world_layer_probe, native_world_layer_lighting,
};

struct NativeWorldColorLayerVaryings {
    clip_position: vec4<f32>,
    uv_lightmap: vec4<f32>,
    normal_fog: vec4<f32>,
    fog_color: vec3<f32>,
    bitangent: vec3<f32>,
    tangent: vec3<f32>,
    eye_to_vertex: vec3<f32>,
    blend_uv: vec4<f32>,
    reflection_correction: vec3<f32>,
}

fn native_world_color_layer_vertex(
    primary: NativeWorldVertexInput,
    layer_uv: vec2<f32>,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldColorLayerVaryings {
    let world = native_world_vertex(primary, scene, object);
    return NativeWorldColorLayerVaryings(world.clip_position, world.uv_lightmap,
        world.normal_fog, world.fog_color, world.bitangent, world.tangent,
        world.eye_to_vertex, vec4<f32>(primary.color.rg, layer_uv),
        world.reflection_correction);
}

fn native_world_color_layer_lighting_input(
    input: NativeWorldColorLayerVaryings,
) -> NativeWorldLayerVaryings {
    var lighting_input: NativeWorldLayerVaryings;
    lighting_input.clip_position = input.clip_position;
    lighting_input.uv_lightmap = input.uv_lightmap;
    lighting_input.normal_fog = input.normal_fog;
    lighting_input.fog_color = input.fog_color;
    lighting_input.bitangent = input.bitangent;
    lighting_input.tangent = input.tangent;
    lighting_input.eye_to_vertex = input.eye_to_vertex;
    lighting_input.blend_uv = input.blend_uv;
    lighting_input.reflection_correction = input.reflection_correction;
    return lighting_input;
}

fn native_world_color_layer_normal(
    input: NativeWorldColorLayerVaryings,
    normal_sample: vec2<f32>,
) -> vec3<f32> {
    let slopes = fma(normal_sample, vec2<f32>(4.015748023986816), vec2<f32>(-2.0157480239868164));
    let mapped_normal = fma(vec3<f32>(slopes.y), input.bitangent,
        fma(vec3<f32>(slopes.x), input.tangent, input.normal_fog.xyz));
    return inverseSqrt(dot(mapped_normal, mapped_normal)) * mapped_normal;
}

fn native_world_color_multiply_fragment(
    input: NativeWorldColorLayerVaryings,
    scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_color_layer_normal(input, normal_sample.rg);
    let layer = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let modulation = fma(vec3<f32>(input.blend_uv.y), layer.rgb - vec3<f32>(1.0), vec3<f32>(1.0));
    let gloss_scale = dot(modulation, vec3<f32>(0.30000001192092896, 0.6000000238418579, 0.10000000149011612));
    let base = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let color_gamma = modulation * base.rgb;
    let gloss = gloss_scale * base.a;
    let lighting_input = native_world_color_layer_lighting_input(input);
    let probe = native_world_layer_probe(lighting_input, normal, gloss, reflection_probe, reflection_sampler);
    let strength = fma(gloss, min(probe.fresnel, gloss * 0.4749999940395355),
        fma(gloss, 0.027499999850988388, 0.014999999664723873));
    return native_world_layer_lighting(lighting_input, scene, normal, color_gamma,
        strength * probe.linear_color, lightmap_secondary, lightmap_sampler);
}

fn native_world_color_blend_fragment(
    input: NativeWorldColorLayerVaryings,
    scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_color_layer_normal(input, normal_sample.rg);
    let base = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let gloss = base.a;
    let lighting_input = native_world_color_layer_lighting_input(input);
    let probe = native_world_layer_probe(lighting_input, normal, gloss, reflection_probe, reflection_sampler);
    let strength = fma(gloss, min(probe.fresnel, gloss * 0.4749999940395355),
        fma(gloss, 0.027499999850988388, 0.014999999664723873));
    let layer = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let weight = layer.a * input.blend_uv.y;
    let color_gamma = fma(vec3<f32>(weight), layer.rgb - base.rgb, base.rgb);
    return native_world_layer_lighting(lighting_input, scene, normal, color_gamma,
        strength * probe.linear_color, lightmap_secondary, lightmap_sampler);
}

fn native_world_color_add_fragment(
    input: NativeWorldColorLayerVaryings,
    scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer_color_map: texture_2d<f32>, layer_color_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_color_layer_normal(input, normal_sample.rg);
    let base = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let gloss = base.a;
    let lighting_input = native_world_color_layer_lighting_input(input);
    let probe = native_world_layer_probe(lighting_input, normal, gloss, reflection_probe, reflection_sampler);
    let strength = fma(gloss, min(probe.fresnel, gloss * 0.4749999940395355),
        fma(gloss, 0.027499999850988388, 0.014999999664723873));
    let layer = sample_material(scene.texture_mip_scale, layer_color_map, layer_color_sampler, input.blend_uv.zw);
    let scaled_layer = layer.rgb * input.blend_uv.y;
    let color_gamma = fma(scaled_layer, vec3<f32>(layer.a), base.rgb);
    let alpha = clamp(fma(layer.a, input.blend_uv.y, 1.0), 0.0, 1.0);
    let result = native_world_layer_lighting(lighting_input, scene, normal, color_gamma,
        strength * probe.linear_color, lightmap_secondary, lightmap_sampler);
    return vec4<f32>(result.rgb, alpha);
}
