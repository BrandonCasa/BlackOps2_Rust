@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_clamp: sampler;
@group(0) @binding(2) var bloom: texture_2d<f32>;
@group(0) @binding(3) var generated_lut: texture_2d<f32>;
struct FilmEffects {
    warp: vec4<f32>,
    screen: vec4<f32>,
}
@group(0) @binding(4) var<uniform> effects: FilmEffects;
@group(0) @binding(5) var electric_shock: texture_2d<f32>;
@group(0) @binding(6) var electric_heat: texture_2d<f32>;

fn shock_frame(uv: vec2<f32>, frame: u32) -> vec3<f32> {
    let cell = vec2<f32>(f32(frame & 3u), f32((frame >> 2u) & 3u));
    return textureSampleLevel(electric_shock, linear_clamp, (uv + cell) * 0.25, 0.0).rgb;
}

fn electric(uv: vec2<f32>, original: vec3<f32>) -> vec3<f32> {
    let t = effects.screen.y;
    let heat_uv = fract(uv + vec2<f32>(0.0, t));
    let heat = textureSampleLevel(electric_heat, linear_clamp, heat_uv, 0.0).xy;
    let moved = saturate(uv + heat * (uv.y * 0.0215147) + vec2<f32>(0.0, 0.005)) - vec2<f32>(0.0, 0.0025);
    let feedback = textureSampleLevel(scene, linear_clamp, moved, 0.0).rgb;
    let frame = t * 15.0;
    let current = u32(frame);
    let layer = mix(shock_frame(uv, current), shock_frame(uv, current + 1u), fract(frame));
    return mix(original, saturate(feedback + layer), effects.screen.z);
}

struct Input { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@fragment fn apply(input: Input) -> @location(0) vec4<f32> {
    var source_uv = input.uv;
    let warp = effects.warp;
    let rewinding = any(warp != vec4<f32>(0.0));
    if rewinding {
        let centered = input.uv * 2.0 - 1.0;
        let radial = vec2<f32>(1.0) - warp.xy * dot(centered, centered);
        source_uv = centered * radial * (0.5 / (vec2<f32>(1.0) - warp.xy)) + 0.5;
    }
    var encoded = textureSample(scene, linear_clamp, source_uv).rgb;
    let light = textureSample(bloom, linear_clamp, source_uv).rgb;
    if rewinding {
        let pixel = 1.0 / vec2<f32>(textureDimensions(scene));
        let split = vec2<f32>(warp.w * pixel.x, 0.0);
        let blur = warp.z * pixel;
        let pair = textureSampleLevel(scene, linear_clamp, source_uv + split, 0.0).rgb
            + textureSampleLevel(scene, linear_clamp, source_uv - split, 0.0).rgb;
        let a = split + blur;
        let b = split + vec2<f32>(-blur.x, blur.y);
        let halo = textureSampleLevel(scene, linear_clamp, source_uv + a, 0.0).rgb
            + textureSampleLevel(scene, linear_clamp, source_uv - a, 0.0).rgb
            + textureSampleLevel(scene, linear_clamp, source_uv + b, 0.0).rgb
            + textureSampleLevel(scene, linear_clamp, source_uv - b, 0.0).rgb;
        encoded = pair * 0.25 + halo * 0.125;
    }
    if effects.screen.z > 0.0 {
        encoded = electric(source_uv, encoded);
    }
    let restored = sqrt(fma(encoded * encoded, vec3<f32>(4.0), light));
    let shoulder = fma(vec3<f32>(1.0) - exp2(fma(restored, vec3<f32>(-5.770780086517334), vec3<f32>(4.328084945678711))), vec3<f32>(0.25), vec3<f32>(0.75));
    let h = select(restored, shoulder, restored > vec3<f32>(0.75));
    let blue = h.b * 31.0;
    let uv = vec2<f32>((floor(blue) * 32.0 + h.r * 31.0 + 0.5) / 1024.0, (h.g * 31.0 + 0.5) / 32.0);
    let a = textureSample(generated_lut, linear_clamp, uv).rgb;
    let b = textureSample(generated_lut, linear_clamp, uv + vec2<f32>(0.03125, 0.0)).rgb;
    var result = fma(vec3<f32>(fract(blue)), b - a, a);
    if effects.screen.w != 0.0 {
        let fade = select(0.0, 1.0, effects.screen.w > 0.0);
        result = mix(result, vec3<f32>(fade), abs(effects.screen.w));
    }
    return vec4<f32>(result, dot(result, vec3<f32>(0.299000, 0.587000, 0.114000)));
}
