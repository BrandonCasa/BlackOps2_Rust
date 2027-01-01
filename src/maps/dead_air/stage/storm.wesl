import package::rendering::native_gbuffer::material_roughness;
import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_functions::get_world_from_local,
    mesh_view_bindings::{globals, view},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::apply_pbr_lighting,
};

// x selects standby, on air or shield. y is the virtual clock at transition.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> broadcast: vec2<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var finishes: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var finishes_sampler: sampler;

struct Pixel {
    @location(0) color: vec4<f32>,
    @if(DA_VIEWMODEL) @builtin(frag_depth) depth: f32,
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
            // An independently positioned fork in each quadrant per strike.
            let index = floor(time * 0.143);
            let axis = vec2<f32>(sin(index * 1.73), cos(index * 1.73));
            let drift = clouds(vec2<f32>(ray.y * 32., index));
            let x = abs(dot(ray.xz, axis)) - 0.67 + 0.145 * (drift - 0.5);
            let branch = max(0.23 - ray.y, 0.) * (0.36 + 0.19 * noise(vec2<f32>(ray.y * 61., index)));
            let fork = min(abs(x), abs(x - branch));
            air += vec3<f32>(0.56, 0.76, 1.) * (1.4 * exp(-650. * fork) + 0.28 * exp(-19. * fork))
                * (1. - smoothstep(0.34, 0.58, ray.y)) * flash * (1. - calm);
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
    grain: vec2<f32>,   // roughness and value
    slope: vec3<f32>,
}

fn plane(
    uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>,
    u: vec3<f32>, v: vec3<f32>, layer: i32, scale: f32,
    wear_depth: f32, grain_depth: f32, weight: f32,
) -> Coating {
    var c: Coating;
    if weight > 0. {
        let sky = textureSampleGrad(finishes, finishes_sampler, uv * 0.239, 0, dx * 0.239, dy * 0.239);
        let offset = 0.024 * sky.rb;
        let damage = textureSampleGrad(finishes, finishes_sampler, uv * 1.73 + offset, 1, dx * 1.73, dy * 1.73);
        let micro = textureSampleGrad(finishes, finishes_sampler, uv * scale, layer, dx * scale, dy * scale);
        let slope = (damage.rg * 2. - 1.) * wear_depth + (micro.rg * 2. - 1.) * grain_depth;
        c.weather = weight * sky;
        c.wear = weight * damage.ba;
        c.grain = weight * micro.ba;
        c.slope = weight * (slope.x * u + slope.y * v);
    }
    return c;
}

fn coating(
    point: vec3<f32>, n: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>,
    layer: i32, scale: f32, wear_depth: f32, grain_depth: f32,
) -> Coating {
    let x = vec3<f32>(1., 0., 0.);
    let y = vec3<f32>(0., 1., 0.);
    let z = vec3<f32>(0., 0., 1.);
    // One projection on flat panels. Blend over radiused edges and tubing.
    let a = max(abs(n) - vec3<f32>(0.24), vec3<f32>(0.));
    let weights = a * a / max(0.001, dot(a, a));
    let side = plane(point.zy, dx.zy, dy.zy, z, y, layer, scale, wear_depth, grain_depth, weights.x);
    let top = plane(point.xz, dx.xz, dy.xz, x, z, layer, scale, wear_depth, grain_depth, weights.y);
    let face = plane(point.xy, dx.xy, dy.xy, x, y, layer, scale, wear_depth, grain_depth, weights.z);
    var c: Coating;
    c.weather = side.weather + top.weather + face.weather;
    c.wear = side.wear + top.wear + face.wear;
    c.grain = side.grain + top.grain + face.grain;
    c.slope = side.slope + top.slope + face.slope;
    return c;
}

// Linear radiance is box-filtered before the square-root encoding in the
// bake. Pick a cone from the specular lobe and keep the poles inside it.
fn reflection_probe(r: vec3<f32>, roughness: f32) -> vec3<f32> {
    let mip = clamp(log2(142. * roughness * roughness), 0., 7.);
    let border = exp2(ceil(mip)) / 1024.;
    let u = 0.5 + atan2(r.x, r.z + 0.000001) * 0.15915494;
    let v = clamp(0.5 + asin(clamp(r.y, -1., 1.)) * 0.31830989, border, 1. - border);
    let radiance = textureSampleLevel(finishes, finishes_sampler, vec2<f32>(u, v), 7, mip).rgb;
    return 4. * radiance * radiance;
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
        var shelter = 0.;
        var wetness = 0.;
        @if(VERTEX_COLORS) {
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
            let q = abs(p.xz);
            let floor_y = -sign(p.x) * 2.4 * clamp((q.x - 24.) / 6., 0., 1.);
            let level = p.y - floor_y;
            let inside = min(8.25 - abs(q.x - 41.25), 10.5 - q.y);
            shelter = smoothstep(-0.14, 1.35, inside) * (1. - smoothstep(5.95, 6.18, level));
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
            let dx = dpdx(p);
            let dy = dpdy(p);
            let footprint = max(length(dx), length(dy));
            var layer = 2;
            var scale = 8.75;
            var wear_depth = 0.87;
            var grain_depth = 0.62;
            if steel || metalwork {
                layer = 3;
                scale = select(4.71, 10.62, steel);
                wear_depth = select(0.63, 0.28, steel);
                grain_depth = select(0.83, 0.69, steel);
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
            let c = coating(point, n, dx * axes, dy * axes, layer, scale, wear_depth, grain_depth);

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
                let width = min(select(0.0039, 0.00062, fine), 0.092 / max(freq.x, freq.y));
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
            var cavity = mix(1., c.wear.y, wear_depth);
            var slope = axes * c.slope;
            var paint = s.material.base_color.rgb;
            var rough = 0.49;
            var metal = 0.;
            if finish <= 1. {
                let flicker = 1. - shelter * 0.36 * smoothstep(0.84, 0.97, noise(vec2<f32>(floor(t * 13.), floor(p.x * 0.2))));
                let pulse = 0.82 + 0.092 * sin(4.5 * t - 37. * point.x);
                let energy = select(0.93 * flicker, pulse, finish == 1.);
                // Frosted lenses fall off near their rims instead of clipping
                // to a constant, saturated stripe across the entire radius.
                let facing = saturate(dot(s.V, s.N));
                s.material.emissive += vec4<f32>(paint * energy * (0.56 + 0.43 * facing + 0.18 * polish), 0.);
                paint *= 0.19;
                slope *= 0.13;
                rough = 0.27;
            } else if cloth {
                cavity *= 0.71 + 0.39 * c.grain.y;
                paint *= 0.58 + 0.64 * c.grain.y - 0.31 * age - 0.2 * tracks;
                rough = 0.87 + 0.13 * polish;
                roll *= 0.18;
            } else if timber {
                paint *= (0.29 + 1.12 * c.grain.y) * (1. - 0.36 * age - 0.23 * tracks);
                paint = mix(paint, vec3<f32>(0.212, 0.132, 0.076), 0.31 * gouge + 0.14 * burnish);
                rough = 0.62 - 0.42 * polish + 0.22 * age;
                wetness = 0.65 * c.weather.b * (1. - shelter);
                cavity *= 0.75 + 0.35 * c.grain.y;
            } else if ceramic {
                // Dark moulded grips use the same selector as porcelain.
                // Decide from vertex tint, never black texels on a nameplate.
                paint *= 0.86 + 0.15 * c.grain.y - 0.08 * age - 0.04 * tracks;
                rough = select(0.31, 0.71, rubber) + 0.2 * polish - 0.077 * burnish;
                cavity *= min(1., c.grain.y + 0.11);
            } else if steel {
                paint = mix(paint, sqrt(paint), 0.29) * (0.65 + 0.47 * c.grain.y - 0.16 * age);
                paint = mix(paint, vec3<f32>(0.49, 0.52, 0.56), 0.19 * burnish + 0.17 * gouge);
                rough = 0.325 + 0.3 * polish + 0.085 * age - 0.08 * burnish;
                metal = 0.92;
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
                    paint = mix(paint, sqrt(paint), 0.41) * (0.68 + 0.45 * c.grain.y);
                    paint *= 1. + 0.27 * burnish + 0.23 * gouge;
                    metal = 0.89;
                    rough = 0.405;
                } else {
                    paint *= 0.81 + 0.2 * c.grain.y;
                    paint = mix(paint, vec3<f32>(0.235, 0.242, 0.246), chip * 0.68);
                    metal = 0.81 * chip;
                    rough = 0.505 - 0.14 * chip;
                }
                paint *= 1. - 0.41 * age - 0.26 * tracks + 0.19 * mineral - 0.2 * stain;
                paint = mix(paint, oxide * (0.88 + 0.43 * polish + 0.28 * mineral), corrosion);
                rough += 0.31 * polish + 0.14 * age + 0.12 * tracks - 0.036 * burnish;
                rough = mix(rough, 0.81, corrosion);
                metal *= 1. - corrosion;
                let film = c.weather.b - 0.14 * c.wear.x + 0.12 * tracks;
                wetness = (1. - shelter) * smoothstep(0.36, 0.72, film)
                    * (0.24 + 0.72 * up) * (1. - 0.66 * corrosion);
                if finish == 7. && floor_face {
                    let plate = textureSampleGrad(finishes, finishes_sampler, point.xz * 0.5, 6,
                        (dx * axes).xz * 0.5, (dy * axes).xz * 0.5);
                    slope += axes * vec3<f32>(plate.r * 2. - 1., 0., plate.g * 2. - 1.);
                    paint *= 1. + 0.25 * plate.b;
                    cavity *= plate.a;
                    metal = max(metal, 0.43 * plate.b);
                    rough -= 0.14 * plate.b;
                    wetness *= 1. - 0.61 * plate.b;
                }
            }
            let relief = slope * (1. - 0.69 * wetness) + roll;
            s.N = normalize(s.N - (relief - s.N * dot(s.N, relief)));
            let ao = clamp(cavity, 0.32, 1.);
            s.diffuse_occlusion *= ao;
            s.specular_occlusion *= ao;
            occlusion *= 0.49 + 0.51 * ao;
            s.material.base_color = vec4<f32>(paint * (1. - 0.24 * wetness), 1.);
            s.material.perceptual_roughness = mix(clamp(rough, 0.22, 0.96), 0.197, wetness);
            s.material.metallic = metal;
        }
        s.material.perceptual_roughness = material_roughness(s.material.perceptual_roughness, s.N);
        // A finite corona cannot produce the unbounded mirror glint of a
        // punctual sun. Compress its peak without desaturating the metal.
        let radiance = apply_pbr_lighting(s).rgb;
        let peak = max(radiance.r, max(radiance.g, radiance.b));
        let lit = radiance / (1. + max(0., peak - 0.29) * 1.12);
        let r = reflect(-s.V, s.N);
        let filtered = s.material.perceptual_roughness;
        let albedo = s.material.base_color.rgb;
        let f0 = mix(vec3<f32>(0.04), albedo, s.material.metallic);
        let fresnel = f0 + (max(vec3<f32>(1. - filtered), f0) - f0)
            * pow(1. - saturate(dot(s.V, s.N)), 5.);
        var environment = reflection_probe(r, filtered);
        if wetness > 0. && s.N.y > 0.7 && abs(p.y) < 0.08 && abs(p.x) < 24. {
            environment += deck_lights(p, r, filtered) * wetness;
        }
        let exposed = 1. - 0.91 * shelter;
        let interior = mix(vec3<f32>(1.), select(vec3<f32>(0.54, 0.29, 0.16),
            vec3<f32>(0.22, 0.47, 0.5), p.x > 0.), shelter);
        let reflected = fresnel * environment * interior * s.specular_occlusion
            * (1. - 0.75 * filtered * filtered);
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
        @if(DA_VIEWMODEL) {
            // Match native_weapon_view::viewmodel_projection, converting
            // the normal camera's 4-inch near plane to 0.1 inches / 64.
            out.depth = 63. / 64. + in.position.z / 2560.;
        }
    }
    return out;
}
