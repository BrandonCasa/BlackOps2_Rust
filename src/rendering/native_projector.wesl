// T6 spot, spot square and spot round use the native frustum, including
// the axis choice used by source_projection when a direction has tied axes.
// All vectors here are in source coordinates, independent of the draw pass.
fn native_projector(
    ray: vec3<f32>, forward: vec3<f32>, scale: f32,
    control: f32, axes: vec4<f32>,
) -> f32 {
    let z = dot(ray, forward);
    if z <= 0.0 { return 0.0; }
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
    let uv = abs(vec2<f32>(dot(plane, rotation), dot(plane, vec2<f32>(-rotation.y, rotation.x))));
    let inner = axes.xz;
    let outer = axes.yw;
    if any(uv >= outer) { return 0.0; }
    if percent == 0.0 {
        let edge = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), (outer - uv) / (outer - inner));
        return edge.x * edge.y;
    }
    if percent == 100.0 && all(axes.xy == axes.zw) {
        return smoothstep(0.0, 1.0, (outer.x - length(uv)) / (outer.x - inner.x));
    }
    let power = 200.0 / percent;
    let terms = pow(uv.xxyy / axes, vec4<f32>(power));
    let sizes = terms.xy + terms.zw;
    if sizes.x <= 1.0 { return 1.0; }
    let norms = pow(sizes, vec2<f32>(-1.0 / power));
    return smoothstep(0.0, 1.0, (norms.y - 1.0) / max(norms.y - norms.x, 1e-8));
}
