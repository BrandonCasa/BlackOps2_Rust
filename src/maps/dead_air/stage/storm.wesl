import package::rendering::native_gbuffer::{equipment_gloss, material_roughness, guide_roughness};
import package::rendering::native_brdf::direct_specular;
import package::rendering::native_model_variants::{weapon_detail_diffuse, weapon_detail_specular};
import package::rendering::native_world::{normal_slope, unit_direction, parallax_ray};
import package::rendering::native_world_plain::native_world_plain_specular_reflection;
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_functions::{get_world_from_local, mesh_position_local_to_world,
        mesh_normal_local_to_world, mesh_tangent_local_to_world, get_visibility_range_dither_level},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{globals, view},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::apply_pbr_lighting,
};

// x selects standby, on air or shield. y is the virtual clock at transition.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> broadcast: vec2<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var finishes: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var finishes_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var reflection_map: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> diffuse_sky: array<vec4<f32>, 9>;

// Evaluate the same cosine-filtered RGB sky that lights native actors.
// The direction coefficients follow the engine's Z-up convention.
fn sky_irradiance(normal: vec3<f32>) -> vec3<f32> {
    let n = vec3<f32>(normal.x, -normal.z, normal.y);
    let c = diffuse_sky[0].rgb
        + diffuse_sky[1].rgb * n.x + diffuse_sky[2].rgb * n.y + diffuse_sky[3].rgb * n.z
        + diffuse_sky[4].rgb * (n.z * n.x) + diffuse_sky[5].rgb * (n.z * n.y)
        + diffuse_sky[6].rgb * (n.x * n.y) + diffuse_sky[7].rgb * (3. * n.z * n.z - 1.)
        + diffuse_sky[8].rgb * (n.x * n.x - n.y * n.y);
    return max(c, vec3<f32>(0.));
}

struct Pixel {
    @location(0) color: vec4<f32>,
}

// Each moving part is a rigid mesh attached to an animated socket. Keep the
// standard world-space inputs for PBR and use the native weapon depth range.
@if(DA_VIEWMODEL)
@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let idx = input.instance_index;
    let local = decompress_vertex(input, idx);
    let model = get_world_from_local(idx);
    var out: VertexOutput;
    out.world_position = mesh_position_local_to_world(model, vec4<f32>(local.position, 1.));
    out.world_normal = mesh_normal_local_to_world(local.normal, idx);
    out.position = position_world_to_clip(out.world_position.xyz);
    // native_weapon_view::viewmodel_projection uses source inches. Bevy's
    // camera uses metres, so 0.1 inch is 0.00254 in this clip space.
    out.position.z = (63. * out.position.w + 0.00254) / 64.;
    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_tangent_local_to_world(model, local.tangent, idx);
    @if(VERTEX_UVS_A)
    out.uv = local.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = local.uv_b;
    @if(VERTEX_COLORS)
    out.color = local.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = idx;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = get_visibility_range_dither_level(idx, model[3]);
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p.xyx * vec3<f32>(0.1031, 0.103, 0.0973));
    let v = q + dot(q, q.yzx + 33.33);
    return fract((v.x + v.y) * v.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i), hash(i + vec2<f32>(1., 0.)), w.x);
    let b = mix(hash(i + vec2<f32>(0., 1.)), hash(i + 1.), w.x);
    return mix(a, b, w.y);
}

fn clouds(p: vec2<f32>) -> f32 {
    let rot = mat2x2<f32>(1.6, 1.2, -1.2, 1.6);
    let q = rot * p;
    let r = rot * q;
    return 0.53 * noise(p) + 0.27 * noise(q) + 0.14 * noise(r) + 0.06 * noise(rot * r);
}

const MIST: vec3<f32> = vec3<f32>(0.076, 0.136, 0.165);
const CORONA: vec3<f32> = vec3<f32>(1.0, 0.295, 0.083);

// Height and analytic slope share the four wave samples. Differentiating
// the interpolant avoids a second water evaluation per normal axis.
fn wave(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3. - 2. * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1., 0.));
    let c = hash(i + vec2<f32>(0., 1.));
    let d = hash(i + 1.);
    let rows = mix(vec2<f32>(a, c), vec2<f32>(b, d), w.x);
    let slope = 6. * f * (1. - f) * vec2<f32>(mix(b - a, d - c, w.y), rows.y - rows.x);
    return vec3<f32>(slope, mix(rows.x, rows.y, w.y));
}

fn sea(ray: vec3<f32>, time: f32, sun: vec3<f32>, corona: vec3<f32>) -> vec3<f32> {
    let range = (view.world_position.y + 5.) / max(0.006, -ray.y);
    let p = view.world_position.xz + range * ray.xz;
    // Cross seas run at different phase speeds. Short chop disappears first
    // with distance, keeping specular glints stable at grazing angles.
    let turn = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    let swell = wave(p * vec2<f32>(0.12, 0.26) - vec2<f32>(0.18, 0.51) * time);
    let cross_sea = wave((turn * p) * vec2<f32>(0.39, 0.87) - vec2<f32>(0.22, 0.98) * time);
    let chop = wave(p * vec2<f32>(1.6, 4.3) - vec2<f32>(0.83, 1.87) * time + 1.4 * cross_sea.z);
    let small = 1. - smoothstep(12., 55., range);
    let slope = swell.xy * vec2<f32>(0.10, 0.22)
        + transpose(turn) * (cross_sea.xy * vec2<f32>(0.07, 0.15))
        + chop.xy * vec2<f32>(0.055, 0.12) * small;
    let normal = normalize(vec3<f32>(-slope.x, 1., -slope.y));
    let r = reflect(ray, normal);
    let fresnel = 0.021 + 0.979 * pow(1. - saturate(dot(-ray, normal)), 5.);
    let ripple = mix(0.5, chop.z, small);
    let crest = 0.5 * swell.z + 0.37 * cross_sea.z + 0.13 * ripple;
    let foam = smoothstep(0.68, 0.82, crest) * (0.4 + 0.6 * ripple);
    let deep = mix(vec3<f32>(0.002, 0.011, 0.018), vec3<f32>(0.015, 0.073, 0.083), crest * crest);
    let sky = mix(MIST, vec3<f32>(0.016, 0.031, 0.057), smoothstep(0., 0.42, abs(r.y)));
    let ring = abs(distance(r, sun) - 0.115);
    let glint = corona * (0.95 * exp(-58. * ring) + 0.34 * exp(-8. * ring));
    let surface = mix(deep, sky + glint, fresnel) + vec3<f32>(0.17, 0.23, 0.25) * foam;
    return mix(MIST, surface, smoothstep(0., 0.16, -ray.y));
}

// Linear interpolation gives lightning sharp corners without periodic teeth.
fn kink(h: f32, seed: f32) -> f32 {
    let segment = vec2<f32>(floor(h), seed);
    return mix(hash(segment), hash(segment + vec2<f32>(1., 0.)), fract(h)) - 0.5;
}

fn lightning(ray: vec3<f32>, seed: f32) -> vec3<f32> {
    let angle = seed * 2.39996 + 0.4;
    let axis = vec2<f32>(sin(angle), cos(angle));
    let x = dot(ray.xz, vec2<f32>(axis.y, -axis.x));
    let y = ray.y;
    if dot(ray.xz, axis) < 0.58 || abs(x) > 0.43 || y > 0.63 {
        return vec3<f32>(0.);
    }
    let fork = 0.16 + 0.12 * hash(vec2<f32>(seed, 24.));
    let trunk = 0.071 * kink(y * 17., seed) + 0.034 * kink(y * 47., seed)
        + 0.011 * kink(y * 126., seed);
    let delta = max(0., fork - y);
    let left = trunk + delta * (0.46 + 0.39 * kink(y * 24., seed + 1.));
    let right = trunk - delta * (0.29 + 0.67 * kink(y * 34., seed + 2.));
    let d = abs(x - trunk);
    let arc = 1.33 * exp(-1090. * d) + 0.22 * exp(-112. * d);
    let forks = (0.54 * exp(-1510. * abs(x - left)) + 0.26 * exp(-1570. * abs(x - right)))
        * smoothstep(0., 0.012, delta) * (1. - smoothstep(0.047, 0.146, delta));
    let glow = 0.24 * exp(-22. * abs(x) - 11. * abs(y - 0.34));
    return vec3<f32>(0.62, 0.78, 1.) * ((arc + forks) * (1. - smoothstep(0.29, 0.44, y)) + glow);
}

fn storm(ray: vec3<f32>, time: f32, flash: f32) -> vec3<f32> {
    let sun = normalize(vec3<f32>(0.43, 0.23, -1.));
    let age = fract((time - broadcast.y) / 3600.) * 3600.;
    let fade = smoothstep(0., 1.3, age);
    let calm = select(0., fade, broadcast.x == 2.);
    let corona = mix(CORONA, vec3<f32>(0.05, 0.91, 0.86), calm);
    var air = MIST;
    if ray.y < 0. {
        air = sea(ray, time, sun, corona);
    } else {
        // Intersect a curved cloud layer instead of stretching a plane to
        // infinity. Sample towards the eclipse to light the windward edges.
        let radius = distance(ray, sun);
        let shell = 4. / (ray.y + sqrt(ray.y * ray.y + 0.08));
        let coord = ray.xz * shell + vec2<f32>(0.085, -0.036) * time;
        let bend = vec2<f32>(noise(coord * 0.54), noise(coord * 0.54 + 19.));
        let p = coord + 0.69 * bend;
        let strata = clouds(p);
        let wisps = clouds(p * 7.3 + vec2<f32>(0.14, 0.19) * time) - 0.5;
        let thickness = strata + 0.21 * wisps;
        let cover = smoothstep(0.32, 0.73, thickness);
        let sunlight = clouds(p + sun.xz * 0.21);
        let edge = saturate(3.6 * (thickness - sunlight));
        let warm = mix(corona, vec3<f32>(1.), 0.24);
        let haze = exp(-2.9 * radius);
        let shelf = mix(MIST, vec3<f32>(0.012, 0.028, 0.062), smoothstep(0., 0.64, ray.y));
        let cloud = shelf * (0.31 + 0.82 * edge + 0.48 * (1. - cover))
            + warm * haze * (0.065 + 0.69 * edge);
        // Dense cloud passes in front of the disc and breaks up its rim.
        let ring = abs(radius - 0.115);
        let rim = 1.22 * exp(-480. * ring) + 0.48 * exp(-63. * ring);
        let arc = 0.085 * exp(-390. * abs(radius - 0.157));
        let glow = 0.38 * exp(-8. * ring) + arc;
        let disc = 0.045 + 0.955 * smoothstep(0.111, 0.116, radius);
        let sky = (shelf * 1.36 + warm * glow) * disc + rim * mix(corona, warm, 0.7);
        air = mix(sky, cloud, cover * 0.89);
        if broadcast.x == 1. {
            // Circular wave fronts travel away from the eclipse as the
            // transmitter takes over. The pulse also colours the cloud bank.
            let band = fract((radius - 0.115) * 6.2 - age * 0.56) - 0.5;
            let pulse = exp(-95. * band * band);
            let field = smoothstep(0.115, 0.14, radius) * exp(-2.4 * radius);
            air += vec3<f32>(0.28, 0.012, 0.002) * fade * field * (pulse + 0.6 * strata);
        } else if broadcast.x == 2. {
            let drift = ray.xz * 2.57 + vec2<f32>(0.046, -0.019) * age;
            let fold = ray.y - 0.13 - 0.31 * clouds(drift);
            let rays = noise(58. * drift);
            let veil = exp(-11. * abs(fold)) * (0.34 + 0.66 * rays);
            let fringe = exp(-68. * abs(fold));
            air += vec3<f32>(0.009, 0.157, 0.129) * calm * (veil + 0.64 * fringe);
        }
        if flash > 0.01 && calm < 1. {
            air += lightning(ray, floor(time * 0.143)) * flash * (1. - calm);
        }
        air = mix(MIST, air, smoothstep(0., 0.125, ray.y));
    }
    return air * (1. + flash * 0.7 * (1. - calm));
}

// Soft contact shadows under the hangars, freight containers and antenna.
fn clearance(p: vec2<f32>, half_size: vec2<f32>) -> f32 {
    return length(max(abs(p) - half_size, vec2<f32>(0.)));
}

fn contact(p: vec2<f32>) -> f32 {
    let q = abs(p);
    if q.x > 24. {
        let pylon = clearance(q - vec2<f32>(27., 9.), vec2<f32>(1.5, 1.8));
        let yard = clearance(vec2<f32>(abs(q.x - 41.25) - 5.25, q.y - 15.), vec2<f32>(1.8, 1.5));
        let stage = clearance(vec2<f32>(abs(q.x - 42.) - 4.5, q.y - 5.25), vec2<f32>(1.65, 2.25));
        let wall_x = clearance(vec2<f32>(abs(q.x - 41.25) - 8.25, q.y - 6.75), vec2<f32>(0.2, 3.75));
        let wall_z = clearance(vec2<f32>(abs(q.x - 42.) - 5.625, q.y - 10.5), vec2<f32>(2.625, 0.2));
        let edge = min(min(wall_x, wall_z), min(min(stage, yard), pylon));
        return 1. - 0.78 * exp(-1.9 * edge);
    }
    let mast = clearance(q, vec2<f32>(2.5));
    let stations = clearance(q - vec2<f32>(11., 9.), vec2<f32>(3., 2.5));
    let boxes = vec2<f32>(1.5, 1.);
    let cargo = min(clearance(q - vec2<f32>(18., 0.), boxes), clearance(q - vec2<f32>(6., 15.), boxes));
    let bench = clearance(vec2<f32>(q.x - 15., p.y + 19.53), vec2<f32>(0.98, 0.365));
    return 1. - 0.84 * exp(-min(5.1 * bench, 1.72 * min(min(mast, stations), cargo)));
}

// The native bloom and film passes decode four times the squared UNORM
// value. Keep two stops above diffuse white for glints and emissive tubes.
fn encode_scene(linear: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(0.5 * sqrt(max(linear, vec3<f32>(0.))), 1.);
}

// Intersect the reflected cone with the illuminated mast and marquees.
// Its footprint widens with distance and roughness, reducing peak radiance.
fn deck_lights(p: vec3<f32>, r: vec3<f32>, rough: f32) -> vec3<f32> {
    let spread = rough * rough;
    let reach = (3.78 - p.y) / max(0.045, r.y);
    let hit = abs(p.xz + reach * r.xz);
    let blur = 0.16 + spread * reach;
    let face = max(hit.x, hit.y);
    let edge = max(min(hit.x, hit.y) - 2.05, 0.);
    let mast = vec2<f32>(face - 2.43, edge) / (blur + 0.36);
    let marquee = abs(p.xz + (4.29 - p.y) / max(0.045, r.y) * r.xz);
    let board = vec2<f32>(max(abs(marquee.x - 5.82) - 1.82, 0.), marquee.y - 6.92) / (blur + 0.34);
    let tint = select(vec3<f32>(1., 0.34, 0.041), vec3<f32>(0.025, 1., 0.79), p.x + reach * r.x > 0.);
    let signs = vec3<f32>(1., 0.043, 0.012) * exp(-dot(mast, mast))
        + tint * exp(-dot(board, board)) * smoothstep(6.83, 7.2, abs(p.z));
    return signs * (0.44 / (0.48 + blur)) * smoothstep(0.04, 0.22, r.y);
}

// Surface gradients live in object space, in metres. Explicit derivatives
// keep the texture footprint continuous as the active projection changes.
struct Coating {
    weather: vec4<f32>, // oxidation, rain tracks, moisture, mineral deposits
    wear: vec2<f32>,    // worn through, cavity occlusion
    grain: vec2<f32>,   // height and cavity
    color: vec4<f32>,   // gamma colour and detail mask
    spec: vec4<f32>,    // gamma specular and gloss
    detail: vec4<f32>,  // detail colour and specular offset
    occ: vec4<f32>,     // diffuse AO, reflection AO, detail bias, oil
    slope: vec3<f32>,
}

fn plane(
    uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>,
    u: vec3<f32>, v: vec3<f32>, layer: i32, scale: f32,
    wear_depth: f32, grain_depth: f32, weight: f32, ray: vec2<f32>, small: bool,
) -> Coating {
    var c: Coating;
    if weight > 0. {
        let macro_scale = select(0.239, 1.18, small);
        let damage_scale = select(1.73, 5.28, small);
        let sky = textureSampleGrad(finishes, finishes_sampler, uv * macro_scale, 0,
            dx * macro_scale, dy * macro_scale);
        let offset = 0.024 * sky.rb;
        let damage = textureSampleGrad(finishes, finishes_sampler, uv * damage_scale + offset, 1,
            dx * damage_scale, dy * damage_scale);
        var st = uv * scale;
        if layer == 5 || layer == 6 {
            let height = textureSampleGrad(finishes, finishes_sampler, st, layer, dx * scale, dy * scale).b;
            st -= clamp(ray, vec2<f32>(-3.), vec2<f32>(3.)) * (height - 0.5) * 0.0027;
        }
        // Six matched profiles in each bank. They use T6's native slope
        // convention, gamma transfer and separate specular/gloss channels.
        let micro = textureSampleGrad(finishes, finishes_sampler, st, layer, dx * scale, dy * scale);
        let slope = normal_slope(damage.rg) * wear_depth + normal_slope(micro.rg) * grain_depth;
        c.color = weight * textureSampleGrad(finishes, finishes_sampler, st, layer + 6, dx * scale, dy * scale);
        c.spec = weight * textureSampleGrad(finishes, finishes_sampler, st, layer + 12, dx * scale, dy * scale);
        let detail_scale = select(6.9, 20.7, small);
        c.detail = weight * textureSampleGrad(finishes, finishes_sampler, uv * detail_scale, 20,
            dx * detail_scale, dy * detail_scale);
        c.occ = weight * textureSampleGrad(finishes, finishes_sampler, uv * damage_scale, 21,
            dx * damage_scale, dy * damage_scale);
        c.weather = weight * sky;
        c.wear = weight * damage.ba;
        c.grain = weight * micro.ba;
        c.slope = weight * (slope.x * u + slope.y * v);
    }
    return c;
}

fn coating(
    point: vec3<f32>, n: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>,
    layer: i32, scale: f32, wear_depth: f32, grain_depth: f32, incident: vec3<f32>, small: bool,
) -> Coating {
    let x = vec3<f32>(1., 0., 0.);
    let y = vec3<f32>(0., 1., 0.);
    let z = vec3<f32>(0., 0., 1.);
    // One projection on flat panels. Blend over radiused edges and tubing.
    let a = max(abs(n) - vec3<f32>(0.24), vec3<f32>(0.));
    let weights = a * a / max(0.001, dot(a, a));
    let side = plane(point.zy, dx.zy, dy.zy, z, y, layer, scale, wear_depth, grain_depth, weights.x,
        parallax_ray(incident, n, z, y), small);
    let top = plane(point.xz, dx.xz, dy.xz, x, z, layer, scale, wear_depth, grain_depth, weights.y,
        parallax_ray(incident, n, x, z), small);
    let face = plane(point.xy, dx.xy, dy.xy, x, y, layer, scale, wear_depth, grain_depth, weights.z,
        parallax_ray(incident, n, x, y), small);
    var c: Coating;
    c.weather = side.weather + top.weather + face.weather;
    c.wear = side.wear + top.wear + face.wear;
    c.grain = side.grain + top.grain + face.grain;
    c.color = side.color + top.color + face.color;
    c.spec = side.spec + top.spec + face.spec;
    c.detail = side.detail + top.detail + face.detail;
    c.occ = side.occ + top.occ + face.occ;
    c.slope = side.slope + top.slope + face.slope;
    return c;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> Pixel {
    let t = globals.time;
    let strike = fract(t * 0.143) * 7.;
    let flash = exp(-6. * strike) + 0.45 * exp(-28. * abs(strike - 0.27));
    var out: Pixel;
    @if(DA_HORIZON) {
        let ray = normalize(in.world_position.xyz - view.world_position);
        out.color = encode_scene(storm(ray, t, flash));
    }
    @else {
        var s = pbr_input_from_standard_material(in, front);
        var occlusion = 1.;
        let p = in.world_position.xyz;
        let dist = distance(view.world_position, p);
        // Enclosure is a property of the map. Keep the same exposure on
        // an imported receiver, its rack and the steel wall behind them.
        let q = abs(p.xz);
        let floor_y = -sign(p.x) * 2.4 * clamp((q.x - 24.) / 6., 0., 1.);
        let level = p.y - floor_y;
        let inside = min(8.25 - abs(q.x - 41.25), 10.5 - q.y);
        let shelter = smoothstep(-0.14, 1.35, inside) * (1. - smoothstep(5.95, 6.18, level));
        var wetness = 0.;
        let dielectric_f0 = 0.16 * s.material.reflectance * s.material.reflectance;
        var f0 = mix(dielectric_f0, s.material.base_color.rgb, s.material.metallic);
        @if(DA_ASSET) {
            // Authored glTF normal, base colour, metallic/roughness and AO
            // have already been sampled with their own UVs by Bevy.
            s.specular_occlusion *= dot(s.diffuse_occlusion, vec3<f32>(0.333333));
        }
        @if(VERTEX_COLORS && !DA_ASSET) {
            // Model::add packs the finish in alpha. Keep the sampled base colour
            // intact so transfers, plate text and coloured lamps retain their ink.
            let finish = round(in.color.a * 8.);
            let cloth = finish == 2.;
            let steel = finish == 3.;
            let timber = finish == 4.;
            let ceramic = finish == 5.;
            let rubber = ceramic && max(in.color.r, max(in.color.g, in.color.b)) < 0.026;
            let metalwork = finish == 6.;
            let fine = steel || ceramic || finish == 1.;
            let baked_ao = 1. - saturate(abs(in.color.a - finish * 0.125) * 20.);
            let floor_face = !fine && level <= 0.04 && level >= -0.012 && s.N.y > 0.91;
            if floor_face {
                occlusion = contact(p.xz);
            } else if level >= 0. && level < 0.4 {
                occlusion = 0.56 + 0.44 * smoothstep(0., 0.39, level);
            }

            // Remove the model's scale, including the millimetre conversion
            // on weapons. No camera-relative motion enters the grain field.
            let model = get_world_from_local(in.instance_index);
            let axes = mat3x3<f32>(normalize(model[0].xyz), normalize(model[1].xyz), normalize(model[2].xyz));
            let point = (p - model[3].xyz) * axes;
            let n = s.N * axes;
            let handheld = length(model[0].xyz) < 0.011;
            let dx = dpdx(p);
            let dy = dpdy(p);
            let footprint = max(length(dx), length(dy));
            var layer = 2;
            var scale = select(2.18, 7.13, handheld);
            var wear_depth = 1.21;
            var grain_depth = 0.85;
            if finish == 7. && floor_face {
                layer = 6;
                scale = 0.5;
                grain_depth = 1.28;
            } else if metalwork {
                layer = 7;
                scale = 2.72;
                wear_depth = 0.91;
                grain_depth = 0.71;
            } else if steel {
                layer = 3;
                scale = select(3.78, 8.13, handheld);
                wear_depth = 0.61;
                grain_depth = 1.1;
            } else if cloth {
                layer = 4;
                scale = 10.4;
                wear_depth = 0.38;
                grain_depth = 0.74;
            } else if timber {
                layer = 5;
                scale = 1.82;
                wear_depth = 0.7;
                grain_depth = 0.91;
            } else if ceramic {
                scale = select(6.3, 13.7, rubber);
                wear_depth = select(0.19, 0.48, rubber);
                grain_depth = select(0.25, 1.19, rubber);
            }
            let c = coating(point, n, dx * axes, dy * axes, layer, scale, wear_depth, grain_depth,
                -s.V * axes, handheld);

            // UV derivatives locate the edge in metres even on an elongated
            // panel. Limit the radius to a fraction of the panel and suppress
            // it at subpixel widths. This also avoids painting a seam down
            // every cylindrical UV unwrap or across a narrow letter.
            var edge = 0.;
            var roll = vec3<f32>(0.);
            @if(VERTEX_UVS_A) {
                let r1 = cross(dy, s.N);
                let r2 = cross(s.N, dx);
                let det = dot(dx, r1);
                let inv_det = sign(det) / max(1e-12, abs(det));
                let u = (dpdx(in.uv.x) * r1 + dpdy(in.uv.x) * r2) * inv_det;
                let v = (dpdx(in.uv.y) * r1 + dpdy(in.uv.y) * r2) * inv_det;
                let freq = max(vec2<f32>(length(u), length(v)), vec2<f32>(0.001));
                let rim = min(in.uv, 1. - in.uv);
                let width = min(select(0.0045, 0.00077, fine || handheld), 0.092 / max(freq.x, freq.y));
                let fade = 1. - smoothstep(width * 0.74, width * 3.4, footprint);
                let mask = (1. - smoothstep(vec2<f32>(0.), freq * width, abs(rim))) * fade;
                let dir = mask * sign(0.5 - in.uv) / freq;
                edge = max(mask.x, mask.y);
                roll = (u * dir.x + v * dir.y) * select(0.34, 0.22, fine);
            }

            let up = max(0., s.N.y);
            let tracks = (c.weather.g - 0.235) * (1. - abs(s.N.y));
            let mineral = c.weather.a - 0.25;
            let age = c.weather.r - 0.5;
            let gouge = smoothstep(0.49, 0.95, c.wear.x) * (1. - c.wear.y);
            let burnish = edge * smoothstep(0.12, 0.65, c.wear.x + 0.14 * c.grain.x);
            let polish = c.grain.x - 0.5;
            let cavity = mix(1., c.wear.y, min(1., wear_depth)) * c.grain.y;
            var slope = axes * c.slope;
            let strength = select(0.68, 0.91, handheld);
            let tint = sqrt(max(s.material.base_color.rgb, vec3<f32>(0.))) * 1.105;
            var paint = weapon_detail_diffuse(c.color, c.detail, c.occ, strength, tint);
            let gamma = weapon_detail_specular(c.spec, c.detail, c.color.a, strength);
            var rough = 1. - c.spec.a;
            var metal = 0.;
            if finish <= 1. {
                let flicker = 1. - shelter * 0.36 * smoothstep(0.84, 0.97, noise(vec2<f32>(floor(t * 13.), floor(p.x * 0.2))));
                let pulse = 0.82 + 0.092 * sin(4.5 * t - 37. * point.x);
                let energy = select(0.93 * flicker, pulse, finish == 1.);
                // Frosted lenses fall off near their rims instead of clipping
                // to a constant, saturated stripe across the entire radius.
                let facing = saturate(dot(s.V, s.N));
                let lamp = mix(s.material.base_color.rgb, paint, 0.26);
                s.material.emissive += vec4<f32>(lamp * energy * (0.54 + 0.53 * facing + 0.16 * polish), 0.);
                paint = lamp * 0.17;
                slope *= 0.13;
                rough = 0.27;
            } else if cloth {
                paint *= 1. - 0.31 * age - 0.2 * tracks;
                roll *= 0.18;
            } else if timber {
                paint *= 1. - 0.36 * age - 0.23 * tracks;
                paint = mix(paint, vec3<f32>(0.212, 0.132, 0.076), 0.31 * gouge + 0.14 * burnish);
                rough += 0.16 * age;
                wetness = 0.65 * c.weather.b * (1. - shelter);
            } else if ceramic {
                // Dark moulded grips use the same selector as porcelain.
                // Decide from vertex tint, never black texels on a nameplate.
                paint = mix(s.material.base_color.rgb, paint, select(0.48, 0.91, rubber));
                rough = select(0.33, 0.76, rubber) + 0.76 * (rough - 0.5) - 0.077 * burnish;
            } else if steel {
                paint *= 1. - 0.24 * age + 0.18 * mineral - 0.12 * tracks;
                paint = mix(paint, vec3<f32>(0.54, 0.56, 0.59), 0.37 * burnish + 0.36 * gouge);
                rough += 0.095 * age - 0.11 * burnish;
                metal = 0.91;
            } else {
                // Iron oxide and copper carbonate form first in chipped
                // areas and water tracks. Keep steel under fresh wear bright.
                let copper = metalwork && paint.r > 1.95 * paint.g && paint.r > 0.073;
                let erosion = saturate(c.wear.x + 0.26 * age + 0.17 * tracks);
                let chip = saturate(0.69 * gouge + 0.68 * burnish + 0.73 * smoothstep(0.73, 0.94, erosion));
                let stain = smoothstep(0.49, 0.89, erosion) * (1. - 0.65 * shelter);
                let oxide = select(vec3<f32>(0.145, 0.056, 0.027), vec3<f32>(0.046, 0.161, 0.129), copper);
                let corrosion = stain * (0.14 + 0.72 * smoothstep(0.56, 0.89, erosion)) * (1. - 0.61 * burnish);
                if metalwork {
                    paint *= 1. + 0.45 * burnish + 0.36 * gouge;
                    metal = 0.83;
                } else {
                    paint = mix(paint, vec3<f32>(0.265, 0.272, 0.276), chip * 0.78);
                    metal = 0.81 * chip;
                    rough -= 0.13 * chip;
                }
                paint *= 1. - 0.41 * age - 0.26 * tracks + 0.19 * mineral - 0.2 * stain;
                paint = mix(paint, oxide * (0.88 + 0.43 * polish + 0.28 * mineral), corrosion);
                rough += 0.12 * age + 0.11 * tracks - 0.086 * burnish;
                rough = mix(rough, 0.81, corrosion);
                metal *= 1. - corrosion;
                let film = c.weather.b - 0.16 * c.wear.x + 0.12 * tracks - 0.17 * polish;
                wetness = (1. - shelter) * smoothstep(0.43, 0.78, film)
                    * (0.14 + 0.67 * up) * (1. - 0.66 * corrosion);
                if layer == 6 {
                    let lip = smoothstep(0.09, 0.42, polish);
                    metal = max(metal, 0.11 + 0.36 * lip);
                    wetness *= 1. - 0.55 * lip;
                }
            }
            let relief = slope * (1. - 0.49 * wetness) - roll;
            s.N = unit_direction(s.N + relief - s.N * dot(s.N, relief));
            let ao = clamp(cavity * baked_ao, 0.1, 1.);
            s.diffuse_occlusion *= ao * c.occ.r;
            s.specular_occlusion *= ao * c.occ.g;
            occlusion *= 0.23 + 0.77 * ao * c.occ.r;
            // The native specular sample is coloured F0 in gamma space.
            // Match Bevy's dielectric 0.16 * reflectance^2 and metallic base
            // so its shadowed practicals agree with the native probe.
            let dielectric = select(gamma, vec3<f32>(0.198), steel || metalwork);
            s.material.reflectance = clamp(dielectric * 2.5, vec3<f32>(0.14), vec3<f32>(0.92));
            let conductor = select(paint, gamma * gamma * saturate(1.38 * sqrt(paint)), steel || metalwork);
            let base = mix(paint * (1. - 0.24 * wetness), conductor, metal);
            f0 = mix(dielectric * dielectric, base, metal);
            s.material.base_color = vec4<f32>(base, 1.);
            s.material.perceptual_roughness = mix(clamp(rough, 0.21, 0.98), 0.24 + 0.11 * c.occ.a, wetness);
            s.material.metallic = metal;
        }
        s.material.perceptual_roughness = material_roughness(s.material.perceptual_roughness, s.N);
        // A finite corona cannot produce the unbounded mirror glint of a
        // punctual sun. Compress its peak without desaturating the metal.
        var radiance = apply_pbr_lighting(s).rgb;
        @if(DA_ASSET) {
            // The station's painted surfaces have baked ambient. Imported
            // gear and clothing instead follow their skinned world normals.
            // Keep the metallic response in the filtered specular pass.
            let diffuse = s.material.base_color.rgb * (1. - s.material.metallic)
                * (vec3<f32>(1.) - f0) * s.diffuse_occlusion;
            radiance += sky_irradiance(s.N) * diffuse * mix(0.25, 0.045, shelter);
        }
        let peak = max(radiance.r, max(radiance.g, radiance.b));
        let lit = radiance / (1. + max(0., peak - 0.24) * 1.29);
        let filtered = s.material.perceptual_roughness;
        let albedo = s.material.base_color.rgb;
        // Reuse the native fitted response, variance-filtered probe mip
        // and direct GGX lobe. The low strip on the horizon is reflected
        // in metal even when a bevel faces away from the key light.
        var gloss = 1. - filtered;
        @if(DA_ASSET) {
            gloss = equipment_gloss(filtered);
        }
        let specular_gloss = vec4<f32>(sqrt(max(f0, vec3<f32>(0.))), gloss);
        var environment = native_world_plain_specular_reflection(-s.V, s.N, specular_gloss,
            reflection_map, reflection_sampler);
        let horizon = normalize(vec3<f32>(-0.73, 0.21, -0.32));
        let horizon_lobe = direct_specular(s.N, s.V, horizon, max(0.37, guide_roughness), f0);
        environment += vec3<f32>(0.033, 0.052, 0.067) * horizon_lobe * saturate(dot(s.N, horizon));
        if wetness > 0. && s.N.y > 0.7 && abs(p.y) < 0.08 && abs(p.x) < 24. {
            let r = reflect(-s.V, s.N);
            environment += deck_lights(p, r, filtered) * wetness * (0.072 + pow(1. - saturate(dot(s.V, s.N)), 5.));
        }
        let exposed = 1. - 0.91 * shelter;
        let interior = mix(vec3<f32>(1.), select(vec3<f32>(0.54, 0.29, 0.16),
            vec3<f32>(0.22, 0.47, 0.5), p.x > 0.), shelter);
        let reflected = environment * interior * s.specular_occlusion;
        let lightning = vec3<f32>(0.12, 0.18, 0.28) * flash * albedo
            * (0.56 + 0.44 * s.N.y) * exposed;
        // The vertical red tubes act as one broad emitter near the grille.
        // The warm strip under each station awning washes down the wall.
        let tower = clearance(p.xz, vec2<f32>(2.44));
        let tubes = exp(-2.3 * tower - 1.7 * abs(p.y - 1.4));
        let awning = clearance(abs(p.xz) - vec2<f32>(11., 9.), vec2<f32>(2.84, 2.53));
        let strip = exp(-1.9 * awning - 1.27 * abs(p.y - 2.78));
        let spill = (vec3<f32>(0.36, 0.023, 0.008) * tubes
            + vec3<f32>(0.31, 0.139, 0.046) * strip) * sqrt(albedo);
        let mist = 1. - exp(-0.00019 * dist * dist * exposed);
        let color = mix((lit + reflected + lightning + spill) * occlusion, MIST, mist);
        out.color = encode_scene(color);
    }
    return out;
}
