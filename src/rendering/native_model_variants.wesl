import package::rendering::native_world::{
    unit_direction, normal_slope, slope_normal, sample_material, gloss_probe, NativeWorldObject,
};
import package::rendering::native_gbuffer::{capture_diffuse, capture_specular_occlusion};
import package::rendering::native_model::{
    NativeModelScene, NativeModelObject, NativeModelVaryings,
};
import package::rendering::native_world_plain::{
    NativeWorldGeometricVertexInput, native_world_plain_base_vertex,
    native_world_plain_specular_reflection,
};

struct NativeModelOcclusion {
    occlusion_amount: vec4<f32>,
}

// Keep the weapon-detail transfer in gamma space until after tint and
// masking. Both the native weapon entry and the station's triplanar path
// supply these same samples, with different texture-coordinate sources.
fn weapon_detail_diffuse(color: vec4<f32>, detail_sample: vec4<f32>,
    occ: vec4<f32>, strength: f32, tint: vec3<f32>) -> vec3<f32> {
    let detail_color = clamp(detail_sample.rgb + vec3<f32>(occ.b) - vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
    let masked_color = fma(vec3<f32>(color.a), color.rgb - detail_color, detail_color);
    let colored = fma(vec3<f32>(strength), masked_color - color.rgb, color.rgb) * tint;
    return colored * colored;
}

fn weapon_detail_specular(specular: vec4<f32>, detail_sample: vec4<f32>,
    mask: f32, strength: f32) -> vec3<f32> {
    let detail_specular = clamp(vec3<f32>(detail_sample.a - 0.5) + specular.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let masked_specular = fma(vec3<f32>(mask), specular.rgb - detail_specular, detail_specular);
    return fma(vec3<f32>(strength), masked_specular - specular.rgb, specular.rgb);
}

struct NativeModelGeometricVertexInput {
    position: vec3<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
    packed_normal: vec3<f32>,
}

struct NativeModelGeometricVaryings {
    clip_position: vec4<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
    normal_fog: vec4<f32>,
    fog_color: vec3<f32>,
    eye_to_vertex: vec4<f32>,
    grid_coords_and_vis: vec4<f32>,
    reflection_correction: vec3<f32>,
    grid_correction: vec3<f32>,
}

fn native_model_geometric_vertex(
    input: NativeModelGeometricVertexInput,
    scene: NativeModelScene,
    object: NativeModelObject,
) -> NativeModelGeometricVaryings {
    return native_model_geometric_vertex_lighting(input, scene, object, vec4<f32>(0.0), false);
}

fn native_model_geometric_vertex_lighting(
    input: NativeModelGeometricVertexInput, scene: NativeModelScene,
    object: NativeModelObject, vertex_light: vec4<f32>, baked: bool,
) -> NativeModelGeometricVaryings {
    let world = native_world_plain_base_vertex(
        NativeWorldGeometricVertexInput(input.position, input.color, input.uv,
            input.packed_normal, vec2<f32>(0.0)),
        scene.world,
        NativeWorldObject(object.world_rows, object.reflection_lighting_sh0,
            object.reflection_lighting_sh1, object.reflection_lighting_sh2, vec4<f32>(1.0), object.primary),
    );
    let normal = world.normal_fog.xyz;
    let squared_yz = normal.yz * normal.yz;
    let quadratic = vec4<f32>(normal.z * normal.x, normal.y * normal.z,
        normal.x * normal.y, fma(normal.x, normal.x, -squared_yz.x));
    let normal_one = vec4<f32>(normal, 1.0);
    let grid_quadratic = dot(object.grid_lighting_sh2, quadratic);
    let reflection_quadratic = dot(object.reflection_lighting_sh2, quadratic);
    let grid_linear = dot(object.grid_lighting_sh1, normal_one);
    let reflection_linear = dot(object.reflection_lighting_sh1, normal_one);
    let reflection_scale = fma(object.reflection_lighting_sh0.w, squared_yz.y,
        reflection_quadratic + reflection_linear);
    let reflection_irradiance = max(reflection_scale * object.reflection_lighting_sh0.xyz,
        vec3<f32>(0.10000000149011612));
    let grid_scale = fma(object.grid_lighting_sh0.w, squared_yz.y,
        grid_quadratic + grid_linear);
    let grid_irradiance = max(grid_scale * object.grid_lighting_sh0.xyz,
        vec3<f32>(0.10000000149011612));
    let irradiance = select(grid_irradiance, (vertex_light.rgb * vertex_light.rgb) * 32.0, baked);
    var grid_coords = object.grid_lighting_coords_and_vis;
    grid_coords.w = select(grid_coords.w, vertex_light.a, baked);
    return NativeModelGeometricVaryings(world.clip_position, world.color, input.uv,
        world.normal_fog, world.fog_color, vec4<f32>(world.eye_to_vertex, 0.0),
        grid_coords, irradiance / reflection_irradiance,
        select(vec3<f32>(1.0), irradiance / grid_irradiance, baked));
}

fn native_model_mapped_normal(
    input: NativeModelVaryings,
    normal_sample: vec2<f32>,
) -> vec3<f32> {
    let slopes = normal_slope(normal_sample);
    return slope_normal(slopes, input.normal_fog.xyz, input.tangent, input.bitangent);
}

fn native_model_atlas_irradiance(
    normal: vec3<f32>,
    grid_coords: vec3<f32>,
    scene: NativeModelScene,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec3<f32> {
    let major_axis = max(max(abs(normal.z), abs(normal.y)), abs(normal.x));
    let lighting_direction = (normal * scene.lighting_lookup_scale.xyz) / major_axis;
    let sample = textureSample(model_lighting, model_lighting_sampler,
        lighting_direction + grid_coords);
    return sample.rgb * sample.rgb;
}

fn native_model_diffuse_lighting(
    normal: vec3<f32>,
    grid_coords: vec3<f32>,
    normal_fog: vec4<f32>,
    fog_color: vec3<f32>,
    colored: vec3<f32>,
    irradiance_scale: vec3<f32>,
    scene: NativeModelScene,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec3<f32> {
    let irradiance = native_model_atlas_irradiance(normal, grid_coords, scene,
        model_lighting, model_lighting_sampler) * irradiance_scale;
    let diffuse = colored * colored;
    capture_diffuse(normal, diffuse);
    let fog_delta = fma(irradiance * diffuse, vec3<f32>(32.0), -fog_color);
    let fogged = fma(vec3<f32>(normal_fog.w), fog_delta, fog_color);
    return sqrt(fogged * scene.world.hdr_control0.x);
}

fn native_model_diffuse_fragment(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let normal = native_model_mapped_normal(input, normal_sample.rg);
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let result = native_model_diffuse_lighting(normal, input.grid_coords_and_vis.xyz,
        input.normal_fog, input.fog_color, color_sample.rgb * input.color.rgb,
        input.grid_correction, scene, model_lighting, model_lighting_sampler);
    return vec4<f32>(result, 1.0);
}

fn native_model_geometric_diffuse_fragment(
    input: NativeModelGeometricVaryings,
    scene: NativeModelScene,
    alpha_test: bool, vertex_occlusion: bool,
    color_map: texture_2d<f32>, color_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec4<f32> {
    let normal = unit_direction(input.normal_fog.xyz);
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let result = native_model_diffuse_lighting(normal, input.grid_coords_and_vis.xyz,
        input.normal_fog, input.fog_color, color_sample.rgb * input.color.rgb,
        input.grid_correction * select(1.0, input.color.a, vertex_occlusion), scene, model_lighting, model_lighting_sampler);
    if alpha_test && fma(color_sample.a, input.color.a, -0.501960813999176) < 0.0 {
        discard;
    }
    return vec4<f32>(result, select(1.0, color_sample.a * input.color.a, alpha_test));
}

fn native_model_alpha_diffuse_fragment(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec4<f32> {
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let colored = color_sample * input.color;
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let normal = native_model_mapped_normal(input, normal_sample.rg);
    let result = native_model_diffuse_lighting(normal, input.grid_coords_and_vis.xyz,
        input.normal_fog, input.fog_color, colored.rgb, vec3<f32>(1.0), scene,
        model_lighting, model_lighting_sampler);
    // Implicit derivatives require uniform control flow until sampling finishes.
    if fma(color_sample.a, input.color.a, -0.501960813999176) < 0.0 {
        discard;
    }
    return vec4<f32>(result, colored.a);
}

fn native_model_specular_lighting(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    occlusion: NativeModelOcclusion,
    normal: vec3<f32>,
    reflected: vec3<f32>,
    colored: vec3<f32>,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec3<f32> {
    capture_specular_occlusion(occlusion.occlusion_amount.x);
    let reflection = (reflected * occlusion.occlusion_amount.y)
        * input.reflection_correction;
    let irradiance = native_model_atlas_irradiance(normal,
        input.grid_coords_and_vis.xyz, scene, model_lighting, model_lighting_sampler)
        * occlusion.occlusion_amount.z * input.grid_correction;
    let diffuse = colored * colored;
    capture_diffuse(normal, diffuse);
    let lit = fma(irradiance * diffuse, vec3<f32>(32.0), reflection);
    let fogged = fma(vec3<f32>(input.normal_fog.w), lit - input.fog_color, input.fog_color);
    return sqrt(fogged * scene.world.hdr_control0.x);
}

fn native_model_normal_specular_fragment(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    occlusion: NativeModelOcclusion,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let normal = native_model_mapped_normal(input, normal_sample.rg);
    let specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex.xyz,
        normal, specular, reflection_probe, reflection_sampler);
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let result = native_model_specular_lighting(input, scene, occlusion, normal,
        reflected, color_sample.rgb * input.color.rgb, model_lighting, model_lighting_sampler);
    return vec4<f32>(result, 1.0);
}

fn native_model_blended_specular_fragment(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    occlusion: NativeModelOcclusion,
    unattenuated_reflection: bool,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let normal = native_model_mapped_normal(input, normal_sample.rg);
    let specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex.xyz,
        normal, specular, reflection_probe, reflection_sampler);
    capture_specular_occlusion(occlusion.occlusion_amount.x);
    var reflection = (reflected * occlusion.occlusion_amount.y) * input.reflection_correction;
    let colored = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv) * input.color;
    if unattenuated_reflection {
        reflection = reflection / colored.a;
    }
    let irradiance = native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, model_lighting, model_lighting_sampler) * occlusion.occlusion_amount.z;
    let diffuse = colored.rgb * colored.rgb;
    capture_diffuse(normal, diffuse);
    let lit = fma(irradiance * diffuse, vec3<f32>(32.0), reflection);
    let fog = colored.a * input.fog_color;
    let delta = fma(lit, vec3<f32>(colored.a), -fog);
    let fogged = fma(vec3<f32>(input.normal_fog.w), delta, fog);
    let alpha = sqrt(colored.a);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}

fn native_model_alpha_specular_fragment(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    occlusion: NativeModelOcclusion,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let colored = color_sample * input.color;
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let normal = native_model_mapped_normal(input, normal_sample.rg);
    let specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex.xyz,
        normal, specular, reflection_probe, reflection_sampler);
    let result = native_model_specular_lighting(input, scene, occlusion, normal,
        reflected, colored.rgb, model_lighting, model_lighting_sampler);
    if fma(color_sample.a, input.color.a, -0.501960813999176) < 0.0 {
        discard;
    }
    return vec4<f32>(result, colored.a);
}

fn native_model_vertex_occlusion_fragment(
    input: NativeModelVaryings,
    scene: NativeModelScene,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv);
    let normal = native_model_mapped_normal(input, normal_sample.rg);
    let color_sample = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv);
    let probe = gloss_probe(input.eye_to_vertex.xyz, normal, color_sample.a, reflection_probe, reflection_sampler);
    let reflected = (probe * input.color.a) * input.reflection_correction;
    let irradiance = native_model_atlas_irradiance(normal,
        input.grid_coords_and_vis.xyz, scene, model_lighting, model_lighting_sampler)
        * input.color.a * input.grid_correction;
    let colored = color_sample.rgb * input.color.rgb;
    let diffuse = colored * colored;
    capture_diffuse(normal, diffuse);
    let lit = fma(diffuse * irradiance, vec3<f32>(32.0), reflected);
    let fogged = fma(vec3<f32>(input.normal_fog.w), lit - input.fog_color, input.fog_color);
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), 1.0);
}

fn native_model_blended_diffuse(
    normal: vec3<f32>, grid_coords: vec3<f32>, correction: vec3<f32>,
    normal_fog: vec4<f32>, fog_color: vec3<f32>, colored: vec4<f32>,
    scene: NativeModelScene, atlas: texture_3d<f32>, atlas_sampler: sampler,
) -> vec4<f32> {
    let irradiance = native_model_atlas_irradiance(normal, grid_coords, scene, atlas, atlas_sampler) * correction;
    let diffuse = colored.rgb * colored.rgb;
    capture_diffuse(normal, diffuse);
    let lit = (irradiance * diffuse) * colored.a;
    let fog = colored.a * fog_color;
    let delta = fma(lit, vec3<f32>(32.0), -fog);
    let fogged = fma(vec3<f32>(normal_fog.w), delta, fog);
    let alpha = sqrt(colored.a);
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}

fn native_model_geometric_specular_fragment(
    input: NativeModelGeometricVaryings, scene: NativeModelScene,
    occlusion: NativeModelOcclusion, transparent: bool,
    color_map: texture_2d<f32>, color_sampler: sampler,
    specular_map: texture_2d<f32>, specular_sampler: sampler,
    atlas: texture_3d<f32>, atlas_sampler: sampler,
    probe: texture_cube<f32>, probe_sampler: sampler,
) -> vec4<f32> {
    let normal = unit_direction(input.normal_fog.xyz);
    let specular = sample_material(scene.world.texture_mip_scale, specular_map, specular_sampler, input.uv);
    let reflected = native_world_plain_specular_reflection(input.eye_to_vertex.xyz,
        normal, specular, probe, probe_sampler);
    capture_specular_occlusion(occlusion.occlusion_amount.x);
    let reflection = (reflected * occlusion.occlusion_amount.y) * input.reflection_correction;
    let irradiance = (native_model_atlas_irradiance(normal, input.grid_coords_and_vis.xyz,
        scene, atlas, atlas_sampler) * occlusion.occlusion_amount.z) * input.grid_correction;
    let colored = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv) * input.color;
    let diffuse = colored.rgb * colored.rgb;
    capture_diffuse(normal, diffuse);
    let lit = fma(irradiance * diffuse, vec3<f32>(32.0), reflection);
    var delta = lit - input.fog_color;
    var fog = input.fog_color;
    var alpha = 1.0;
    if transparent {
        fog = colored.a * fog;
        delta = fma(lit, vec3<f32>(colored.a), -fog);
        alpha = sqrt(colored.a);
    }
    let fogged = fma(vec3<f32>(input.normal_fog.w), delta, fog);
    if transparent && !(alpha > 0.0) { discard; }
    return vec4<f32>(sqrt(fogged * scene.world.hdr_control0.x), alpha);
}

fn native_model_detail_diffuse_fragment(
    input: NativeModelVaryings, scene: NativeModelScene, detail_scale: vec4<f32>,
    color_map: texture_2d<f32>, color_sampler: sampler,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    detail_map: texture_2d<f32>, detail_sampler: sampler,
    model_lighting: texture_3d<f32>, model_lighting_sampler: sampler,
) -> vec4<f32> {
    let detail = sample_material(scene.world.texture_mip_scale, detail_map, detail_sampler, input.uv * detail_scale.xy).rg;
    let base = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv).rg;
    let scale = vec2<f32>(4.015748023986816);
    let bias = vec2<f32>(-2.0157480239868164);
    let slopes = fma(vec2<f32>(detail_scale.z), fma(detail, scale, bias), fma(base, scale, bias));
    let normal = slope_normal(slopes, input.normal_fog.xyz, input.tangent, input.bitangent);
    let color = sample_material(scene.world.texture_mip_scale, color_map, color_sampler, input.uv).rgb * input.color.rgb;
    return vec4<f32>(native_model_diffuse_lighting(normal, input.grid_coords_and_vis.xyz,
        input.normal_fog, input.fog_color, color, input.grid_correction, scene,
        model_lighting, model_lighting_sampler), 1.0);
}
