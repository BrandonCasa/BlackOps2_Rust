struct BloomConstants {
    thresholds: vec4<f32>, input_scale: vec4<f32>, input_bias: vec4<f32>,
    gamma: vec4<f32>, output_scale: vec4<f32>, output_bias: vec4<f32>,
    rgb_high: vec4<f32>, rgb_low: vec4<f32>, y_high: vec4<f32>, y_low: vec4<f32>,
    step: vec4<f32>,
}
@group(0) @binding(0) var source_image: texture_2d<f32>;
@group(0) @binding(1) var linear_clamp: sampler;
@group(0) @binding(2) var<uniform> controls: BloomConstants;
@group(0) @binding(3) var low_image: texture_2d<f32>;
struct Input { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

// Integrate radiance over the source pixels covered by a bloom texel.
// Fixed offsets can skip an entire thin light as it moves across the frame.
fn scene_light(input: Input) -> vec3<f32> {
    let source = textureDimensions(source_image);
    let output = vec2u(round(1.0 / fwidth(input.uv)));
    let cell = vec2u(input.position.xy);
    let first = (cell * source + output / 2u) / output;
    let last = ((cell + 1u) * source + output / 2u) / output;

    // Up to 6x6 groups of four texels cover a 4K frame. Spread them over larger footprints.
    let span = vec2f(max(last - first, vec2u(1u)));
    let size = min(span, vec2f(12.0));
    let origin = vec2f(first) * controls.step.xy;
    let stride = controls.step.xy * (span / size);
    var energy = vec3f(0.0);
    for (var y = 1.0; y <= size.y; y += 2.0) {
        for (var x = 1.0; x <= size.x; x += 2.0) {
            let uv = fma(vec2f(x, y), stride, origin);
            let r = textureGather(0, source_image, linear_clamp, uv);
            let g = textureGather(1, source_image, linear_clamp, uv);
            let b = textureGather(2, source_image, linear_clamp, uv);
            // Discard the extra column or row on odd footprints in WGSL gather order.
            let valid = select(vec2f(0.0), vec2f(1.0), vec2f(x, y) < size);
            let mask = vec4f(valid.y, valid.x * valid.y, valid.x, 1.0);
            energy += vec3f(dot(r * r, mask), dot(g * g, mask), dot(b * b, mask));
        }
    }
    return energy * (4.0 / (size.x * size.y));
}

@fragment fn downsample(input: Input) -> @location(0) vec4<f32> {
    let linear = scene_light(input);
    let y = dot(linear, vec3<f32>(0.2126, 0.7152, 0.0722));
    let t = controls.thresholds;
    // A zero-width knee is a hard threshold. Avoid 0/0 on black frames.
    let width = max(t.zw - t.xy, vec2<f32>(1e-6));
    let ramp = smoothstep(vec2<f32>(0.0), width, vec2<f32>(y) - t.xy);
    let mapped = saturate(fma(vec4<f32>(linear, y) * ramp.xxxy, controls.input_scale, controls.input_bias));
    return fma(pow(mapped, controls.gamma), controls.output_scale, controls.output_bias);
}

@fragment fn convolution(input: Input) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let offset = controls.step.xy * 0.75;
    let a = textureSample(source_image, linear_clamp, uv - offset);
    let b = textureSample(source_image, linear_clamp, uv + vec2<f32>(offset.x, -offset.y));
    let c = textureSample(source_image, linear_clamp, uv + vec2<f32>(-offset.x, offset.y));
    let d = textureSample(source_image, linear_clamp, uv + offset);
    return (a + b + c + d) * 0.25;
}

// Nine-tap binomial kernel folded into five bilinear reads. Both axes
// are centered on the output pixel, with weights summing to one.
fn blur(uv: vec2<f32>, axis: vec2<f32>) -> vec4<f32> {
    let inner = axis * (112.0 / 84.0);
    let outer = axis * (28.0 / 9.0);
    let center = textureSample(source_image, linear_clamp, uv);
    let near = textureSample(source_image, linear_clamp, uv - inner)
             + textureSample(source_image, linear_clamp, uv + inner);
    let far = textureSample(source_image, linear_clamp, uv - outer)
            + textureSample(source_image, linear_clamp, uv + outer);
    return (center * 70.0 + near * 84.0 + far * 9.0) / 256.0;
}

@fragment fn blur_y(input: Input) -> @location(0) vec4<f32> {
    return blur(input.uv, vec2<f32>(0.0, controls.step.y));
}
@fragment fn blur_x(input: Input) -> @location(0) vec4<f32> {
    return blur(input.uv, vec2<f32>(controls.step.x, 0.0));
}
@fragment fn combine(input: Input) -> @location(0) vec4<f32> {
    let low = textureSample(low_image, linear_clamp, input.uv);
    let high = textureSample(source_image, linear_clamp, input.uv);
    let rgb = fma(high.rgb, controls.rgb_high.rgb, low.rgb * controls.rgb_low.rgb);
    let y = fma(vec3<f32>(high.a), controls.y_high.rgb, low.a * controls.y_low.rgb);
    return vec4<f32>(rgb + y, 1.0);
}
