import package::rendering::native_world::NativeWorldScene;

struct NativeFxFrame {
    scene: NativeWorldScene,
    z_near: vec4<f32>,
    render_target_size: vec4<f32>,
    viewport_size: vec2<u32>,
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
    let center = vec2<i32>(uv * vec2<f32>(size));
    let radius = max(1, size.y / 450);
    // Leave two inches for lights recessed into their own fixtures.
    let threshold = frame.z_near.x / max(depth - 2.0, frame.z_near.x);
    var visible = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let pixel = clamp(center + vec2<i32>(x, y) * radius, vec2<i32>(0), size - vec2<i32>(1));
            visible += select(0.0, 1.0, textureLoad(float_z, pixel, 0).x <= threshold);
        }
    }
    return vec4<f32>(alpha * visible / 9.0 * smoothstep(0.0, 0.05, edge));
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

    let distance_squared = dot(world_position.xyz, world_position.xyz);
    let direction = inverseSqrt(distance_squared) * world_position.xyz;
    let sun_amount = clamp(fma(scene.sun_fog.y,
        dot(scene.sun_fog_dir.xyz, direction), scene.sun_fog.x), 0.0, 1.0);
    let fog = fma(vec4<f32>(sun_amount), scene.sun_fog_color - scene.fog_color,
        scene.fog_color);
    output.fog_color = sqrt(clamp(fog.xyz * scene.hdr_control0.x,
        vec3<f32>(0.0), vec3<f32>(1.0)));

    let height_term = fma(scene.fog_consts.w, world_position.z, scene.fog_consts.x);
    let height_exp = exp2(min(height_term, 64.0) * 1.4426950216293335);
    let height_integral = select(height_term + 1.0, height_exp, height_term < 0.0);
    let height_delta = world_position.z * scene.fog_consts.w;
    let near_horizontal = abs(height_delta) < 9.999999747378752e-05;
    let denominator = select(height_delta, 1.0, near_horizontal);
    let fog_integral = select(
        (height_integral - scene.fog_consts2.x) / denominator,
        clamp(scene.fog_consts2.x, 0.0, 1.0),
        near_horizontal,
    ) * scene.fog_consts.y;
    let fog_amount = 1.0 - min(exp2(fma(fog_integral, sqrt(distance_squared),
        scene.fog_consts.z)), 1.0);
    let fog_transmission = fma(-fog_amount, fog.w, 1.0);
    output.uv_depth_fog = vec4<f32>(input.uv, vertex_depth,
        fog_transmission * fog_transmission);
    return output;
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
    // floatZ stores zNear / viewDepth.
    let scene_depth = frame.z_near.x / max(abs(sampled_depth), 1e-8);
    let depth_feather = clamp((scene_depth - input.uv_depth_fog.z)
        * object.feather_parms.x, 0.0, 1.0);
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
