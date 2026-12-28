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
    let uv = fract(tile);
    let sample_color = textureSampleGrad(pattern, pattern_sampler, uv, dpdx(tile), dpdy(tile));
    let finish_type = u32(finish.response.x);
    let base = surface.material.base_color.rgb;
    let detail = clamp(dot(base, vec3<f32>(0.62, 1.2, 0.18)) + 0.68, 0.64, 1.24);
    var color = sample_color.rgb;
    var radiance = vec3<f32>(0.);
    if finish_type == 2u {
        let facets = textureSample(secondary, pattern_sampler, uv).rg;
        let alignment = dot(surface.N, surface.V);
        let shine = pow(max(0., cos(38. * alignment + 17. * facets.x + 9. * sample_color.b)), 36.);
        color = mix(vec3<f32>(0.14, 0.2, 0.25), vec3<f32>(0.91, 0.98, 1.), facets.y);
        radiance = color * shine * 3.;
    } else if finish_type == 3u {
        radiance = textureSample(secondary, pattern_sampler, uv).rgb * 1.7;
    } else if finish_type == 4u {
        let drift = globals.time * vec2<f32>(0.043, 0.071);
        let heat = textureSample(distortion, pattern_sampler, fract(tile + drift)).rg;
        let embers = textureSample(secondary, pattern_sampler, fract(tile - drift + 0.11 * heat)).rgb;
        let mask = textureSample(reveal, pattern_sampler, uv).r;
        radiance = embers * smoothstep(0.01, 0.45, mask + 0.25 * heat.r) * 2.3;
    } else if finish_type == 5u {
        let drift = vec2<f32>(0., globals.time * 0.041);
        let layer = textureSample(secondary, pattern_sampler, fract(tile + drift)).rgb;
        let bright = textureSample(reveal, pattern_sampler, uv).rgb;
        color = mix(color, layer, sample_color.a);
        radiance = bright * (1.2 + 0.4 * sin(globals.time * 1.9));
    }
    surface.material.base_color = vec4<f32>(color * detail, 1.);
    surface.material.emissive = vec4<f32>(radiance, 1.);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(surface);
    out.color = main_pass_post_lighting_processing(surface, out.color);
    out.color = vec4<f32>(sqrt(max(out.color.rgb, vec3<f32>(0.0))), 1.);
    return out;
}
