// Pool coordinates, spacing and the signed-distance field are in metres.
struct Pool {
    center_radius: vec4<f32>,
    normal_age: vec4<f32>,
}
struct GelView {
    world_from_clip: mat4x4<f32>,
    clip_from_world: mat4x4<f32>,
    eye_time: vec4<f32>,
    sun_exposure: vec4<f32>,
    radiance_count: vec4<f32>,
    viewport: vec4<f32>,
    pools: array<Pool, 64>,
}
struct Input {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var background: texture_2d<f32>;
@group(0) @binding(2) var environment: texture_cube<f32>;
@group(0) @binding(3) var filtering: sampler;
@group(0) @binding(4) var<uniform> view: GelView;

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(.1031, .1030, .0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// The last two components are the analytic derivatives of the first. Using
// those for refraction keeps the surface normal independent of pixel density.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3. - 2. * f);
    let du = 6. * f * (1. - f);
    let a = hash(cell);
    let b = hash(cell + vec2<f32>(1., 0.));
    let c = hash(cell + vec2<f32>(0., 1.));
    let d = hash(cell + 1.);
    let cross_term = a - b - c + d;
    let value = a + u.x * (b - a) + u.y * (c - a) + u.x * u.y * cross_term;
    return vec3<f32>(value, du * (vec2<f32>(b, c) - a + u.yx * cross_term));
}

struct Contributor {
    distance: f32,
    radius: f32,
    gradient: vec2<f32>,
    normal: vec3<f32>,
    flow: vec2<f32>,
    elevation: f32,
}
struct Surface {
    distance: f32,
    gradient: vec2<f32>,
    normal: vec3<f32>,
    wave: vec2<f32>,
    flow: vec2<f32>,
    elevation: f32,
}

// Keep this soft union identical to maps/dierise/sliquifier/pools.rs. Only
// the outside of the union has a meniscus. No layer can double the opacity.
fn sample_field(p: vec3<f32>) -> Surface {
    var first = Contributor(1e4, 0., vec2<f32>(0.), vec3<f32>(0., 1., 0.), vec2<f32>(0.), 0.);
    var second = first;
    var wave = vec2<f32>(0.);
    for (var i = 0u; i < u32(view.radiance_count.w); i++) {
        let pool = view.pools[i];
        let offset = p - pool.center_radius.xyz;
        let normal = pool.normal_age.xyz;
        let radius = pool.center_radius.w;
        if abs(offset.y) >= 1.2192 || abs(dot(offset, normal)) >= .1524 { continue; }
        let length_xz = length(offset.xz);
        let d = length_xz - radius;
        if d > .63 { continue; }
        let g = offset.xz / max(length_xz, .0001);
        // Backtrace the surface pattern along the expanding front. It settles
        // into the same world-space field at every point, including the neck.
        let age = pool.normal_age.w;
        let front = smoothstep(0., .7, length_xz / max(.001, radius));
        let flow = g * (.43 * front * exp(-4.3 * age));
        let candidate = Contributor(d, radius, g, normal, flow, dot(offset, normal));
        if d < first.distance {
            second = first;
            first = candidate;
        } else if d < second.distance {
            second = candidate;
        }
        // Each new impact sends a brief pulse into the shared fluid.
        let r = length_xz - 2.45 * age;
        wave += g * sin(28. * r) * (.14 * exp(-6. * r * r - 2.6 * age));
    }
    let k = max(.0001, min(.508, 2. * min(first.radius, second.radius)));
    let h = .5 * max(1. - (second.distance - first.distance) / k, 0.);
    return Surface(first.distance - k * h * h, mix(first.gradient, second.gradient, h),
                   normalize(mix(first.normal, second.normal, h)), wave,
                   mix(first.flow, second.flow, h), mix(first.elevation, second.elevation, h));
}

fn world_at(uv: vec2<f32>, z: f32) -> vec3<f32> {
    let clip = vec4<f32>(uv * vec2<f32>(2., -2.) + vec2<f32>(-1., 1.), z, 1.);
    let p = view.world_from_clip * clip;
    return p.xyz / max(p.w, 1e-6);
}

fn screen_pixel(uv: vec2<f32>) -> vec2<f32> {
    return view.viewport.xy + uv * view.viewport.zw;
}

fn read_scene(pixel: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(background));
    let c = textureSampleLevel(background, filtering, pixel / size, 0.).rgb;
    return c * c;
}

// Near reflections stop on a depth crossing. Screen edges and disoccluded
// regions fall back to the map's local reflection probe.
fn reflection(p: vec3<f32>, direction: vec3<f32>, environment_color: vec3<f32>) -> vec3<f32> {
    var previous = .0;
    for (var i = 0; i < 14; i++) {
        let t = .08 * exp2(.56 * f32(i));
        let point = p + direction * t;
        let clip = view.clip_from_world * vec4<f32>(point, 1.);
        if clip.w <= .001 { break; }
        let uv = clip.xy / clip.w * vec2<f32>(.5, -.5) + .5;
        let edge = min(uv, 1. - uv);
        let margin = min(edge.x, edge.y);
        if margin <= .002 { break; }
        let pixel = screen_pixel(uv);
        let z = textureLoad(depth, vec2<i32>(pixel), 0);
        if z <= .00001 || z > 63. / 64. { continue; }
        let delta = length(point - view.eye_time.xyz) - length(world_at(uv, z) - view.eye_time.xyz);
        if delta > 0. {
            if i > 0 && delta < t - previous + .04 {
                let confidence = smoothstep(.002, .14, margin) * (1. - smoothstep(2., 10., t));
                return mix(environment_color, read_scene(pixel), .72 * confidence);
            }
            break;
        }
        previous = t;
    }
    return environment_color;
}

// Fleeting air pockets cluster in small eddies. A dome bends the highlight
// toward the light. Its size and life cycle are independent of its position.
fn bubbles(q: vec2<f32>, t: f32, footprint: f32) -> vec2<f32> {
    let cell = floor(q);
    let seed = hash(cell);
    if seed < .64 || footprint > .16 { return vec2<f32>(0.); }
    let phase = fract(t * (.16 + .17 * hash(cell + 3.)) + seed * 9.);
    let radius = (.035 + .116 * pow(hash(cell + 137.), 2.)) * sin(3.14159 * phase);
    let offset = vec2<f32>(hash(cell + 11.), hash(cell - 43.)) - .5;
    let xy = fract(q) - .5 - .62 * offset - vec2<f32>(0., (phase - .5) * .08);
    let aa = max(.009, footprint);
    let cov = 1. - smoothstep(radius - aa, radius + aa, length(xy));
    let turn = 4.8 * (seed - .77) + .56 * phase;
    let spec_offset = radius * vec2<f32>(sin(turn), cos(turn)) * .48;
    let size = .29 * radius + aa;
    let highlight = 1. - smoothstep(0., size, length(xy + spec_offset));
    return vec2<f32>(cov, highlight) * smoothstep(.2, 2., radius / aa)
         * (1. - smoothstep(.033, .14, aa));
}

@fragment
fn fragment(input: Input) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(input.position.xy);
    let z = textureLoad(depth, pixel, 0);
    let p = world_at(input.uv, z);
    let dx = dpdx(p);
    let dy = dpdy(p);
    let footprint = max(length(dx), length(dy));
    if z <= .00001 || z > 63. / 64. { discard; }
    let field = sample_field(p);
    if field.distance > .12 || abs(field.elevation) > .048 { discard; }
    // Reject step risers and character silhouettes intersecting the film.
    let face = cross(dy, dx);
    if dot(face, field.normal) <= .66 * length(face) { discard; }
    let t = view.eye_time.w;
    let drift = vec2<f32>(.064, -.046) * t;
    let space = p.xz + field.flow;
    let slow = noise(space * 1.63 + drift);
    let fold = noise(space.yx * 2.7 - drift.yx + slow.x * 1.2);
    let warped = space + .128 * vec2<f32>(fold.x, slow.x);
    let swirl = noise(warped * 5.2 - drift.yx * 1.7);
    let flowing = warped + .046 * vec2<f32>(swirl.x, fold.x);
    let fine = noise(flowing * 17. + drift * 2.3);
    let micro = noise(flowing.yx * 61. - drift * 3.1);
    let detail = 1. - smoothstep(.008, .034, footprint);
    let grain = 1. - smoothstep(.002, .012, footprint);
    // Anchor the shoreline to the floor. Break it up from decimetres down to
    // millimetres, and feather through a variable band rather than a contour.
    let bank = noise(p.xz * 3.35 + .024 * vec2<f32>(slow.x, fold.x));
    let ripple = noise(p.xz * 9.8 + bank.x * 1.36);
    let fringe = noise(p.zx * 29. + ripple.x * .86);
    let feather = noise(p.xz * 87. + fringe.x);
    let irregular = dot(vec4<f32>(bank.x, ripple.x, fringe.x, feather.x) - .5,
                         vec4<f32>(.116, .063, .029 * detail, .012 * grain));
    let pinch = smoothstep(.08, .76, length(field.gradient));
    let d = field.distance + irregular * mix(.24, 1., pinch);
    let aa = clamp(footprint, .002, .027);
    let feather_width = (.052 + .105 * fold.x + .026 * fine.x) * mix(.46, 1., pinch);
    let coast = 1. - smoothstep(-feather_width - aa, .018 + aa, d);
    let coverage = coast * (1. - smoothstep(.012, .048, abs(field.elevation)));
    if coverage < .001 { discard; }

    // A curved lip catches the environment even in diffuse indoor light.
    let lip = pinch * (1. - smoothstep(.0, .078, abs(d + .058)));
    let shallow = pinch * (1. - smoothstep(.005, .18, -d));
    let depth_mix = smoothstep(.21, .79, .52 * slow.x + .34 * fold.x + .14 * fine.x);
    let gloss_field = noise(flowing * 7.86 - drift * .88);
    let gloss = smoothstep(.11, .87, .39 * depth_mix + .32 * gloss_field.x +
                           .17 * swirl.x + .12 * mix(.5, micro.x, grain));
    let slope = slow.yz * .051 + swirl.yz * .073 + fine.yz * (.045 * detail)
              + micro.zy * (.026 * grain * (1. - .68 * gloss))
              + field.gradient * (.19 * lip) + field.wave;
    let n = normalize(field.normal + vec3<f32>(slope.x, 0., slope.y));
    let v = normalize(view.eye_time.xyz - p);
    let nv = saturate(dot(v, n));
    let specular = .046 + .9 * pow(1. - nv, 5.);
    let reflected = reflect(-v, n);
    let source_direction = vec3<f32>(reflected.x, -reflected.z, reflected.y);
    let cube = textureSampleLevel(environment, filtering, source_direction, mix(4.2, .48, gloss));
    let probe = min(cube.rgb * (view.sun_exposure.w / max(.0001, cube.a)), vec3<f32>(3.));
    let reflected_color = mix(probe, reflection(p + field.normal * .008, reflected, probe), gloss);
    let air = bubbles(flowing * 6.8 + drift * .35, t, 6.8 * footprint);
    let floor_color = textureLoad(background, pixel, 0).rgb;
    let floor_linear = floor_color * floor_color;
    let displaced = p + vec3<f32>(slope.x, 0., slope.y) * .067;
    let bent = view.clip_from_world * vec4<f32>(displaced, 1.);
    let bent_uv = bent.xy / max(bent.w, .001) * vec2<f32>(.5, -.5) + .5;
    var transmitted = floor_linear;
    if all(bent_uv > vec2<f32>(0.)) && all(bent_uv < vec2<f32>(1.)) {
        let target_pixel = screen_pixel(bent_uv);
        let target_z = textureLoad(depth, vec2<i32>(target_pixel), 0);
        if distance(world_at(bent_uv, target_z), p) < .1 {
            transmitted = read_scene(target_pixel);
        }
    }

    let light = dot(floor_linear, vec3<f32>(.2126, .7152, .0722));
    let body = saturate(.36 * slow.x + .29 * swirl.x + .2 * fold.x + .15 * fine.x);
    let streak = 1. - smoothstep(.006, .065, abs(body + .18 * swirl.x - .618));
    let tint = mix(vec3<f32>(.061, .001, .182), vec3<f32>(.494, .019, 1.02), body);
    let veil = vec3<f32>(.36, .079, .73) * (.23 * streak + .032 * lip + .12 * (micro.x - .5) * grain);
    let thickness = clamp(.39 + .51 * depth_mix + .15 * (fine.x - .5)
                        + .12 * grain * (micro.x - .5) - .16 * shallow, .23, .94);
    let pigment = (tint + veil) * (.247 + 1.07 * sqrt(light)) * (1. - .19 * air.x);
    let diffuse = mix(transmitted, pigment, thickness);
    let spec = (.017 + .115 * gloss + .044 * lip) + specular * mix(.45, 1., gloss);
    let alignment = saturate(dot(reflected, view.sun_exposure.xyz));
    let sun = min(view.radiance_count.rgb * view.sun_exposure.w, vec3<f32>(2.));
    let sparkle = sun * (.09 * pow(alignment, 32.) + (1.78 * gloss) * pow(alignment, mix(65., 640., gloss))) * smoothstep(.02, .21, light);
    let glints = vec3<f32>(.64, .46, 1.) * (.28 * air.y + .043 * gloss * streak);
    let liquid = mix(diffuse, reflected_color, min(.85, spec)) + glints + sparkle;
    return vec4<f32>(sqrt(max(mix(floor_linear, liquid, coverage), vec3<f32>(0.))), 1.);
}
