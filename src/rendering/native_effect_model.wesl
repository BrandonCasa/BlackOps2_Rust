// Effect variants use the original texture order and packed controls from
// material.rs. Each entry point only binds the images used by that program.
import package::rendering::native_model::{NativeModelScene, NativeModelObject, NativeModelVertexInput, native_model_vertex};
import package::rendering::native_scripted_model::{NativeModelScriptInputs, NativeModelScriptedScene, native_scripted_bitangent};
import package::rendering::native_world::{
    native_world_unpack_direction, unit_direction, scene_fog, surface_probe, parallax_ray, layer_uv,
};
import package::rendering::native_brdf::direct_specular;
import package::rendering::native_model_variants::native_model_atlas_irradiance;
import package::rendering::native_gbuffer::{probe_mip, guide_roughness};
import package::rendering::native_fx::{NativeFxFrame, particle_fade};

struct NativeEffectModelConstants { source: array<vec4<f32>, 12> }
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(0) @binding(1) var<uniform> view: NativeModelScriptedScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
@group(1) @binding(1) var<uniform> scripts: NativeModelScriptInputs;
@group(2) @binding(0) var image0: texture_2d<f32>;
@group(2) @binding(1) var sampler0: sampler;
@group(2) @binding(2) var image1: texture_2d<f32>;
@group(2) @binding(3) var sampler1: sampler;
@group(2) @binding(4) var image2: texture_2d<f32>;
@group(2) @binding(5) var sampler2: sampler;
@group(2) @binding(6) var image3: texture_2d<f32>;
@group(2) @binding(7) var sampler3: sampler;
@group(2) @binding(8) var image4: texture_2d<f32>;
@group(2) @binding(9) var sampler4: sampler;
@group(2) @binding(10) var image5: texture_2d<f32>;
@group(2) @binding(11) var sampler5: sampler;
@group(2) @binding(12) var image6: texture_2d<f32>;
@group(2) @binding(13) var sampler6: sampler;
@group(2) @binding(28) var probe: texture_cube<f32>;
@group(2) @binding(29) var probe_sampler: sampler;
@group(2) @binding(31) var<uniform> material: NativeEffectModelConstants;
// Group 3 is selected per entry point. Water uses the model atlas and
// depth-feathered effects use the frame and reverse-Z texture.
@group(3) @binding(0) var atlas: texture_3d<f32>;
@group(3) @binding(1) var atlas_sampler: sampler;
@group(3) @binding(0) var<uniform> frame: NativeFxFrame;
@group(3) @binding(1) var float_z: texture_2d<f32>;
@group(3) @binding(2) var float_z_sampler: sampler;

struct Input {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}

struct Surface {
    @builtin(position) position: vec4<f32>,
    @location(0) eye: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec3<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) correction: vec3<f32>,
    @location(6) fog: vec4<f32>,
    @location(7) @interpolate(flat) grid: vec4<f32>,
}

@vertex fn vertex(input: Input) -> Surface {
    let v = native_model_vertex(NativeModelVertexInput(input.position, input.color,
        input.uv, input.normal.xyz, input.tangent.xyz), scene, object);
    return Surface(v.clip_position, v.eye_to_vertex.xyz, v.color, v.uv, v.normal_fog.xyz,
        vec4<f32>(v.tangent, sign(input.position.w)), v.reflection_correction,
        vec4<f32>(v.fog_color, 1.0 - v.normal_fog.w), v.grid_coords_and_vis);
}

fn world_position(position: vec4<f32>) -> vec4<f32> {
    let r = object.world_rows;
    return vec4<f32>(position.xyz, 1.0) * mat4x4<f32>(r[0], r[1], r[2], r[3]);
}

fn clip_position(world: vec4<f32>) -> vec4<f32> {
    let r = scene.world.view_projection_rows;
    return world * mat4x4<f32>(r[0], r[1], r[2], r[3]);
}

fn world_basis() -> mat3x3<f32> {
    let r = object.world_rows;
    return mat3x3<f32>(r[0].xyz, r[1].xyz, r[2].xyz);
}

@vertex fn vertex_unlit(input: Input) -> Surface {
    let world = world_position(input.position);
    let normal = unit_direction(native_world_unpack_direction(input.normal.xyz) * world_basis());
    return Surface(clip_position(world), world.xyz, input.color, input.uv, normal,
        vec4<f32>(0.0), vec3<f32>(0.0), scene_fog(world.xyz, scene.world), vec4<f32>(0.0));
}

fn scroll(uv: vec2<f32>, scale: vec2<f32>, speed: vec2<f32>) -> vec2<f32> {
    let offset = fract((scene.world.game_time.w * speed) * scale);
    return fma(uv, scale, offset);
}

fn distort(uv: vec2<f32>, noise: vec2<f32>, strength: f32) -> vec2<f32> {
    return uv + (2.0 * noise - 1.0) * strength;
}

fn falloff(input: Surface, controls: vec2<f32>) -> f32 {
    let cosine = saturate(dot(unit_direction(input.normal), unit_direction(-input.eye)));
    return pow(cosine, controls.x) * controls.y;
}

fn feather(position: vec4<f32>, width: f32) -> f32 {
    let uv = position.xy * frame.render_target_size.zw;
    let depth = textureSample(float_z, float_z_sampler, uv).r;
    return particle_fade(depth, frame.z_near.x, 1.0 / position.w, 1.0 / max(1e-4, width));
}

fn soft_intersection(input: Surface, distance: f32, width: f32) -> f32 {
    let fade = feather(input.position, max(1.0, width));
    return mix(fade, 1.0, saturate(length(input.eye) / max(distance, 1e-6)));
}

fn encode(linear: vec3<f32>, alpha: f32) -> vec4<f32> {
    return sqrt(max(vec4<f32>(linear * scene.world.hdr_control0.x, alpha), vec4<f32>(0.0)));
}

fn additive(color: vec3<f32>) -> vec4<f32> {
    return encode(color * color, 1.0);
}

fn scrolling(input: Surface, color: vec3<f32>, alpha: f32) -> vec4<f32> {
    if alpha <= 0.0 { discard; }
    let glow = color * input.color.rgb;
    return encode(mix(glow * glow, input.fog.rgb, input.fog.a), alpha);
}

fn distorted_color(input: Surface) -> vec3<f32> {
    let c = material.source;
    let noise = textureSample(image0, sampler0, scroll(input.uv, c[3].xy, c[3].zw)).rg;
    let uv = distort(input.uv, noise, c[2].w);
    return textureSample(image0, sampler0, scroll(uv, c[1].xy, c[1].zw)).rgb * c[2].x;
}

@fragment fn distort_opaque(input: Surface) -> @location(0) vec4<f32> {
    return scrolling(input, distorted_color(input), 1.0);
}

@fragment fn distort_alpha(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let alpha = textureSample(image1, sampler1, scroll(input.uv, c[0].xy, c[0].zw)).g;
    let fade = soft_intersection(input, c[4].x, c[4].y);
    return scrolling(input, distorted_color(input), falloff(input, c[2].yz) * alpha * input.color.a * fade);
}

fn falloff_color(input: Surface, fade: f32) -> vec4<f32> {
    let c = material.source;
    let color = textureSample(image0, sampler0, scroll(input.uv, c[0].xy, c[0].zw)).rgb;
    return scrolling(input, color * c[1].x, falloff(input, c[1].yz) * input.color.a * fade);
}

@fragment fn scrolling_feather(input: Surface) -> @location(0) vec4<f32> {
    let fade = soft_intersection(input, material.source[1].w, material.source[2].x);
    let ring = falloff_color(input, fade);
    // Attenuate the polygonal rim after the vortex's square-root alpha boost.
    return vec4<f32>(ring.rgb, ring.a * smoothstep(0.0, 0.4, input.color.a));
}

@fragment fn scrolling_falloff(input: Surface) -> @location(0) vec4<f32> {
    return falloff_color(input, 1.0);
}

@fragment fn tendril(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let mask = textureSample(image1, sampler1, (input.uv + c[2].xy) * c[0].xy).r;
    let uv = scroll(input.uv + c[4].xy, c[1].zw, c[1].xy);
    let glow = textureSample(image0, sampler0, uv).rgb * c[3].rgb;
    let coverage = mask * textureSample(image2, sampler2, uv).r * c[3].a;
    return additive(glow * coverage * c[0].z);
}

fn radial_fade(eye: vec3<f32>, range: vec2<f32>) -> f32 {
    let distance = length(eye.xy);
    if range.x == range.y { return step(range.x, distance); }
    return smoothstep(0.0, 1.0, (distance - range.x) / (range.y - range.x));
}

@fragment fn sky_pillar(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let facing = abs(dot(unit_direction(input.normal), unit_direction(input.eye)));
    let noise = textureSample(image0, sampler0, scroll(input.uv, c[4].zw, c[4].xy)).rg;
    let uv = scroll(distort(input.uv, noise, c[3].w), c[0].xy, c[0].zw);
    let tint = textureSample(image1, sampler1, uv).rgb * c[2].rgb;
    let mask = textureSample(image2, sampler2, uv).r;
    let reveal = textureSample(image3, sampler3, (input.uv + scripts.vectors[0].xy) * c[1].yz).r;
    let distance_fade = radial_fade(input.eye, c[5].yz) * c[5].x;
    let opacity = pow(facing, c[3].x) * c[3].y * mask * reveal * distance_fade;
    let fade = feather(input.position, c[3].z) * input.color.a;
    return additive(tint * (fade * opacity * c[2].a) * c[1].x);
}

@fragment fn electric_disc(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let distance_fade = radial_fade(input.eye, c[10].xy) * c[9].w;
    let offset = mix(c[5].xy, c[10].zw, distance_fade);
    let cloud = textureSample(image2, sampler2, scroll(input.uv, c[4].xy, c[3].yz)).rg;
    let uv = distort(input.uv, cloud, c[4].z) + offset;
    let glow = textureSample(image3, sampler3, scroll(uv, c[2].zw, c[2].xy)).rgb;
    let coverage = textureSample(image4, sampler4, scroll(uv, c[0].xy, c[0].zw)).r;
    let mask = textureSample(image5, sampler5, input.uv).r;

    let noise = textureSample(image0, sampler0, scroll(input.uv, c[7].zw, c[7].xy)).rg;
    let arc_uv = scroll(distort(input.uv, noise, c[8].x), c[9].xy, c[8].yz);
    let arcs = textureSample(image1, sampler1, arc_uv).rgb * c[9].z;
    let rim = textureSample(image6, sampler6, arc_uv).r * falloff(input, c[1].yz) * c[9].z;
    let fade = feather(input.position, c[3].x) * input.color.a;
    let tinted = vec4<f32>(glow + arcs, (coverage * mask + rim) * fade) * input.color * c[6];
    return additive(tinted.rgb * tinted.a * c[1].x);
}

fn reflected(input: Surface, normal: vec3<f32>, level: f32) -> vec3<f32> {
    let direction = reflect(unit_direction(input.eye), normal);
    let raw = textureSampleLevel(probe, probe_sampler, direction, probe_mip(normal, level));
    return (raw.rgb / max(raw.a, 1e-6)) * input.correction;
}

fn electric(input: Surface, blended: bool) -> vec4<f32> {
    let c = material.source;
    let noise = textureSample(image0, sampler0, scroll(input.uv, c[2].zw, c[2].xy)).rg;
    let uv = scroll(distort(input.uv, noise, c[3].x), c[4].xy, c[3].yz);
    let arcs = textureSample(image1, sampler1, uv).rgb * c[4].z;
    let coverage = textureSample(image2, sampler2, uv).r * c[4].z;
    let fade = feather(input.position, c[0].w) * input.color.a;
    let mask = falloff(input, c[0].yz) * coverage * fade;
    let tinted = vec4<f32>(arcs, mask) * input.color * c[1];
    let glow = tinted.rgb * select(tinted.a, 1.0, blended) * c[0].x;
    let environment = reflected(input, unit_direction(input.normal), 0.8) * (0.95 * c[4].w);
    if blended && tinted.a <= 0.0 { discard; }
    return encode(glow * glow + environment, select(1.0, tinted.a, blended));
}

@fragment fn electric_sphere(input: Surface) -> @location(0) vec4<f32> {
    return electric(input, false);
}

@fragment fn electric_sphere_alpha(input: Surface) -> @location(0) vec4<f32> {
    return electric(input, true);
}

fn ice_normal(input: Surface, scale: vec2<f32>) -> vec3<f32> {
    let bump = textureSample(image0, sampler0, input.uv * scale).rg;
    let slopes = (4.015748 * bump - 2.015748) * material.source[4].x;
    let n = unit_direction(input.normal);
    let bitangent = native_scripted_bitangent(n, input.tangent);
    return unit_direction(n + slopes.x * input.tangent.xyz + slopes.y * bitangent);
}

fn ice(input: Surface, diffuse: vec3<f32>, mask: f32, scale: vec2<f32>, strength: f32) -> vec4<f32> {
    let c = material.source;
    let environment = reflected(input, ice_normal(input, scale), 0.8) * (0.95 * strength);
    let glow = diffuse * (falloff(input, c[1].yz) * mask * c[1].x);
    return encode(glow * glow + environment, 1.0);
}

@fragment fn ice_static(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let color = textureSample(image1, sampler1, scroll(input.uv, c[2].zw, c[2].xy)).rgb;
    let mask = textureSample(image2, sampler2, scroll(input.uv, c[0].xy, c[0].zw)).r;
    return ice(input, color, mask, c[3].yz, c[3].x);
}

@fragment fn ice_blizzard(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let noise = textureSample(image1, sampler1, scroll(input.uv, c[5].xy, c[4].zw)).rg;
    let uv = distort(input.uv, noise, c[5].z);
    let color = textureSample(image2, sampler2, scroll(uv, c[2].zw, c[2].xy)).rgb;
    let mask = textureSample(image3, sampler3, scroll(uv, c[0].xy, c[0].zw)).r;
    let fade = feather(input.position, c[3].x) * input.color.a;
    return ice(input, color * input.color.rgb, mask * input.color.a * fade, c[3].zw, c[3].y);
}

struct Sphere {
    @builtin(position) position: vec4<f32>,
    @location(0) radius: f32,
    @location(1) @interpolate(flat) center: vec3<f32>,
}

@vertex fn vertex_sphere(input: Input) -> Sphere {
    let inverse_view = scene.world.inverse_view_rows;
    let center = object.world_rows[0].w * inverse_view[0].xyz
        + object.world_rows[1].w * inverse_view[1].xyz
        + object.world_rows[2].w * inverse_view[2].xyz;
    let radius = length(input.position.xyz * world_basis());
    return Sphere(clip_position(world_position(input.position)), radius, center);
}

@fragment fn light_sphere(input: Sphere) -> @location(0) vec4<f32> {
    let c = material.source;
    let uv = input.position.xy * frame.render_target_size.zw;
    let depth = textureSample(float_z, float_z_sampler, uv).r;
    let distance = frame.z_near.x / max(abs(depth), 1e-8);
    // The material FOV is authored for the original 16:9 projection.
    let span = tan(radians(c[0].x) * 0.5) * 1.5 * distance;
    let position = vec3<f32>((uv - 0.5) * vec2<f32>(16.0 / 9.0, -1.0) * span, distance);
    let radius = max(input.radius + c[0].y, 1e-6);
    let weight = saturate(1.0 - length(input.center - position) / radius);
    return vec4<f32>(c[1].rgb * weight, 1.0);
}

struct Portal {
    @builtin(position) position: vec4<f32>,
    @location(0) back: vec4<f32>,
    @location(1) front: vec4<f32>,
}

@vertex fn vertex_portal(input: Input) -> Portal {
    let c = material.source;
    let time = scene.world.game_time.w;
    // Three travelling waves displace the mesh. Their analytic gradient
    // bends the parallax ray along with the silhouette.
    let p = 1.0 - input.uv;
    let k0 = vec2<f32>(3.623052, 0.25334847);
    let k1 = vec2<f32>(8.250306, -1.4547516);
    let k2 = vec2<f32>(19.577713, 5.2458324);
    let phase = vec3<f32>(dot(k0, p), dot(k1, p), dot(k2, p))
        + time * c[11].z * vec3<f32>(5.6548667, 9.424778, 7.5398226);
    let amplitude = vec3<f32>(7.5, 3.0, 1.7) * input.color.a;
    let height = dot(sin(phase), amplitude);
    let wave = cos(phase) * amplitude;
    let slope = (k0 * wave.x + k1 * wave.y + k2 * wave.z) * 0.025;
    let n = unit_direction(native_world_unpack_direction(input.normal.xyz) * world_basis());
    let t = unit_direction(native_world_unpack_direction(input.tangent.xyz) * world_basis());
    let handedness = sign(input.position.w);
    let world = world_position(input.position).xyz + n * height;
    let normal = unit_direction(n + slope.x * t + slope.y * handedness * cross(n, t));
    let b = cross(normal, t) * handedness;
    let ray = parallax_ray(world, normal, t, b);
    let origin = vec2<f32>(0.5);
    let zero = vec2<f32>(0.0);
    let layer0 = layer_uv(input.uv, ray, c[5].zw, c[6].xy, zero, origin, zero, c[6].w + 1e-5, time);
    let layer1 = layer_uv(input.uv, ray, c[2].zw, c[3].xy, c[3].zw, origin, zero, c[5].y + 1e-5, time);
    let layer2 = layer_uv(input.uv, ray, c[1].zw, vec2<f32>(-0.06, 0.0), c[2].xy, origin, zero, c[5].x + 1e-5, time);
    let layer3 = layer_uv(input.uv, ray, c[0].xy, c[0].zw, c[1].xy, origin, zero, 1e-5, time);
    return Portal(clip_position(vec4<f32>(world, 1.0)), vec4<f32>(layer0, layer1), vec4<f32>(layer2, layer3));
}

@fragment fn portal(input: Portal) -> @location(0) vec4<f32> {
    let c = material.source;
    let time = scene.world.game_time.w + vec2<f32>(0.0, 1.875);
    let period = select(c[9].w, 1.0, c[9].w == 0.0);
    let pulse = sin(time / period * c[10].x * 6.0);
    let bounded = min(max(pulse, c[9].zz), c[9].yy);
    let zoom = 0.5 + 0.5 * (bounded.x + bounded.y);
    let core = textureSample(image0, sampler0, (input.back.xy - 0.5) * zoom + 0.5) * c[6].z;
    let noise = textureSample(image1, sampler1, scroll(input.back.zw, c[11].xy, c[10].zw)).rg;
    let swirl = textureSample(image2, sampler2, distort(input.back.zw, noise, c[10].y));
    let body = textureSample(image3, sampler3, input.front.xy);
    let ripple = textureSample(image4, sampler4, scroll(input.front.zw, c[8].zw, c[8].xy)).rg;
    let fringe = textureSample(image5, sampler5, distort(input.front.zw, ripple, c[9].x));
    let glow = swirl.rgb * clamp(pulse.x + pulse.y, 0.5, 1.25);
    let background = mix(core.rgb * core.a, glow, 1.25 * swirl.a * c[4].z);
    let middle = mix(background, body.rgb, body.a * c[4].y);
    return additive(mix(middle, fringe.rgb, fringe.a * c[4].x) * c[7].rgb * c[4].w);
}

fn effect_specular(input: Surface, normal: vec3<f32>, gloss: f32, f0: vec3<f32>,
    reflection: f32, highlight: f32) -> vec3<f32> {
    let indirect = surface_probe(input.eye, normal, gloss, f0, probe, probe_sampler);
    let sun = scene.world.sun_position.xyz;
    let direct = direct_specular(normal, unit_direction(-input.eye), sun, guide_roughness, f0);
    let light = scene.world.sun_diffuse.rgb * (input.grid.w * saturate(dot(normal, sun)));
    return indirect * input.correction * reflection + direct * light * highlight;
}

@fragment fn orb_scroll(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let uv = (input.uv + scene.world.game_time.w * c[0].xy) * c[0].z;
    let mask = textureSample(image0, sampler0, input.uv);
    let energy = mask * textureSample(image1, sampler1, uv) * c[1].x;
    let sparkle = effect_specular(input, unit_direction(input.normal), 1.0, vec3<f32>(0.04), c[0].w, 1.0);
    if energy.a <= 0.0 { discard; }
    return encode(mix(energy.rgb * energy.rgb + sparkle, input.fog.rgb, input.fog.a), energy.a);
}

fn water_slopes(uv: vec2<f32>, time: f32, scale: vec2<f32>) -> vec2<f32> {
    let noise_uv = uv * 2.8403659 + vec2<f32>(0.0, fract(-0.1420183 * scene.world.game_time.w));
    let noise = textureSample(image2, sampler2, noise_uv * vec2<f32>(0.9971, -0.09)).r;
    let warped = pow(max(uv, vec2<f32>(0.0)), vec2<f32>(1.0 + noise * 0.1));
    let p = (warped - 0.5) / select(scale, vec2<f32>(1.0), scale == vec2<f32>(0.0)) + 0.5;
    let a = p - time * vec2<f32>(-0.008910338, 0.79995036);
    let b = p - (time * vec2<f32>(-0.0144793, 1.2999194) + 0.5);
    // Preserve signed remainders for clamped samplers, but take gradients
    // before wrapping to avoid a low-resolution seam at every tile boundary.
    let first = textureSampleGrad(image3, sampler3, a - trunc(a), dpdx(a), dpdy(a));
    let second = textureSampleGrad(image3, sampler3, b - trunc(b), dpdx(b), dpdy(b));
    return (first.rg + second.rg) * 2.007874 - 2.015748;
}

@fragment fn water_reveal(input: Surface) -> @location(0) vec4<f32> {
    let c = material.source;
    let uv = input.uv;
    let wave = water_slopes(uv, scene.world.game_time.w * c[0].x, c[3].yz);
    let height = textureSample(image0, sampler0, uv).r - scripts.vectors[3].z;
    let dry = 1.0 - smoothstep(-0.06, 0.06, height);
    let edge = dry * smoothstep(-0.03, 0.03, height);
    let base = textureSample(image1, sampler1, uv).rg * 4.015748 - 2.015748;
    let slope = base + (1.0 - dry) * c[3].x * wave;
    let n = unit_direction(input.normal);
    let b = native_scripted_bitangent(n, input.tangent);
    let normal = unit_direction(n + input.tangent.xyz * slope.x + b * slope.y);
    let spec = textureSample(image5, sampler5, uv);
    let crest = wave.x + wave.y > 0.0;
    let gloss = mix(select(1.0, spec.a, crest), spec.a, dry);
    let tint = spec.rgb + (1.0 - dry) * select(0.285714, 0.214286, crest);
    let sparkle = effect_specular(input, normal, gloss, saturate(tint * tint), c[2].w, 0.25);
    let wet = textureSample(image4, sampler4, saturate(uv - wave)).rgb * vec3<f32>(0.73342, 0.78822, 0.89286);
    let color = mix(wet, textureSample(image4, sampler4, uv).r * c[2].rgb, dry) * input.color.rgb;
    let irradiance = native_model_atlas_irradiance(normal, input.grid.xyz, scene, atlas, atlas_sampler);
    let sun = scene.world.sun_diffuse.rgb * input.grid.w * saturate(dot(normal, scene.world.sun_position.xyz));
    let glow = c[1].rgb * (edge * c[0].y);
    let lit = vec4<f32>(color * color * (32.0 * irradiance + sun) + sparkle + glow * glow, 1.0);
    let hero = view.hero_lighting;
    let graded = vec3<f32>(dot(lit, hero[0]), dot(lit, hero[1]), dot(lit, hero[2]));
    return encode(mix(graded, input.fog.rgb, input.fog.a), 1.0);
}
