import package::rendering::dlss_inputs::Reprojection;

@group(0) @binding(0) var source_scene: texture_2d<f32>;
@if(WEAPON)
@group(0) @binding(1) var dlss_input: texture_2d<f32>;

@if(WEAPON)
@group(1) @binding(0) var<uniform> view: Reprojection;
@if(WEAPON)
@group(1) @binding(1) var weapon_color: texture_2d<f32>;
@if(WEAPON)
@group(1) @binding(2) var weapon_depth: texture_depth_2d;
@if(WEAPON)
@group(1) @binding(3) var opaque_scene: texture_2d<f32>;
@if(WEAPON)
@group(1) @binding(4) var scene_depth: texture_depth_2d;
@if(WEAPON)
@group(1) @binding(5) var traced_scene: texture_2d<f32>;

struct FragmentInput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@if(WEAPON)
fn resolve_weapon(input: FragmentInput, reconstructed: vec3<f32>) -> vec3<f32> {
    let pixel = vec2<i32>(input.position.xy);
    let z = textureLoad(weapon_depth, pixel, 0);
    let weapon_plane = 63.0 / 64.0;
    if z <= weapon_plane { return reconstructed; }
    let encoded = textureLoad(weapon_color, pixel, 0).rgb;
    let size = view.render_size.xy;
    let sample = input.uv * size - view.jitter_delta.zw - 0.5;
    let base = vec2<i32>(floor(sample));
    let f = fract(sample);
    let tracing = view.render_size.w > 0.0;
    var coverage = 0.0;
    var low_material = vec3<f32>(0.0);
    var light_min = vec3<f32>(65504.0);
    var light_max = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let delta = vec2<i32>(i % 2, i / 2);
        let weight = 1.0 - abs(vec2<f32>(delta) - f);
        let w = weight.x * weight.y;
        if w <= 0.0 { continue; }
        let q = clamp(base + delta, vec2<i32>(0), vec2<i32>(size) - 1);
        let depth = textureLoad(scene_depth, q, 0);
        if depth <= weapon_plane || abs(depth - z) > (z - weapon_plane) * 0.125 { continue; }
        // Compare the actual DLSS input with the opaque pass. The reactive
        // mask also flags animated camo, which is part of the weapon itself.
        let source = textureLoad(opaque_scene, q, 0).rgb;
        let material = source * source;
        var encoded_opaque = source;
        var light = vec3<f32>(0.0);
        if tracing {
            let traced = textureLoad(traced_scene, q, 0);
            if traced.a >= 0.0 {
                encoded_opaque = sqrt(max(traced.rgb, vec3<f32>(0.0)));
                light = max(traced.rgb - material, vec3<f32>(0.0));
            }
        }
        let input_color = textureLoad(dlss_input, q, 0).rgb;
        let delta_rgb = abs(sqrt(max(input_color, vec3<f32>(0.0))) - encoded_opaque);
        if any(delta_rgb > vec3<f32>(0.501 / 255.0)) { continue; }
        coverage += w;
        if tracing {
            low_material += material * w;
            light_min = min(light_min, light);
            light_max = max(light_max, light);
        }
    }
    if coverage == 0.0 { return reconstructed; }
    var surface = encoded * encoded;
    if tracing {
        // The trace pass adds light to weapon materials. RR has already
        // denoised it, so a raw minimum would reintroduce isolated hits.
        let lower = select(light_min, vec3<f32>(0.0), view.render_size.w > 1.0);
        surface += clamp(reconstructed - low_material / coverage, lower, light_max);
    }
    return mix(reconstructed, surface, coverage);
}

@fragment
fn fragment(input: FragmentInput) -> @location(0) vec4<f32> {
    let linear = textureLoad(source_scene, vec2<i32>(input.position.xy), 0);
    var color = linear.rgb;
    @if(WEAPON) {
        color = resolve_weapon(input, color);
    }
    return vec4<f32>(sqrt(max(color, vec3<f32>(0.0))), linear.a);
}
