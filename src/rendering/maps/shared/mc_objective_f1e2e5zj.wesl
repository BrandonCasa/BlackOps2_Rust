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
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    let primary_vertex = ((r1).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o0.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    o1 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o1.zw);
    o1.z = ((scene.world.game_time).zzzz).z;
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r1.w);
    r2 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r2.w);
    r0 = vec4<f32>((select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    o2.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((draw.inverse_transpose[0]).xyzx).xyz))).x;
    o2.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((draw.inverse_transpose[1]).xyzx).xyz))).y;
    o2.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((draw.inverse_transpose[2]).xyzx).xyz))).z;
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
    let surface_normal = input.geometric_normal;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    r0.x = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0.x = (((r0).xxxx) * ((input.v2).zzzz)).x;
    r0.x = (fma((r0).xxxx, vec4<f32>(-0.5), (input.v1).zzzz)).x;
    r0.x = (((r0).xxxx) * (vec4<f32>(6.283180236816406))).x;
    let angle5 = (r0).xxxx;
    r0.x = (sin(angle5)).x;
    r0.x = (fma(-((r0).xxxx), vec4<f32>(0.5), vec4<f32>(0.5))).x;
    r0 = vec4<f32>(r0.x, ((-((material.values[0]).xxyz)) + ((material.values[1]).xxyz)).yzw);
    r0 = vec4<f32>(r0.x, (fma((r0).xxxx, (r0).yyzw, (material.values[0]).xxyz)).yzw);
    let instruction_9 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r1 = instruction_9;
    surface_diffuse = instruction_9.rgb * instruction_9.rgb;
    r2.x = (vec4<f32>(dot((vec4<f32>(0.3330000042915344, 0.3330000042915344, 0.3330000042915344, 0.0)).xyz, ((r1).xyzx).xyz))).x;
    r2.x = (((r2).xxxx) + (vec4<f32>(0.5))).x;
    r0 = vec4<f32>(r0.x, (((r0).yyzw) * ((r2).xxxx)).yzw);
    r2.x = ((-((material.values[2]).xxxx)) + ((material.values[2]).yyyy)).x;
    r0.x = (fma((r0).xxxx, (r2).xxxx, (material.values[2]).xxxx)).x;
    r1 = vec4<f32>((((r1).xyzx) * ((r0).xxxx)).xyz, r1.w);
    o0 = vec4<f32>((fma((r0).yzwy, (r1).wwww, (r1).xyzx)).xyz, o0.w);
    o0.w = ((r1).wwww).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
