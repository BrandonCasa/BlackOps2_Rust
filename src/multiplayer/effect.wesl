import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
};

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    let surface = pbr_input_from_standard_material(in, front);
    let color = surface.material.base_color;
    // The native scene is gamma encoded. Preserve coverage until Bevy applies
    // the particle's additive or premultiplied blend convention.
    let encoded = vec4<f32>(sqrt(max(color.rgb, vec3<f32>(0.0))), color.a);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, encoded);
    return out;
}
