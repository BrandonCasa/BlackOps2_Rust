struct UiVertexOutput {
    @location(0) uv: vec2<f32>,
    @location(1) border_widths: vec4<f32>,
    @location(2) border_radius_x: vec4<f32>,
    @location(3) border_radius_y: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @builtin(position) position: vec4<f32>,
};
@group(1) @binding(0) var smoke: texture_2d<f32>;
@group(1) @binding(1) var linear_sampler: sampler;
@group(1) @binding(2) var glow: texture_2d<f32>;
@group(1) @binding(3) var<uniform> frame: vec2<f32>;

@fragment
fn fragment(input: UiVertexOutput) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(input.uv.x, (frame.x + input.uv.y) / 32.0);
    let shadow = textureSample(smoke, linear_sampler, uv).a;
    let green = textureSample(glow, linear_sampler, uv);
    // The original black layer attenuates the scene, then green light adds over it.
    return vec4<f32>(green.rgb * green.a, shadow) * frame.y;
}
