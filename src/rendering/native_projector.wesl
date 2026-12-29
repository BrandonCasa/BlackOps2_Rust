@group(0) @binding(16) var projected_masks: texture_2d_array<f32>;
@group(0) @binding(17) var projected_sampler: sampler;
@group(0) @binding(18) var<uniform> projected_rows: array<array<vec4<f32>, 2>, 256>;

// T6 spot, spot square and spot round use the native frustum, including
// the axis choice used by source_projection when a direction has tied axes.
// All vectors here are in source coordinates, independent of the draw pass.
fn native_projector(
    ray: vec3<f32>, forward: vec3<f32>, scale: f32,
    control: f32, axes: vec4<f32>,
) -> vec3<f32> {
    let z = dot(ray, forward);
    if z <= 0.0 { return vec3<f32>(0.0); }
    let square = forward * forward;
    let xy = select(0u, 1u, square.y < square.x);
    let index = select(xy, 2u, square.z < square[xy]);
    var up = -forward[index] * forward;
    up[index] += 1.0;
    up = normalize(up);
    let right = cross(forward, up);
    let percent = round(control);
    let roll = radians((control - percent) * 2048.0);
    let rotation = vec2<f32>(cos(roll), sin(roll));
    let plane = vec2<f32>(dot(ray, right), dot(ray, up)) * (scale / z);
    let point = vec2<f32>(dot(plane, rotation), dot(plane, vec2<f32>(-rotation.y, rotation.x)));
    return vec3<f32>(point, projector_feather(abs(point), percent, axes));
}

// Reciprocal radii of the inner and outer superellipses. Normalize by
// the major axis before raising to high powers for nearly square spots.
fn spot_feather(scaled: vec4<f32>, power: f32) -> f32 {
    let major = max(scaled.xy, scaled.zw);
    if major.y >= 1.0 { return 0.0; }
    if major.x <= 0.5 { return 1.0; }
    let axis = max(major, vec2<f32>(1e-8));
    let ratio = min(scaled.xy, scaled.zw) / axis;
    let radius = pow(1.0 + pow(ratio, vec2<f32>(power)), vec2<f32>(-1.0 / power)) / axis;
    return smoothstep(0.0, 1.0, (radius.y - 1.0) / max(radius.y - radius.x, 1e-8));
}

fn projector_feather(uv: vec2<f32>, percent: f32, axes: vec4<f32>) -> f32 {
    let inner = axes.xz;
    let outer = axes.yw;
    if any(uv >= outer) { return 0.0; }
    if percent == 0.0 {
        let edge = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), (outer - uv) / max(outer - inner, vec2<f32>(1e-6)));
        return edge.x * edge.y;
    }
    if percent == 100.0 && all(axes.xy == axes.zw) {
        return smoothstep(0.0, 1.0, (outer.x - length(uv)) / max(outer.x - inner.x, 1e-6));
    }
    return spot_feather(uv.xxyy / max(axes, vec4<f32>(1e-6)), 200.0 / percent);
}

fn projected_light(
    ray: vec3<f32>, forward: vec3<f32>, scale: f32,
    slot: f32, axes: vec4<f32>,
) -> vec3<f32> {
    if slot > -0.5 {
        return vec3<f32>(native_projector(ray, forward, scale, slot, axes).z);
    }
    let rows = projected_rows[u32(-slot - 1.0)];
    let point = native_projector(ray, forward, scale, rows[1].w, axes);
    if point.z <= 0.0 { return vec3<f32>(0.0); }
    // Only the cone feather uses absolute coordinates. The cookie slides
    // and rotates across the full signed plane, including asymmetric beams.
    let uv = vec2<f32>(dot(point.xy, rows[0].xy) + rows[0].z,
                       dot(point.xy, rows[1].xy) + rows[1].z);
    let mask = textureSampleLevel(projected_masks, projected_sampler, uv, i32(rows[0].w), 0.0);
    return mask.rgb * mask.rgb * point.z;
}
