import package::rendering::native_gbuffer::{filtered_roughness, pixel_variance};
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
    // Derive before wrapping. Across a tile seam fract() would force the coarsest mip.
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
        let facets = textureSampleGrad(secondary, pattern_sampler, uv, dx, dy).rg;
        let alignment = dot(surface.N, surface.V);
        let phase = 38.0 * alignment + 17.0 * facets.x + 9.0 * sample_color.b;
        // A phase jump between stones is intentional. Only average toward the
        // lobe mean when the viewing angle varies rapidly within a pixel.
        let glint = pow(max(0.0, cos(phase)), 36.0);
        let shine = mix(glint, 0.06603, smoothstep(0.25, 2.0, 38.0 * fwidth(alignment)));
        color = mix(vec3<f32>(0.14, 0.2, 0.25), vec3<f32>(0.91, 0.98, 1.), facets.y);
        radiance = color * shine * 3.;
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
    surface.material.emissive = vec4<f32>(radiance, 1.);
    surface.material.perceptual_roughness = filtered_roughness(
        surface.material.perceptual_roughness, pixel_variance(surface.N));
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(surface);
    out.color = main_pass_post_lighting_processing(surface, out.color);
    out.color = vec4<f32>(sqrt(max(out.color.rgb, vec3<f32>(0.0))), 1.);
    return out;
}
