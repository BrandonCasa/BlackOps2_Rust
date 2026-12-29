struct NativeModelDrawMatrices {
    world_view: array<vec4<f32>, 4>,
    inverse_world_view: array<vec4<f32>, 4>,
    clip: array<vec4<f32>, 4>,
    inverse_transpose: array<vec4<f32>, 3>,
    parameter0: vec4<f32>,
    parameter4: vec4<f32>,
    ui3d_setup5: vec4<f32>,
    target_size: vec4<f32>,
}

// T6 supplies row vectors. Keep the row order for points, clip coordinates
// and inverse-transpose directions in both world and first-person draws.
fn draw_transform(point: vec4<f32>, rows: array<vec4<f32>, 4>) -> vec4<f32> {
    return point * mat4x4<f32>(rows[0], rows[1], rows[2], rows[3]);
}

fn draw_direction(v: vec3<f32>, rows: array<vec4<f32>, 3>) -> vec3<f32> {
    return v * mat3x3<f32>(rows[0].xyz, rows[1].xyz, rows[2].xyz);
}
