struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
@group(1) @binding(2) var<uniform> draw: NativeModelDrawMatrices;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    let instruction_0 = (input.position).xyzx;
    r0 = vec4<f32>(instruction_0.x, instruction_0.y, instruction_0.z, r0.w);
    let instruction_1 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_1.w);
    let instruction_2 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r1 = vec4<f32>(instruction_2.x, r1.y, r1.z, r1.w);
    let instruction_3 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, instruction_3.y, r1.z, r1.w);
    let instruction_4 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, instruction_4.z, r1.w);
    let instruction_5 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_5.w);
    let primary_vertex = ((r1).xyzw).xyz;
    let instruction_6 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o0 = vec4<f32>(instruction_6.x, o0.y, o0.z, o0.w);
    let instruction_7 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, instruction_7.y, o0.z, o0.w);
    let instruction_8 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, o0.y, instruction_8.z, o0.w);
    let instruction_9 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_9.w);
    let instruction_10 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o1 = vec4<f32>(instruction_10.x, instruction_10.y, o1.z, o1.w);
    let instruction_11 = (scene.world.game_time).zzzz;
    o1 = vec4<f32>(o1.x, o1.y, instruction_11.z, o1.w);
    let instruction_12 = ((input.normal).xyzx) + ((input.normal).xyzx);
    r0 = vec4<f32>(instruction_12.x, instruction_12.y, instruction_12.z, r0.w);
    let instruction_13 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r1 = vec4<f32>(instruction_13.x, instruction_13.y, instruction_13.z, r1.w);
    let instruction_14 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r2 = vec4<f32>(instruction_14.x, instruction_14.y, instruction_14.z, r2.w);
    let instruction_15 = select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r0.w);
    let instruction_16 = vec4<f32>(dot(((r0).xyzx).xyz, ((draw.inverse_transpose[0]).xyzx).xyz));
    o2 = vec4<f32>(instruction_16.x, o2.y, o2.z, o2.w);
    let instruction_17 = vec4<f32>(dot(((r0).xyzx).xyz, ((draw.inverse_transpose[1]).xyzx).xyz));
    o2 = vec4<f32>(o2.x, instruction_17.y, o2.z, o2.w);
    let instruction_18 = vec4<f32>(dot(((r0).xyzx).xyz, ((draw.inverse_transpose[2]).xyzx).xyz));
    o2 = vec4<f32>(o2.x, o2.y, instruction_18.z, o2.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    let decoded = select(2.0 * input.normal.xyz, 2.0 * input.normal.xyz - vec3<f32>(2.0),
        input.normal.xyz >= vec3<f32>(0.5));
    result.geometric_normal = vec3<f32>(dot(decoded, object.world_rows[0].xyz),
        dot(decoded, object.world_rows[1].xyz), dot(decoded, object.world_rows[2].xyz));
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal = normalize(input.geometric_normal);
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    let instruction_0 = vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz));
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_1.x, r0.y, r0.z, r0.w);
    let instruction_2 = ((r0).xxxx) * ((input.v2).zzzz);
    r0 = vec4<f32>(instruction_2.x, r0.y, r0.z, r0.w);
    let instruction_3 = fma((r0).xxxx, vec4<f32>(-0.5), (input.v1).zzzz);
    r0 = vec4<f32>(instruction_3.x, r0.y, r0.z, r0.w);
    let instruction_4 = ((r0).xxxx) * (vec4<f32>(6.283180236816406));
    r0 = vec4<f32>(instruction_4.x, r0.y, r0.z, r0.w);
    let angle5 = (r0).xxxx;
    let instruction_5 = sin(angle5);
    r0 = vec4<f32>(instruction_5.x, r0.y, r0.z, r0.w);
    let instruction_6 = fma(-((r0).xxxx), vec4<f32>(0.5), vec4<f32>(0.5));
    r0 = vec4<f32>(instruction_6.x, r0.y, r0.z, r0.w);
    let instruction_7 = (-((material.values[0]).xxyz)) + ((material.values[1]).xxyz);
    r0 = vec4<f32>(r0.x, instruction_7.y, instruction_7.z, instruction_7.w);
    let instruction_8 = fma((r0).xxxx, (r0).yyzw, (material.values[0]).xxyz);
    r0 = vec4<f32>(r0.x, instruction_8.y, instruction_8.z, instruction_8.w);
    let instruction_9 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r1 = instruction_9;
    surface_diffuse = instruction_9.rgb * instruction_9.rgb;
    let instruction_10 = vec4<f32>(dot((vec4<f32>(0.3330000042915344, 0.3330000042915344, 0.3330000042915344, 0.0)).xyz, ((r1).xyzx).xyz));
    r2 = vec4<f32>(instruction_10.x, r2.y, r2.z, r2.w);
    let instruction_11 = ((r2).xxxx) + (vec4<f32>(0.5));
    r2 = vec4<f32>(instruction_11.x, r2.y, r2.z, r2.w);
    let instruction_12 = ((r0).yyzw) * ((r2).xxxx);
    r0 = vec4<f32>(r0.x, instruction_12.y, instruction_12.z, instruction_12.w);
    let instruction_13 = (-((material.values[2]).xxxx)) + ((material.values[2]).yyyy);
    r2 = vec4<f32>(instruction_13.x, r2.y, r2.z, r2.w);
    let instruction_14 = fma((r0).xxxx, (r2).xxxx, (material.values[2]).xxxx);
    r0 = vec4<f32>(instruction_14.x, r0.y, r0.z, r0.w);
    let instruction_15 = ((r1).xyzx) * ((r0).xxxx);
    r1 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r1.w);
    let instruction_16 = fma((r0).yzwy, (r1).wwww, (r1).xyzx);
    o0 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, o0.w);
    let instruction_17 = (r1).wwww;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_17.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
