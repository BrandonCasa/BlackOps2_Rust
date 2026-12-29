struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) light: vec2<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    o0 = vec4<f32>(((r1).xyzx).xyz, o0.w);
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r2.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r2).xyzx)).xyz, r0.w);
    o1 = vec4<f32>(((r0).xyzx).xyz, o1.w);
    o1.w = (vec4<f32>(0.0)).w;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    r2 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r2 = vec4<f32>((select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r2.w);
    r3.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r2).yzxy)).xyz, r3.w);
    r3 = vec4<f32>((fma((r0).yzxy, (r2).zxyz, -((r3).xyzx))).xyz, r3.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r2.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).w;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).wwww) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    r0.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot((-((r1).xyzx)).xyz, (-((r1).xyzx)).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r4 = vec4<f32>((((r0).wwww) * (-((r1).xyzx))).xyz, r4.w);
    r3.y = (vec4<f32>(dot(((r4).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r3.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r0 = vec4<f32>(r0.x, ((-((r3).xxyx)) / ((r0).xxxx)).yz, r0.w);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).x;
    r0 = vec4<f32>((bitcast<vec4<f32>>(bitcast<vec4<u32>>((r0).yzyy) & bitcast<vec4<u32>>((r0).xxxx))).xy, r0.zw);
    r0.z = (((material.values[3]).xxxx) + (vec4<f32>(9.999999747378752e-06))).z;
    r0 = vec4<f32>((((r0).zzzz) * ((r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((((r0).xyxx) * ((material.values[0]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((vec4<f32>(input.uv, 0.0, 1.0)).xxxy) + (-((material.values[2]).zzzw))).zw);
    r0 = vec4<f32>((fma((r0).zwzz, (material.values[0]).xyxx, (r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((material.values[0]).zwzz, (material.values[0]).xyxx, (r0).xyxx)).xy, r0.zw);
    r0.z = (fma((material.values[2]).yyyy, (scene.game_time).wwww, vec4<f32>(1.0))).z;
    r0.z = (((r0).zzzz) * ((material.values[2]).xxxx)).z;
    r0.z = (((r0).zzzz) * (vec4<f32>(6.283185005187988))).z;
    let angle55 = (r0).zzzz;
    r2.x = (sin(angle55)).x;
    r3.x = (cos(angle55)).x;
    r4.z = ((r2).xxxx).z;
    r4.y = ((r3).xxxx).y;
    r4.x = (-((r2).xxxx)).x;
    r2.y = (vec4<f32>(dot(((r4).xyxx).xy, ((r0).xyxx).xy))).y;
    r2.x = (vec4<f32>(dot(((r4).yzyy).xy, ((r0).xyxx).xy))).x;
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[1]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((r0).xyxx, (material.values[0]).xyxx, (r2).xyxx)).xy, r0.zw);
    o3 = vec4<f32>((((r0).xyxx) + ((material.values[2]).zwzz)).xy, o3.zw);
    o3 = vec4<f32>(o3.xy, (vec4<f32>(0.0, 0.0, 0.0, 0.0)).zw);
    let primary_vertex = ((r1).xyzw).xyz;
    o4.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o4.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o4.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o4.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o4;
    result.v3 = o3;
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
    r0.x = (clamp((object.color).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r0.x = (((r0).xxxx) * ((material.values[4]).zzzz)).x;
    let instruction_3 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r1 = instruction_3;
    surface_diffuse = instruction_3.rgb * instruction_3.rgb;
    r0.x = (((r0).xxxx) * ((r1).wwww)).x;
    r0 = vec4<f32>(r0.x, (((r1).wwww) * ((r1).xxyz)).yzw);
    r0 = vec4<f32>((((r0).xxxx) * ((r0).yzwy)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[4]).wwww)).xyz, r0.w);
    let instruction_8 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_8.x, instruction_8.y, instruction_8.z, r0.w);
    surface_diffuse = instruction_8.xyz;
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
