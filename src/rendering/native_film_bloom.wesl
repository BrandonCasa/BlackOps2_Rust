struct BloomConstants {
    thresholds: vec4<f32>, input_scale: vec4<f32>, input_bias: vec4<f32>,
    gamma: vec4<f32>, output_scale: vec4<f32>, output_bias: vec4<f32>,
    rgb_high: vec4<f32>, rgb_low: vec4<f32>, y_high: vec4<f32>, y_low: vec4<f32>,
    grid: vec4<u32>,
}
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(2) var<uniform> controls: BloomConstants;
struct Input { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

// Evaluate the two authored knees per *source* sample before integrating.
// A thin, intense emitter should survive the same way at any subpixel phase.
fn highlights(encoded: vec3f) -> vec4f {
    let linear = encoded * encoded * 4.0;
    let y = dot(linear, vec3f(0.2126, 0.7152, 0.0722));
    let t = controls.thresholds;
    let width = max(t.zw - t.xy, vec2f(1e-6));
    let ramp = smoothstep(vec2f(0.0), width, vec2f(y) - t.xy);
    let mapped = saturate(fma(vec4f(linear, y) * ramp.xxxy, controls.input_scale, controls.input_bias));
    return fma(pow(mapped, controls.gamma), controls.output_scale, controls.output_bias);
}

@fragment
fn downsample(input: Input) -> @location(0) vec4f {
    let size = textureDimensions(source_image);
    let scale = vec2f(size) / vec2f(controls.grid.xy);
    let lower = floor(input.position.xy) * scale;
    let upper = min(lower + scale, vec2f(size));
    let first = vec2u(lower);
    let last = vec2u(ceil(upper));
    var sum = vec4f(0.0);
    for (var y = first.y; y < last.y; y++) {
        for (var x = first.x; x < last.x; x++) {
            let p = vec2f(f32(x), f32(y));
            let overlap = min(upper, p + 1.0) - max(lower, p);
            sum += highlights(textureLoad(source_image, vec2u(x,y), 0).rgb) * (overlap.x * overlap.y);
        }
    }
    return sum / (scale.x * scale.y);
}
