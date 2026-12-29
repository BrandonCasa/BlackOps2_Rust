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

// Use the HUD's prefiltered mips at small sizes. Inset by half a texel
// of the coarser mip so neither bilinear footprint crosses a frame edge.
fn strip_sample(strip: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let cell = vec2<f32>(textureDimensions(strip)) / vec2<f32>(1.0, 32.0);
    let footprint = fwidth(uv) * cell;
    let limit = min(f32(textureNumLevels(strip) - 1u), floor(log2(max(1.0, cell.y))));
    let lod = clamp(log2(max(1.0, max(footprint.x, footprint.y))), 0.0, limit);
    let inset = min(vec2<f32>(0.5), 0.5 * exp2(ceil(lod)) / cell);
    let local = clamp(uv, inset, 1.0 - inset);
    return textureSampleLevel(strip, linear_sampler, vec2<f32>(local.x, (frame.x + local.y) / 32.0), lod);
}

@fragment
fn fragment(input: UiVertexOutput) -> @location(0) vec4<f32> {
    let shadow = strip_sample(smoke, input.uv).a;
    let green = strip_sample(glow, input.uv);
    // The original black layer attenuates the scene, then green light adds over it.
    return vec4<f32>(green.rgb * green.a, shadow) * frame.y;
}
