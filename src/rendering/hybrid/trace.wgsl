enable wgpu_ray_query;
enable wgpu_ray_query_vertex_return;

struct Light {
    position_radius: vec4f,
    rgb_inner: vec4f,
    direction_outer: vec4f,
    projector: vec4f,
    shell: f32,
    inv_falloff_sq: f32,
    beam_length: f32,
    emitter_radius: f32,
}
struct LightGrid {
    offsets: array<u32, 4097>,
    data: array<vec4u>, // four indices per vector, then five vectors per light
}
@group(0) @binding(13) var<storage, read> grid: LightGrid;
@group(0) @binding(19) var emitter_radiance: texture_2d<f32>;

fn is_emitter(light: Light) -> bool {
    return light.direction_outer.w < -1.0;
}

fn light_color(light: Light) -> vec3f {
    if is_emitter(light) {
        let slot = u32(light.rgb_inner.w);
        return textureLoad(emitter_radiance, vec2u(slot % 256u, slot / 256u), 0).rgb;
    }
    return light.rgb_inner.rgb;
}

fn light_span(p: vec3f) -> vec2u {
    let cell = vec2u(clamp(p.xz / 8.0 + 32.0, vec2f(0), vec2f(63)));
    let i = cell.y * 64u + cell.x;
    return vec2u(grid.offsets[i], grid.offsets[i + 1u]);
}

fn light_id(i: u32) -> u32 {
    return grid.data[i >> 2u][i & 3u];
}

fn grid_light(id: u32) -> Light {
    let start = ((grid.offsets[4096] + 3u) >> 2u) + id * 5u;
    let extra = bitcast<vec4f>(grid.data[start + 4u]);
    return Light(bitcast<vec4f>(grid.data[start]), bitcast<vec4f>(grid.data[start + 1u]),
        bitcast<vec4f>(grid.data[start + 2u]), bitcast<vec4f>(grid.data[start + 3u]),
        extra.x, extra.y, extra.z, extra.w);
}
struct TraceView {
    world_from_clip: mat4x4f,
    previous_clip_from_world: mat4x4f,
    eye_frame: vec4f,
    sun_direction: vec4f, // xyz points at the sun, w = native exposure multiplier
    sun_rgb: vec4f,       // w = valid previous frame
    fog_color: vec4f,
    options: vec4f,       // quality, fog integral at eye, rain, ray reconstruction
    fog_consts: vec4f,
    fog_sun: vec4f,
    fog_fade: vec4f,
    render_size: vec2u,
    beam_tiles: array<vec4u, 32>,
    beams: array<Light, 32>,
}
// Reading neighboring writes from this dispatch would race.
struct History {
    depth: f32,
    normal_age: u32, // snorm XYZ, frame count in the high byte
    rg: u32,
    b_lights: u32, // half-float blue, local light signature
    visibility: u32, // solar and up to three local visibility fractions
    material: u32,
}
@group(0) @binding(0) var scene: acceleration_structure<vertex_return>;
@group(0) @binding(1) var<uniform> view: TraceView;
@group(0) @binding(2) var depth: texture_depth_2d;
@group(0) @binding(3) var native_scene: texture_2d<f32>;
@group(0) @binding(4) var normal_roughness: texture_2d<f32>;
@group(0) @binding(5) var albedo_emission: texture_2d<f32>;
@group(0) @binding(6) var hdr: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var<storage, read> previous: array<History>;
@group(0) @binding(8) var<storage, read_write> current: array<u32>;
@group(0) @binding(9) var<storage, read_write> cache: array<atomic<u32>>;
// Low/high halves: color tile and residency/emission slot. Second word: cutout
// threshold and emitter tag, or the water flag for an untextured hit.
@group(0) @binding(10) var<storage, read> materials: array<vec2u>;
@group(0) @binding(11) var atlas: texture_2d<f32>;
@group(0) @binding(12) var<storage, read> triangles: array<u32>;

const MAX_RAY = 1600.0;
const BIAS = 0.001;
const PI = 3.14159265;
const UP = vec3f(0.0, 1.0, 0.0);

fn luminance(rgb: vec3f) -> f32 {
    return dot(rgb, vec3f(0.2126, 0.7152, 0.0722));
}

fn pcg(seed: u32) -> u32 {
    let state = seed * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

var<private> rng: u32;
fn random() -> f32 {
    rng = pcg(rng);
    return f32(rng >> 8u) * (1.0 / 16777216.0);
}

fn basis(n: vec3f) -> mat3x3f {
    let axis = select(UP, vec3f(1, 0, 0), abs(n.y) > 0.99);
    let x = normalize(cross(axis, n));
    return mat3x3f(x, cross(n, x), n);
}

fn disk() -> vec2f {
    let phi = 2.0 * PI * random();
    return sqrt(random()) * vec2f(cos(phi), sin(phi));
}

fn cosine_ray(n: vec3f) -> vec3f {
    let xy = disk();
    return basis(n) * vec3f(xy, sqrt(max(0.0, 1.0 - dot(xy, xy))));
}

fn fresnel(f0: f32, cosine: f32) -> f32 {
    let x = 1.0 - saturate(cosine);
    return f0 + (1.0 - f0) * x * x * x * x * x;
}

fn glossy_ray(n: vec3f, v: vec3f, alpha: f32) -> vec3f {
    let tbn = basis(n);
    let stretch = vec3f(alpha, alpha, 1.0);
    let vh = normalize((transpose(tbn) * v) * stretch);
    let t1 = select(vec3f(1, 0, 0), vec3f(-vh.y, vh.x, 0) *
        inverseSqrt(max(1e-12, dot(vh.xy, vh.xy))), dot(vh.xy, vh.xy) > 1e-12);
    let t2 = cross(vh, t1);
    let p = disk();
    let y = mix(sqrt(max(0.0, 1.0 - p.x * p.x)), p.y, 0.5 + 0.5 * vh.z);
    let h = t1 * p.x + t2 * y + vh * sqrt(max(0.0, 1.0 - p.x * p.x - y * y));
    return reflect(-v, tbn * normalize(stretch * vec3f(h.xy, max(0.0, h.z))));
}

fn smith(c: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    return 2.0 * c / max(1e-6, c + sqrt(a2 + (1.0 - a2) * c * c));
}

fn hit_uv(hit: RayIntersection, id: u32) -> vec2f {
    let first = triangles[id] + 4u * hit.primitive_index;
    let a = unpack2x16float(triangles[first]);
    let b = unpack2x16float(triangles[first + 1u]);
    let c = unpack2x16float(triangles[first + 2u]);
    let uv = a + (b - a) * hit.barycentrics.x + (c - a) * hit.barycentrics.y;
    return fract(uv);
}

fn tile_origin(index: u32) -> vec2u {
    return vec2u(index & 63u, index >> 6u) * 64u;
}

fn covered(hit: RayIntersection) -> bool {
    let id = hit.instance_custom_data + hit.geometry_index;
    let tile = materials[id];
    if tile.x == 0u { return false; }
    let origin = tile_origin(tile.x & 65535u);
    let alpha = unpack4x8unorm(triangles[triangles[id] + 4u * hit.primitive_index + 3u]);
    let vertex = alpha.x + dot(alpha.yz - alpha.xx, hit.barycentrics);
    let uv = hit_uv(hit, id) * 64.0 - 0.5;
    let lo = vec2u(vec2i(floor(uv)) + 64) % vec2u(64);
    var taps: vec4f;
    if all(lo < vec2u(63)) {
        // Gather exactly at the four-texel corner. Keep the original bilinear weights.
        let center = vec2f(origin + lo + 1u) / vec2f(textureDimensions(atlas));
        taps = textureGather(3, atlas, projected_sampler, center).wzxy;
    } else {
        // Wrap within this material, never across atlas tiles.
        let hi = (lo + 1u) % vec2u(64);
        taps = vec4f(textureLoad(atlas, origin + lo, 0).a,
            textureLoad(atlas, origin + vec2u(hi.x, lo.y), 0).a,
            textureLoad(atlas, origin + vec2u(lo.x, hi.y), 0).a,
            textureLoad(atlas, origin + hi, 0).a);
    }
    let f = fract(uv);
    let a = mix(taps.x, taps.y, f.x);
    let b = mix(taps.z, taps.w, f.x);
    let coverage = vertex * mix(a, b, f.y);
    return select(coverage >= 128.0 / 255.0, coverage > 0.0, (tile.y & 255u) == 1u);
}

fn visible(p: vec3f, direction: vec3f, distance: f32) -> bool {
    var q: ray_query<vertex_return>;
    rayQueryInitialize(&q, scene, RayDesc(
        RAY_FLAG_TERMINATE_ON_FIRST_HIT,
        0xffu, BIAS, max(BIAS, distance - BIAS), p, direction));
    while rayQueryProceed(&q) {
        if covered(rayQueryGetCandidateIntersection(&q)) {
            rayQueryConfirmIntersection(&q);
        }
    }
    return rayQueryGetCommittedIntersection(&q).kind == RAY_QUERY_INTERSECTION_NONE;
}

struct Hit {
    distance: f32,
    normal: vec3f,
    water: bool,
    albedo: vec3f,
    emission: vec3f,
    emitter_tag: u32,
}

fn emission_at(pixel: vec2u) -> vec3f {
    let glow = textureLoad(atlas, pixel, 0);
    let encoded = glow.rgb / max(glow.a, 1.0 / 255.0);
    return encoded * encoded;
}

// Each texel has its own HDR divisor. Filtering the packed texels makes a
// hot ember nearly disappear next to black. Blend radiance inside the tile.
fn hit_emission(origin: vec2u, uv: vec2f) -> vec3f {
    let pixel = uv * 64.0 - 0.5;
    let lo = vec2u(vec2i(floor(pixel)) + 64) % vec2u(64);
    let hi = (lo + 1u) % vec2u(64);
    let f = fract(pixel);
    let a = mix(emission_at(origin + lo), emission_at(origin + vec2u(hi.x, lo.y)), f.x);
    let b = mix(emission_at(origin + vec2u(lo.x, hi.y)), emission_at(origin + hi), f.x);
    return mix(a, b, f.y);
}

fn intersect(p: vec3f, direction: vec3f) -> Hit {
    var q: ray_query<vertex_return>;
    rayQueryInitialize(&q, scene, RayDesc(RAY_FLAG_NONE, 0x01u, BIAS, MAX_RAY, p, direction));
    while rayQueryProceed(&q) {
        if covered(rayQueryGetCandidateIntersection(&q)) {
            rayQueryConfirmIntersection(&q);
        }
    }
    let hit = rayQueryGetCommittedIntersection(&q);
    if hit.kind == RAY_QUERY_INTERSECTION_NONE {
        return Hit();
    }
    let tri = getCommittedHitVertexPositions(&q);
    let e0 = hit.object_to_world * vec4f(tri[1] - tri[0], 0);
    let e1 = hit.object_to_world * vec4f(tri[2] - tri[0], 0);
    let n = normalize(cross(e0, e1));
    let id = hit.instance_custom_data + hit.geometry_index;
    let tile = materials[id];
    if tile.x == 0u {
        return Hit(hit.t, faceForward(n, direction, n), tile.y != 0u, vec3f(0), vec3f(0), 0u);
    }
    // Bilinear secondary hits without bleeding into adjacent 64x64 tiles.
    let uv = hit_uv(hit, id);
    let pixel = clamp(uv * 64.0, vec2f(0.5), vec2f(63.5));
    let texel = 1.0 / vec2f(textureDimensions(atlas));
    let origin = tile_origin(tile.x & 65535u);
    let color = textureSampleLevel(atlas, projected_sampler, (vec2f(origin) + pixel) * texel, 0.0).rgb;
    var emission = vec3f(0);
    let glow = tile.x >> 16u;
    if glow >= 2u {
        emission = hit_emission(tile_origin(glow - 2u), uv);
    }
    return Hit(hit.t, faceForward(n, direction, n), false, color * color, emission, tile.y >> 8u);
}

fn falloff(light: Light, from_light: vec3f, d: f32) -> vec3f {
    if is_emitter(light) {
        // Projected solid angle of a disc divided by pi. Bounded at contact,
        // inverse square at distance and smoothly culled at the grid radius.
        let r2 = light.emitter_radius * light.emitter_radius;
        let edge = 1.0 - smoothstep(0.65, 1.0, d / light.position_radius.w);
        return vec3f(edge * r2 / (r2 + d * d));
    }
    let cone = light.direction_outer;
    if light.projector.y > 0.0 {
        let cosine = dot(cone.xyz, from_light);
        let z = cosine * d;
        let outer2 = cone.w * cone.w;
        // Bound even a rolled square by its corner radius before evaluating the cookie.
        let radius2 = dot(light.projector.yw, light.projector.yw);
        let bound = outer2 + (1.0 - outer2) * radius2;
        if z <= 0.0 || z >= light.position_radius.w || cosine * cosine * bound * 1.0005 < outer2 {
            return vec3f(0);
        }
        let scale = cone.w * inverseSqrt(max(1.0 - outer2, 1e-12));
        let ray = vec3f(from_light.x, -from_light.z, from_light.y);
        let forward = vec3f(cone.x, -cone.z, cone.y);
        let shape = projected_light(ray, forward, scale, light.rgb_inner.w, light.projector);
        let feather = smoothstep(0.0, 1.0, 1.0 - z / light.position_radius.w);
        return shape * feather / max(1.0, d * d * light.inv_falloff_sq);
    }
    let fade = saturate(1.0 - d / light.position_radius.w);
    var weight = fade * fade;
    if light.beam_length == 0.0 && light.inv_falloff_sq > 0.0 {
        // T6 lit omni/spot: cb0[82..83] form the cubic range feather,
        // cb0[79].w supplies the squared distance for full intensity.
        // Authored range on these maps is [0, radius, 0, 0].
        weight = weight * (3.0 - 2.0 * fade) / max(1.0, d * d * light.inv_falloff_sq);
    }
    if any(cone.xyz != vec3f(0)) {
        let t = saturate((dot(cone.xyz, from_light) - cone.w) / max(light.rgb_inner.w - cone.w, 1e-5));
        weight *= t * t * (3.0 - 2.0 * t);
    }
    if light.beam_length > 0.0 {
        weight /= 1.0 + d * d * light.inv_falloff_sq;
    }
    return vec3f(weight);
}

struct Candidate {
    rgb: vec3f,
    power: f32,
    dir: vec3f,
    distance: f32,
    angular_radius: f32,
    id: u32,
}

struct Lamps {
    first: Candidate,
    second: Candidate,
    spare: Candidate,
    area: Candidate,
}

fn lamps_at(p: vec3f, n: vec3f, budget: u32) -> Lamps {
    let span = light_span(p);
    var first: Candidate;
    var second: Candidate;
    var spare: Candidate;
    var area: Candidate;
    var next_area: Candidate;
    for (var i = span.x; i < span.y; i++) {
        let id = light_id(i);
        let light = grid_light(id);
        let delta = light.position_radius.xyz - p;
        let d2 = dot(delta, delta);
        let radius = light.position_radius.w;
        if (light.projector.y == 0.0 && d2 >= radius * radius)
            || d2 <= BIAS * BIAS || dot(n, delta) <= 0.0 { continue; }
        let d = sqrt(d2);
        if is_emitter(light) && d <= light.shell { continue; }
        let dir = delta / d;
        let rgb = light_color(light) * (dot(n, dir) * falloff(light, -dir, d));
        let power = luminance(rgb);
        if power <= 0.0001 { continue; }
        let candidate = Candidate(rgb, power, dir, d - light.shell, light.emitter_radius / d, id);
        // Direct diffuse spill must not evict an authored lamp, its shadow
        // fallback, or its specular lobe, even if the surface is brighter.
        if is_emitter(light) {
            if power > area.power {
                next_area = area;
                area = candidate;
            } else if power > next_area.power {
                next_area = candidate;
            }
            continue;
        }
        if power <= select(second.power, spare.power, budget == 2u) { continue; }
        if power > first.power {
            spare = second;
            second = first;
            first = candidate;
        } else if power > second.power {
            spare = second;
            second = candidate;
        } else {
            spare = candidate;
        }
    }
    if first.power == 0.0 {
        return Lamps(area, next_area, Candidate(), Candidate());
    }
    return Lamps(first, second, spare, area);
}

// Earth's sun subtends 0.53 degrees. Offsetting rays on its disk makes
// occlusion depend on blocker separation without blurring the receiver.
const SUN_TAN_RADIUS = 0.00465;

fn sun_visible(p: vec3f, uv: vec2f) -> bool {
    let dir = basis(view.sun_direction.xyz) * vec3f(uv * SUN_TAN_RADIUS, 1);
    return visible(p, normalize(dir), MAX_RAY);
}

fn unblocked(p: vec3f, c: Candidate, uv: vec2f) -> bool {
    if c.power <= 0.0 { return false; }
    if c.distance <= 2.0 * BIAS { return true; }
    let light = grid_light(c.id);
    let axis = select(c.dir, light.direction_outer.xyz, light.beam_length > 0.0);
    let offset = basis(axis) * vec3f(uv * light.emitter_radius, 0);
    let ray = c.dir * (c.distance + light.shell) + offset;
    let distance = length(ray);
    return distance <= light.shell + 2.0 * BIAS || visible(p, ray / distance, distance - light.shell);
}

// A single rotating visibility bit on a bright patch is visible even
// through a broad reflection. Integrate a fixed set of equal-area disk
// sectors on the receiver instead. Every quality covers the whole disk.
// Each ring samples its centroid in squared radius, where area is uniform.
fn disk_visibility(p: vec3f, c: Candidate, count: u32) -> f32 {
    if c.distance <= 2.0 * BIAS { return 1.0; }
    var total = 0.0;
    for (var i = 0u; i < count; i++) {
        var uv = vec2f(0);
        if i != 0u {
            let ring = (i - 1u) / 4u;
            let quadrant = (i - 1u) % 4u;
            let radius = sqrt(f32(4u * ring + 3u) / f32(count));
            let angle = f32(quadrant) * (PI / 2.0) + f32(ring) * (PI / 4.0);
            uv = radius * vec2f(cos(angle), sin(angle));
        }
        total += f32(unblocked(p, c, uv));
    }
    return total / f32(count);
}

fn emitter_visibility(p: vec3f, c: Candidate) -> f32 {
    let count = select(5u, select(9u, 17u, view.options.x >= 3.0), view.options.x >= 2.0);
    return disk_visibility(p, c, count);
}

fn direct_visibility(p: vec3f, c: Candidate, uv: vec2f) -> f32 {
    if c.power <= 0.0 { return 0.0; }
    if is_emitter(grid_light(c.id)) { return emitter_visibility(p, c); }
    return f32(unblocked(p, c, uv));
}

struct Irradiance {
    rgb: vec3f,
    emitter: u32, // light index + 1, zero when no area source reached the receiver
}

fn irradiance_at(p: vec3f, n: vec3f) -> Irradiance {
    let cosine = saturate(dot(n, view.sun_direction.xyz));
    var result: Irradiance;
    if cosine > 0.0 && any(view.sun_rgb.xyz > vec3f(0)) && sun_visible(p, disk()) {
        result.rgb = view.sun_rgb.xyz * cosine;
    }
    let lights = lamps_at(p, n, 1u);
    if lights.area.power > 0.0 && unblocked(p, lights.area, disk()) {
        result.rgb += lights.area.rgb;
        result.emitter = lights.area.id + 1u;
    }
    var lamp = lights.first;
    if !unblocked(p, lamp, disk()) {
        lamp = lights.second;
        if !unblocked(p, lamp, disk()) { return result; }
    }
    result.rgb += lamp.rgb;
    if is_emitter(grid_light(lamp.id)) { result.emitter = lamp.id + 1u; }
    return result;
}

struct CacheSlot {
    index: u32,
    tag: u32,
}

fn slot_for(p: vec3f, n: vec3f) -> CacheSlot {
    let cell = bitcast<vec3u>(vec3i(floor(p * 5.0)));
    let face = pack4x8snorm(vec4f(round(n * 4.0) * 0.25, 0));
    let key = pcg(cell.x ^ pcg(cell.y ^ pcg(cell.z ^ pcg(face))));
    let epoch = (u32(view.eye_frame.w) + (key & 31u)) >> 5u;
    return CacheSlot(key % arrayLength(&cache), max(1u, (key >> 21u) ^ (epoch & 2047u)));
}

fn cached_radiance(slot: CacheSlot) -> vec3f {
    let entry = atomicLoad(&cache[slot.index]);
    if (entry >> 21u) != slot.tag || view.sun_rgb.w == 0.0 {
        return vec3f(-1);
    }
    let rgb = vec3f(vec3u(entry, entry >> 7u, entry >> 14u) & vec3u(127u)) / 127.0;
    return rgb * rgb * 32.0;
}

fn save_radiance(slot: CacheSlot, value: vec3f) {
    let rgb = vec3u(round(sqrt(saturate(value / 32.0)) * 127.0));
    atomicStore(&cache[slot.index], (slot.tag << 21u) | rgb.x | (rgb.y << 7u) | (rgb.z << 14u));
}

struct Path {
    radiance: vec3f,
    distance: f32,
    reflected_emission: vec3f,
}

// A material can occur on several surfaces in a single light cell. Match
// the closest instance, not just any source sharing the hit texture.
fn emitter_at(receiver: vec3f, hit: vec3f, tag: u32) -> u32 {
    let span = light_span(receiver);
    var closest = 1e20;
    var result = 0u;
    for (var i = span.x; i < span.y; i++) {
        let id = light_id(i);
        let lamp = grid_light(id);
        if !is_emitter(lamp) || lamp.projector.x != f32(tag) { continue; }
        let d = distance(lamp.position_radius.xyz, hit);
        if d < closest && d <= 2.0 * lamp.emitter_radius
            && distance(receiver, lamp.position_radius.xyz) < lamp.position_radius.w {
            result = id + 1u;
            closest = d;
        }
    }
    return result;
}

// Use the same budget, backup rule and disk sample as the direct pass.
// A proxy outside the budget or behind a blocker cannot replace a visible
// textured ray hit. Only emissive hits need this extra visibility test.
fn direct_emitter(p: vec3f, n: vec3f, source: u32, uv: vec2f, full: bool) -> bool {
    let lights = lamps_at(p, n, select(1u, 2u, full));
    if lights.area.power > 0.0 {
        return lights.area.id + 1u == source && emitter_visibility(p, lights.area) > 0.0;
    }
    if lights.first.id + 1u == source && lights.first.power > 0.0 {
        return emitter_visibility(p, lights.first) > 0.0;
    }
    return lights.second.id + 1u == source && lights.second.power > 0.0 &&
        (full || direct_visibility(p, lights.first, uv.yx) == 0.0) && emitter_visibility(p, lights.second) > 0.0;
}

fn indirect_ray(origin: vec3f, wi: vec3f, normal: vec3f, pixel: vec2u) -> Path {
    var p = origin;
    var direction = wi;
    var result: Path;
    var throughput = vec3f(1);
    var first_slot: CacheSlot;
    var first_albedo: vec3f;
    var first_emission: vec3f;
    var previous_emitter = 0u;
    var old = vec3f(-1);
    for (var bounce = 0u; bounce < 2u; bounce++) {
        let hit = intersect(p, direction);
        if hit.distance == 0.0 {
            result.radiance += throughput * view.fog_color.xyz;
            break;
        }
        if bounce == 0u {
            result.distance = hit.distance;
        }
        let n = hit.normal;
        var glow = hit.emission;
        if hit.emitter_tag != 0u && any(glow > vec3f(0)) {
            let source = emitter_at(p, p + hit.distance * direction, hit.emitter_tag);
            if source != 0u {
                if !any(light_color(grid_light(source - 1u)) > vec3f(0)) {
                    // A live cue can turn off a surface whose atlas is static.
                    glow = vec3f(0);
                } else if source == previous_emitter || (bounce == 0u &&
                    direct_emitter(p, normal, source, soft_sample(pixel), view.options.x >= 2.0)) {
                    // The area sample accounted for diffuse light. Keep the
                    // texture separately for the resolved part of the reflection.
                    if bounce == 0u { result.reflected_emission = glow; }
                    glow = vec3f(0);
                }
            }
        }
        p += hit.distance * direction + BIAS * n;
        if hit.water {
            direction = reflect(direction, n);
            throughput *= fresnel(0.02037, dot(n, direction));
            continue;
        }
        let slot = slot_for(p, n);
        let cached = cached_radiance(slot);
        // Most nearby paths hit the same cells. Amortize refreshes while
        // retaining the staggered 32-frame invalidation in slot_for.
        if cached.x >= 0.0 && (bounce > 0u || random() > 0.025 * view.options.x) {
            result.radiance += throughput * (glow + hit.albedo * cached);
            break;
        }
        let irradiance = irradiance_at(p, n);
        if bounce > 0u {
            result.radiance += throughput * (glow + hit.albedo * irradiance.rgb);
            break;
        }
        first_slot = slot;
        first_albedo = hit.albedo;
        first_emission = glow;
        old = cached;
        previous_emitter = irradiance.emitter;
        result.radiance = irradiance.rgb;
        direction = cosine_ray(n);
    }
    if first_slot.tag != 0u {
        if old.x >= 0.0 {
            result.radiance = mix(old, result.radiance, 0.3);
        }
        save_radiance(first_slot, result.radiance);
        result.radiance = first_emission + first_albedo * result.radiance;
    }
    return result;
}

fn fog_opacity(ray: vec3f) -> f32 {
    let sun = saturate(view.fog_fade.x + view.fog_fade.y * dot(view.fog_sun.xyz, ray));
    return mix(view.fog_color.w, view.fog_sun.w, sun);
}

fn transmittance(ray: vec3f, distance: f32) -> f32 {
    let c = view.fog_consts;
    let inches = distance * view.fog_fade.z;
    let dz = ray.y * inches * c.w;
    let h = c.x + dz;
    let integral = select(h + 1.0, exp(min(h, 0.0)), h < 0.0);
    var density = saturate(view.options.y);
    if abs(dz) >= 0.0001 { density = (integral - view.options.y) / dz; }
    return 1.0 - fog_opacity(ray) * (1.0 - saturate(exp2(density * c.y * inches + c.z)));
}

fn beam_scatter(light: Light, ray: vec3f, depth_limit: f32) -> vec3f {
    let lens = light.position_radius.xyz;
    let eye = view.eye_frame.xyz;
    let axis = light.direction_outer.xyz;
    let radius = light.beam_length / (2.0 * max(light.direction_outer.w, 0.5));
    let center = lens - eye + axis * select(0.0, radius, light.direction_outer.w > 0.5);
    let along = dot(center, ray);
    let perpendicular = center - along * ray;
    let h2 = radius * radius - dot(perpendicular, perpendicular);
    if h2 <= 0.0 { return vec3f(0); }
    let half_span = sqrt(h2);
    let start = max(0.0, along - half_span);
    let end = min(depth_limit, along + half_span);
    if end <= start { return vec3f(0); }

    let step_size = (end - start) / 6.0;
    var sum = 0.0;
    var moment = 0.0;
    for (var i = 0u; i < 6u; i++) {
        let t = start + (f32(i) + 0.5) * step_size;
        let delta = (eye - lens) + ray * t;
        let d = max(length(delta), BIAS);
        let fade = saturate(1.0 - d / light.beam_length);
        // Volumetric fixtures are untextured white_light projectors.
        let weight = falloff(light, delta / d, d).r * fade * fade;
        sum += weight;
        moment += weight * t;
    }
    if sum <= 0.0001 { return vec3f(0); }
    let t = moment / sum;
    let inches = t * view.fog_fade.z;
    let height = view.fog_consts.x + ray.y * inches * view.fog_consts.w;
    let density = exp(min(height, 0.0)) * (-view.fog_consts.y * view.fog_fade.z);
    let scatter = sum * step_size * density * fog_opacity(ray) * transmittance(ray, t);
    if scatter <= 0.00001 { return vec3f(0); }
    let point = eye + ray * t;
    let delta = lens - point;
    let d = length(delta);
    if d > light.shell + 2.0 * BIAS && !visible(point, delta / d, d - light.shell) {
        return vec3f(0);
    }
    return light.rgb_inner.rgb * scatter;
}

fn lamp_fog(ndc: vec2f, ray: vec3f, depth_limit: f32) -> vec3f {
    let tile = min(vec2u((ndc + 1.0) * vec2f(8, 4)), vec2u(15, 7));
    let i = tile.y * 16u + tile.x;
    var mask = view.beam_tiles[i / 4u][i % 4u];
    var fog = vec3f(0);
    while mask != 0u {
        let light = view.beams[firstTrailingBit(mask)];
        mask &= mask - 1u;
        fog += beam_scatter(light, ray, depth_limit);
    }
    return fog * view.sun_direction.w;
}

// Full temporal records match History. RR only needs the roughness byte.
fn store_history(index: u32, value: History) {
    let base = index * 6u;
    current[base] = bitcast<u32>(value.depth);
    current[base + 1u] = value.normal_age;
    current[base + 2u] = value.rg;
    current[base + 3u] = value.b_lights;
    current[base + 4u] = value.visibility;
    current[base + 5u] = value.material;
}

fn previous_at(pixel: vec2i, size: vec2u, expected_depth: f32, n: vec3f,
    material: vec4f) -> History {
    if any(pixel < vec2i(0)) || any(pixel >= vec2i(size)) {
        return History();
    }
    let h = previous[u32(pixel.y) * size.x + u32(pixel.x)];
    let old_material = unpack4x8unorm(h.material);
    if abs(h.depth - expected_depth) > max(0.008, expected_depth * 0.008)
        || dot(unpack4x8snorm(h.normal_age).xyz, n) < 0.93
        || (old_material.w < 0.0625) != (material.w < 0.0625)
        || any(abs(old_material - material) > vec4f(0.12, 0.12, 0.12, 0.08)) {
        return History();
    }
    return h;
}

// A sharp reflection can resolve the texture. For a broad GGX lobe,
// sample the luminous disk explicitly instead of waiting for a random
// hemisphere ray to find a small, intense patch. Both routes use the
// same visibility decision, with complementary weights on matched hits.
fn area_gloss(roughness: f32) -> f32 {
    return smoothstep(0.085, 0.30, roughness);
}

// Candidate RGB already includes the incidence cosine and range falloff.
// Reuse the selected light and its shadow ray for the glossy lobe.
fn local_light(c: Candidate, visibility: f32, diffuse: vec3f, n: vec3f, v: vec3f,
    roughness: f32, f0: f32) -> vec3f {
    if visibility <= 0.0 || c.power <= 0.0 { return vec3f(0); }
    if is_emitter(grid_light(c.id)) {
        // Combine the disk's half-vector footprint with the GGX slope.
        // The normalized lobe widens and loses peak intensity at close range.
        let slope = min(1.0, length(vec2f(roughness * roughness, 0.5 * c.angular_radius)));
        let specular = direct_specular(n, v, c.dir, sqrt(slope), vec3f(f0));
        return c.rgb * visibility * (diffuse + area_gloss(roughness) * specular);
    }
    let width = sqrt(min(1.0, roughness * roughness + 0.5 * c.angular_radius));
    return c.rgb * visibility * (diffuse + direct_specular(n, v, c.dir, width, vec3f(f0)));
}

fn ndc_at(pixel: vec2u, size: vec2u) -> vec2f {
    return ((vec2f(pixel) + 0.5) / vec2f(size)) * vec2f(2, -2) + vec2f(-1, 1);
}

fn unproject(ndc: vec2f, z: f32) -> vec4f {
    // Weapons use a 0.1-inch near plane and depth range [63/64, 1].
    let world_z = select(z, (z - 63.0 / 64.0) * 2560.0, z > 63.0 / 64.0);
    return view.world_from_clip * vec4f(ndc, select(1.0, world_z, z > 0.0), 1.0);
}

fn rain_amount(n: vec3f, value: f32, z: f32) -> f32 {
    // Standing water can collect on scenery. Keep the authored finish on
    // animated models (negative roughness) and the first-person depth layer.
    return select(0.0, saturate(view.options.z * n.y), value > 0.12 && z <= 63.0 / 64.0);
}

fn surface_roughness(value: f32, rain: f32, exposed: bool) -> f32 {
    return mix(clamp(abs(value), 0.04, 1.0), 0.12, select(0.0, rain, exposed));
}

struct Incident {
    depth: f32, // Signed view distance. Weapon and world layers can overlap in metres.
    normal: u32, // snorm XYZ and roughness, negative for rain exposed samples
    diffuse_rg: u32,
    diffuse_b_spec_r: u32,
    spec_gb: u32,
    distance: f32,
}
@group(0) @binding(14) var<storage, read_write> samples: array<Incident>;

// Rotate the launch pixel through each 2x2 footprint over four frames.
fn phase() -> vec2u {
    let f = u32(view.eye_frame.w);
    return vec2u(f & 1u, (f ^ (f >> 1u)) & 1u);
}

fn launch_pixel(tile: vec2u, size: vec2u) -> vec2u {
    return min(tile * 2u + phase(), size - 1u);
}

fn rain_exposed(pixel: vec2u, size: vec2u, origin: vec3f) -> bool {
    // Bounce already tested this exact point. Other pixels keep their own
    // sky ray so rain doesn't bleed under cover or across silhouettes.
    let tile = pixel / 2u;
    if all(pixel == launch_pixel(tile, size)) {
        let index = tile.y * ((size.x + 1u) / 2u) + tile.x;
        return unpack4x8snorm(samples[index].normal).w < 0.0;
    }
    return visible(origin, UP, MAX_RAY);
}

fn peak(rgb: vec3f) -> f32 {
    return max(rgb.r, max(rgb.g, rgb.b));
}

@compute @workgroup_size(8, 8)
fn bounce(@builtin(global_invocation_id) gid: vec3u) {
    let size = textureDimensions(hdr);
    let dims = (size + 1u) / 2u;
    if any(gid.xy >= dims) { return; }
    let pixel = launch_pixel(gid.xy, size);
    let index = gid.y * dims.x + gid.x;
    let nr = textureLoad(normal_roughness, pixel, 0);
    let z = textureLoad(depth, pixel, 0);
    let surface = textureLoad(albedo_emission, pixel, 0);
    if z <= 0.0 || dot(nr.xyz, nr.xyz) < 0.5 || surface.a >= 1.0 {
        samples[index] = Incident();
        return;
    }
    let world = unproject(ndc_at(pixel, size), z);
    let p = world.xyz / world.w;
    let v = normalize(view.eye_frame.xyz - p);
    let n = faceForward(normalize(nr.xyz), -v, nr.xyz);
    let origin = p + n * BIAS + v * BIAS;
    rng = pcg(index ^ pcg(u32(view.eye_frame.w)));
    let water = nr.w >= 0.0 && nr.w < 0.0625;
    let rain = rain_amount(n, nr.w, z);
    let exposed = rain > 0.0 && visible(origin, UP, MAX_RAY);
    let roughness = surface_roughness(nr.w, rain, exposed);
    let f0 = select(0.04, 0.02037, water);
    var gi = vec3f(0);
    var reflection: Path;
    let alpha = roughness * roughness;
    let nv = saturate(dot(n, v));
    let spec = fresnel(f0, nv);
    let lum = luminance(surface.rgb) * (1.0 - spec);
    // Sample the mixture once, stratifying by lobe on Ultra. Estimate both
    // contributions for every path using the same PDF (common 1/pi omitted).
    let ultra = view.options.x >= 3.0;
    let gloss = clamp(spec / max(0.0001, spec + lum), 0.2, 0.8);
    let share = select(select(gloss, 0.5, ultra), 1.0, water);
    let count = select(1u, 2u, ultra);
    let a2 = alpha * alpha;
    let pdf_scale = a2 / (2.0 * (nv + sqrt(a2 + (1.0 - a2) * nv * nv)));
    for (var i = 0u; i < count; i++) {
        let glossy = (f32(i) + random()) < share * f32(count);
        var l: vec3f;
        if glossy {
            l = glossy_ray(n, v, alpha);
        } else {
            l = cosine_ray(n);
        }
        let nl = dot(n, l);
        if nl <= 0.0 { continue; }
        let path = indirect_ray(origin, l, n, pixel);
        let h = normalize(v + l);
        let nh = saturate(dot(n, h));
        let f = max(a2, nh * nh * (a2 - 1.0) + 1.0);
        let spec_pdf = pdf_scale / (f * f);
        let scale = 1.0 / max(1e-10, f32(count) * mix(nl, spec_pdf, share));
        if !water { gi += path.radiance * (nl * scale); }
        reflection.radiance += (path.radiance + path.reflected_emission * (1.0 - area_gloss(roughness)))
            * (spec_pdf * scale * smith(nl, alpha) * fresnel(f0, dot(v, h)));
        if glossy { reflection.distance = path.distance; }
    }
    if !water {
        // The directly sampled disk is evaluated at full resolution. Limit
        // only the residual stochastic path, before a single bright texel
        // spreads across the footprint. Use the receiver's own channels:
        // high red albedo must not justify a large spike in a dark blue band.
        let encoded = textureLoad(native_scene, pixel, 0).rgb;
        let delta = 5.0 / 255.0;
        let limit = max(delta * (2.0 * encoded + delta), 0.25 * encoded * encoded);
        let estimate = gi * (surface.rgb * (1.0 - spec)) + reflection.radiance;
        let gain = 1.0 / max(1.0, peak(estimate * view.sun_direction.w / limit));
        gi *= gain;
        reflection.radiance *= gain;
    }
    let guide = pack4x8snorm(vec4f(n, select(roughness, -roughness, exposed)));
    let receiver = select(1.0, -1.0, z > 63.0 / 64.0) / world.w;
    // A small PDF can push even a finite HDR path beyond half-float range.
    // Keep the packed incident samples finite for the spatial estimator.
    gi = min(gi, vec3f(65504));
    reflection.radiance = min(reflection.radiance, vec3f(65504));
    samples[index] = Incident(receiver, guide,
        pack2x16float(gi.rg), pack2x16float(vec2f(gi.b, reflection.radiance.r)),
        pack2x16float(reflection.radiance.gb), reflection.distance);
}

// Reject isolated high-energy paths before upsampling or accumulating them.
// Diffuse irradiance and specular radiance are still separate here, and have
// not been modulated by the receiver's texture.
@group(0) @binding(15) var<storage, read> noisy: array<Incident>;

struct Lobe {
    sum: vec3f,
    weight: f32,
    brightest: vec4f,
    second: f32,
    glossy_hit: bool,
}

fn include_sample(lobe: Lobe, rgb: vec3f, w: f32, glossy_hit: bool) -> Lobe {
    if w <= 0.0 { return lobe; }
    var result = lobe;
    // A tap barely grazing the depth/normal window cannot corroborate a
    // second bright path. Rank by its effective support, before exposure.
    let intensity = peak(rgb) * saturate(w * 4.0);
    let weighted = rgb * w;
    if intensity > lobe.brightest.a {
        result.sum += lobe.brightest.rgb;
        result.brightest = vec4f(weighted, intensity);
        result.second = lobe.brightest.a;
        result.glossy_hit = glossy_hit;
    } else {
        result.sum += weighted;
        result.second = max(lobe.second, intensity);
    }
    result.weight += w;
    return result;
}

fn resolve_lobe(lobe: Lobe, contrast: f32, rough: f32, encoded: vec3f, response: vec3f) -> vec3f {
    if lobe.weight <= 0.0 { return vec3f(0); }
    let inv = 1.0 / lobe.weight;
    let supported = lobe.second * contrast;
    var retained = 1.0;
    if lobe.brightest.a > supported {
        // Treat only the unsupported part of a single path as noise, even
        // when disocclusion leaves fewer than four taps. Translate a small
        // display-space increment to linear light at this receiver. A narrow
        // glossy hit gets more latitude than a stray diffuse sample.
        let gloss = select(0.0, 1.0 - smoothstep(0.08, 0.24, rough), lobe.glossy_hit);
        let delta = (3.0 + 4.0 * gloss) / 255.0;
        let allowance = delta * (2.0 * encoded + delta);
        let gain = peak(lobe.brightest.rgb * (inv * view.sun_direction.w) * response / allowance);
        retained = min(1.0, supported / lobe.brightest.a + 1.0 / max(gain, 1.0));
    }
    // Keep the path's hue. Coherent HDR, authored emission and direct
    // lighting are independent of this single-sample allowance.
    return (lobe.sum + lobe.brightest.rgb * retained) * inv;
}

struct GatherTap {
    normal: vec4f,
    diffuse_depth: vec4f,
    spec_distance: vec4f,
}

fn unpack_incident(s: Incident) -> GatherTap {
    let br = unpack2x16float(s.diffuse_b_spec_r);
    return GatherTap(unpack4x8snorm(s.normal),
        vec4f(unpack2x16float(s.diffuse_rg), br.x, s.depth),
        vec4f(br.y, unpack2x16float(s.spec_gb), s.distance));
}

var<workgroup> noisy_tile: array<GatherTap, 144>;

@compute @workgroup_size(8, 8)
fn denoise(@builtin(global_invocation_id) gid: vec3u, @builtin(local_invocation_index) lane: u32) {
    let dims = (view.render_size + 1u) / 2u;
    // The 64 overlapping 5x5 filters share one 12x12 tile. Zero depth
    // rejects taps outside the image. All lanes must reach the barrier.
    let local = gid.xy % 8u;
    let base = gid.xy - local - 2u;
    for (var i = lane; i < 144u; i += 64u) {
        let q = base + vec2u(i % 12u, i / 12u);
        if all(q < dims) {
            var value = unpack_incident(noisy[q.y * dims.x + q.x]);
            if value.diffuse_depth.w != 0.0 {
                value.normal = vec4f(normalize(value.normal.xyz), value.normal.w);
            }
            noisy_tile[i] = value;
        }
    }
    workgroupBarrier();
    if any(gid.xy >= dims) { return; }
    let index = gid.y * dims.x + gid.x;
    let slot = i32((local.y + 2u) * 12u + local.x + 2u);
    let center = noisy[index];
    if center.depth == 0.0 {
        samples[index] = center;
        return;
    }
    let guide = noisy_tile[slot].normal;
    let n = guide.xyz;
    let rough = abs(guide.w);
    let z_scale = 1.0 / max(0.002, abs(center.depth) * 0.018);
    let pixel = launch_pixel(gid.xy, view.render_size);
    let encoded = textureLoad(native_scene, pixel, 0).rgb;
    let albedo = textureLoad(albedo_emission, pixel, 0).rgb;
    // Bound each tap's influence before neighbouring bright paths can
    // corroborate each other. The normalization preserves uniform radiance.
    let delta = 6.0 / 255.0;
    let response = view.sun_direction.w / (delta * (2.0 * encoded + delta));
    let diffuse_response = response * albedo;
    let glossy_response = response * smoothstep(0.08, 0.30, rough);
    var illumination: Lobe;
    var reflection: Lobe;
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            let tap = noisy_tile[slot + y * 12 + x];
            let nr = tap.normal;
            let depth_z = tap.diffuse_depth.w;
            if depth_z * center.depth <= 0.0 || (abs(nr.w) < 0.0625) != (rough < 0.0625) { continue; }
            let depth_w = saturate(1.0 - abs(depth_z - center.depth) * z_scale);
            let dn = 1.0 - saturate(dot(n, nr.xyz));
            let distance2 = f32(x*x + y*y);
            let rough_delta = abs(rough - abs(nr.w));
            let diffuse_w = depth_w * saturate(1.0 - dn * 5.0) * exp2(-distance2 * 0.28)
                * (1.0 - smoothstep(0.25, 0.5, rough_delta));
            var spec_w = depth_w * saturate(1.0 - dn * mix(96.0, 8.0, rough))
                * saturate(1.0 - rough_delta * 6.0)
                * exp2(-distance2 * mix(2.0, 0.28, rough));
            let hit_distance = tap.spec_distance.w;
            if center.distance > 0.0 && hit_distance > 0.0 {
                let gap = abs(hit_distance - center.distance) / max(hit_distance, center.distance);
                spec_w *= saturate(1.0 - gap * (1.0 - rough));
            }
            let incoming = tap.diffuse_depth.rgb;
            let reflected = tap.spec_distance.rgb;
            let wd = diffuse_w / (1.0 + peak(incoming * diffuse_response));
            let wr = spec_w / (1.0 + peak(reflected * glossy_response));
            illumination = include_sample(illumination, incoming, wd, false);
            reflection = include_sample(reflection, reflected, wr, hit_distance > 0.0);
        }
    }
    let gi = resolve_lobe(illumination, 2.0, rough, encoded, albedo);
    let spec = resolve_lobe(reflection, mix(4.0, 2.0, rough), rough, encoded, vec3f(1));
    samples[index] = Incident(center.depth, center.normal, pack2x16float(gi.rg),
        pack2x16float(vec2f(gi.b, spec.r)), pack2x16float(spec.gb), center.distance);
}

struct Estimate {
    radiance: vec3f,
    distance: f32,
    valid: bool,
}

var<workgroup> incident_tile: array<GatherTap, 49>;

fn stage_incident(gid: vec2u, shift: vec2u, size: vec2u) -> vec2i {
    // An 8x8 group spans four half-resolution samples (five on odd shifts).
    // Include a one-sample border so the 3x3 gather can stay within this tile.
    let base = vec2i(gid / 8u * 4u) - vec2i((shift + 1u) / 2u) - 1;
    let lane = (gid.y % 8u) * 8u + gid.x % 8u;
    if lane < 49u {
        let dims = (size + 1u) / 2u;
        let uv = base + vec2i(vec2u(lane % 7u, lane / 7u));
        let q = vec2u(clamp(uv, vec2i(0), vec2i(dims) - 1));
        incident_tile[lane] = unpack_incident(samples[q.y * dims.x + q.x]);
    }
    return base;
}

fn gather(pixel: vec2u, size: vec2u, depth_z: f32, n: vec3f, roughness: f32,
    diffuse: vec3f, water: bool, tile_base: vec2i, encoded: vec3f) -> Estimate {
    let dims = (size + 1u) / 2u;
    let center = (vec2f(pixel) - vec2f(phase())) * 0.5;
    let corner = vec2i(pixel / 2u);
    var light: Lobe;
    var refl: Lobe;
    var dist = vec2f(0);
    for (var i = 0u; i < 9u; i++) {
        let tap = corner + vec2i(vec2u(i % 3u, i / 3u)) - 1;
        let offset = vec2u(tap - tile_base);
        let sample = incident_tile[offset.y * 7u + offset.x];
        let nr = sample.normal;
        let delta = vec2f(clamp(tap, vec2i(0), vec2i(dims) - 1)) - center;
        let dz = abs(depth_z - sample.diffuse_depth.w) / max(0.005, abs(depth_z) * 0.018);
        let dn = saturate(dot(n, nr.xyz));
        let spatial = exp2(-1.5 * dot(delta, delta));
        // A grazing surface can just miss the footprint after a camera cut.
        // Allow a narrow shoulder only for matching normals and depth layers.
        let same_face = dn > 0.96 && depth_z * sample.diffuse_depth.w > 0.0;
        let shoulder = select(0.0, 0.15 * saturate(1.0 - 0.625 * dz), same_face);
        let w = select(0.0, spatial, water == (abs(nr.w) < 0.0625))
            * max(shoulder, saturate(1.0 - dz)) * saturate(2.5 * dn - 1.5);
        let g = w * saturate(1.0 - abs(abs(nr.w) - roughness) * 4.0)
            * saturate(1.0 - (1.0 - dn) * (16.0 - 14.0 * roughness));
        light = include_sample(light, sample.diffuse_depth.rgb, w, false);
        refl = include_sample(refl, sample.spec_distance.rgb, g, sample.spec_distance.w > 0.0);
        if sample.spec_distance.w > 0.0 { dist += vec2f(sample.spec_distance.w, 1) * g; }
    }
    // RR skips the half-resolution denoiser. Apply the same peak test here
    // and fade out vanishing matches instead of normalizing one to full power.
    let confidence = smoothstep(vec2f(0.005), vec2f(0.08), vec2f(light.weight, refl.weight));
    let gi = resolve_lobe(light, 2.0, roughness, encoded, diffuse) * confidence.x;
    let spec = resolve_lobe(refl, mix(4.0, 2.0, roughness), roughness, encoded, vec3f(1)) * confidence.y;
    // An isolated wire can have no matching tap this phase. Keep its own
    // verified history instead of mixing a black sample into the estimate.
    let distance = dist.x / max(dist.y, 1e-5);
    return Estimate(gi * diffuse + spec, distance, select(confidence.x, confidence.y, water) > 0.0);
}

fn soft_sample(pixel: vec2u) -> vec2f {
    // Stratify the emitter samples across the screen and over time.
    let f = f32(u32(view.eye_frame.w) & 1023u);
    let uv = fract(vec2f(dot(vec2f(pixel), vec2f(0.75487767, 0.5698403)),
        dot(vec2f(pixel), vec2f(0.4301597, 0.75487767))) + f * vec2f(0.618034, 0.506966));
    let phi = 2.0 * PI * uv.x;
    return sqrt(uv.y) * vec2f(cos(phi), sin(phi));
}

struct Shadow {
    depth: f32,
    normal: u32,
    lights: u32,
    mask: u32,
}

var<workgroup> shadows: array<Shadow, 64>;

fn signature(c: Candidate) -> u32 {
    if c.power <= 0.0 { return 0u; }
    let light = grid_light(c.id);
    let pos = bitcast<vec3u>(light.position_radius.xyz);
    let cone = pack4x8snorm(light.direction_outer);
    return pcg(pos.x ^ pcg(pos.y ^ pcg(pos.z ^ cone)));
}

fn filtered_shadow(l: vec2i, z: f32, n: vec3f, key: u32, mask: vec4f, old: History) -> vec4f {
    shadows[l.y * 8 + l.x] = Shadow(z, pack4x8snorm(vec4f(n, 0)), key, pack4x8unorm(mask));
    workgroupBarrier();
    var sum = mask * 1.75;
    var weights = vec4f(1.75);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let tap = l + vec2i(i, j);
            if any(tap < vec2i(0)) || any(tap >= vec2i(8)) || (i == 0 && j == 0) { continue; }
            let sample = shadows[tap.y * 8 + tap.x];
            let normal_weight = saturate(dot(unpack4x8snorm(sample.normal).xyz, n) * 5.0 - 4.0);
            let w = normal_weight * saturate(1.0 - abs(sample.depth - z) / max(0.003, abs(z) * 0.008));
            let ws = vec4f(w, vec3f(select(0.0, w, sample.lights == key)));
            sum += ws * unpack4x8unorm(sample.mask);
            weights += ws;
        }
    }
    let current_vis = sum / weights;
    let prev = unpack4x8unorm(old.visibility);
    let a = f32(min(old.normal_age >> 24u, 12u));
    let matched = select(0.0, a, old.b_lights >> 16u == key);
    let age = vec4f(a, vec3f(matched));
    // Moving occluders must not leave a trail when a receiver stays put.
    let limit = select(vec4f(0.52), vec4f(0.26), abs(current_vis - 0.5) >= vec4f(0.49));
    let clamped = clamp(prev, current_vis - limit, current_vis + limit);
    let result = mix(clamped, current_vis, 1.0 / (age + 1.0));
    let difference = abs(prev - current_vis);
    return select(result, current_vis, (difference < vec4f(0.027)) | (difference > vec4f(0.85)));
}

var<workgroup> rr_roughness: array<f32, 64>;

// RR groups never shift. Share the incident tile barrier and let one lane
// per four horizontal pixels own a whole word, even at the right edge.
fn store_roughness(pixel: vec2u, lane: u32, size: vec2u, roughness: f32) {
    rr_roughness[lane] = roughness;
    workgroupBarrier();
    if all(pixel < size) && (pixel.x & 3u) == 0u {
        let word = pixel.y * ((size.x + 3u) >> 2u) + (pixel.x >> 2u);
        current[word] = pack4x8unorm(vec4f(rr_roughness[lane], rr_roughness[lane + 1u],
            rr_roughness[lane + 2u], rr_roughness[lane + 3u]));
    }
}

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) gid: vec3u, @builtin(local_invocation_index) lane: u32) {
    let size = textureDimensions(hdr);
    // Move the filter boundaries so the same pixels don't always miss
    // a neighbor. Padded lanes still have to reach workgroupBarrier().
    let frame = u32(view.eye_frame.w);
    let rr = view.options.w > 0.0;
    let shift = select(vec2u(frame * 3u, frame * 5u) & vec2u(7), vec2u(0), rr);
    let pos = gid.xy - shift;
    let inside = all(pos < size);
    let pixel = min(pos, size - 1u);
    let index = pixel.y * size.x + pixel.x;
    let encoded = textureLoad(native_scene, pixel, 0).rgb;
    let native_color = encoded * encoded;
    let nr = textureLoad(normal_roughness, pixel, 0);
    let z = textureLoad(depth, pixel, 0);
    let ndc = ndc_at(pixel, size);
    let world = unproject(ndc, z);
    let p = world.xyz / world.w;
    let to_eye = view.eye_frame.xyz - p;
    let distance = length(to_eye);
    let v = to_eye / distance;
    let fog = lamp_fog(ndc, -v, select(MAX_RAY, distance, z > 0.0));
    let valid = inside && z > 0.0 && dot(nr.xyz, nr.xyz) >= 0.5;
    let normal = select(UP, nr.xyz, valid);
    let n = faceForward(normalize(normal), -v, normal);
    let origin = p + n * BIAS + v * BIAS;
    let surface = textureLoad(albedo_emission, pixel, 0);
    let attenuation = transmittance(-v, distance);
    let shade = valid && surface.a < 1.0 && attenuation > 0.00001;
    // Camera-only reprojection would smear moving characters without previous poses.
    let animated = nr.w < 0.0;
    let water = !animated && nr.w < 0.0625;
    let rain = rain_amount(n, nr.w, z);
    let exposed = shade && rain > 0.0 && rain_exposed(pixel, size, origin);
    let roughness = surface_roughness(nr.w, rain, exposed);
    let material = vec4f(surface.rgb, roughness);
    var old: History;
    if !rr && shade && !animated && view.sun_rgb.w > 0.0 {
        let prev_clip = view.previous_clip_from_world * vec4f(p, 1);
        if prev_clip.w > 0.0 {
            let uv = prev_clip.xy / prev_clip.w * vec2f(0.5, -0.5) + 0.5;
            let coords = vec2i(floor(uv * vec2f(size)));
            old = previous_at(coords, size, prev_clip.w, n, material);
        }
    }

    let f0 = select(0.04, 0.02037, water);
    let spec = fresnel(f0, dot(n, v));
    let transmission = 1.0 - spec;
    let diffuse = select(surface.rgb * transmission, vec3f(0), water);
    let has_diffuse = any(diffuse > vec3f(0));
    let uv = soft_sample(pixel);
    let cosine = saturate(dot(n, view.sun_direction.xyz));
    let sunny = shade && cosine > 0.0 && any(view.sun_rgb.xyz > vec3f(0)) && sun_visible(origin, uv);
    var lights: Lamps;
    let full = view.options.x >= 2.0;
    if shade && has_diffuse {
        lights = lamps_at(origin, n, select(1u, 2u, full));
    }
    let a = direct_visibility(origin, lights.first, uv.yx);
    var b = 0.0;
    if full || a == 0.0 { b = direct_visibility(origin, lights.second, -uv); }
    var c = f32(full && (a == 0.0 || b == 0.0) && unblocked(origin, lights.spare, -uv.yx));
    var fallback = vec3f(0);
    if lights.area.power > 0.0 {
        // Filter the persistent area shadow in the third visibility lane.
        // Keep a successful one-off backup lamp if a primary was blocked.
        if c > 0.0 { fallback = local_light(lights.spare, 1.0, diffuse, n, v, roughness, f0); }
        lights.spare = lights.area;
        c = emitter_visibility(origin, lights.area);
    }
    let mask = vec4f(f32(sunny), a, b, c);
    let receiver = select(1.0, -1.0, z > 63.0 / 64.0) / world.w;
    var visibility = mask;
    var key = 0u;
    let tile_base = stage_incident(gid.xy, shift, size);
    if rr {
        store_roughness(gid.xy, lane, size, select(0.0, select(abs(nr.w), roughness, shade), valid));
    } else {
        // filtered_shadow already synchronizes the group.
        key = (signature(lights.first) ^ (signature(lights.second) >> 3u)
            ^ (signature(lights.spare) >> 7u)) & 65535u;
        visibility = filtered_shadow(vec2i(gid.xy % 8u), select(0.0, receiver, shade), n, key, mask, old);
        // The screen tile shifts each frame. Never reintroduce its motion
        // into a resolved area shadow, particularly on first-person meshes.
        if lights.first.power > 0.0 && is_emitter(grid_light(lights.first.id)) { visibility.y = a; }
        if lights.second.power > 0.0 && is_emitter(grid_light(lights.second.id)) { visibility.z = b; }
        if lights.area.power > 0.0 { visibility.w = c; }
    }
    if !inside { return; }
    if !shade {
        if !rr {
            var skipped: History;
            if valid { skipped.material = pack4x8unorm(vec4f(surface.rgb, abs(nr.w))); }
            store_history(index, skipped);
        }
        textureStore(hdr, pixel, vec4f(native_color + fog, 0));
        return;
    }
    let sun = view.sun_rgb.xyz * (cosine * visibility.x);
    let direct = fallback + sun * (diffuse + direct_specular(n, v, view.sun_direction.xyz, roughness, vec3f(f0)))
        + local_light(lights.first, visibility.y, diffuse, n, v, roughness, f0)
        + local_light(lights.second, visibility.z, diffuse, n, v, roughness, f0)
        + local_light(lights.spare, visibility.w, diffuse, n, v, roughness, f0);
    let exposure = view.sun_direction.w;
    let path = gather(pixel, size, receiver, n, roughness, diffuse, water, tile_base, encoded);
    var indirect = path.radiance * (attenuation * exposure);
    if !rr {
        let age = old.normal_age >> 24u;
        let history_rgb = vec3f(unpack2x16float(old.rg), unpack2x16float(old.b_lights).x);
        let limit = select(16u, 4u, water);
        let history_age = min(age + u32(path.valid), limit);
        indirect = mix(history_rgb, indirect, f32(path.valid) / f32(max(1u, history_age)));
        var next: History;
        next.depth = select(1.0 / world.w, -1.0, animated);
        next.rg = pack2x16float(indirect.rg);
        next.normal_age = pack4x8snorm(vec4f(n, 0)) | (history_age << 24u);
        next.b_lights = pack2x16float(vec2f(indirect.b, 0.0)) | (key << 16u);
        next.visibility = pack4x8unorm(visibility);
        next.material = pack4x8unorm(material);
        store_history(index, next);
    }

    let sun_weight = select(0.0, cosine * visibility.x, z <= 63.0 / 64.0);
    let fill = select(1.0 - 0.55 * sun_weight, transmission, water);
    let base = native_color * mix(1.0, fill, attenuation * (1.0 - surface.a));
    let color = base + fog + (indirect + direct * (exposure * attenuation)) * (1.0 - surface.a);
    textureStore(hdr, pixel, vec4f(color, path.distance));
}
