import package::rendering::native_world::{
    unit_direction, world_direction, normal_slope, slope_normal, world_position_fog, probe_correction,
    sample_material, gloss_probe, surface_probe, world_lighting, NativeWorldScene, NativeWorldObject,
    NativeWorldVertexInput, NativeWorldVaryings, native_world_unpack_direction, native_omni_diffuse,
};

struct NativeWorldGeometricVertexInput {
    position: vec3<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
    packed_normal: vec3<f32>,
    lightmap_uv: vec2<f32>,
}

fn native_world_position_fog(
    input: NativeWorldGeometricVertexInput,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldVaryings {
    return world_position_fog(input.position, input.color, input.uv, input.lightmap_uv, scene, object);
}

fn native_world_plain_base_vertex(
    input: NativeWorldGeometricVertexInput,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldVaryings {
    var output = native_world_position_fog(input, scene, object);
    let decoded_normal = native_world_unpack_direction(input.packed_normal);
    let normal = world_direction(decoded_normal, object);
    output.normal_fog = vec4<f32>(normal, output.normal_fog.w);
    return output;
}

fn native_world_diffuse_vertex(
    input: NativeWorldVertexInput,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldVaryings {
    let geometric = NativeWorldGeometricVertexInput(input.position.xyz, input.color,
        input.uv, input.packed_normal, input.lightmap_uv);
    var output = native_world_plain_base_vertex(geometric, scene, object);
    let decoded_tangent = native_world_unpack_direction(input.packed_tangent);
    let tangent = world_direction(decoded_tangent, object);
    output.tangent = tangent;
    output.bitangent = sign(input.position.w) * cross(output.normal_fog.xyz, tangent);
    return output;
}

fn native_world_geometric_specular_vertex(
    input: NativeWorldGeometricVertexInput,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldVaryings {
    var output = native_world_plain_base_vertex(input, scene, object);
    output.reflection_correction = probe_correction(output.normal_fog.xyz, object);
    return output;
}

fn native_world_plain_mapped_normal(
    input: NativeWorldVaryings,
    normal_sample: vec2<f32>,
) -> vec3<f32> {
    let slopes = normal_slope(normal_sample);
    return slope_normal(slopes, input.normal_fog.xyz, input.tangent, input.bitangent);
}

fn native_world_diffuse_fragment(
    input: NativeWorldVaryings,
    scene: NativeWorldScene,
    color_sample: vec4<f32>,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    blended: bool,
    opacity: f32,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_plain_mapped_normal(input, normal_sample.rg);
    let colored = color_sample.rgb * input.color.rgb;
    let diffuse = colored * colored;
    let lit = world_lighting(input.uv_lightmap.zw, input.normal_fog.xyz, input.reflection_correction,
        normal, diffuse, vec3<f32>(0.0), lightmap_secondary, lightmap_sampler);
    if blended {
        let fog_color = opacity * input.fog_color;
        let fog_delta = fma(lit, vec3<f32>(opacity), -fog_color);
        let fogged = fma(vec3<f32>(input.normal_fog.w), fog_delta, fog_color);
        return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), sqrt(opacity));
    }
    var fog_delta = lit - input.fog_color;
    @if(!HYBRID) {
        if scene.omni_lights.enabled.x != 0.0 {
            let omni = native_omni_diffuse(scene.omni_lights, input.eye_to_vertex, normal);
            fog_delta += diffuse * omni;
        }
    }
    let fogged = fma(vec3<f32>(input.normal_fog.w), fog_delta, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), 1.0);
}

fn native_world_plain_specular_reflection(
    eye_to_vertex: vec3<f32>,
    normal: vec3<f32>,
    specular_sample: vec4<f32>,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec3<f32> {
    return surface_probe(eye_to_vertex, normal, specular_sample.a, specular_sample.rgb * specular_sample.rgb,
        reflection_probe, reflection_sampler);
}

fn native_world_plain_specular_lighting(
    input: NativeWorldVaryings,
    scene: NativeWorldScene,
    normal: vec3<f32>,
    reflected: vec3<f32>,
    color_sample: vec4<f32>,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    blended: bool,
    opacity: f32,
) -> vec4<f32> {
    let colored = color_sample.rgb * input.color.rgb;
    let lit = world_lighting(input.uv_lightmap.zw, input.normal_fog.xyz, input.reflection_correction,
        normal, colored * colored, reflected, lightmap_secondary, lightmap_sampler);
    if blended {
        let fog_color = opacity * input.fog_color;
        let fog_delta = fma(lit, vec3<f32>(opacity), -fog_color);
        let fogged = fma(vec3<f32>(input.normal_fog.w), fog_delta, fog_color);
        return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), sqrt(opacity));
    }
    let fogged = fma(vec3<f32>(input.normal_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), 1.0);
}

fn native_world_normal_specular_fragment(
    input: NativeWorldVaryings,
    scene: NativeWorldScene,
    color_sample: vec4<f32>,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
    blended: bool,
    opacity: f32,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let normal = native_world_plain_mapped_normal(input, normal_sample.rg);
    let specular = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    return native_world_plain_specular_lighting(input, scene, normal, reflected,
        color_sample, lightmap_secondary, lightmap_sampler, blended, opacity);
}

fn native_world_geometric_specular_fragment(
    input: NativeWorldVaryings,
    scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
    blended: bool,
) -> vec4<f32> {
    let normal = unit_direction(input.normal_fog.xyz);
    let specular = sample_material(scene.texture_mip_scale, specular_map, specular_sampler, input.uv_lightmap.xy);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex, normal,
        specular, reflection_probe, reflection_sampler);
    let color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    return native_world_plain_specular_lighting(input, scene, normal, reflected,
        color, lightmap_secondary, lightmap_sampler, blended, color.a * input.color.a);
}

fn native_world_geometric_gloss_fragment(
    input: NativeWorldVaryings, scene: NativeWorldScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    lightmap_secondary: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal = normalize(input.normal_fog.xyz);
    let color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let reflected = gloss_probe(input.eye_to_vertex, normal, color.a, reflection_probe, reflection_sampler);
    return native_world_plain_specular_lighting(input, scene, normal, reflected,
        color, lightmap_secondary, lightmap_sampler, false, 1.0);
}
