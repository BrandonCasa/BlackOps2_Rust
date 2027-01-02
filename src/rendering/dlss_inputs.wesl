@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;
struct Reprojection {
    world_from_clip: mat4x4<f32>,
    clip_from_world: mat4x4<f32>,
    previous_clip_from_world: mat4x4<f32>,
    render_size: vec4<f32>,
    jitter_delta: vec4<f32>,
    eye: vec4<f32>,
}
@group(0) @binding(2) var<uniform> reprojection: Reprojection;
@group(0) @binding(3) var before_transparency: texture_2d<f32>;
@if(!RR)
@group(0) @binding(4) var previous_reactive: texture_2d<f32>;
@if(HYBRID)
@group(0) @binding(5) var traced_scene: texture_2d<f32>;
@if(RR)
@group(0) @binding(6) var normal_roughness: texture_2d<f32>;
@if(HYBRID && RR)
@group(0) @binding(7) var<storage, read> history: array<u32>;
@if(HYBRID && RR)
@group(0) @binding(8) var lit_normal: texture_storage_2d<rgba16float, write>;

// Split-sum GGX fit from Ray Tracing Gems, chapter 32.
@if(RR)
fn specular_albedo(roughness: f32, cosine: f32) -> f32 {
    let a = roughness * roughness;
    let y = vec3<f32>(1.0, a, a * a * a);
    let x = vec3<f32>(1.0, cosine, cosine * cosine * cosine);
    let bias = ((0.99044 - 1.28514 * cosine) + a * (1.29678 - 0.755907 * cosine)) /
        dot(y, vec3<f32>(
            dot(x, vec3<f32>(1.0, 2.92338, 59.4188)),
            dot(x, vec3<f32>(20.3225, -27.0302, 222.592)),
            dot(x, vec3<f32>(121.563, 626.13, 316.627))));
    let z = vec3<f32>(1.0, cosine * cosine, x.z);
    let scale = ((0.0365463 + 3.32707 * cosine) + a * (9.0632 - 9.04756 * cosine)) /
        dot(y, vec3<f32>(
            dot(z, vec3<f32>(1.0, 3.59685, -1.36772)),
            dot(z, vec3<f32>(9.04401, -16.3174, 9.22949)),
            dot(z, vec3<f32>(5.56589, 19.7886, -20.2123))));
    let f0 = select(0.04, 0.02037, roughness < 0.0625);
    return saturate(f0 * max(scale, 0.0) + max(bias, 0.0));
}

fn can_reproject(current: vec4<f32>, previous: vec4<f32>) -> bool {
    return min(current.w, previous.w) > 1e-5;
}

fn motion_vector(current: vec4<f32>, previous: vec4<f32>) -> vec2<f32> {
    if !can_reproject(current, previous) {
        return vec2<f32>(0.0);
    }
    return (current.xy / current.w - previous.xy / previous.w) * vec2<f32>(0.5, -0.5);
}

struct Input { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
struct Output {
    @location(0) color: vec4<f32>,
    @location(1) motion: vec2<f32>,
    @if(!RR) @location(2) bias: f32,
    @if(!RR) @location(3) reactive: f32,
    @if(RR) @location(2) specular: vec4<f32>,
    @if(RR) @location(3) reflected_motion: vec2<f32>,
    @builtin(frag_depth) depth: f32,
}
@fragment
fn fragment(input: Input) -> Output {
    let pixel = vec2<i32>(input.position.xy);
    let encoded = textureLoad(scene, pixel, 0);
    var linear = encoded.rgb * encoded.rgb;
    let z = textureLoad(depth, pixel, 0);
    let ndc = input.position.xy / reprojection.render_size.xy * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let world = reprojection.world_from_clip * vec4<f32>(ndc, z, 1.0);
    let current = reprojection.clip_from_world * world;
    let previous = reprojection.previous_clip_from_world * world;
    let velocity = motion_vector(current, previous);
    var output: Output;
    var opaque: vec3<f32>;
    @if(!RR) { opaque = textureLoad(before_transparency, pixel, 0).rgb; }
    var specular_distance = -1.0;
    @if(HYBRID) {
        let traced = textureLoad(traced_scene, pixel, 0);
        if traced.a >= 0.0 {
            opaque = sqrt(saturate(traced.rgb));
            if all(abs(opaque - encoded.rgb) <= vec3<f32>(0.501 / 255.0)) {
                // A particle or glass layer drawn over the reflection moves
                // with the visible surface, not the virtual hit behind it.
                specular_distance = traced.a;
                linear = traced.rgb;
                opaque = encoded.rgb;
            }
        }
    }
    @if(RR) {
        output.reflected_motion = velocity;
        var material = textureLoad(normal_roughness, pixel, 0);
        material.w = saturate(abs(material.w));
        if z > 0.0 && dot(material.xyz, material.xyz) > 0.5 {
            let offset = world.xyz - reprojection.eye.xyz * world.w;
            let ray = offset * inverseSqrt(max(dot(offset, offset), 1e-12));
            material = vec4<f32>(faceForward(normalize(material.xyz), ray, material.xyz), material.w);
            @if(HYBRID) {
                if specular_distance >= 0.0 {
                    let stride = (u32(reprojection.render_size.x) + 3u) >> 2u;
                    let word = history[u32(pixel.y) * stride + (u32(pixel.x) >> 2u)];
                    material.w = unpack4x8unorm(word)[u32(pixel.x) & 3u];
                }
            }
            let reflectance = specular_albedo(material.w, saturate(abs(dot(material.xyz, ray))));
            output.specular = vec4<f32>(vec3<f32>(reflectance), 1.0);
            if specular_distance > 0.0 {
                // Undo the weapon depth mapping before extending the ray to the virtual hit.
                let scene_z = select(z, (z - 63.0 / 64.0) * 2560.0, z > 63.0 / 64.0);
                let surface = reprojection.world_from_clip * vec4<f32>(ndc, scene_z, 1.0);
                let virtual_hit = surface + vec4<f32>(ray * (specular_distance * surface.w), 0.0);
                output.reflected_motion = motion_vector(
                    current, reprojection.previous_clip_from_world * virtual_hit);
            }
        } else {
            material = vec4<f32>(0.0);
        }
        @if(HYBRID) {
            textureStore(lit_normal, pixel, material);
        }
    }
    output.color = vec4<f32>(linear, encoded.a);
    output.motion = velocity;
    @if(!RR) {
        let difference = abs(encoded.rgb - opaque);
        let brightness = max(max(max(encoded.r, encoded.g), encoded.b), max(max(opaque.r, opaque.g), opaque.b));
        let reactive = clamp(max(max(difference.r, difference.g), difference.b) / max(brightness, 1.0 / 255.0), 0.0, 1.0);
        let previous_uv = (input.position.xy + reprojection.jitter_delta.xy) / reprojection.render_size.xy - velocity;
        var old_reactive = 0.0;
        if reprojection.render_size.z > 0.0 && all(previous_uv >= vec2<f32>(0.0)) && all(previous_uv < vec2<f32>(1.0)) {
            old_reactive = textureLoad(previous_reactive, vec2<i32>(previous_uv * reprojection.render_size.xy), 0).r;
        }
        output.bias = max(reactive, old_reactive);
        output.reactive = reactive;
    }
    output.depth = z;
    return output;
}
