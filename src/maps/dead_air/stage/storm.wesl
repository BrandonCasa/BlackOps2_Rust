import package::rendering::native_gbuffer::material_roughness;
import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::{globals, view},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::apply_pbr_lighting,
};

// x selects standby, on air or shield. y is the virtual clock at transition.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> broadcast: vec2<f32>;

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
    return 1. - 0.84 * exp(-1.72 * min(min(mast, stations), cargo));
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
            // Model::add packs the finish in alpha so every part of a rig
            // can keep sharing its material, including bulbs and lettering.
            let finish = round(in.color.a * 8.);
            let q = abs(p.xz);
            let floor_y = -sign(p.x) * 2.4 * clamp((q.x - 24.) / 6., 0., 1.);
            let level = p.y - floor_y;
            let inside = min(8.25 - abs(q.x - 41.25), 10.5 - q.y);
            shelter = smoothstep(-0.14, 1.35, inside) * (1. - smoothstep(5.95, 6.18, level));
            let floor_face = level <= 0.04 && level >= -0.012 && s.N.y > 0.91;
            if floor_face {
                occlusion = contact(p.xz);
            }

            // Inverse surface Jacobian converts screen gradients to metres.
            // This works on the merged primitives without tangent attributes.
            let dx = dpdx(p);
            let dy = dpdy(p);
            let r1 = cross(dy, s.N);
            let r2 = cross(s.N, dx);
            let det = dot(dx, r1);
            let inverse_det = sign(det) / max(1e-10, abs(det));
            let footprint = max(length(dx), length(dy));
            let fine = 1. - smoothstep(0.0015, 0.007, footprint);
            let detail = 1. - smoothstep(0.007, 0.035, footprint);
            var bevel = 0.;
            @if(VERTEX_UVS_A) {
                let u = dpdx(in.uv.x) * r1 + dpdy(in.uv.x) * r2;
                let v = dpdx(in.uv.y) * r1 + dpdy(in.uv.y) * r2;
                let scale = vec2<f32>(length(u), length(v)) * abs(inverse_det);
                let rim = min(in.uv, 1. - in.uv) / max(scale, vec2<f32>(0.001));
                bevel = (1. - smoothstep(0., 0.009, min(rim.x, rim.y))) * detail;
            }

            // One shared height field drives the normal, paint wear, metal
            // exposure and roughness. Fade each octave at its pixel footprint.
            let side = select(p.x, p.z, abs(s.N.x) > abs(s.N.z));
            let uv = select(vec2<f32>(side, p.y), p.xz, abs(s.N.y) > 0.65);
            let wash = noise(uv * 0.67 + 19.3);
            let blotch = noise(uv * 3.4 + wash * 1.6 + 0.48 * noise(uv * 13.));
            let grit = (noise(uv * 43.) - 0.5) * detail;
            let pores = (noise(uv * 185.) - 0.5) * fine;
            let patina = wash * 0.34 + blotch * 0.66 + grit * 0.28 + pores * 0.16;
            var paint = s.material.base_color.rgb;
            var relief = -0.003 * bevel + 0.0015 * grit + 0.0007 * pores;
            var rough = 0.53;
            var metal = 0.;
            if finish == 0. {
                let flicker = 1. - shelter * 0.48 * smoothstep(0.84, 0.97, noise(vec2<f32>(floor(t * 13.), floor(p.x * 0.2))));
                s.material.emissive += vec4<f32>(1.4 * flicker * in.color.rgb, 0.);
                paint *= 0.28;
                relief = 0.;
                rough = 0.23;
            } else if finish == 2. {
                // Velvet nap and woven pile on the seats, curtains and runner.
                let nap = noise(uv * vec2<f32>(51., 12.)) - 0.5;
                paint *= 0.74 + 0.44 * patina + detail * 0.22 * nap;
                rough = 0.91;
                relief += detail * 0.002 * nap;
            } else if finish == 4. {
                let grain = noise(vec2<f32>(uv.x * 74. + 2.8 * blotch, uv.y * 3.)) - 0.5;
                paint *= 0.67 + 0.55 * patina + 0.62 * grain * detail;
                rough = 0.68;
                relief += 0.002 * grain * detail;
                wetness = 0.6 * wash * (1. - shelter);
            } else {
                let bare = finish == 6.;
                let tread = finish == 7. && floor_face;
                let runoff = noise(uv * vec2<f32>(28., 1.75) + 0.42 * wash);
                let streak = (runoff - 0.5) * detail * (1. - abs(s.N.y));
                let wear = patina - 0.32 * bevel + 0.41 * streak + 0.065 * detail;
                let chip = 1. - smoothstep(0.19, 0.285, wear);
                let rust = (1. - smoothstep(0.16, 0.315, wear + 0.18 * grit)) * (1. - 0.8 * shelter);
                paint *= 0.76 + 0.45 * patina + 0.28 * streak;
                if bare {
                    // Aged metal keeps coloured specular even on dark iron.
                    paint = mix(paint, sqrt(paint), 0.44);
                    metal = 0.87;
                    rough = 0.37;
                } else {
                    paint = mix(paint, vec3<f32>(0.28, 0.30, 0.29), chip);
                    metal = 0.84 * chip;
                    relief -= 0.0008 * chip;
                }
                paint = mix(paint, vec3<f32>(0.116, 0.041, 0.018) * (0.8 + 0.67 * grit), rust);
                rough = mix(rough, 0.86, rust) + 0.29 * (patina - 0.5);
                metal *= 1. - rust;
                relief += 0.0011 * rust;
                wetness = (1. - shelter) * smoothstep(0.36, 0.63, wash * 0.6 + 0.4 * patina)
                    * (0.25 + 0.75 * max(0., s.N.y));
                if tread {
                    // Steel plate, recessed bolts and pressed chequers.
                    let groove = abs(fract(uv / 2.) - 0.5);
                    let seam = smoothstep(0.491, 0.499, max(groove.x, groove.y))
                        * (1. - smoothstep(0.016, 0.07, footprint));
                    let cell = fract(vec2<f32>(uv.x + uv.y, uv.x - uv.y) * 5.) - 0.5;
                    let bar = min(length(cell * vec2<f32>(2., 7.)), length((abs(cell) - 0.5) * vec2<f32>(7., 2.)));
                    let lip = (1. - smoothstep(0.39, 0.94, bar)) * detail;
                    let bolt = length(groove - 0.455);
                    let stud = (1. - smoothstep(0.009, 0.014, bolt)) * detail;
                    let recess = (1. - smoothstep(0.014, 0.02, bolt)) * detail;
                    paint *= (1. - 0.62 * seam) * (1. + 0.14 * lip - 0.67 * recess + 0.94 * stud);
                    relief += 0.0035 * lip - 0.0055 * seam - 0.004 * recess + 0.007 * stud;
                    metal = max(metal, 0.25 * lip + 0.67 * stud);
                    rough -= 0.1 * lip;
                }
            }
            let slope = (dpdx(relief) * r1 + dpdy(relief) * r2) * inverse_det;
            s.N = normalize(s.N - slope * (1. - 0.78 * wetness) / max(1., length(slope)));
            s.material.base_color = vec4<f32>(paint * (1. - 0.28 * wetness), 1.);
            s.material.perceptual_roughness = mix(clamp(rough, 0.25, 0.95), 0.22, wetness);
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
        let horizon = mix(MIST, vec3<f32>(0.014, 0.029, 0.056), smoothstep(0., 0.54, abs(r.y)));
        var environment = horizon * (0.3 + 0.7 * smoothstep(-0.28, 0.06, r.y));
        if wetness > 0. && s.N.y > 0.7 && abs(p.y) < 0.08 && abs(p.x) < 24. {
            environment += deck_lights(p, r, filtered) * wetness;
        }
        let exposed = 1. - 0.91 * shelter;
        let reflected = fresnel * environment * exposed * (1. - 0.7 * filtered);
        let lightning = vec3<f32>(0.12, 0.18, 0.28) * flash * albedo
            * (0.56 + 0.44 * s.N.y) * exposed;
        // The vertical red tubes act as one broad emitter near the grille.
        // The warm strip under each station awning washes down the wall.
        let tower = clearance(p.xz, vec2<f32>(2.44));
        let tubes = exp(-2.3 * tower - 1.7 * abs(p.y - 1.4));
        let awning = clearance(abs(p.xz) - vec2<f32>(11., 9.), vec2<f32>(2.84, 2.53));
        let strip = exp(-1.9 * awning - 1.27 * abs(p.y - 2.78));
        let spill = (vec3<f32>(0.55, 0.025, 0.008) * tubes
            + vec3<f32>(0.48, 0.185, 0.055) * strip) * sqrt(albedo);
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
