// Coordinates are camera-relative metres, with positive Y down and Z forward.
struct ContactView {
    projection: vec4<f32>,
    light: vec4<f32>,
}
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var before_transparency: texture_2d<f32>;
@group(0) @binding(2) var<uniform> view: ContactView;
@group(0) @binding(3) var visibility_field: texture_2d<f32>;

struct Input {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

const WEAPON_PLANE = 63.0 / 64.0;

struct Receiver {
    pixel: vec2<i32>,
    uv: vec2<f32>,
    texel: vec2<f32>,
    pitch: vec2<f32>,
    ray: vec3<f32>,
    z: f32,
    weapon: bool,
    normal: vec3<f32>,
    radius: f32,
    bias: f32,
}

fn metres(d: f32, weapon: bool) -> f32 {
    // A 4-inch world near plane and the final 1/64th of reverse Z for
    // a 0.1-inch weapon near plane. Undo the projection before comparing.
    let reciprocal = select(d, (d - WEAPON_PLANE) * 2560.0, weapon);
    return view.projection.z / max(reciprocal, 1e-8);
}

fn sample_z(r: Receiver, offset: vec2<i32>) -> f32 {
    let uv = r.uv + vec2<f32>(offset) * r.texel;
    if any(uv <= vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) { return 0.0; }
    let d = textureLoad(depth, r.pixel + offset, 0);
    if d <= 0.0 || (d > WEAPON_PLANE) != r.weapon { return 0.0; }
    return metres(d, r.weapon);
}

// Select the continuous side of a depth edge. Using a symmetric difference
// across a fingertip would turn its silhouette into a dark outline.
fn slope(r: Receiver, axis: vec2<i32>) -> f32 {
    let a = sample_z(r, axis) - r.z;
    let b = r.z - sample_z(r, -axis);
    let dz = select(a, b, abs(b) < abs(a));
    return select(0.0, dz, abs(dz) < r.radius);
}

fn separation(r: Receiver, offset: vec2<i32>, z: f32) -> vec3<f32> {
    return r.ray * (z - r.z) + vec3<f32>(vec2<f32>(offset) * r.pitch * (z / r.z), 0.0);
}

fn horizon(r: Receiver, offset: vec2<i32>) -> f32 {
    let z = sample_z(r, offset);
    if z <= 0.0 { return 0.0; }
    let delta = separation(r, offset, z);
    let d2 = max(dot(delta, delta), 1e-10);
    let height = dot(r.normal, delta) - r.bias;
    let angle = saturate(height * inverseSqrt(d2) - 0.08);
    return angle * saturate(1.0 - d2 / (r.radius * r.radius));
}

// Integrate the horizon at finger scale. A sample must be part of the same
// depth partition and within reach in *three dimensions*. A gun crossing a
// distant palm on screen thus cannot paint a silhouette on it.
fn grip_contact(r: Receiver, pixels: f32) -> f32 {
    let directions = array<vec2<f32>, 12>(
        vec2<f32>(1., 0.), vec2<f32>(.866, .5), vec2<f32>(.5, .866),
        vec2<f32>(0., 1.), vec2<f32>(-.5, .866), vec2<f32>(-.866, .5),
        vec2<f32>(-1., 0.), vec2<f32>(-.866, -.5), vec2<f32>(-.5, -.866),
        vec2<f32>(0., -1.), vec2<f32>(.5, -.866), vec2<f32>(.866, -.5));
    // Mix the lengths in successive directions. Shared, fixed pixel steps
    // between a raised cuff and a smooth arm used to leave concentric bands.
    // The furthest taps carry zero weight before we stop sampling.
    let far = clamp(pixels * .84, 4., .135 / r.texel.y);
    var blocked = 0.;
    var total = 0.;
    for (var i = 0; i < 12; i++) {
        var axis = directions[i];
        let stagger = fract(f32(i) * .618034);
        for (var j = 0; j < 9; j++) {
            let u = (f32(j) + .2 + .6 * stagger) / 9.;
            let step_size = 1.35 + (far - 1.35) * u * u;
            let offset = vec2<i32>(round(axis * step_size));
            // Each ring samples a different azimuth, fixed in screen space.
            axis = vec2<f32>(.9781476 * axis.x - .2079117 * axis.y, .2079117 * axis.x + .9781476 * axis.y);
            let z = sample_z(r, offset);
            let radial = (1. - u * u * u) * (1. - u * u * u);
            total += radial;
            if z <= 0. { continue; }
            let dp = separation(r, offset, z);
            let d2 = max(dot(dp, dp), 1e-10);
            let h = (dot(dp, r.normal) - r.bias) * inverseSqrt(d2);
            let angular = saturate((h - .09) * 1.1);
            // Integrate instead of picking a maximum. A surface that fills
            // most of the hemisphere occludes more than a thin silhouette.
            let reach = 1. - smoothstep(.0016, r.radius * r.radius, d2);
            blocked += angular * reach * radial / (1. + 480. * d2);
        }
    }
    return .80 * (1. - exp(-8.8 * blocked / total));
}

// March towards the map's light in view space and reproject each step.
// A hit must be near the ray and above the local receiver, limiting halos
// from unrelated geometry and self-shadowing on sloped surfaces.
fn sun_contact(r: Receiver) -> f32 {
    let light = view.light.xyz;
    let cosine = dot(light, r.normal);
    if cosine <= 0.02 || view.light.w <= 0.0 { return 0.0; }
    let projected = (light.xy - light.z * r.ray.xy) / r.pitch;
    var shadow = 0.0;
    let steps = select(5, 12, r.weapon);
    for (var i = 1; i <= steps; i++) {
        let f = f32(i) / f32(steps);
        let t = r.radius * f * f;
        let ray_z = r.z + t * light.z;
        if ray_z <= 0.0 { break; }
        let offset = vec2<i32>(round(projected * (t * r.z / ray_z)));
        let z = sample_z(r, offset);
        if z <= 0.0 { continue; }
        let gap = ray_z - z;
        let height = dot(r.normal, separation(r, offset, z));
        let hit = smoothstep(r.bias, r.bias * 3.0, min(height, gap));
        let thickness = 1.0 - smoothstep(0.12, 0.44, gap / r.radius);
        shadow = max(shadow, hit * thickness * (1.0 - smoothstep(0.25, 1.0, f)));
    }
    return shadow * smoothstep(0.02, 0.4, cosine);
}

fn contacts(input: Input, late_pass: bool) -> vec4<f32> {
    var r: Receiver;
    r.texel = fwidth(input.uv);
    r.uv = input.uv;
    r.pixel = vec2<i32>(input.position.xy);
    let d = textureLoad(depth, r.pixel, 0);
    r.weapon = d > WEAPON_PLANE;
    if d <= 0.0 || (!r.weapon && view.projection.w == 0.0) { discard; }
    if late_pass && d <= textureLoad(before_transparency, r.pixel, 0).r { discard; }
    r.z = metres(d, r.weapon);
    r.radius = select(0.18, 0.118, r.weapon);
    r.pitch = 2.0 * r.z * r.texel * view.projection.xy;
    let pixels = r.radius / r.pitch.y;
    if pixels < 1.5 || r.z > select(30.0, 2.0, r.weapon) { discard; }
    r.ray = vec3<f32>((r.uv * 2.0 - 1.0) * view.projection.xy, 1.0);
    // Weapon depth is compressed. Allow one float ULP at that distance.
    r.bias = max(r.pitch.y * 0.55, select(0.001, 0.00151 * r.z * r.z, r.weapon));
    let stride = select(1, 2, r.weapon);
    let dx = slope(r, vec2<i32>(stride, 0)) / f32(stride);
    let dy = slope(r, vec2<i32>(0, stride)) / f32(stride);
    let tx = r.ray * dx + vec3<f32>(r.pitch.x, 0.0, 0.0);
    let ty = r.ray * dy + vec3<f32>(0.0, r.pitch.y, 0.0);
    r.normal = normalize(cross(ty, tx));
    if r.weapon {
        let indirect = grip_contact(r, pixels);
        let direct = sun_contact(r);
        let visibility = (1. - indirect) * (1. - .135 * direct);
        let fade = 1. - smoothstep(1.1, 2., r.z);
        return vec4<f32>(mix(1., visibility, fade), -r.z, dx, dy);
    }
    // The short horizon catches finger/stock and foot/floor contacts even
    // in ambient light. Count each direction only once across both rings.
    let inner = i32(clamp(round(pixels * 0.12), 1.0, 5.0));
    let outer = i32(clamp(round(pixels * 0.44), 2.0, 18.0));
    let axes = array<vec2<i32>, 4>(vec2<i32>(1, 0), vec2<i32>(0, 1),
                                   vec2<i32>(-1, 0), vec2<i32>(0, -1));
    var occlusion = 0.0;
    for (var i = 0; i < 4; i++) {
        occlusion += max(horizon(r, axes[i] * inner), horizon(r, axes[i] * outer));
    }
    let ambient = occlusion * 0.105;
    let fade = smoothstep(1.5, 4.0, pixels) * (1.0 - smoothstep(18.0, 30.0, r.z));
    let visibility = 1.0 - min(0.42, ambient + 0.2 * sun_contact(r)) * fade;
    return vec4<f32>(visibility, r.z, dx, dy);
}

@fragment fn opaque(input: Input) -> @location(0) vec4<f32> { return contacts(input, false); }
@fragment fn late(input: Input) -> @location(0) vec4<f32> { return contacts(input, true); }

// Average visibility, never material color. Reject taps that depart from
// the receiver's tangent plane in either direction. A glove casting onto
// skin should leave a continuous penumbra without bleeding over the cuff.
@fragment
fn resolve(input: Input) -> @location(0) vec4<f32> {
    let p = vec2<i32>(input.position.xy);
    let center = textureLoad(visibility_field, p, 0);
    if center.y == 0.0 { discard; }
    let z = abs(center.y);
    let weapon = center.y < 0.0;
    let sigma = max(0.00085, z * 0.0025);
    let pixels = clamp(round(0.0017 / fwidth(input.uv.y)), 1.0, 4.0);
    var visibility = 0.0;
    var count = 0.0;
    let radius = select(1, 3, weapon);
    let size = vec2<i32>(textureDimensions(visibility_field));
    for (var j = -radius; j <= radius; j++) {
        for (var i = -radius; i <= radius; i++) {
            let offset = vec2<i32>(round(vec2<f32>(f32(i), f32(j)) * select(1.0, pixels, weapon)));
            let q = p + offset;
            if any(q < vec2<i32>(0)) || any(q >= size) { continue; }
            let tap = textureLoad(visibility_field, q, 0);
            if tap.y * center.y <= 0.0 { continue; }
            let dz = abs(tap.y) - z;
            let a = dz - dot(center.zw, vec2<f32>(offset));
            let b = dz - dot(tap.zw, vec2<f32>(offset));
            let error = min(abs(a), abs(b)) / sigma;
            let weight = exp2(-f32(i * i + j * j) * 0.32 - error * error);
            visibility += tap.x * weight;
            count += weight;
        }
    }
    // Native color stores sqrt(linear). The blend preserves destination alpha.
    return vec4<f32>(vec3<f32>(sqrt(visibility / count)), 1.0);
}
