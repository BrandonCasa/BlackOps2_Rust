import bevy_pbr::render::{
    mesh_view_bindings::view,
    pbr_functions::calculate_tbn_mikktspace,
    pbr_types::PbrInput,
};
import package::rendering::native_world::{normal_slope, slope_normal, surface_probe};
import package::rendering::native_scripted_model::emissive_probe;
import package::rendering::native_brdf::direct_specular;
import package::rendering::native_gbuffer::guide_roughness;

struct GearSample {
    position: vec4f,
    direction: vec4f,
    direct: vec4f,
    ambient: array<vec4f, 9>,
}

struct GearFrame {
    parameters: vec4f,
    probe: array<vec4f, 3>,
    samples: array<GearSample>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<storage, read> frame: GearFrame;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var environment: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var environment_sampler: sampler;

// MP supplies the original T6 BC5 slope bytes even in the glTF-only case.
// Tiled surface detail adds a scaled slope before normalization.
fn weapon_normal(uv: vec2f, normal: vec3f, tangent: vec4f,
    base: texture_2d<f32>, detail: texture_2d<f32>, filtering: sampler, scale: vec3f) -> vec3f {
    var slope = normal_slope(textureSampleBias(base, filtering, uv, view.mip_bias).rg);
    if scale.z != 0. {
        let layer = textureSampleBias(detail, filtering, uv * scale.xy, view.mip_bias);
        slope += normal_slope(layer.rg) * scale.z;
    }
    let basis = calculate_tbn_mikktspace(normal, tangent);
    return slope_normal(slope, basis[2], basis[0], basis[1]);
}

// The view layer occupies the last 1/64 of reverse depth. In particular,
// the two hands on one weapon must sample the same part of the light grid.
fn sample_index(position: vec3f, z: f32) -> u32 {
    var index = 0u;
    if z < 63.0 / 64.0 {
        var best = 1e12;
        for (var i = 0u; i < u32(frame.parameters.y); i++) {
            let offset = position - frame.samples[i].position.xyz;
            let distance2 = dot(offset, offset);
            if distance2 < best {
                best = distance2;
                index = i;
            }
        }
    }
    return index;
}

fn irradiance(c: array<vec4f, 9>, n: vec3f) -> vec3f {
    let first = c[0].rgb + c[1].rgb * n.x + c[2].rgb * n.y + c[3].rgb * n.z;
    let second = c[4].rgb * n.z * n.x + c[5].rgb * n.z * n.y + c[6].rgb * n.y * n.x
        + c[7].rgb * (3.0 * n.z * n.z - 1.0) + c[8].rgb * (n.x * n.x - n.y * n.y);
    return clamp(first + second, vec3f(0.0), vec3f(32.0));
}

// Light grids and cubemaps are Z-up. The skinned forward path is Y-up.
fn grid_direction(d: vec3f) -> vec3f {
    return vec3f(d.x, -d.z, d.y);
}

// As in native_model_vertex_lighting_with_basis, probe correction uses
// the geometry, independently of the normal map's detail and gloss.
fn reflection_correction(sample: GearSample, normal: vec3f) -> vec3f {
    let n = grid_direction(normalize(normal));
    let q = vec4f(n.z * n.x, n.y * n.z, n.x * n.y, n.x * n.x - n.y * n.y);
    let strength = dot(frame.probe[1], vec4f(n, 1.)) + dot(frame.probe[2], q) + frame.probe[0].w * n.z * n.z;
    return max(irradiance(sample.ambient, n), vec3f(.1)) / max(frame.probe[0].rgb * strength, vec3f(.1));
}

fn shade_emissive(surface: PbrInput, emission: vec3f, lighting: vec2f) -> vec4f {
    let sample = frame.samples[sample_index(surface.world_position.xyz, surface.frag_coord.z)];
    let probe = emissive_probe(grid_direction(-surface.V), grid_direction(surface.N),
        lighting.y, environment, environment_sampler);
    let lit = emission + lighting.x * probe * reflection_correction(sample, surface.world_normal);
    return vec4f(sqrt(max(vec3f(0.), lit * frame.parameters.x)), 1.);
}

fn shade(surface: PbrInput, mapped_gloss: f32, amounts: vec2f) -> vec4f {
    let m = surface.material;
    let sample = frame.samples[sample_index(surface.world_position.xyz, surface.frag_coord.z)];
    let n = grid_direction(surface.N);
    let v = grid_direction(surface.V);
    let ambient = irradiance(sample.ambient, n);
    let correction = reflection_correction(sample, surface.world_normal);
    let roughness = clamp(m.perceptual_roughness, .04, 1.);
    let fallback = saturate(log2(max(1., 2. / pow(roughness, 4.) - 2.)) / 13.);
    let gloss = select(fallback, mapped_gloss, mapped_gloss >= 0.);
    let diffuse = m.base_color.rgb * (1. - m.metallic);
    let f0 = mix(.16 * m.reflectance * m.reflectance, m.base_color.rgb, m.metallic);
    let indirect = surface_probe(-v, n, gloss, f0, environment, environment_sampler) * correction;
    let l = sample.direction.xyz;
    let sun = sample.direct.rgb * saturate(dot(n, l));
    // weapon_detail_lighting uses red for ambient and direct specular,
    // green for the corrected environment reflection.
    // surface_probe chooses the native direct-highlight width separately
    // from its cubemap footprint. Keep both tied to the unmodified gloss.
    let width = select(roughness, guide_roughness, mapped_gloss >= 0.);
    let direct = direct_specular(n, v, l, width, f0) * sun * surface.diffuse_occlusion;
    let color = diffuse * (ambient * surface.diffuse_occlusion + sun)
        + indirect * surface.specular_occlusion * amounts.x + direct * amounts.y;
    let encoded = sqrt(max(vec3f(0.), color * frame.parameters.x + m.emissive.rgb));
    return vec4f(encoded, m.base_color.a);
}
