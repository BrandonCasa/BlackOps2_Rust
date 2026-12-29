@group(0) @binding(0) var level: texture_depth_2d;
// xy = rendered extent within the native attachment, z = ratio of near planes.
@group(0) @binding(1) var<uniform> mapping: vec4<f32>;

@fragment
fn fragment(@location(0) uv: vec2<f32>) -> @builtin(frag_depth) f32 {
    let pixel = clamp(vec2<i32>(uv * mapping.xy), vec2<i32>(0), vec2<i32>(mapping.xy) - 1);
    // A closer editor near plane can map a foreground sample beyond one.
    return saturate(textureLoad(level, pixel, 0) * mapping.z);
}
