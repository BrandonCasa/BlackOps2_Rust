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

fn storm(ray: vec3<f32>, time: f32, flash: f32) -> vec3<f32> {
    // The transmitter is dragging an eclipsed sun and its radio echoes
    // below the cloud deck. Tilt their reflection into the wind.
    let sun = normalize(vec3<f32>(0.43, 0.23, -1.));
    let radius = distance(vec3<f32>(ray.x, abs(ray.y), ray.z), sun);
    let water = ray.y < 0.;
    let age = fract((time - broadcast.y) / 3600.) * 3600.;
    let fade = smoothstep(0., 1.3, age);
    let calm = select(0., fade, broadcast.x == 2.);
    let corona = mix(CORONA, vec3<f32>(0.05, 0.91, 0.86), calm);
    var air = MIST;
    if water {
        let t = (view.world_position.y + 5.) / -ray.y;
        let p = view.world_position.xz + t * ray.xz;
        let wind = vec2<f32>(0.38, 1.07) * time;
        let crest = clouds(p * vec2<f32>(0.38, 1.35) - wind);
        let reflection = (0.26 + 3.5 * crest * crest) * exp(-radius * 9.);
        let foam = smoothstep(0.68, 0.86, crest);
        let ocean = mix(vec3<f32>(0.003, 0.012, 0.023), vec3<f32>(0.033, 0.098, 0.121), crest * crest);
        air = mix(MIST, ocean + 0.1 * foam + corona * reflection * 0.31, smoothstep(0.0, 0.105, -ray.y));
    } else {
        let p = ray.xz * 3.1 / (0.085 + ray.y);
        let strata = clouds(p + vec2<f32>(0.29, -0.08) * time);
        let shelf = mix(MIST, vec3<f32>(0.011, 0.024, 0.047), smoothstep(0., 0.42, ray.y));
        let cloud = mix(shelf * 1.65, shelf * 0.22, smoothstep(0.18, 0.79, strata));
        let ring = abs(radius - 0.115);
        let rim = 0.74 * exp(-410. * ring) + 0.48 * exp(-67. * ring);
        let arc = 0.118 * exp(-460. * abs(radius - 0.157));
        let glow = 0.45 * exp(-9. * ring) + arc;
        air = mix(MIST, cloud + corona * glow * (1.1 - strata), smoothstep(0., 0.05, ray.y));
        air *= smoothstep(0.108, 0.116, radius) * 0.91 + 0.09;
        air += corona * rim;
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
            let x = abs(dot(ray.xz, axis)) - 0.67 + 0.21 * (drift - 0.5);
            let fork = min(abs(x), abs(x - max(0.23 - ray.y, 0.) * 0.37));
            air += vec3<f32>(0.56, 0.76, 1.) * (exp(-380. * fork) + 0.34 * exp(-23. * fork))
                * (1. - smoothstep(0.34, 0.58, ray.y)) * flash * (1. - calm);
        }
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

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> Pixel {
    let t = globals.time;
    let strike = fract(t * 0.143) * 7.;
    let flash = exp(-6. * strike) + 0.45 * exp(-28. * abs(strike - 0.27));
    var out: Pixel;
    @if(DA_HORIZON) {
        let ray = normalize(in.world_position.xyz - view.world_position);
        out.color = vec4<f32>(sqrt(storm(ray, t, flash)), 1.);
    }
    @else {
        var s = pbr_input_from_standard_material(in, front);
        var occlusion = 1.;
        let p = in.world_position.xyz;
        let dist = distance(view.world_position, p);
        @if(VERTEX_COLORS) {
            // Station geometry packs light tubes and windows into the same
            // static mesh as steelwork. Their alpha carries emission strength.
            let light = 1. - s.material.base_color.a;
            let uv = p.xz + vec2<f32>(0.74, -0.51) * p.y;
            let stain = noise(uv * 2.4) * 0.64 + noise(uv * 29.) * 0.36;
            let worn = mix(vec3<f32>(0.65, 0.38, 0.27), vec3<f32>(1.27), smoothstep(0.04, 0.72, stain));
            var paint = s.material.base_color.rgb * worn;
            let footprint = length(fwidth(uv));
            let q = abs(p.xz);
            let floor_y = -sign(p.x) * 2.4 * clamp((q.x - 24.) / 6., 0., 1.);
            let level = p.y - floor_y;
            // Fade the weather at each of the four openings. The ceiling
            // screens the room from direct skylight. Keep practical lights,
            // enamel signs and the brass aisle trim readable in the dark.
            let inside = min(8.25 - abs(q.x - 41.25), 10.5 - q.y);
            let shade = smoothstep(-0.14, 1.35, inside) * (1. - smoothstep(5.95, 6.18, level));
            let pool = distance(vec2<f32>(abs(q.x - 42.), q.y), vec2<f32>(4.5, 5.25));
            let lamp = exp(-0.33 * pool * pool);
            let glow = select(vec3<f32>(1., 0.26, 0.085), vec3<f32>(0.06, 0.68, 0.76), p.x > 0.);
            paint *= mix(vec3<f32>(1.), vec3<f32>(0.28) + glow * (0.12 + lamp * 0.88), shade);
            if level <= 0.04 && level >= -0.012 && s.N.y > 0.91 {
                let wet = smoothstep(0.39, 0.66, noise(uv * 0.86) + 0.1 * stain) * (1. - 0.88 * shade);
                s.material.perceptual_roughness = mix(0.47, 0.18, wet);
                let groove = abs(fract(uv / 2.) - 0.5);
                let plate = 1. - smoothstep(0.491, 0.499, max(groove.x, groove.y));
                paint *= (0.42 + 0.58 * plate) * (1. - 0.29 * wet);
                // Pressed chequers and recessed fasteners. Fade the pattern
                // before a single pixel spans one rib of the steel tread.
                let small = 1. - smoothstep(0.007, 0.035, footprint);
                let cell = fract(vec2<f32>(uv.x + uv.y, uv.x - uv.y) * 5.) - 0.5;
                let bar = min(length(cell * vec2<f32>(2., 7.)), length((abs(cell) - 0.5) * vec2<f32>(7., 2.)));
                let lip = 1. - smoothstep(0.49, 0.82, bar);
                let bolt = length(groove - 0.455);
                let stud = 1. - smoothstep(0.009, 0.014, bolt);
                let recess = 1. - smoothstep(0.014, 0.02, bolt);
                paint *= 1. + small * (0.29 * lip - 0.69 * recess + 1.12 * stud);
                let sheen = 0.26 * wet * pow(1. - abs(s.V.y), 4.);
                s.material.emissive = vec4<f32>(MIST * sheen, 0.);
                occlusion = contact(p.xz);
            } else if abs(s.N.y) < 0.1 && dist < 18. {
                let rain = noise(p.xz * 11. + vec2<f32>(0.25, -0.37) * p.y);
                let rust = (1. - smoothstep(0.14, 0.39, rain)) * (1. - smoothstep(10., 18., dist));
                paint *= mix(vec3<f32>(1.), vec3<f32>(1.12, 0.65, 0.39), rust);
            }
            let flicker = 1. - shade * 0.48 * smoothstep(0.84, 0.97, noise(vec2<f32>(floor(t * 13.), floor(p.x * 0.2))));
            s.material.base_color = vec4<f32>(paint, 1.);
            s.material.emissive += vec4<f32>(0.29 * light * flicker * in.color.rgb, 0.);
        }
        s.material.perceptual_roughness = material_roughness(s.material.perceptual_roughness, s.N);
        let lit = apply_pbr_lighting(s).rgb;
        let sky = vec3<f32>(0.025, 0.039, 0.063) * (0.58 + 0.38 * s.N.y);
        let reflected = s.material.base_color.rgb * sky * (1. + 4. * flash);
        let mist = 1. - exp(-0.00021 * dist * dist);
        let color = mix((lit + reflected) * occlusion, MIST, mist);
        out.color = vec4<f32>(sqrt(max(vec3<f32>(0.), color)), 1.);
        @if(DA_VIEWMODEL) {
            // Match native_weapon_view::viewmodel_projection, converting
            // the normal camera's 4-inch near plane to 0.1 inches / 64.
            out.depth = 63. / 64. + in.position.z / 2560.;
        }
    }
    return out;
}
