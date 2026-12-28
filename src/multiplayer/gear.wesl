import package::rendering::native_gbuffer::{filtered_roughness, pixel_variance};
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var surface = pbr_input_from_standard_material(in, front);
    surface.material.perceptual_roughness = filtered_roughness(
        surface.material.perceptual_roughness, pixel_variance(surface.N));
    surface.material.base_color = alpha_discard(surface.material.flags, surface.material.alpha_cutoff, surface.material.base_color);
    var out: FragmentOutput;
    let lighting = apply_pbr_lighting(surface);
    let color = main_pass_post_lighting_processing(surface, lighting);
    out.color = vec4<f32>(sqrt(max(color.rgb, vec3<f32>(0.0))), 1.0);
    return out;
}
