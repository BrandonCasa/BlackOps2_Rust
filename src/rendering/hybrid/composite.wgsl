@group(0) @binding(0) var radiance: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let position = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(position * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let linear = textureLoad(radiance, vec2i(position.xy), 0).rgb;
    // Match the UNORM value reconstructed by dlss_inputs when it tests
    // whether transparency changed this pixel. HDR stays in radiance.
    return vec4f(sqrt(saturate(linear)), 1.0);
}
