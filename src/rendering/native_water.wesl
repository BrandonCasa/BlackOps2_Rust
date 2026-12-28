import package::rendering::native_projector::spot_feather;
import package::rendering::native_gbuffer::{capture_water, pixel_variance};
import package::rendering::native_world::{sample_material, scene_fog, NativeWorldScene, NativeWorldObject};

struct NativeWaterScene {
    world: NativeWorldScene,
    game_time: vec4<f32>,
    z_near: vec4<f32>,
    render_target_size: vec4<f32>, // xy viewport, zw inverse texture size
}

struct NativeWaterMaterial {
    normal_position_scale: vec4<f32>,
    lo_normal_scroll: vec4<f32>,
    hi_normal_scroll: vec4<f32>,
    normal_scroll_speed: vec4<f32>,
    control0: vec4<f32>,
    control1: vec4<f32>,
    color_n: vec4<f32>,
    color_s: vec4<f32>,
    normal_scale: vec4<f32>,
}

struct NativeWaterSunLight {
    position: vec4<f32>,
    diffuse: vec4<f32>,
}

struct NativeWaterPointLight {
    position: vec4<f32>,
    diffuse: vec4<f32>,
    attenuation: vec4<f32>,
    falloff_a: vec4<f32>,
    falloff_b: vec4<f32>,
}

struct NativeWaterProjectedLight {
    light: NativeWaterPointLight,
    spot_matrix_rows: array<vec4<f32>, 3>,
}

struct NativeWaterSpotCookie {
    spot_direction: vec4<f32>,
    cookie_slide: vec4<f32>,
}

struct NativeWaterSpotCone {
    control1: vec4<f32>,
    control2: vec4<f32>,
}

struct NativeWaterVertexInput {
    position: vec3<f32>,
    color: vec4<f32>,
    lightmap_uv: vec2<f32>,
}

struct NativeWaterVaryings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) position_lightmap: vec4<f32>,
    // W is the clip depth in inches.
    @location(1) @interpolate(perspective, centroid) eye_and_clip_w: vec4<f32>,
    @location(2) normal_uv0: vec4<f32>,
    @location(3) normal_uv1: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) reflection_correction: vec3<f32>,
}

fn native_water_vertex(
    input: NativeWaterVertexInput, scene: NativeWaterScene,
    material: NativeWaterMaterial, object: NativeWorldObject,
) -> NativeWaterVaryings {
    let position = input.position;
    let homogeneous = vec4<f32>(position, 1.0);
    let relative = vec4<f32>(dot(homogeneous, object.world_rows[0]),
        dot(homogeneous, object.world_rows[1]), dot(homogeneous, object.world_rows[2]),
        dot(homogeneous, object.world_rows[3]));
    let clip = vec4<f32>(dot(relative, scene.world.view_projection_rows[0]),
        dot(relative, scene.world.view_projection_rows[1]),
        dot(relative, scene.world.view_projection_rows[2]),
        dot(relative, scene.world.view_projection_rows[3]));
    let low_time = scene.game_time.w * material.lo_normal_scroll;
    let low_offset = low_time * material.normal_scroll_speed.xxyy;
    let low_uv = fma(position.xyxy, material.normal_position_scale.xxyy, low_offset);
    let high_time = scene.game_time.w * material.hi_normal_scroll;
    let high_offset = high_time * material.normal_scroll_speed.zzww;
    let high_uv = fma(position.xyxy, material.normal_position_scale.zzww, high_offset);
    let sh = dot(object.reflection_lighting_sh1.zw, vec2<f32>(1.0))
        + object.reflection_lighting_sh0.w;
    let correction = vec3<f32>(1.0) / max(sh * object.reflection_lighting_sh0.rgb,
        vec3<f32>(0.10000000149011612));
    return NativeWaterVaryings(clip, vec4<f32>(position.xy, input.lightmap_uv),
        vec4<f32>(relative.xyz, clip.w), low_uv, high_uv, input.color, correction);
}

struct NativeWaterSurface {
    normal: vec3<f32>,
    incident: vec3<f32>,
    fresnel: f32,
    variance: f32,
    water_color: vec4<f32>,
    depth_amount: f32,
    refracted: vec3<f32>,
}

fn native_water_fresnel(cosine: f32, control: vec4<f32>) -> f32 {
    let complement = 1.0 - cosine;
    let squared = complement * complement;
    let fourth = squared * squared;
    return fma(control.w, fourth * complement, control.z);
}

fn native_water_surface(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
) -> NativeWaterSurface {
    let low0 = sample_material(scene.world.texture_mip_scale, normal00, normal_sampler00, input.normal_uv0.xy);
    let low1 = sample_material(scene.world.texture_mip_scale, normal00, normal_sampler00, input.normal_uv0.zw);
    let low = fma(vec4<f32>(low0.rg, low1.rg), vec4<f32>(material.normal_scale.x),
        vec4<f32>(material.normal_scale.y));
    let high0 = sample_material(scene.world.texture_mip_scale, normal01, normal_sampler01, input.normal_uv1.xy);
    let high1 = sample_material(scene.world.texture_mip_scale, normal01, normal_sampler01, input.normal_uv1.zw);
    let high = fma(vec4<f32>(high0.rg, high1.rg), vec4<f32>(material.normal_scale.z),
        vec4<f32>(material.normal_scale.w));
    let combined = low + high;
    let slopes = combined.xy + combined.zw;
    let mapped = vec3<f32>(slopes, 1.0);
    let normal = inverseSqrt(dot(mapped, mapped)) * mapped;
    let distance_squared = dot(input.eye_and_clip_w.xyz, input.eye_and_clip_w.xyz);
    let incident = inverseSqrt(max(distance_squared, 1e-12)) * input.eye_and_clip_w.xyz;
    let facing = clamp(dot(normal, -incident), 0.0, 1.0);
    let fresnel = saturate(native_water_fresnel(facing, material.control0));
    let water_color = fma(vec4<f32>(facing), material.color_s - material.color_n, material.color_n);
    capture_water(normal, water_color.rgb);
    let screen_uv = input.clip_position.xy * scene.render_target_size.zw;
    let z_sample = textureSample(float_z, float_z_sampler, screen_uv).r;
    let thickness = scene.z_near.x / max(z_sample, 1e-12) - input.eye_and_clip_w.w;
    let depth_amount = clamp(thickness * material.control1.w, 0.0, 1.0);
    // Reject offsets that would pull foreground silhouettes into the water.
    // Fade back to the undistorted lookup near shore and at viewport edges.
    let pixels = scene.render_target_size.xy;
    let edge = min(input.clip_position.xy, pixels - input.clip_position.xy) - 0.5;
    let fade = smoothstep(0.0, 9.0, min(edge.x, edge.y));
    let offset = normal.xy * (8.0 * fade * sqrt(depth_amount)) * scene.render_target_size.zw;
    let candidate = textureSampleLevel(float_z, float_z_sampler, screen_uv + offset, 0.0).r;
    let clearance = scene.z_near.x / max(candidate, 1e-12) - input.eye_and_clip_w.w;
    let uv = screen_uv + offset * smoothstep(0.0, 1.0, clearance);
    let refract_sample = textureSampleLevel(refract_map, refract_sampler, uv, 0.0);
    let refracted = (refract_sample.rgb * refract_sample.rgb) / max(scene.world.hdr_control0.x, 1e-6);
    return NativeWaterSurface(normal, incident, fresnel, pixel_variance(normal),
        water_color, depth_amount, refracted);
}

fn native_water_base_light(
    input: NativeWaterVaryings,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
) -> vec3<f32> {
    let uv = input.position_lightmap.zw;
    let directed = textureSample(lightmap, lightmap_sampler,
        fma(uv, vec2<f32>(1.0, 0.3333333432674408), vec2<f32>(0.0, 0.3333333432674408)));
    let directed_color = (1.0 / (directed.a + 9.999999974752427e-07)) * directed.rgb;
    let quarter = directed_color * 0.25;
    let ambient = textureSample(lightmap, lightmap_sampler, uv * vec2<f32>(1.0, 0.3333333432674408));
    return fma(ambient.rgb, vec3<f32>(1.0 / (ambient.a + 9.999999974752427e-07)), quarter);
}

fn native_water_primary_visibility(
    input: NativeWaterVaryings,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
) -> f32 {
    return textureSample(lightmap, lightmap_sampler,
        fma(input.position_lightmap.zw, vec2<f32>(1.0, 0.3333333432674408),
            vec2<f32>(0.0, 0.6666666865348816))).a;
}

fn native_water_reflected(
    input: NativeWaterVaryings, surface: NativeWaterSurface, base_light: vec3<f32>,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec3<f32> {
    let direction = reflect(surface.incident, surface.normal);
    let mip = 0.5 * log2(1.0 + 1024.0 * surface.variance);
    let sample = textureSampleLevel(reflection_probe, reflection_sampler, direction, mip);
    let probe = (1.0 / (sample.a + 9.999999974752427e-07)) * sample.rgb;
    return surface.fresnel * ((base_light * probe) * input.reflection_correction);
}

fn native_water_compose(
    input: NativeWaterVaryings, surface: NativeWaterSurface,
    diffuse_light: vec3<f32>, reflected: vec3<f32>,
) -> vec3<f32> {
    let opacity = saturate(surface.water_color.a * input.color.a) * surface.depth_amount;
    // Vertex alpha paints clear shallows. Fresnel attenuates the added
    // water tint, while the underlying scene keeps its authored visibility.
    let tint = surface.water_color.rgb * diffuse_light * (1.0 - surface.fresnel);
    return mix(surface.refracted, tint, opacity) + reflected * surface.depth_amount;
}

fn native_water_finish(
    input: NativeWaterVaryings, scene: NativeWaterScene,
    surface: NativeWaterSurface, lit: vec3<f32>,
) -> vec4<f32> {
    let fog = scene_fog(input.eye_and_clip_w.xyz, scene.world);
    let amount = fog.a * surface.depth_amount;
    let fogged = fma(vec3<f32>(amount), fog.rgb - lit, lit);
    return vec4<f32>(sqrt(max(fogged * scene.world.hdr_control0.x, vec3<f32>(0.0))), 0.0);
}

fn native_water_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let base_light = native_water_base_light(input, lightmap, lightmap_sampler);
    let surface = native_water_surface(input, scene, material, normal00, normal_sampler00,
        normal01, normal_sampler01, float_z, float_z_sampler, refract_map, refract_sampler);
    let reflected = native_water_reflected(input, surface, base_light, reflection_probe, reflection_sampler);
    let lit = native_water_compose(input, surface, base_light, reflected);
    return native_water_finish(input, scene, surface, lit);
}

struct NativeWaterDirectLight {
    direction: vec3<f32>,
    radiance: vec3<f32>,
    sun: bool,
}

fn native_water_direct_specular(
    surface: NativeWaterSurface, material: NativeWaterMaterial,
    direction: vec3<f32>, radiance: vec3<f32>, n_dot_l: f32,
) -> vec3<f32> {
    if n_dot_l <= 0.0 { return vec3<f32>(0.0); }
    let half_vector = direction - surface.incident;
    let half_squared = dot(half_vector, half_vector);
    if half_squared <= 1e-12 { return vec3<f32>(0.0); }
    let half_direction = inverseSqrt(half_squared) * half_vector;
    let n_dot_h = clamp(dot(surface.normal, half_direction), 0.0, 1.0);
    if n_dot_h <= 0.0 { return vec3<f32>(0.0); }
    // Broaden the two authored highlights when waves become subpixel.
    // Keep at least half the peak so narrow sun glints survive. The
    // (power + 2) ratio preserves the integrated cosine-lobe energy.
    let power = material.control0.xy;
    let broadened = power / (1.0 + min(power * surface.variance, vec2<f32>(1.0)));
    let energy = (broadened + 2.0) / (power + 2.0);
    let lobe = dot(pow(vec2<f32>(n_dot_h), broadened) * energy, material.control1.xy);
    let h_dot_l = clamp(dot(half_direction, direction), 0.0, 1.0);
    let fresnel = native_water_fresnel(h_dot_l, material.control0);
    let denominator = 4.0 * clamp(dot(half_direction, -surface.incident), 0.0, 1.0);
    if denominator <= 0.0 { return vec3<f32>(0.0); }
    let factor = (((n_dot_l * fresnel) * (1.0 / denominator)) * lobe) * material.control1.z;
    return radiance * factor;
}

fn native_water_direct_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    light: NativeWaterDirectLight,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let base_light = native_water_base_light(input, lightmap, lightmap_sampler);
    let visibility = native_water_primary_visibility(input, lightmap, lightmap_sampler);
    let radiance = light.radiance * visibility;
    let surface = native_water_surface(input, scene, material, normal00, normal_sampler00,
        normal01, normal_sampler01, float_z, float_z_sampler, refract_map, refract_sampler);
    let n_dot_l = clamp(dot(surface.normal, light.direction), 0.0, 1.0);
    let diffuse_light = fma(radiance, vec3<f32>(n_dot_l), base_light);
    let reflected = native_water_reflected(input, surface, base_light, reflection_probe, reflection_sampler);
    let composed = native_water_compose(input, surface, diffuse_light, reflected);
    // Trace resolves the sun glint. Water still needs its baked diffuse and local lamps.
    @if(HYBRID) {
        if light.sun { return native_water_finish(input, scene, surface, composed); }
    }
    let specular = native_water_direct_specular(surface, material, light.direction, radiance, n_dot_l);
    let lit = fma(specular, vec3<f32>(surface.depth_amount), composed);
    return native_water_finish(input, scene, surface, lit);
}

fn native_water_sun_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    sun: NativeWaterSunLight,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    return native_water_direct_fragment(input, scene, material,
        NativeWaterDirectLight(sun.position.xyz, sun.diffuse.rgb, true),
        normal00, normal_sampler00, normal01, normal_sampler01, float_z, float_z_sampler,
        refract_map, refract_sampler, lightmap, lightmap_sampler, reflection_probe, reflection_sampler);
}

fn native_water_smooth_falloff(value: f32) -> f32 {
    return fma(-2.0, value, 3.0) * (value * value);
}

fn native_water_projected_position(input: NativeWaterVaryings, light: NativeWaterProjectedLight) -> vec3<f32> {
    let position = vec4<f32>(input.eye_and_clip_w.xyz, 1.0);
    let projected = vec3<f32>(dot(light.spot_matrix_rows[0], position),
        dot(light.spot_matrix_rows[1], position), dot(light.spot_matrix_rows[2], position));
    return vec3<f32>(projected.xy / projected.z, projected.z);
}

fn native_water_distance_attenuation(input: NativeWaterVaryings, light: NativeWaterPointLight) -> f32 {
    let delta = light.position.xyz - input.eye_and_clip_w.xyz;
    return clamp((1.0 / max(dot(delta, delta), 1e-12)) * light.attenuation.w, 0.0, 1.0);
}

fn native_water_light_sample(
    input: NativeWaterVaryings, light: NativeWaterPointLight, radiance: vec3<f32>,
) -> NativeWaterDirectLight {
    let delta = light.position.xyz - input.eye_and_clip_w.xyz;
    let direction = inverseSqrt(max(dot(delta, delta), 1e-12)) * delta;
    return NativeWaterDirectLight(direction, radiance, false);
}

fn native_water_cookie(
    projected: vec3<f32>, cookie: NativeWaterSpotCookie,
    attenuation_map: texture_2d<f32>, attenuation_sampler: sampler,
) -> vec3<f32> {
    let uv = vec2<f32>(dot(projected.xy, cookie.spot_direction.xy) + cookie.spot_direction.z,
        dot(projected.xy, cookie.cookie_slide.xy) + cookie.cookie_slide.z);
    let sample = textureSample(attenuation_map, attenuation_sampler, uv);
    return sample.rgb * sample.rgb;
}

fn native_water_spot_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    light: NativeWaterProjectedLight, cone: NativeWaterSpotCone, cookie: NativeWaterSpotCookie,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    attenuation_map: texture_2d<f32>, attenuation_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let projected = native_water_projected_position(input, light);
    let range = clamp(fma(vec2<f32>(projected.z), light.light.falloff_a.zw,
        light.light.falloff_b.zw), vec2<f32>(0.0), vec2<f32>(1.0));
    let shape = spot_feather(abs(projected.xxyy * cone.control1), cone.control2.x);
    let falloff = native_water_smooth_falloff(range.x * range.y) * shape;
    let factor = falloff * native_water_distance_attenuation(input, light.light);
    let cookie_color = native_water_cookie(projected, cookie, attenuation_map, attenuation_sampler);
    let sample = native_water_light_sample(input, light.light, (factor * cookie_color) * light.light.diffuse.rgb);
    return native_water_direct_fragment(input, scene, material, sample,
        normal00, normal_sampler00, normal01, normal_sampler01, float_z, float_z_sampler,
        refract_map, refract_sampler, lightmap, lightmap_sampler, reflection_probe, reflection_sampler);
}

fn native_water_square_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    light: NativeWaterProjectedLight, cookie: NativeWaterSpotCookie,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    attenuation_map: texture_2d<f32>, attenuation_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let projected = native_water_projected_position(input, light);
    let feathers = clamp(fma(vec4<f32>(abs(projected.xy), projected.zz), light.light.falloff_a,
        light.light.falloff_b), vec4<f32>(0.0), vec4<f32>(1.0));
    let falloff = (native_water_smooth_falloff(feathers.y) * native_water_smooth_falloff(feathers.x))
        * native_water_smooth_falloff(feathers.z * feathers.w);
    let factor = falloff * native_water_distance_attenuation(input, light.light);
    let cookie_color = native_water_cookie(projected, cookie, attenuation_map, attenuation_sampler);
    let sample = native_water_light_sample(input, light.light, (factor * cookie_color) * light.light.diffuse.rgb);
    return native_water_direct_fragment(input, scene, material, sample,
        normal00, normal_sampler00, normal01, normal_sampler01, float_z, float_z_sampler,
        refract_map, refract_sampler, lightmap, lightmap_sampler, reflection_probe, reflection_sampler);
}

fn native_water_round_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    light: NativeWaterProjectedLight,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let projected = native_water_projected_position(input, light);
    let radius = sqrt(dot(projected.xy, projected.xy));
    let feathers = clamp(fma(vec3<f32>(radius, projected.zz), light.light.falloff_a.xzw,
        light.light.falloff_b.xzw), vec3<f32>(0.0), vec3<f32>(1.0));
    let falloff = native_water_smooth_falloff(feathers.y * feathers.z) * native_water_smooth_falloff(feathers.x);
    let factor = falloff * native_water_distance_attenuation(input, light.light);
    let sample = native_water_light_sample(input, light.light, factor * light.light.diffuse.rgb);
    return native_water_direct_fragment(input, scene, material, sample,
        normal00, normal_sampler00, normal01, normal_sampler01, float_z, float_z_sampler,
        refract_map, refract_sampler, lightmap, lightmap_sampler, reflection_probe, reflection_sampler);
}

fn native_water_omni_fragment(
    input: NativeWaterVaryings, scene: NativeWaterScene, material: NativeWaterMaterial,
    light: NativeWaterPointLight,
    normal00: texture_2d<f32>, normal_sampler00: sampler,
    normal01: texture_2d<f32>, normal_sampler01: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    refract_map: texture_2d<f32>, refract_sampler: sampler,
    lightmap: texture_2d<f32>, lightmap_sampler: sampler,
    reflection_probe: texture_cube<f32>, reflection_sampler: sampler,
) -> vec4<f32> {
    let delta = light.position.xyz - input.eye_and_clip_w.xyz;
    let distance = sqrt(dot(delta, delta));
    let range = clamp(fma(vec2<f32>(distance), light.falloff_a.zw, light.falloff_b.zw),
        vec2<f32>(0.0), vec2<f32>(1.0));
    let factor = native_water_distance_attenuation(input, light) * native_water_smooth_falloff(range.y * range.x);
    let sample = native_water_light_sample(input, light, factor * light.diffuse.rgb);
    return native_water_direct_fragment(input, scene, material, sample,
        normal00, normal_sampler00, normal01, normal_sampler01, float_z, float_z_sampler,
        refract_map, refract_sampler, lightmap, lightmap_sampler, reflection_probe, reflection_sampler);
}
