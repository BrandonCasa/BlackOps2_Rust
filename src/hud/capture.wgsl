struct UiVertexOutput {
    @location(0) uv: vec2<f32>,
    @location(1) border_widths: vec4<f32>,
    @location(2) border_radius_x: vec4<f32>,
    @location(3) border_radius_y: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @builtin(position) position: vec4<f32>,
};
@group(1) @binding(0) var<uniform> color: vec4<f32>;
@group(1) @binding(1) var<uniform> progress: f32;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let delta = in.uv - vec2<f32>(0.5);
    let radius = length(delta) * 2.0;
    // Match the original stroke center and integrated width. Filter in
    // screen pixels so the radial and angular edges stay soft at any HUD scale.
    let pixel = max(fwidth(radius), 1e-5);
    let distance = abs(radius - (1.0 - 1.0 / 12.0 - 0.03));
    let ring = 1.0 - smoothstep(0.071667 - 0.5 * pixel, 0.071667 + 0.5 * pixel, distance);
    let turns = atan2(delta.x, -delta.y) / 6.28318530718;
    let arc = abs(fract(turns - 0.5 * progress + 0.5) - 0.5);
    let edge = pixel / (6.28318530718 * max(radius, pixel));
    let filled = saturate(0.5 + (0.5 * progress - arc) / edge);
    let coverage = select(select(filled, 1.0, progress >= 1.0), 0.0, progress <= 0.0);
    return vec4<f32>(color.rgb, color.a * ring * coverage);
}
