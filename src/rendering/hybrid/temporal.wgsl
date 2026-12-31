// Illumination is signed: tracing can add radiance or take away part of the
// baked fill. Keep the untraced material out of temporal history in both cases.
struct View {
    world_from_clip: mat4x4f,
    previous_clip_from_world: mat4x4f,
    input_size_jitter: vec4f,
    output_size_valid_stage: vec4f,
}
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var result: texture_2d<f32>;
@group(0) @binding(2) var rays: texture_2d<f32>;
@group(0) @binding(3) var unlit: texture_2d<f32>;
@group(0) @binding(4) var after_transparency: texture_2d<f32>;
@group(0) @binding(5) var depth: texture_depth_2d;
@group(0) @binding(6) var normals: texture_2d<f32>;
@group(0) @binding(7) var motion: texture_2d<f32>;
@group(0) @binding(8) var previous: texture_2d<f32>;
@group(0) @binding(9) var previous_guides: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

struct Output {
    @location(0) color: vec4f,
    @location(1) light_age: vec4f,
    @location(2) guides: vec4f,
}
const WEAPON = 63.0 / 64.0;

fn peak(v: vec3f) -> f32 {
    return max(max(v.x, v.y), v.z);
}

fn luminance(v: vec3f) -> f32 {
    return dot(v, vec3f(0.2126, 0.7152, 0.0722));
}

fn fold(p: vec2f) -> vec2f {
    return (1.0 - abs(p.yx)) * select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
}

fn encode_normal(n: vec3f) -> vec2f {
    let p = n.xy / dot(abs(n), vec3f(1.0));
    return select(p, fold(p), n.z < 0.0);
}

fn decode_normal(p: vec2f) -> vec3f {
    let z = 1.0 - dot(abs(p), vec2f(1.0));
    return normalize(vec3f(select(p, fold(p), z < 0.0), z));
}

fn scene_z(z: f32) -> f32 {
    return select(z, (z - WEAPON) * 2560.0, z > WEAPON);
}

fn material(q: vec2i) -> vec3f {
    let encoded = textureLoad(unlit, q, 0).rgb;
    return encoded * encoded;
}

fn covered(q: vec2i, trace: vec3f) -> bool {
    let overlay = textureLoad(after_transparency, q, 0).rgb;
    return peak(abs(overlay - sqrt(saturate(trace)))) > 0.501 / 255.0;
}

// Ray Reconstruction can still contain the vanished foreground even if
// our own light history is empty. On a *confirmed* newly exposed surface
// resolve the current jittered input directly until the old image clears.
// The input already contains transparency, so this preserves smoke and glass.
fn fresh_surface(pos: vec2f, limit: vec2i) -> vec3f {
    let corner = vec2i(floor(pos - 0.5));
    let phase = fract(pos - 0.5);
    var sum = vec3f(0);
    for (var i = 0; i < 4; i++) {
        let offset = vec2i(i % 2, i / 2);
        let w = 1.0 - abs(vec2f(offset) - phase);
        let encoded = textureLoad(after_transparency, clamp(corner + offset, vec2i(0), limit), 0).rgb;
        sum += encoded * encoded * (w.x * w.y);
    }
    return sum;
}

// Subpixel reprojection. Test all four surfaces separately *before* filtering
// to keep foreground history out of disocclusions and the weapon off the world.
fn reproject(uv: vec2f, expected: f32, n: vec3f, base: f32, moving: bool) -> vec4f {
    let size = view.output_size_valid_stage.xy;
    let pos = uv * size - 0.5;
    let origin = vec2i(floor(pos));
    let f = fract(pos);
    var sum = vec4f(0.0);
    var count = 0.0;
    for (var i = 0; i < 4; i++) {
        let delta = vec2i(i % 2, i / 2);
        let q = origin + delta;
        if any(q < vec2i(0)) || any(q >= vec2i(size)) { continue; }
        let guide = textureLoad(previous_guides, q, 0);
        let error = abs(guide.z - expected);
        if guide.z * expected <= 0.0 || error > max(0.0025, abs(expected) * 0.012)
             || abs(guide.w - base) > 0.02 + base * 0.25
             || dot(decode_normal(guide.xy), n) < 0.91 { continue; }
        let h = textureLoad(previous, q, 0);
        if h.w == 0.0 || (h.w < 0.0) != moving { continue; }
        let w = 1.0 - abs(vec2f(delta) - f);
        let weight = w.x * w.y;
        // A different jitter phase samples different untraced texels. Put the
        // stored illumination on *this* reference before measuring its change.
        // Otherwise subtracting one material footprint and restoring another
        // injects aliasing into the already steady reconstructed image.
        let adjustment = select(0.0, guide.w - base, view.output_size_valid_stage.w > 0.0);
        sum += vec4f(h.rgb + adjustment, abs(h.w)) * weight;
        count += weight;
    }
    if count < 0.1 { return vec4f(0.0); }
    return vec4f(sum.rgb / count, sum.w);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> Output {
    let current = textureLoad(result, vec2i(position.xy), 0);
    var out = Output(current, vec4f(0.0), vec4f(0.0));
    let display = view.output_size_valid_stage.xy;
    let reconstructed = view.output_size_valid_stage.w > 0.0;
    let uv = position.xy / display;
    let size = view.input_size_jitter.xy;
    let pos = uv * size - view.input_size_jitter.zw;
    let limit = vec2i(size) - 1;
    let q = clamp(vec2i(floor(pos)), vec2i(0), limit);
    let z = textureLoad(depth, q, 0);
    let normal = textureLoad(normals, q, 0);
    if z <= 0.0 || dot(normal.xyz, normal.xyz) < 0.5 { return out; }
    let n = normalize(normal.xyz);
    let weapon = z > WEAPON;
    let moving = weapon || normal.w < 0.0;
    let world_z = scene_z(z);
    let ndc = uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let world = view.world_from_clip * vec4f(ndc, world_z, 1.0);
    if world.w <= 0.0 { return out; }
    let depth_m = 1.0 / world.w;
    let layer_sign = select(1.0, -1.0, weapon);
    var base = material(q);
    if view.output_size_valid_stage.w > 1.5 {
        out.guides = vec4f(encode_normal(n), layer_sign * depth_m, luminance(base));
        if !moving && view.output_size_valid_stage.z > 0.0 {
            let previous_uv = uv - textureLoad(motion, q, 0).xy;
            let expected = (view.previous_clip_from_world * world).w * depth_m;
            if all(previous_uv >= vec2f(0)) && all(previous_uv < vec2f(1)) && expected > 0.0 {
                let prev = vec2i(previous_uv * display);
                let old_depth = textureLoad(previous_guides, prev, 0).z;
                let age = textureLoad(previous, prev, 0).w;
                // Normal history starts at one. The fractional range counts
                // recovery frames and cannot be mistaken for a moving mesh.
                var recovery = 0.0;
                if old_depth > 0.0 && old_depth < expected * 0.88 {
                    recovery = 0.125;
                } else if age > 0.0 && age < 0.875 && abs(old_depth - expected) < expected * 0.012 {
                    recovery = age + 0.125;
                }
                if recovery > 0.0 {
                    let rgb = mix(fresh_surface(pos, limit), current.rgb, smoothstep(0.5, 1.0, recovery));
                    out.color = vec4f(rgb, current.a);
                    out.light_age = vec4f(rgb - base, recovery);
                    return out;
                }
            }
        }
    }
    let center = textureLoad(rays, q, 0);
    if center.a < 0.0 || (reconstructed && covered(q, center.rgb)) { return out; }
    var lo = center.rgb - base;
    var hi = lo;
    var weight = 0.0;
    var sum = vec3f(0.0);
    var spread = 0.0;
    // Use the actual ray contribution to bound history. For SR and RR gather
    // the current material at the jittered footprint. Never add the raw ray
    // sample back to an already reconstructed pixel.
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let p = clamp(q + vec2i(x,y), vec2i(0), limit);
            let d = textureLoad(depth, p, 0);
            if (d > WEAPON) != weapon || abs(scene_z(d) - world_z) > world_z * 0.022 { continue; }
            let guide = textureLoad(normals, p, 0);
            if dot(guide.xyz, n) < 0.82 { continue; }
            let ray = textureLoad(rays, p, 0);
            let native = material(p);
            let light = ray.rgb - native;
            lo = min(lo, light);
            hi = max(hi, light);
            if reconstructed {
                let w = max(1.0 - abs(vec2f(p) + 0.5 - pos), vec2f(0.0));
                if w.x * w.y <= 0.0 { continue; }
                if covered(p, ray.rgb) { return out; }
                spread = max(spread, peak(abs(native - base)));
                weight += w.x * w.y;
                sum += native * (w.x * w.y);
            }
        }
    }
    let energy = peak(max(abs(lo), abs(hi)));
    if energy < 0.00001 { return out; }
    if reconstructed {
        if weight < 0.72 { return out; }
        base = sum / weight;
    }
    let brightness = luminance(base);
    let signal = current.rgb - base;
    let age_sign = select(1.0, -1.0, moving);
    out.guides = vec4f(encode_normal(n), layer_sign * depth_m, brightness);
    out.light_age = vec4f(signal, age_sign);
    if view.output_size_valid_stage.z == 0.0 { return out; }

    let previous_clip = view.previous_clip_from_world * world;
    if previous_clip.w <= 0.0 { return out; }
    var old_uv = previous_clip.xy / previous_clip.w * vec2f(0.5, -0.5) + 0.5;
    if reconstructed {
        old_uv = uv - textureLoad(motion, q, 0).xy;
    } else if weapon {
        // No object motion buffer in native mode. Keep weapon history short
        // and only accept a matching point in camera space.
        old_uv = uv;
    }
    let expected = select(previous_clip.w * depth_m, depth_m, weapon);
    let old = reproject(old_uv, expected * layer_sign, n, brightness, moving);
    if old.w == 0.0 { return out; }
    let motion_pixels = length((old_uv - uv) * display);
    let water = !moving && normal.w < 0.0625;
    var limit_age = select(12.0, 4.0, water || moving);
    if reconstructed { limit_age = min(limit_age, 8.0); }
    // The stability preference changes history length, never whether
    // we denoise. Reject disocclusions identically at every setting.
    limit_age *= clamp(view.output_size_valid_stage.z, 0.5, 1.5);
    let age = min(old.w + 1.0, limit_age);
    if reconstructed {
        // SR and RR already own reconstruction of detail and chromatic edges.
        // Smooth the remaining ray intensity in the current surface colour,
        // bounded by locally traced energy. Retain current chromaticity.
        let y = luminance(current.rgb);
        let delta = luminance(old.rgb - signal);
        let variation = peak(hi - lo);
        let width = min(0.012 + 0.13 * y, 0.002 + 0.42 * energy + 0.22 * variation);
        let active_light = smoothstep(0.00001, 0.0008 + 0.012 * y, energy);
        let reactive = 1.0 - smoothstep(width, 2.0 * width, abs(delta));
        let detail = 1.0 - smoothstep(0.025, 0.16 + brightness * 0.4, spread);
        let speed = select(0.012, 0.1, moving || water || normal.w < 0.16);
        let confidence = active_light * reactive * detail / (1.0 + speed * motion_pixels);
        let tint = current.rgb / max(0.0005, y);
        let intensity = clamp(delta, -width, width) * confidence * (1.0 - 1.0 / age);
        let correction = tint * intensity;
        out.light_age = vec4f(signal + correction, age_sign * (1.0 + (age - 1.0) * confidence));
        out.color = vec4f(max(current.rgb + correction, vec3f(0.0)), current.a);
        return out;
    }
    // Preserve real changes to lamp output and specular highlights. A stale
    // shadow cannot persist beyond the local range of the new lighting.
    let pad = vec3f(0.001 + 0.045 * energy) + (hi - lo) * 0.15;
    let bounded = clamp(old.rgb, min(lo, signal) - pad, max(hi, signal) + pad);
    let change = peak(abs(old.rgb - signal));
    let variation = peak(hi - lo);
    let range = 0.006 + 0.2 * energy + variation;
    let response = 1.0 - smoothstep(range, 2.0 * range, change);
    let speed = select(0.008, 0.065, moving || water || normal.w < 0.16);
    let confidence = response / (1.0 + speed * motion_pixels);
    let blend = (1.0 - 1.0 / age) * confidence;
    let correction = (bounded - signal) * blend;
    out.light_age = vec4f(signal + correction, age_sign * (1.0 + (age - 1.0) * confidence));
    out.color = vec4f(max(current.rgb + correction, vec3f(0.0)), current.a);
    return out;
}
