import package::rendering::native_model::NativeModelScene;
struct NativeUi3dReticleConstants { source: array<vec4<f32>, 5> }
fn native_ui3d_reticle(uv: vec2<f32>, fragment_xy: vec2<f32>, target_size: vec2<f32>,
    window5: vec4<f32>, scene: NativeModelScene, material: NativeUi3dReticleConstants,
    ui3d: texture_2d<f32>, ui3d_sampler: sampler,
    noise_map: texture_2d<f32>, noise_sampler: sampler) -> vec4<f32> {
    let c = material.source;
    let mask = textureSample(ui3d, ui3d_sampler, fma(uv, window5.xy, window5.zw));
    let weights = pow(saturate(mask.ga), vec2<f32>(max(0.0, c[1].y)));
    let glow = weights.x * c[0].rgb + weights.y * c[4].rgb;
    let noise = textureSample(noise_map, noise_sampler, (fragment_xy / target_size) * c[1].x).r;
    let transmission = fma(-c[1].z, noise, 1.0);
    let reticle = fma(vec3<f32>(mask.r), c[2].rgb, mask.b * c[3].rgb);
    let gamma = fma(reticle, vec3<f32>(transmission), glow * noise) * c[0].a;
    return vec4<f32>(sqrt((gamma * gamma) * scene.world.hdr_control0.x), 1.0);
}
struct NativeSonarConstants { source: array<vec4<f32>, 10> }
// Map depth into the authored pulse LUT. Wrap around its center so the
// scan and the silhouette repeat in phase at either end of the range.
fn scan_phase(distance: f32, phase: f32, spacing: f32) -> f32 {
    return fract(fma(spacing, phase, -distance) / spacing + 0.5) - 0.5;
}

fn native_sonar_fragment(uv: vec2<f32>, fragment_xy: vec2<f32>, target_size: vec2<f32>,
    fog_color: vec3<f32>, fog_transmission: f32, noise_zw: vec2<f32>, seconds: f32,
    z_near: f32, weapon0: vec4<f32>, weapon4: vec4<f32>, scene: NativeModelScene,
    material: NativeSonarConstants,
    static_noise: texture_2d<f32>, static_sampler: sampler,
    lookup: texture_2d<f32>, lookup_sampler: sampler,
    float_z: texture_2d<f32>, float_z_sampler: sampler,
    sonar_color: texture_2d<f32>, sonar_color_sampler: sampler,
    sonar_depth: texture_depth_2d, sonar_depth_sampler: sampler) -> vec4<f32> {
    let c = material.source;
    let screen_uv = fragment_xy / target_size;
    let sonar_uv = (screen_uv - weapon4.xy) / weapon4.zw;
    let depth_sample = textureSample(sonar_depth, sonar_depth_sampler, sonar_uv);
    let color = textureSample(sonar_color, sonar_color_sampler, sonar_uv);
    let raw_sonar_depth = z_near / max(abs(depth_sample), 1e-8);
    let sonar_distance = select(raw_sonar_depth, 0.0, raw_sonar_depth >= 10000.0);
    let period = max(c[4].x, 1e-6);
    let phase = fract(seconds / period);
    let pulse_distance = max((period / max(c[4].y, 1e-6)) * c[1].x, 1e-6);
    let player_phase = scan_phase(sonar_distance, phase, pulse_distance);
    let player_lookup = textureSample(lookup, lookup_sampler, vec2<f32>(player_phase / c[6].x + 0.5, 0.5));
    let player_visibility = min(color.a, max(player_lookup.g, c[6].z));
    let player_intensity = dot(color.rgb, vec3<f32>(0.33000001311302185));
    var player = (player_intensity * c[1].yzw) * c[5].z;
    let center_sample = textureSample(float_z, float_z_sampler, screen_uv).r;
    let distance = z_near / max(abs(center_sample), 1e-8);
    let adjusted_distance = select(distance, 100000.0, distance <= 10.0);
    player *= select(0.0, 1.0, sonar_distance >= adjusted_distance + 10.0);
    player *= player_visibility;
    let offset = c[4].z * 0.005;
    let d0 = z_near / max(abs(textureSample(float_z, float_z_sampler, screen_uv + vec2<f32>(-offset, offset)).r), 1e-8);
    let d1 = z_near / max(abs(textureSample(float_z, float_z_sampler, screen_uv + vec2<f32>(-offset, -offset)).r), 1e-8);
    let d2 = z_near / max(abs(textureSample(float_z, float_z_sampler, screen_uv + vec2<f32>(offset, -offset)).r), 1e-8);
    let d3 = z_near / max(abs(textureSample(float_z, float_z_sampler, screen_uv + vec2<f32>(offset, offset)).r), 1e-8);
    let minimum = min(min(min(d0, d1), min(d2, d3)), min(distance, 1e7));
    let total = d3 + (d2 + (d1 + d0));
    let edge = clamp((abs(fma(-total, 0.25, distance)) * c[4].w) / distance, 0.0, 1.0);
    let shape_phase = scan_phase(minimum, phase, pulse_distance);
    let pulse_lookup = textureSample(lookup, lookup_sampler, vec2<f32>(shape_phase / c[5].w + 0.5, 0.5));
    let edge_lookup = textureSample(lookup, lookup_sampler, vec2<f32>(shape_phase / c[6].y + 0.5, 0.5));
    let noise = textureSample(static_noise, static_sampler, uv / c[0].yz + noise_zw);
    let scatter = fma(noise.g - 0.5, c[2].z, 1.0);
    let line_transmission = 1.0 - 2.0 * c[3].w * noise.b;
    let ranges = vec2<f32>(distance * scatter, sonar_distance);
    let start = max(c[0].w * 0.5, 1e-6);
    let near = smoothstep(vec2<f32>(start), vec2<f32>(2.0 * start), ranges);
    let far = 1.0 - smoothstep(c[1].xx, vec2<f32>(max(c[2].x, c[1].x + 1e-3)), ranges);
    let visibility = near * far;
    let pulse = c[7].rgb * (visibility.x * pulse_lookup.r * c[9].x * step(0.1, minimum));
    let contour = select(0.0, edge * edge * edge, c[5].x < minimum && minimum < c[5].y);
    let edge_color = c[8].rgb * (contour * c[8].a * edge_lookup.b);
    let signal = pulse + player * visibility.y + edge_color;
    let emission = signal * (line_transmission * (1.0 - weapon0.y) * c[2].w);
    let fogged = mix(fog_color, emission * emission, fog_transmission);
    return vec4<f32>(sqrt(max(fogged * scene.world.hdr_control0.x, vec3<f32>(0.0))), 1.0);
}
