import package::rendering::native_fx::NativeFxFrame;

struct NativeCloudObject {
    world_rows: array<vec4<f32>, 4>,
    outdoor_rows: array<vec4<f32>, 3>,
    view_right: vec4<f32>,
    view_up: vec4<f32>,
    cloud_matrix: vec4<f32>,
    velocity_world: vec4<f32>,
    color: vec4<f32>,
}

struct NativeCloudVaryings {
    clip_position: vec4<f32>,
    uv: vec2<f32>,
    outdoor: vec3<f32>,
}

struct NativeCloudSimpleVaryings {
    clip_position: vec4<f32>,
    uv: vec2<f32>,
}

fn cloud_corner(packed: vec4<f32>) -> vec2<f32> {
    // SNORM W values encode the corner index in steps of 8192.
    let corners = array<vec2<f32>, 4>(vec2<f32>(0.0,0.0), vec2<f32>(0.0,1.0),
        vec2<f32>(1.0,0.0), vec2<f32>(1.0,1.0));
    return corners[i32(packed.w * 4.0)];
}

fn cloud_world(position: vec4<f32>, object: NativeCloudObject) -> vec4<f32> {
    return vec4<f32>(dot(position, object.world_rows[0]), dot(position, object.world_rows[1]),
        dot(position, object.world_rows[2]), dot(position, object.world_rows[3]));
}

fn cloud_clip(world: vec4<f32>, frame: NativeFxFrame) -> vec4<f32> {
    return vec4<f32>(dot(world, frame.scene.view_projection_rows[0]),
        dot(world, frame.scene.view_projection_rows[1]), dot(world, frame.scene.view_projection_rows[2]),
        dot(world, frame.scene.view_projection_rows[3]));
}

fn cloud_output(world: vec4<f32>, input: vec4<f32>, uv: vec2<f32>,
    frame: NativeFxFrame, object: NativeCloudObject) -> NativeCloudVaryings {
    var output: NativeCloudVaryings;
    output.clip_position = cloud_clip(world, frame);
    output.uv = uv;
    output.outdoor = vec3<f32>(dot(input, object.outdoor_rows[0]),
        dot(input, object.outdoor_rows[1]), dot(input, object.outdoor_rows[2]));
    return output;
}

// Rain stretches with the wind, vertical sprites with camera up. They
// share the same cylindrical billboard and packed corner convention.
fn cloud_streak(packed: vec4<f32>, frame: NativeFxFrame, object: NativeCloudObject,
    axis: vec3<f32>) -> NativeCloudVaryings {
    let uv = cloud_corner(packed);
    let corner = (uv - 0.5) * object.cloud_matrix.xy;
    let input = vec4<f32>(packed.xyz, 1.0);
    var world = cloud_world(input, object);
    let inverse_radius = inverseSqrt(max(dot(world.xy, world.xy), 1e-12));
    let side = vec3<f32>(-world.y, 0.0, -world.x) * inverse_radius;
    let width_direction = fma(axis.yzx, side.yzx, -(side * axis.zxy));
    world = vec4<f32>(world.xyz + corner.x * width_direction + corner.y * axis, world.w);
    return cloud_output(world, input, uv, frame, object);
}

fn cloud_billboard_world(packed: vec4<f32>, uv: vec2<f32>,
    object: NativeCloudObject) -> vec4<f32> {
    let corner = uv - vec2<f32>(0.5);
    let input = vec4<f32>(packed.xyz, 1.0);
    let world = cloud_world(input, object);
    let view_offset = corner.x * object.cloud_matrix.xy + corner.y * object.cloud_matrix.zw;
    return vec4<f32>(world.xyz + object.view_right.xyz * view_offset.x
        + object.view_up.xyz * view_offset.y, world.w);
}

fn native_cloud_snow_vertex(packed: vec4<f32>, frame: NativeFxFrame,
    object: NativeCloudObject) -> NativeCloudVaryings {
    let uv = cloud_corner(packed);
    return cloud_output(cloud_billboard_world(packed, uv, object), vec4<f32>(packed.xyz, 1.0),
        uv, frame, object);
}

fn native_cloud_simple_vertex(packed: vec4<f32>, frame: NativeFxFrame,
    object: NativeCloudObject) -> NativeCloudSimpleVaryings {
    let uv = cloud_corner(packed);
    return NativeCloudSimpleVaryings(cloud_clip(cloud_billboard_world(packed, uv, object), frame), uv);
}

fn native_cloud_simple_fragment(uv: vec2<f32>, object: NativeCloudObject,
    color_map: texture_2d<f32>, color_sampler: sampler) -> vec4<f32> {
    let source_color = textureSample(color_map, color_sampler, uv) * object.color;
    return vec4<f32>(source_color.xyz * 0.5, source_color.w);
}

fn native_cloud_additive_fragment(uv: vec2<f32>, object: NativeCloudObject,
    color_map: texture_2d<f32>, color_sampler: sampler) -> vec4<f32> {
    let source_color = textureSample(color_map, color_sampler, uv) * object.color;
    let premultiplied = source_color.xyz * source_color.w;
    return vec4<f32>(premultiplied * 0.5, source_color.w);
}

fn native_cloud_fragment(input: NativeCloudVaryings, object: NativeCloudObject,
    color_map: texture_2d<f32>, color_sampler: sampler,
    outdoor_map: texture_2d<f32>, outdoor_sampler: sampler) -> vec4<f32> {
    let height = textureSample(outdoor_map, outdoor_sampler, input.outdoor.xy).w;
    let source_color = textureSample(color_map, color_sampler, input.uv) * object.color;
    // All four corners use the particle center. A drop exactly on the
    // outdoor height is visible, including on a flat height map.
    let visibility = step(height, input.outdoor.z);
    return vec4<f32>(source_color.xyz * 0.5, source_color.w * visibility);
}
