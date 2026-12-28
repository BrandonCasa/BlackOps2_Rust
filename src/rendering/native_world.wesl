import package::rendering::native_gbuffer::{capture_primary_visibility, capture_diffuse, capture_reflectance, probe_mip};

struct NativeOmniLights {
    position_x: vec4<f32>,
    position_y: vec4<f32>,
    position_z: vec4<f32>,
    falloffs: vec4<f32>,
    reds: vec4<f32>,
    greens: vec4<f32>,
    blues: vec4<f32>,
    enabled: vec4<f32>,
}

struct NativeWorldScene {
    view_projection_rows: array<vec4<f32>, 4>,
    inverse_view_rows: array<vec4<f32>, 3>,

    fog_color: vec4<f32>,
    fog_consts: vec4<f32>,
    fog_consts2: vec4<f32>,
    sun_fog_dir: vec4<f32>,
    sun_fog_color: vec4<f32>,
    sun_fog: vec4<f32>,
    hdr_control0: vec4<f32>,
    game_time: vec4<f32>,
    sun_position: vec4<f32>,
    sun_diffuse: vec4<f32>,
    omni_lights: NativeOmniLights,
    camera_origin: vec3<f32>,
    texture_mip_scale: f32,
}

fn sample_material(mip_scale: f32, image: texture_2d<f32>, image_sampler: sampler,
    uv: vec2<f32>) -> vec4<f32> {
    return textureSampleGrad(image, image_sampler, uv, dpdx(uv) * mip_scale, dpdy(uv) * mip_scale);
}

fn native_omni_diffuse(
    lights: NativeOmniLights, position: vec3<f32>, normal: vec3<f32>,
) -> vec3<f32> {
    let x = lights.position_x - vec4<f32>(position.x);
    let y = lights.position_y - vec4<f32>(position.y);
    let z = lights.position_z - vec4<f32>(position.z);
    let distance = sqrt(fma(z, z, fma(x, x, y * y)));
    let projected = fma(z, vec4<f32>(normal.z), fma(x, vec4<f32>(normal.x), y * normal.y));
    let cosine = clamp(projected / max(distance, vec4<f32>(1e-8)), vec4<f32>(0.0), vec4<f32>(1.0));
    let falloff = clamp(fma(distance, lights.falloffs, vec4<f32>(1.0)), vec4<f32>(0.0), vec4<f32>(1.0));
    let weights = cosine * (falloff * falloff);
    return vec3<f32>(dot(lights.reds, weights), dot(lights.greens, weights), dot(lights.blues, weights));
}

struct NativeWorldObject {
    world_rows: array<vec4<f32>, 4>,
    reflection_lighting_sh0: vec4<f32>,
    reflection_lighting_sh1: vec4<f32>,
    reflection_lighting_sh2: vec4<f32>,
    color: vec4<f32>,
    primary: array<vec4<f32>, 4>,
}

struct NativeWorldVertexInput {
    // Position W stores tangent handedness.
    position: vec4<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
    packed_normal: vec3<f32>,
    packed_tangent: vec3<f32>,
    lightmap_uv: vec2<f32>,
}

struct NativeWorldVaryings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv_lightmap: vec4<f32>,
    @location(2) normal_fog: vec4<f32>,
    @location(3) fog_color: vec3<f32>,
    @location(4) bitangent: vec3<f32>,
    @location(5) tangent: vec3<f32>,
    @location(6) eye_to_vertex: vec3<f32>,
    @location(7) reflection_correction: vec3<f32>,
}

fn native_world_unpack_direction(packed: vec3<f32>) -> vec3<f32> {
    return select(2.0 * packed, 2.0 * packed - vec3<f32>(2.0), packed >= vec3<f32>(0.5));
}

// T6 integrates an exponential layer below the fog ceiling and constant
// density above it. At the horizon the derivative is the density at the eye.
// Return linear fog RGB and opacity together, including the sun-facing tint.
fn scene_fog(position: vec3<f32>, scene: NativeWorldScene) -> vec4<f32> {
    let distance = length(position);
    let direction = position / max(distance, 1e-6);
    let sun = saturate(fma(scene.sun_fog.y, dot(scene.sun_fog_dir.xyz, direction), scene.sun_fog.x));
    let tint = mix(scene.fog_color, scene.sun_fog_color, sun);
    let c = scene.fog_consts;
    let dz = position.z * c.w;
    let height = c.x + dz;
    let integral = select(height + 1.0, exp(min(height, 0.0)), height < 0.0);
    let horizontal = abs(dz) < 1e-4;
    let eye = scene.fog_consts2.x;
    let density = select((integral - eye) / select(dz, 1.0, horizontal), saturate(eye), horizontal);
    let amount = 1.0 - saturate(exp2(fma(density * c.y, distance, c.z)));
    return vec4<f32>(tint.rgb, amount * tint.a);
}

// The sequence and 10 Hz ember clock are shared by character and world
// materials. The scanner samples the same sequence at continuous time.
fn source_noise(seed: f32) -> vec4<f32> {
    let k = vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516);
    var noise = vec4<f32>(seed);
    noise.x = fract(dot(noise, k));
    noise.y = fract(dot(noise, k));
    noise.z = fract(dot(noise, k));
    noise.w = fract(dot(noise, k));
    noise.x = fract(dot(noise, k));
    noise.y = fract(dot(noise, k));
    noise.z = fract(dot(noise, k));
    noise.w = fract(dot(noise, k));
    return noise;
}

fn ember_flicker(seconds: f32, seed: f32, low: f32, high: f32) -> f32 {
    let ticks = fma(seconds, 10.0, -fract(seconds * 10.0));
    let random = source_noise(fma(ticks, 0.1, seed)).w;
    return fma(random, high - low, low);
}

// This ratio is independent of eye distance. Avoid a divide at tangent
// views and project only the face visible to the camera.
fn parallax_ray(eye_to_vertex: vec3<f32>, normal: vec3<f32>,
    tangent: vec3<f32>, bitangent: vec3<f32>) -> vec2<f32> {
    let facing = -dot(eye_to_vertex, normal);
    let along = vec2<f32>(dot(eye_to_vertex, tangent), dot(eye_to_vertex, bitangent));
    return select(vec2<f32>(0.0), along / max(facing, 1e-6), facing > 0.0);
}

fn layer_uv(
    uv: vec2<f32>, ray: vec2<f32>,
    scale: vec2<f32>, offset: vec2<f32>, scroll: vec2<f32>,
    origin: vec2<f32>, rotation: vec2<f32>, depth: f32, seconds: f32,
) -> vec2<f32> {
    let displacement = ray * depth;
    let shifted = fma(offset, scale, fma(uv - origin, scale, displacement * scale));
    let angle = (fma(rotation.y, seconds, 1.0) * rotation.x) * 6.2831854820251465;
    let sine = sin(angle);
    let cosine = cos(angle);
    let rotated = vec2<f32>(dot(vec2<f32>(cosine, sine), shifted),
        dot(vec2<f32>(-sine, cosine), shifted));
    return fma(vec2<f32>(seconds) * scroll, scale, rotated) + origin;
}

// Front and middle each have their own reveal control. The back
// layer stores coverage in alpha and is composited over black.
fn layered_color(front: vec4<f32>, middle: vec4<f32>, back: vec4<f32>,
    weights: vec2<f32>) -> vec3<f32> {
    let base = mix(back.rgb * back.a, middle.rgb, middle.a * weights.y);
    return mix(base, front.rgb, front.a * weights.x);
}

fn reveal_weight(amount: f32, alpha: f32, controls: vec2<f32>) -> f32 {
    let t = fma(amount, 0.998, 0.001);
    let slopes = pow(vec2<f32>(t, 1.0 - t), controls.yy) * vec2<f32>(-1.0, 1.0);
    let edges = saturate(fma(controls.xx, slopes, vec2<f32>(1.0 - t)));
    if edges.x == edges.y { return step(edges.x, alpha); }
    return saturate((alpha - edges.x) / (edges.y - edges.x));
}

// A collapsed or cancelling tangent must not introduce NaNs into lighting
// or the normal and roughness buffer. Keep zero vectors at zero.
fn unit_direction(v: vec3<f32>) -> vec3<f32> {
    return v * inverseSqrt(max(dot(v, v), 1e-12));
}

fn world_direction(v: vec3<f32>, object: NativeWorldObject) -> vec3<f32> {
    return unit_direction(vec3<f32>(dot(v, object.world_rows[0].xyz),
        dot(v, object.world_rows[1].xyz), dot(v, object.world_rows[2].xyz)));
}

// T6 stores signed slopes around byte 128 in the first two channels.
fn normal_slope(sample: vec2<f32>) -> vec2<f32> {
    return fma(sample, vec2<f32>(255.0 / 63.5), vec2<f32>(-128.0 / 63.5));
}

fn slope_normal(slope: vec2<f32>, n: vec3<f32>, t: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return unit_direction(fma(vec3<f32>(slope.y), b, fma(vec3<f32>(slope.x), t, n)));
}

fn world_position_fog(position_xyz: vec3<f32>, color: vec4<f32>, uv: vec2<f32>,
    lightmap_uv: vec2<f32>, scene: NativeWorldScene, object: NativeWorldObject) -> NativeWorldVaryings {
    let position = vec4<f32>(position_xyz, 1.0);
    let world_position = vec4<f32>(
        dot(position, object.world_rows[0]),
        dot(position, object.world_rows[1]),
        dot(position, object.world_rows[2]),
        dot(position, object.world_rows[3]),
    );
    var output: NativeWorldVaryings;
    output.clip_position = vec4<f32>(
        dot(world_position, scene.view_projection_rows[0]),
        dot(world_position, scene.view_projection_rows[1]),
        dot(world_position, scene.view_projection_rows[2]),
        dot(world_position, scene.view_projection_rows[3]),
    );
    output.color = color * object.color;
    output.uv_lightmap = vec4<f32>(uv, lightmap_uv);

    let fog = scene_fog(world_position.xyz, scene);
    output.fog_color = fog.xyz;
    output.eye_to_vertex = world_position.xyz;
    output.normal_fog = vec4<f32>(vec3<f32>(0.0), 1.0 - fog.a);
    return output;
}

fn probe_correction(normal: vec3<f32>, object: NativeWorldObject) -> vec3<f32> {
    let quadratic = vec4<f32>(normal.z * normal.x, normal.y * normal.z, normal.x * normal.y,
        fma(normal.x, normal.x, -normal.y * normal.y));
    let reflection_linear = dot(object.reflection_lighting_sh1, vec4<f32>(normal, 1.0));
    let reflection_quadratic = dot(object.reflection_lighting_sh2, quadratic);
    let reflection_scale = fma(object.reflection_lighting_sh0.w, normal.z * normal.z,
        reflection_quadratic + reflection_linear);
    return 1.0 / max(reflection_scale * object.reflection_lighting_sh0.xyz, vec3<f32>(0.1));
}

fn native_world_vertex_with_basis(
    input: NativeWorldVertexInput,
    decoded_normal: vec3<f32>,
    decoded_tangent: vec3<f32>,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldVaryings {
    var output = world_position_fog(input.position.xyz, input.color, input.uv,
        input.lightmap_uv, scene, object);
    let normal = world_direction(decoded_normal, object);
    let tangent = world_direction(decoded_tangent, object);
    output.normal_fog = vec4<f32>(normal, output.normal_fog.w);
    output.tangent = tangent;
    output.bitangent = sign(input.position.w) * cross(normal, tangent);
    output.reflection_correction = probe_correction(normal, object);
    return output;
}

fn native_world_vertex(
    input: NativeWorldVertexInput,
    scene: NativeWorldScene,
    object: NativeWorldObject,
) -> NativeWorldVaryings {
    return native_world_vertex_with_basis(input,
        native_world_unpack_direction(input.packed_normal),
        native_world_unpack_direction(input.packed_tangent), scene, object);
}

// Split-sum environment BRDF, using the same prefiltered probe as the
// translated materials. The two fitted terms multiply and bias linear F0.
fn surface_probe(eye: vec3<f32>, normal: vec3<f32>, gloss: f32, f0: vec3<f32>,
    probe: texture_cube<f32>, probe_sampler: sampler) -> vec3<f32> {
    capture_reflectance(f0);
    let mip = probe_mip(normal, 4.0 * (1.0 - gloss));
    let incident = unit_direction(eye);
    let sample = textureSampleLevel(probe, probe_sampler, reflect(incident, normal), mip);
    let roughness = mip * 0.25;
    let nv = saturate(dot(normal, -incident));
    let fit = vec4<f32>(1.0, 0.0425, 1.04, -0.04) - roughness * vec4<f32>(1.0, 0.0275, 0.572, -0.022);
    let grazing = min(fit.x * fit.x, exp2(-9.28 * nv)) * fit.x + fit.y;
    let brdf = fit.zw + vec2<f32>(-1.04, 1.04) * grazing;
    return (sample.rgb / max(sample.a, 1e-6)) * saturate(f0 * brdf.x + brdf.y);
}

fn gloss_probe(eye: vec3<f32>, normal: vec3<f32>, gloss: f32,
    probe: texture_cube<f32>, probe_sampler: sampler) -> vec3<f32> {
    return surface_probe(eye, normal, gloss, vec3<f32>(0.04), probe, probe_sampler);
}

// The three stacked lightmap banks store ambient, directional radiance,
// then light direction and visibility. Only the diffuse term uses the bump normal.
fn world_lighting(lm_uv: vec2<f32>, geometry: vec3<f32>, correction: vec3<f32>,
    normal: vec3<f32>, diffuse: vec3<f32>, reflected: vec3<f32>,
    lightmap: texture_2d<f32>, light_sampler: sampler) -> vec3<f32> {
    let uv = lm_uv * vec2<f32>(1.0, 1.0 / 3.0);
    let a = textureSample(lightmap, light_sampler, uv);
    let b = textureSample(lightmap, light_sampler, uv + vec2<f32>(0.0, 1.0 / 3.0));
    let c = textureSample(lightmap, light_sampler, uv + vec2<f32>(0.0, 2.0 / 3.0));
    capture_primary_visibility(c.a);
    capture_diffuse(normal, diffuse);
    let ambient = a.rgb / (a.a + 1e-6);
    let directed = b.rgb / (b.a + 1e-6);
    let light = 2.0 * c.rgb - 1.0;
    let irradiance = ambient + directed * saturate(dot(light, normal));
    let environment = ambient + directed * saturate(dot(light, geometry));
    return diffuse * irradiance + reflected * (environment * correction);
}

fn native_world_fragment(
    input: NativeWorldVaryings,
    scene: NativeWorldScene,
    color_map: texture_2d<f32>,
    color_sampler: sampler,
    normal_map: texture_2d<f32>,
    normal_sampler: sampler,
    lightmap_secondary: texture_2d<f32>,
    lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>,
    reflection_sampler: sampler,
) -> vec4<f32> {
    let normal_sample = sample_material(scene.texture_mip_scale, normal_map, normal_sampler, input.uv_lightmap.xy);
    let slopes = normal_slope(normal_sample.xy);
    let normal = slope_normal(slopes, input.normal_fog.xyz, input.tangent, input.bitangent);
    let color = sample_material(scene.texture_mip_scale, color_map, color_sampler, input.uv_lightmap.xy);
    let reflected = gloss_probe(input.eye_to_vertex, normal, color.a, reflection_probe, reflection_sampler);
    let tinted = color.rgb * input.color.rgb;
    let lit = world_lighting(input.uv_lightmap.zw, input.normal_fog.xyz, input.reflection_correction,
        normal, tinted * tinted, reflected, lightmap_secondary, lightmap_sampler);
    let fogged = fma(vec3<f32>(input.normal_fog.w), lit - input.fog_color, input.fog_color);
    // RGB is already encoded. A second sRGB pass would distort it.
    return vec4<f32>(sqrt(fogged * scene.hdr_control0.x), 1.0);
}
