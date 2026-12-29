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
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var image_2: texture_2d<f32>;
@group(2) @binding(5) var image_2_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
    var o5: vec4<f32>;
    var o6: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    r0 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = vec4<f32>(((input.position).xyzx).xyz, r1.w);
    r1.w = (vec4<f32>(1.0)).w;
    r2.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r2.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r2.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r2.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r1.y = (inverseSqrt((r1).xxxx)).y;
    r1.x = (sqrt((r1).xxxx)).x;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r2).xxyz)).yzw);
    r1.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.sun_fog).yyyy, (r1).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = fma((r1).yyyy, (r0).xyzw, (scene.fog_color).xyzw);
    o0 = vec4<f32>(((r0).xyzx).xyz, o0.w);
    r0.x = (fma((scene.fog_consts).wwww, (r2).zzzz, (scene.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.fog_consts2).xxxx))).x;
    r0.y = (((r2).zzzz) * ((scene.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.fog_consts).yyyy)).x;
    r0.x = (fma((r0).xxxx, (r1).xxxx, (scene.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    o1.w = (fma(-((r0).xxxx), (r0).wwww, vec4<f32>(1.0))).w;
    o1 = vec4<f32>(((r2).xyzx).xyz, o1.w);
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r1.w);
    r3 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r1.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r1).xyzx)).xyz, r0.w);
    o2 = vec4<f32>(((r0).xyzx).xyz, o2.w);
    o2.w = (vec4<f32>(0.0)).w;
    o3 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o3.zw);
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>((select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r3.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r1).yzxy)).xyz, r3.w);
    r3 = vec4<f32>((fma((r0).yzxy, (r1).zxyz, -((r3).xyzx))).xyz, r3.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).w;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).wwww) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    r0.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot((-((r2).xyzx)).xyz, (-((r2).xyzx)).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r4 = vec4<f32>((((r0).wwww) * (-((r2).xyzx))).xyz, r4.w);
    r3.y = (vec4<f32>(dot(((r4).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r3.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r0 = vec4<f32>(r0.x, ((-((r3).xxyx)) / ((r0).xxxx)).yz, r0.w);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).x;
    r0 = vec4<f32>((bitcast<vec4<f32>>(bitcast<vec4<u32>>((r0).yzyy) & bitcast<vec4<u32>>((r0).xxxx))).xy, r0.zw);
    r0 = vec4<f32>((((r0).xyxx) * (vec4<f32>(9.999999747378752e-06, 9.999999747378752e-06, 0.0, 0.0))).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((r0).xxxy) * ((material.values[0]).xxxy)).zw);
    r1 = vec4<f32>((((vec4<f32>(input.uv, 0.0, 1.0)).xyxx) + (vec4<f32>(-0.5, -0.5, 0.0, 0.0))).xy, r1.zw);
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (fma((material.values[0]).zzzw, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r1 = vec4<f32>(r1.xy, (((scene.game_time).wwww) * ((material.values[1]).xxxy)).zw);
    r0 = vec4<f32>(r0.xy, (fma((r1).zzzw, (material.values[0]).xxxy, (r0).zzzw)).zw);
    o4 = vec4<f32>((((r0).zwzz) + (vec4<f32>(0.5, 0.5, 0.0, 0.0))).xy, o4.zw);
    r0 = vec4<f32>(r0.xy, (((r0).xxxy) * ((material.values[1]).zzzw)).zw);
    r0 = vec4<f32>((((r0).xyxx) * ((material.values[3]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((r1).xyxx, (material.values[3]).xyxx, (r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, (material.values[1]).zzzw, (r0).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (fma((material.values[2]).zzzw, (material.values[1]).zzzw, (r0).zzzw)).zw);
    r0 = vec4<f32>((fma((material.values[3]).zwzz, (material.values[3]).xyxx, (r0).xyxx)).xy, r0.zw);
    r1 = vec4<f32>((((scene.game_time).wwww) * ((material.values[2]).xyxx)).xy, r1.zw);
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, (material.values[1]).zzzw, (r0).zzzw)).zw);
    o4 = vec4<f32>(o4.xy, (((r0).zzzw) + (vec4<f32>(0.0, 0.0, 0.5, 0.5))).zw);
    r0 = vec4<f32>(r0.xy, (((scene.game_time).wwww) * ((material.values[4]).xxxy)).zw);
    r0 = vec4<f32>((fma((r0).zwzz, (material.values[3]).xyxx, (r0).xyxx)).xy, r0.zw);
    o5 = vec4<f32>((((r0).xyxx) + (vec4<f32>(0.5, 0.5, 0.0, 0.0))).xy, o5.zw);
    o5 = vec4<f32>(o5.xy, (vec4<f32>(0.0, 0.0, 0.0, 0.0)).zw);
    let primary_vertex = ((r2).xyzw).xyz;
    o6.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o6.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o6.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o6.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o6;
    result.v0 = o0;
    result.v1 = o1;
    result.v4 = o4;
    result.v5 = o5;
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
    var r3: vec4<f32>;
    r0 = vec4<f32>((clamp((object.color).yzyy, vec4<f32>(0.0), vec4<f32>(1.0))).xy, r0.zw);
    r0 = vec4<f32>(((-((r0).xyxx)) + (vec4<f32>(1.0, 1.0, 0.0, 0.0))).xy, r0.zw);
    r0.x = (((r0).xxxx) * ((material.values[5]).wwww)).x;
    r0.y = (((r0).yyyy) * ((material.values[6]).xxxx)).y;
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).zwzz).xy);
    r0.x = (((r0).xxxx) * ((r1).wwww)).x;
    let instruction_6 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v4).xyxx).xy);
    r2 = instruction_6;
    surface_diffuse = instruction_6.rgb * instruction_6.rgb;
    r3 = vec4<f32>((((r2).wwww) * ((r2).xyzx)).xyz, r3.w);
    r1 = vec4<f32>((fma(-((r2).xyzx), (r2).wwww, (r1).xyzx)).xyz, r1.w);
    let instruction_9 = fma((r0).xxxx, (r1).xxyz, (r3).xxyz);
    r0 = vec4<f32>(instruction_9.x, r0.y, instruction_9.z, instruction_9.w);
    r1 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v5).xyxx).xy);
    r1 = vec4<f32>((fma((r1).xyzx, (r1).xyzx, -((r0).xzwx))).xyz, r1.w);
    r1.w = (((r1).wwww) * ((r1).wwww)).w;
    r0.y = (((r0).yyyy) * ((r1).wwww)).y;
    r0 = vec4<f32>((fma((r0).yyyy, (r1).xyzx, (r0).xzwx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[6]).yyyy)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r0).xyzx, -((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
