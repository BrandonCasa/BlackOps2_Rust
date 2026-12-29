@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_clamp: sampler;
@group(0) @binding(2) var bloom: texture_2d<f32>;
@group(0) @binding(3) var generated_lut: texture_2d<f32>;
struct FilmEffects {
    warp: vec4<f32>,
    screen: vec4<f32>,
}
@group(0) @binding(4) var<uniform> effects: FilmEffects;
@group(0) @binding(5) var overlay_color: texture_2d<f32>;
@group(0) @binding(6) var overlay_detail: texture_2d<f32>;

fn flame_frame(uv: vec2<f32>, frame: u32) -> vec3<f32> {
    let cell = vec2<f32>(f32(frame & 3u), f32((frame >> 2u) & 3u));
    let inset = 2.0 / vec2<f32>(textureDimensions(overlay_color));
    let local = clamp(uv, inset, 1.0 - inset);
    return textureSampleLevel(overlay_color, linear_clamp, (local + cell) * 0.25, 0.0).rgb;
}

fn flame_distortion(uv: vec2<f32>, original: vec3<f32>) -> vec3<f32> {
    let t = effects.screen.y;
    let heat_uv = fract(uv + vec2<f32>(0.0, t));
    let heat = textureSampleLevel(overlay_detail, linear_clamp, heat_uv, 0.0).xy;
    let moved = saturate(uv + heat * (uv.y * 0.0215147) + vec2<f32>(0.0, 0.005)) - vec2<f32>(0.0, 0.0025);
    let feedback = textureSampleLevel(scene, linear_clamp, moved, 0.0).rgb;
    let frame = t * 15.0;
    let current = u32(frame);
    let layer = mix(flame_frame(uv, current), flame_frame(uv, current + 1u), fract(frame));
    return mix(original, saturate(feedback + layer), abs(effects.screen.z));
}

fn afterlife_mask(center: vec2<f32>, offset: vec2<f32>, phase: f32, step: f32) -> f32 {
    let angle = floor(phase) * step;
    let c = cos(angle);
    let s = sin(angle);
    let rotated = vec2<f32>(dot(center, vec2<f32>(c, s)), dot(center, vec2<f32>(-s, c)));
    let coords = rotated * (2.520593 - 2.680593 * fract(phase)) + 0.5 + offset;
    return textureSampleLevel(overlay_detail, linear_clamp, fract(coords), 0.0).x;
}

fn afterlife(uv: vec2<f32>, original: vec3<f32>) -> vec3<f32> {
    let center = uv - 0.5;
    let slope = textureSampleLevel(overlay_color, linear_clamp, uv, 0.0).xy * 4.015748 - 2.015748;
    let phase = effects.screen.y * 0.175 + vec2<f32>(0.0, 0.5);
    let mask_a = afterlife_mask(center, slope * 0.25, phase.x, 146.978592);
    let mask_b = afterlife_mask(center, slope * 0.25, phase.y, 293.957184);
    let envelope = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), abs(fract(phase) * 2.0 - 1.0) * 2.0);
    let amount = max(mask_a * envelope.y, mask_b * envelope.x);
    let luma = dot(original, vec3<f32>(0.3, 0.59, 0.11));
    let blur = amount * 0.03 * luma * luma;
    let inward = -center * inverseSqrt(max(1e-8, dot(center, center)));
    let sample_uv = uv + inward * blur;
    let color = textureSampleLevel(scene, linear_clamp, sample_uv + vec2<f32>(0.156234, 0.300659) * blur, 0.0).rgb
        + textureSampleLevel(scene, linear_clamp, sample_uv + vec2<f32>(-0.673996, -0.141340) * blur, 0.0).rgb
        + textureSampleLevel(scene, linear_clamp, sample_uv + vec2<f32>(0.333068, -0.542503) * blur, 0.0).rgb
        + textureSampleLevel(scene, linear_clamp, sample_uv + vec2<f32>(0.977288, 0.211027) * blur, 0.0).rgb;
    return color * 0.25;
}

fn vulture(uv: vec2<f32>) -> vec3<f32> {
    let radius = length(uv * 2.0 - 1.0) * 0.707214;
    let vignette = smoothstep(0.1, 0.8, radius);
    let first = fract(uv + effects.screen.y * vec2<f32>(0.01, 0.17));
    let second = fract(uv + effects.screen.y * vec2<f32>(0.013, 0.13));
    let noise = textureSampleLevel(overlay_color, linear_clamp, first, 0.0).x
        * textureSampleLevel(overlay_color, linear_clamp, second, 0.0).x;
    let mask = textureSampleLevel(overlay_detail, linear_clamp, fract(uv * 8.0), 0.0).x;
    return vec3<f32>(0.0, 0.9, 0.0) * (0.4 * effects.screen.x * vignette * noise * mask);
}

// Roll off the peak as one color to retain the hue of fire and neon.
// Blend in the original channel curve to keep the white core of hot lights.
fn film_shoulder(color: vec3<f32>) -> vec3<f32> {
    let knee = 0.75;
    let excess = max(color - knee, vec3<f32>(0.0));
    let mapped = min(color, vec3<f32>(knee)) + 0.25 * (1.0 - exp(-4.0 * excess));
    let peak = max(color.r, max(color.g, color.b));
    let white = max(mapped.r, max(mapped.g, mapped.b));
    return mix(mapped, color * (white / max(peak, 1e-6)), 0.4);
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
    if effects.screen.z != 0.0 {
        encoded = flame_distortion(source_uv, encoded);
    } else if effects.screen.x < 0.0 {
        encoded = afterlife(source_uv, encoded);
    }
    let radiance = fma(encoded * encoded, vec3<f32>(4.0), light);
    let h = film_shoulder(sqrt(max(radiance, vec3<f32>(0.0))));
    let blue = h.b * 31.0;
    let uv = vec2<f32>((floor(blue) * 32.0 + h.r * 31.0 + 0.5) / 1024.0, (h.g * 31.0 + 0.5) / 32.0);
    let a = textureSample(generated_lut, linear_clamp, uv).rgb;
    let b = textureSample(generated_lut, linear_clamp, uv + vec2<f32>(0.03125, 0.0)).rgb;
    var result = fma(vec3<f32>(fract(blue)), b - a, a);
    if effects.screen.x > 0. {
        result += vulture(input.uv);
    }
    // Static interleaved gradient noise, one quantization step peak-to-peak.
    // Dither before fades so blackout and flash frames remain exact.
    let noise = fract(52.9829189 * fract(dot(input.position.xy, vec2<f32>(0.06711056, 0.00583715))));
    result = saturate(result + (noise - 0.5) / 255.0);
    if effects.screen.w != 0.0 {
        let fade = select(0.0, 1.0, effects.screen.w > 0.0);
        result = mix(result, vec3<f32>(fade), abs(effects.screen.w));
    }
    return vec4<f32>(result, dot(result, vec3<f32>(0.299000, 0.587000, 0.114000)));
}
