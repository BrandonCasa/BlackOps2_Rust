import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
};

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    let surface = pbr_input_from_standard_material(in, front);
    let color = surface.material.base_color;
    // Apply a gentle shoulder to flame and tracer peaks to retain core detail
    // in the native UNORM target. Leave smoke and thin edges unchanged.
    let rgb = sqrt(max(color.rgb, vec3<f32>(0.0)));
    let peak = max(rgb.r, max(rgb.g, rgb.b)) * color.a;
    let scale = 1.0 / (1.0 + 0.2 * max(peak - 1.0, 0.0));
    // Bevy still applies the material's blend convention to the original alpha.
    let encoded = vec4<f32>(rgb * scale, color.a);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, encoded);
    return out;
}
