import package::rendering::native_gbuffer::material_roughness;
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Finish {
    scale_offset: vec4<f32>,
    response: vec4<f32>,
}

const FINISH_PEAK: f32 = 3.0;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> finish: Finish;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var pattern: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var pattern_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var secondary: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var reveal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var distortion: texture_2d<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var surface = pbr_input_from_standard_material(in, front);
    let tile = in.uv * finish.scale_offset.xy + finish.scale_offset.zw;
    // Keep the pattern and scrolling layers on the same mip across UV seams.
    let dx = dpdx(tile);
    let dy = dpdy(tile);
    let uv = fract(tile);
    let sample_color = textureSampleGrad(pattern, pattern_sampler, uv, dx, dy);
    let finish_type = u32(finish.response.x);
    let base = surface.material.base_color.rgb;
    let detail = clamp(dot(base, vec3<f32>(0.62, 1.2, 0.18)) + 0.68, 0.64, 1.24);
    var color = sample_color.rgb;
    var radiance = vec3<f32>(0.);
    if finish_type == 2u {
        // Match the original WarpMap sampling and keep the full angular peak.
        // Averaging phase across pixels turns isolated flashes into a steady glow.
        let facets = textureSample(secondary, pattern_sampler, uv).rg;
        let alignment = dot(surface.N, surface.V);
        let phase = 38.0 * alignment + 17.0 * facets.x + 9.0 * sample_color.b;
        let shine = pow(max(0.0, cos(phase)), 36.0);
        color = mix(vec3<f32>(0.14, 0.2, 0.25), vec3<f32>(0.91, 0.98, 1.), facets.y);
        radiance = color * shine * FINISH_PEAK;
    } else if finish_type == 3u {
        radiance = textureSampleGrad(secondary, pattern_sampler, uv, dx, dy).rgb * 1.7;
    } else if finish_type == 4u {
        let drift = globals.time * vec2<f32>(0.043, 0.071);
        let heat = textureSampleGrad(distortion, pattern_sampler, fract(tile + drift), dx, dy).rg;
        let warped = tile - drift + 0.11 * heat;
        let embers = textureSampleGrad(secondary, pattern_sampler, fract(warped), dpdx(warped), dpdy(warped)).rgb;
        let mask = textureSampleGrad(reveal, pattern_sampler, uv, dx, dy).r;
        radiance = embers * smoothstep(0.01, 0.45, mask + 0.25 * heat.r) * 2.3;
    } else if finish_type == 5u {
        let drift = vec2<f32>(0., globals.time * 0.041);
        let layer = textureSampleGrad(secondary, pattern_sampler, fract(tile + drift), dx, dy).rgb;
        let bright = textureSampleGrad(reveal, pattern_sampler, uv, dx, dy).rgb;
        color = mix(color, layer, sample_color.a);
        radiance = bright * (1.2 + 0.4 * sin(globals.time * 1.9));
    }
    surface.material.base_color = vec4<f32>(color * detail, 1.);
    // These maps specify relative brightness. A full flash reaches white
    // after native film restores 4x radiance. Zero weight skips Bevy's
    // physical camera exposure for emission only.
    surface.material.emissive = vec4<f32>(radiance * (0.25 / FINISH_PEAK), 0.);
    // Metal includes Gold and the trim on Diamond. Both need the authored
    // highlight width to keep bright edges distinct from the darker setting.
    if finish_type != 1u && finish_type != 2u {
        surface.material.perceptual_roughness = material_roughness(
            surface.material.perceptual_roughness, surface.N);
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(surface);
    out.color = main_pass_post_lighting_processing(surface, out.color);
    out.color = vec4<f32>(sqrt(max(out.color.rgb, vec3<f32>(0.0))), 1.);
    return out;
}
