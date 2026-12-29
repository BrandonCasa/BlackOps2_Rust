import package::rendering::native_world::{NativeWorldScene, scene_fog};

struct NativeFxFrame {
    scene: NativeWorldScene,
    z_near: vec4<f32>,
    render_target_size: vec4<f32>,
    viewport_size: vec2<u32>,
}

// Quadratic B-spline weights sum to one and slide continuously across
// depth texels. Use the same nine visibility tests as the original grid.
fn flare_weights(f: f32) -> vec3<f32> {
    let side = vec2<f32>(0.5 - f, 0.5 + f);
    let weight = 0.5 * side * side;
    return vec3<f32>(weight.x, 0.75 - f * f, weight.y);
}

// The lens sprites move away from the light on screen. Test the light once
// per vertex against the opaque scene, before expanding those sprites.
fn native_flare_alpha(alpha: f32, world_rows: array<vec4<f32>, 4>,
    frame: NativeFxFrame, float_z: texture_2d<f32>) -> vec4<f32> {
    let source = vec4<f32>(world_rows[0].w, world_rows[1].w, world_rows[2].w, 1.0);
    let rows = frame.scene.view_projection_rows;
    let depth = dot(source, rows[3]);
    if depth <= frame.z_near.x {
        return vec4<f32>(0.0);
    }
    let ndc = vec2<f32>(dot(source, rows[0]), dot(source, rows[1])) / depth;
    let edge = 1.0 - max(abs(ndc.x), abs(ndc.y));
    if edge <= 0.0 {
        return vec4<f32>(0.0);
    }
    // DLSS renders into the upper-left region of the full-size depth texture.
    let size = vec2<i32>(frame.viewport_size);
    let uv = ndc * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    let stride = max(1, size.y / 450);
    let point = uv * vec2<f32>(size) / f32(stride);
    let center = vec2<i32>(point) * stride + stride / 2;
    let offset = fract(point) - 0.5;
    let wx = flare_weights(offset.x);
    let wy = flare_weights(offset.y);
    // Leave two inches for lights recessed into their own fixtures.
    let threshold = frame.z_near.x / max(depth - 2.0, frame.z_near.x);
    var visible = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let pixel = clamp(center + vec2<i32>(x, y) * stride, vec2<i32>(0), size - vec2<i32>(1));
            visible += select(0.0, wx[x + 1] * wy[y + 1], textureLoad(float_z, pixel, 0).x <= threshold);
        }
    }
    return vec4<f32>(alpha * visible * smoothstep(0.0, 0.05, edge));
}

// Sample the resolved color and depth within the same active viewport.
// Stop at texel centers to keep linear taps out of the unused DLSS margin.
fn refracted_uv(uv: vec2<f32>, displaced: vec2<f32>, frame: NativeFxFrame) -> vec2<f32> {
    let texel = frame.render_target_size.zw;
    let low = 0.5 * texel;
    let high = vec2<f32>(frame.viewport_size) * texel - low;
    let edge = min(uv - low, high - uv);
    let offset = displaced - uv;
    let fade = smoothstep(vec2<f32>(0.0), max(2.0 * abs(offset), texel), edge);
    return clamp(uv + offset * fade, low, high);
}

// Keep the original flare's center weight. Spread the remaining energy
// over four diagonal taps, using the mip chain to soften their overlap.
fn soft_flare_sprite(sheet: texture_2d<f32>, sheet_sampler: sampler,
    uv: vec2<f32>, local: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(sheet));
    let extent = max(fwidth(uv) / max(fwidth(local), vec2<f32>(1e-6)), 1.0 / size);
    let tile = extent * size;
    let side = min(tile.x, tile.y);
    let limit = min(f32(textureNumLevels(sheet) - 1u), floor(log2(max(side * 0.25, 1.0))));
    let span = fwidth(uv) * size;
    let lod = clamp(log2(max(1.0, max(span.x, span.y))), 0.0, limit);
    let spread = clamp(side * 0.015, 1.0, exp2(limit));
    let halo_lod = max(lod, log2(spread));
    let inset = min(0.5 * exp2(ceil(halo_lod)) / size, 0.5 * extent);
    let origin = uv - local * extent;
    // Only the cell bounds depend on the coarser mip. Tying the blur
    // radius to ceil(lod) would make the core pop as the sprite shrinks.
    let radius = max(1.225, 0.7 * spread) / size;
    let low = origin + inset;
    let high = origin + extent - inset;
    let lo = clamp(uv - radius, low, high);
    let hi = clamp(uv + radius, low, high);
    let core = textureSampleLevel(sheet, sheet_sampler, clamp(uv, low, high), lod);
    let halo = textureSampleLevel(sheet, sheet_sampler, lo, halo_lod)
        + textureSampleLevel(sheet, sheet_sampler, hi, halo_lod)
        + textureSampleLevel(sheet, sheet_sampler, vec2<f32>(lo.x, hi.y), halo_lod)
        + textureSampleLevel(sheet, sheet_sampler, vec2<f32>(hi.x, lo.y), halo_lod);
    let mask = smoothstep(vec2<f32>(0.0), vec2<f32>(0.12), min(local, 1.0 - local));
    return (0.25 * core + 0.1875 * halo) * (mask.x * mask.y);
}

struct NativeFxObject {
    world_rows: array<vec4<f32>, 4>,
    feather_parms: vec4<f32>,
    dissolve_scale: f32,
}

struct NativeFxVertexInput {
    position: vec3<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
}

struct NativeFxVaryings {
    clip_position: vec4<f32>,
    color: vec4<f32>,
    fog_color: vec3<f32>,
    uv_depth_fog: vec4<f32>,
}

fn native_fx_vertex(
    input: NativeFxVertexInput,
    frame: NativeFxFrame,
    object: NativeFxObject,
    feather: bool,
) -> NativeFxVaryings {
    let scene = frame.scene;
    let position = vec4<f32>(input.position, 1.0);
    let world_position = vec4<f32>(
        dot(position, object.world_rows[0]),
        dot(position, object.world_rows[1]),
        dot(position, object.world_rows[2]),
        dot(position, object.world_rows[3]),
    );
    var output: NativeFxVaryings;
    output.clip_position = vec4<f32>(
        dot(world_position, scene.view_projection_rows[0]),
        dot(world_position, scene.view_projection_rows[1]),
        dot(world_position, scene.view_projection_rows[2]),
        dot(world_position, scene.view_projection_rows[3]),
    );
    let vertex_depth = output.clip_position.w;
    output.color = input.color;
    if feather {
        output.color.w = clamp(vertex_depth * object.feather_parms.x, 0.0, 1.0) * input.color.w;
    }

    let fog = scene_fog(world_position.xyz, scene);
    output.fog_color = sqrt(saturate(fog.rgb * scene.hdr_control0.x));
    let fog_transmission = 1.0 - fog.a;
    output.uv_depth_fog = vec4<f32>(input.uv, vertex_depth,
        fog_transmission * fog_transmission);
    return output;
}

fn particle_fade(z: f32, near_plane: f32, particle_depth: f32, scale: f32) -> f32 {
    // Preserve the linear depth ramp. Additive sparks and thin electric
    // filaments can lie entirely within the first few percent of it.
    let distance = near_plane / max(abs(z), 1e-8) - particle_depth;
    return saturate(distance * scale);
}

fn native_fx_fragment(
    input: NativeFxVaryings,
    fragment_position: vec4<f32>,
    frame: NativeFxFrame,
    object: NativeFxObject,
    color_map: texture_2d<f32>,
    color_sampler: sampler,
    float_z: texture_2d<f32>,
    float_z_sampler: sampler,
    dissolve: bool,
) -> vec4<f32> {
    let screen_uv = fragment_position.xy * frame.render_target_size.zw;
    let sampled_depth = textureSample(float_z, float_z_sampler, screen_uv).x;
    let depth_feather = particle_fade(sampled_depth, frame.z_near.x, input.uv_depth_fog.z, object.feather_parms.x);
    let sample = textureSample(color_map, color_sampler, input.uv_depth_fog.xy);
    let color = fma(vec3<f32>(input.uv_depth_fog.w),
        fma(input.color.xyz, sample.xyz, -input.fog_color), input.fog_color);
    var alpha = sample.w * input.color.w;
    if dissolve {
        alpha = clamp(fma(sample.w + input.color.w, object.dissolve_scale,
            -object.dissolve_scale), 0.0, 1.0);
    }
    return vec4<f32>(color, depth_feather * alpha);
}
