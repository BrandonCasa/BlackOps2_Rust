enable wgpu_ray_query;
enable wgpu_ray_query_vertex_return;

// Raster visibility, TLAS and view transforms share Bevy world space (Y up,
// metres). Transport is linear. Only the native scene input is sqrt encoded.
struct Light {
    position_radius: vec4f,
    rgb_inner: vec4f,
    direction_outer: vec4f,
    shell: f32,
}
struct LightGrid {
    cells: array<vec2u, 1024>,
    lights: array<Light>,
}
@group(0) @binding(13) var<storage, read> grid: LightGrid;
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
}
// Two 24-byte buffers alternate. Never read this dispatch's neighbours.
struct History {
    depth: f32,
    normal: u32,
    rg: u32,
    b_second_moment: u32,
    age: u32,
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
@group(0) @binding(8) var<storage, read_write> current: array<History>;
@group(0) @binding(9) var<storage, read_write> cache: array<atomic<u32>>;
struct HitMaterial {
    color: vec4f, // fallback albedo, emissive strength (negative for water)
    tile: vec4u,  // color origin, residency/emission slot, cutout threshold byte
}
@group(0) @binding(10) var<storage, read> materials: array<HitMaterial>;
@group(0) @binding(11) var atlas: texture_2d<f32>;
@group(0) @binding(12) var<storage, read> triangles: array<u32>;

const MAX_RAY = 1600.0; // covers the diagonal of the exported world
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

// Sample visible GGX normals in the stretched tangent frame. With this PDF
// the specular throughput reduces to F(v,h) * G1(l) for separable Smith.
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

// The TLAS custom index is the first geometry's material. The parallel UV
// table stores an offset into its own packed per-triangle payload.
fn hit_uv(hit: RayIntersection, id: u32) -> vec2f {
    let first = triangles[id] + 4u * hit.primitive_index;
    let a = unpack2x16float(triangles[first]);
    let b = unpack2x16float(triangles[first + 1u]);
    let c = unpack2x16float(triangles[first + 2u]);
    let uv = a + (b - a) * hit.barycentrics.x + (c - a) * hit.barycentrics.y;
    return fract(uv);
}

// Opaque triangles commit in hardware. Only masked candidates execute this
// branch, and holes leave the query live for geometry behind the cutout.
fn covered(hit: RayIntersection) -> bool {
    let id = hit.instance_custom_data + hit.geometry_index;
    let tile = materials[id].tile;
    if tile.z == 0u { return false; }
    let alpha = unpack4x8unorm(triangles[triangles[id] + 4u * hit.primitive_index + 3u]);
    let vertex = alpha.x + dot(alpha.yz - alpha.xx, hit.barycentrics);
    // Filter within this tile, wrapping both taps at the material boundary.
    let uv = hit_uv(hit, id) * 64.0 - 0.5;
    let lo = vec2u(vec2i(floor(uv)) + 64) % vec2u(64);
    let hi = (lo + 1u) % vec2u(64);
    let f = fract(uv);
    let a = mix(textureLoad(atlas, tile.xy + lo, 0).a,
        textureLoad(atlas, tile.xy + vec2u(hi.x, lo.y), 0).a, f.x);
    let b = mix(textureLoad(atlas, tile.xy + vec2u(lo.x, hi.y), 0).a,
        textureLoad(atlas, tile.xy + hi, 0).a, f.x);
    let coverage = vertex * mix(a, b, f.y);
    return select(coverage >= 128.0 / 255.0, coverage > 0.0, tile.w == 1u);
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
    let material = materials[id];
    var albedo = material.color.rgb;
    var emission = albedo * max(0.0, material.color.w);
    if material.tile.z > 0u {
        let pixel = min(vec2u(hit_uv(hit, id) * 64.0), vec2u(63));
        let color = textureLoad(atlas, material.tile.xy + pixel, 0).rgb;
        albedo = color * color;
        if material.tile.z >= 2u {
            let index = material.tile.z - 2u;
            let origin = vec2u(index % 64u, index / 64u) * 64u;
            // Emission tiles use alpha as an HDR divisor, not coverage.
            let glow = textureLoad(atlas, origin + pixel, 0);
            let encoded = glow.rgb / max(glow.a, 1.0 / 255.0);
            emission = encoded * encoded;
        } else {
            emission = albedo * max(0.0, material.color.w);
        }
    }
    return Hit(hit.t, faceForward(n, direction, n), material.color.w < 0.0, albedo, emission);
}

// The native light axis points from the receiver towards the source.
// Only a visible light can raise the threshold for subsequent candidates.
fn local_light(p: vec3f, n: vec3f, budget: u32) -> vec3f {
    let cell = vec2u(clamp(p.xz / 16.0 + 16.0, vec2f(0), vec2f(31)));
    let span = grid.cells[cell.y * 32u + cell.x];
    var best = vec2f(0);

    var colors: array<vec3f, 2>;
    for (var i = span.x; i < span.y; i++) {
        let light = grid.lights[i];
        let delta = light.position_radius.xyz - p;
        let d2 = dot(delta, delta);
        let radius = light.position_radius.w;
        if d2 >= radius * radius || d2 <= BIAS * BIAS { continue; }
        let d = sqrt(d2);
        let dir = delta / d;
        var cosine = saturate(dot(n, dir));
        let cone = light.direction_outer;
        if any(cone.xyz != vec3f(0)) {
            cosine *= saturate((dot(cone.xyz, dir) - cone.w) / max(light.rgb_inner.w - cone.w, 1e-5));
        }
        let fade = 1.0 - d / radius;
        let rgb = light.rgb_inner.rgb * (cosine * fade * fade);
        let power = luminance(rgb);
        if power <= max(0.0001, best[budget - 1u]) { continue; }
        if d > light.shell && !visible(p, dir, d - light.shell) { continue; }
        if power > best.x {
            best = vec2f(power, best.x);
            colors[1] = colors[0];
            colors[0] = rgb;
        } else {
            best.y = power;
            colors[1] = rgb;
        }
    }
    return colors[0] + select(vec3f(0), colors[1], budget == 2u);
}

fn sun_light(p: vec3f, n: vec3f) -> vec3f {
    let cosine = saturate(dot(n, view.sun_direction.xyz));
    if cosine > 0.0 && visible(p, view.sun_direction.xyz, MAX_RAY) {
        return view.sun_rgb.xyz * cosine;
    }
    return vec3f(0);
}

// The key combines a 20 cm world cell and a quantized face normal. Cache
// incident diffuse irradiance so texture detail and emission stay per-hit.
// Updating the tag and RGB together avoids torn entries between invocations.
// Collisions replace an entry. Only a matching nonzero tag may supply light.
struct CacheSlot {
    index: u32,
    tag: u32,
}

fn slot_for(p: vec3f, n: vec3f) -> CacheSlot {
    let cell = bitcast<vec3u>(vec3i(floor(p * 5.0)));
    let face = pack4x8snorm(vec4f(round(n * 4.0) * 0.25, 0));
    let key = pcg(cell.x ^ pcg(cell.y ^ pcg(cell.z ^ pcg(face))));
    // Stagger expiry over cells so a moving emitter cannot leave a permanent
    // contribution, even on a surface that goes unseen for many frames.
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
}

// One or two explicit secondary surfaces. Cache the first surface's incident
// lighting after next-event estimation and transport from the second.
// A cached continuation at the second hit propagates longer paths over time.
fn indirect_ray(origin: vec3f, wi: vec3f) -> Path {
    var p = origin;
    var direction = wi;
    var result: Path;
    var throughput = vec3f(1);
    var first_slot: CacheSlot;
    var first_albedo: vec3f;
    var first_emission: vec3f;
    var old = vec3f(-1);
    for (var bounce = 0u; bounce < 2u; bounce++) {
        let hit = intersect(p, direction);
        if hit.distance == 0.0 {
            // The authored atmospheric colour defines the distant environment.
            result.radiance += throughput * view.fog_color.xyz;
            break;
        }
        if bounce == 0u {
            result.distance = hit.distance;
        }
        let n = hit.normal;
        p += hit.distance * direction + BIAS * n;
        if hit.water {
            direction = reflect(direction, n);
            throughput *= fresnel(0.02037, dot(n, direction));
            continue;
        }
        let slot = slot_for(p, n);
        let cached = cached_radiance(slot);
        if cached.x >= 0.0 && (bounce > 0u || random() > 0.125 * view.options.x) {
            result.radiance += throughput * (hit.emission + hit.albedo * cached);
            break;
        }
        let irradiance = sun_light(p, n) + local_light(p, n, 1u);
        if bounce > 0u {
            result.radiance += throughput * (hit.emission + hit.albedo * irradiance);
            break;
        }
        first_slot = slot;
        first_albedo = hit.albedo;
        first_emission = hit.emission;
        old = cached;
        result.radiance = irradiance;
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

// Native color already contains the height fog. Apply the source transfer
// only to additional transport, including the sun-dependent opacity.
fn transmittance(ray: vec3f, distance: f32) -> f32 {
    let c = view.fog_consts;
    let inches = distance * view.fog_fade.z;
    let dz = ray.y * inches * c.w;
    let h = c.x + dz;
    let integral = select(h + 1.0, exp(min(h, 0.0)), h < 0.0);
    var density = saturate(view.options.y);
    if abs(dz) >= 0.0001 { density = (integral - view.options.y) / dz; }
    let sun = saturate(view.fog_fade.x + view.fog_fade.y * dot(view.fog_sun.xyz, ray));
    let opacity = mix(view.fog_color.w, view.fog_sun.w, sun);
    return 1.0 - opacity * (1.0 - saturate(exp2(density * c.y * inches + c.z)));
}

fn previous_at(pixel: vec2i, size: vec2u, expected_depth: f32, n: vec3f,
    material: vec4f) -> History {
    if any(pixel < vec2i(0)) || any(pixel >= vec2i(size)) {
        return History();
    }
    let h = previous[u32(pixel.y) * size.x + u32(pixel.x)];
    if abs(h.depth - expected_depth) > max(0.008, expected_depth * 0.008)
        || dot(unpack4x8snorm(h.normal).xyz, n) < 0.93
        || any(abs(unpack4x8unorm(h.material) - material) > vec4f(0.12, 0.12, 0.12, 0.08)) {
        return History();
    }
    return h;
}

// Analytic sun highlights from the same visibility test as the diffuse lobe.
// The native directional light is scaled for a unit Lambertian surface.
fn sun_specular(v: vec3f, n: vec3f, roughness: f32, f0: f32) -> f32 {
    let l = view.sun_direction.xyz;
    let nl = dot(n, l);
    let nv = dot(n, v);
    if nl <= 0.0 || nv <= 0.0 {
        return 0.0;
    }
    let h = normalize(l + v);
    let a = max(roughness * roughness, 0.02);
    let nh = saturate(dot(n, h));
    let f = nh * nh * (a * a - 1.0) + 1.0;
    return (a * a / (f * f)) * smith(nl, a) * smith(nv, a)
        * fresnel(f0, dot(v, h)) / (4.0 * nl * nv);
}

// Use a single importance-sampled lobe on settled matte pixels. Trace both
// lobes on disocclusion/high variance and for RR's independent hit distance.
fn indirect(p: vec3f, n: vec3f, v: vec3f, diffuse: vec3f, roughness: f32,
    f0: f32, water: bool, both: bool) -> Path {
    let spec = fresnel(f0, dot(n, v));
    let probability = clamp(spec / (spec + luminance(diffuse)), 0.1, 0.9);
    let glossy = water || both || random() < probability;
    var result: Path;
    if !glossy || (both && !water) {
        let gi = indirect_ray(p, cosine_ray(n));
        result.radiance = diffuse * gi.radiance / select(1.0 - probability, 1.0, both);
    }
    if glossy {
        let alpha = roughness * roughness;
        let l = glossy_ray(n, v, alpha);
        let cosine = dot(n, l);
        if cosine > 0.0 {
            let reflection = indirect_ray(p, l);
            let vh = sqrt(saturate(0.5 + 0.5 * dot(v, l)));
            let weight = smith(cosine, alpha) * fresnel(f0, vh);
            result.radiance += reflection.radiance * weight / select(probability, 1.0, water || both);
            result.distance = reflection.distance;
        }
    }
    return result;
}

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) gid: vec3u) {
    let size = textureDimensions(hdr);
    let pixel = gid.xy;
    if any(pixel >= size) {
        return;
    }
    let index = pixel.y * size.x + pixel.x;
    let encoded = textureLoad(native_scene, pixel, 0).rgb;
    let native_color = encoded * encoded;
    let nr = textureLoad(normal_roughness, pixel, 0);
    let z = textureLoad(depth, pixel, 0);
    // Preserve the sky and passes without a lit material. Also invalidate any
    // prior surface at this pixel so it cannot bleed through reprojection.
    if z <= 0.0 || dot(nr.xyz, nr.xyz) < 0.5 {
        current[index] = History();
        textureStore(hdr, pixel, vec4f(native_color, 0));
        return;
    }

    rng = pcg(index ^ pcg(u32(view.eye_frame.w)));
    let ndc = ((vec2f(pixel) + 0.5) / vec2f(size)) * vec2f(2, -2) + vec2f(-1, 1);
    // Reverse native_weapon_view's 0.1 inch near plane and [63/64,1]
    // viewport mapping before applying the ordinary 4 inch projection.
    let world_z = select(z, (z - 63.0 / 64.0) * 2560.0, z > 63.0 / 64.0);
    let world = view.world_from_clip * vec4f(ndc, world_z, 1.0);
    let p = world.xyz / world.w;
    let to_eye = view.eye_frame.xyz - p;
    let distance = length(to_eye);
    let v = normalize(to_eye);
    let n = faceForward(normalize(nr.xyz), -v, nr.xyz);
    let origin = p + n * BIAS + v * BIAS;
    let surface = textureLoad(albedo_emission, pixel, 0);
    // Animated draws have no previous-pose position in this pass. Camera-only
    // reprojection would accumulate the surface behind a moving character.
    let animated = nr.w < 0.0;
    let water = !animated && nr.w < 0.0625;
    var roughness = clamp(abs(nr.w), 0.04, 1.0);
    // Rain only wets surfaces that can see the sky through the actual scene.
    if !water && view.options.z > 0.0 && n.y > 0.0 && visible(origin, UP, MAX_RAY) {
        roughness = mix(roughness, min(roughness, 0.12), saturate(view.options.z * n.y));
    }
    let material = vec4f(surface.rgb, roughness);
    let prev_clip = view.previous_clip_from_world * vec4f(p, 1);
    var old: History;
    if !animated && view.sun_rgb.w > 0.0 && prev_clip.w > 0.0 {
        let uv = prev_clip.xy / prev_clip.w * vec2f(0.5, -0.5) + 0.5;
        let coords = vec2i(floor(uv * vec2f(size)));
        old = previous_at(coords, size, prev_clip.w, n, material);
    }
    var next: History;
    next.depth = select(1.0 / world.w, -1.0, animated);
    next.normal = pack4x8snorm(vec4f(n, 0));
    next.material = pack4x8unorm(material);

    let f0 = select(0.04, 0.02037, water);
    let transmission = 1.0 - fresnel(f0, dot(n, v));
    let diffuse = select(surface.rgb * transmission, vec3f(0), water);
    let sun = sun_light(origin, n);
    let local = local_light(origin, n, select(1u, 2u, view.options.x >= 2.0));
    let direct = diffuse * (sun + local) + sun * sun_specular(v, n, roughness, f0);
    let exposure = view.sun_direction.w;
    let attenuation = transmittance(-v, distance);
    let age = old.age;
    let bm = unpack2x16float(old.b_second_moment);
    let history_rgb = vec3f(unpack2x16float(old.rg), bm.x);
    let mean = luminance(history_rgb);
    let variance = max(0.0, bm.y - mean * mean);
    let noisy = age < 3u || variance > 0.16 * mean * mean + 0.00001;
    let rr = view.options.w > 0.0;
    let both = rr || view.options.x >= 3.0 ||
        (view.options.x >= 2.0 && (noisy || roughness < 0.4));
    var path = indirect(origin, n, v, diffuse, roughness, f0, water, both);
    if view.options.x >= 3.0 && noisy {
        let extra = indirect(origin, n, v, diffuse, roughness, f0, water, true);
        path.radiance = 0.5 * (path.radiance + extra.radiance);
    }
    let incoming = path.radiance * (attenuation * exposure);
    let energy = luminance(incoming);
    // Filter only stochastic transport. Local lighting and moving shadow edges
    // stay current. Let RR see unfiltered samples and their hit distances.
    let history_age = min(age + 1u, select(16u, 4u, water));
    let blend = select(1.0 / f32(history_age), 1.0, rr);
    let filtered = mix(history_rgb, incoming, blend);
    let moment = mix(bm.y, energy * energy, 1.0 / f32(history_age));
    next.rg = pack2x16float(filtered.rg);
    next.b_second_moment = pack2x16float(vec2f(filtered.b, min(moment, 65504.0)));
    next.age = history_age;
    current[index] = next;

    // Leave occluded lightmaps, viewmodel lighting and distant fog intact.
    // Displace baked sunlight only where the traced sun actually reaches.
    let sun_weight = select(0.0, saturate(dot(n, view.sun_direction.xyz)),
        any(sun > vec3f(0)) && z <= 63.0 / 64.0);
    let fill = select(1.0 - 0.55 * sun_weight, transmission, water);
    let base = native_color * mix(1.0, fill, attenuation * (1.0 - surface.a));
    let color = base + (filtered + direct * (exposure * attenuation)) * (1.0 - surface.a);
    textureStore(hdr, pixel, vec4f(color, path.distance));
}
