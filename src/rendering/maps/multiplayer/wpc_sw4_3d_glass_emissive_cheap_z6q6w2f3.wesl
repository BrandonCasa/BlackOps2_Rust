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
@group(2) @binding(4) var reflection_probe: texture_cube<f32>;
@group(2) @binding(5) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
    @location(7) v7: vec4<f32>,
    @location(13) primary: vec4<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
    var o5: vec4<f32>;
    var o6: vec4<f32>;
    var o7: vec4<f32>;
    var o8: vec4<f32>;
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
    o2 = (input.color).xyzw;
    o3.w = (vec4<f32>(0.0)).w;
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
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r1).xxxx)))).y;
    r1.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).z;
    r1.y = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).zzzz) + -(bitcast<vec4<i32>>((r1).yyyy)))).y;
    o4.w = (vec4<f32>(bitcast<vec4<i32>>((r1).yyyy))).w;
    r1 = vec4<f32>(r1.x, (((input.tangent).xxyz) + ((input.tangent).xxyz)).yzw);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>(r1.x, (select((r1).yyzw, (r4).xxyz, bitcast<vec4<u32>>((r3).xxyz) != vec4<u32>(0u))).yzw);
    r3.x = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.y = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r1.y = (inverseSqrt((r1).yyyy)).y;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r3).xxyz)).yzw);
    o4 = vec4<f32>(((r1).yzwy).xyz, o4.w);
    o5 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o5.zw);
    o5 = vec4<f32>(o5.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r3 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r3.zw);
    r4.w = (fma((r0).xxxx, (r0).xxxx, -((r3).xxxx))).w;
    r4 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r4.w);
    r3.x = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r4).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r0.w = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.w = (((r3).xxxx) + ((r0).wwww)).w;
    r0.w = (fma((object.reflection_lighting_sh0).wwww, (r3).yyyy, (r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((object.reflection_lighting_sh0).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((max((r3).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r3.w);
    o6 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r3).xyzx)).xyz, o6.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r1).zwyz)).xyz, r3.w);
    r3 = vec4<f32>((fma((r0).yzxy, (r1).wyzw, -((r3).xyzx))).xyz, r3.w);
    r3 = vec4<f32>((((r1).xxxx) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot((-((r2).xyzx)).xyz, (-((r2).xyzx)).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r4 = vec4<f32>((((r0).wwww) * (-((r2).xyzx))).xyz, r4.w);
    r3.y = (vec4<f32>(dot(((r4).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r3.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r1).yzwy).xyz))).x;
    r0.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r0 = vec4<f32>(r0.x, ((-((r3).xxyx)) / ((r0).xxxx)).yz, r0.w);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).x;
    r0 = vec4<f32>((bitcast<vec4<f32>>(bitcast<vec4<u32>>((r0).yzyy) & bitcast<vec4<u32>>((r0).xxxx))).xy, r0.zw);
    r0.z = (((material.values[0]).wwww) + (vec4<f32>(9.999999747378752e-06))).z;
    o7 = vec4<f32>((fma((r0).xyxx, (r0).zzzz, (vec4<f32>(input.uv, 0.0, 1.0)).xyxx)).xy, o7.zw);
    let primary_vertex = ((r2).xyzw).xyz;
    o8.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o8.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o8.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o8.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o8;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.primary = vec4<f32>(primary_vertex, o1.w);
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal: vec3<f32>;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    r0.x = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>(r0.x, (((r0).xxxx) * ((input.v1).xxyz)).yzw);
    r1 = vec4<f32>((fma(-((input.v1).xyzx), (r0).xxxx, (scene.sun_position).xyzx)).xyz, r1.w);
    r0.x = (vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r2 = vec4<f32>((((r0).xxxx) * ((input.v3).xyzx)).xyz, r2.w);
    r0.x = (vec4<f32>(dot(((r0).yzwy).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (((r0).xxxx) + ((r0).xxxx)).x;
    surface_normal = ((r2).xyzx).xyz;
    r0 = vec4<f32>((fma((r2).xyzx, -((r0).xxxx), (r0).yzwy)).xyz, r0.w);
    r3 = vec4<f32>((fma((material.values[2]).xxxx, vec4<f32>(0.25, -4.0, 0.0, 0.0), vec4<f32>(0.75, 4.0, 0.0, 0.0))).xy, r3.zw);
    r0 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r0).xyzx).xyz, probe_mip(surface_normal, ((r3).yyyy).x));
    r3.x = (clamp((r3).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.w = (((r0).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r3).xxxx) * ((r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r0.w = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1.x = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, ((scene.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1.x = (((r1).xxxx) * ((r1).xxxx)).x;
    r0.w = (log2((r0).wwww)).w;
    r1.y = (((material.values[2]).xxxx) * (vec4<f32>(13.0))).y;
    r1.y = (exp2((r1).yyyy)).y;
    r0.w = (((r0).wwww) * ((r1).yyyy)).w;
    r1.y = (fma((r1).yyyy, vec4<f32>(0.125), vec4<f32>(0.25))).y;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (((r0).wwww) * ((r1).yyyy)).w;
    r1.y = (clamp(((material.values[2]).xxxx) + (vec4<f32>(0.5450000166893005)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r1.x = (fma((r1).xxxx, (r1).yyyy, -((r1).yyyy))).x;
    r1.x = (((r1).xxxx) + (vec4<f32>(1.0099999904632568))).x;
    r1.y = (clamp(vec4<f32>(dot(((scene.sun_position).xyzx).xyz, ((r2).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r1.x = (((r1).yyyy) / ((r1).xxxx)).x;
    r0.w = (((r0).wwww) * ((r1).xxxx)).w;
    r0 = ((r0).xyzw) * ((material.values[1]).xxxy);
    r3 = fma((input.v5).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    let instruction_38 = textureSample(image_1, image_1_sampler, ((r3).zwzz).xy);
    r4 = instruction_38;
    capture_primary_visibility(instruction_38.a);
    r3 = textureSample(image_1, image_1_sampler, ((r3).xyxx).xy);
    let instruction_40 = ((r4).wwww) * ((scene.sun_diffuse).xxyz);
    r1 = vec4<f32>(instruction_40.x, r1.y, instruction_40.z, instruction_40.w);
    r4 = vec4<f32>((fma((r4).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-1.0, -1.0, -1.0, 0.0))).xyz, r4.w);
    r2.x = (clamp(vec4<f32>(dot(((r4).xyzx).xyz, ((r2).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2 = vec4<f32>(r2.x, (((r0).wwww) * ((r1).xxzw)).yzw);
    r0.w = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r2).xxxx) * ((r3).xyzx)).xyz, r3.w);
    r4 = vec4<f32>((((input.v5).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0))).xy, r4.zw);
    r4 = textureSample(image_1, image_1_sampler, ((r4).xyxx).xy);
    r0.w = (((r4).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r3 = vec4<f32>((fma((r4).xyzx, (r0).wwww, (r3).xyzx)).xyz, r3.w);
    r4 = vec4<f32>((((r3).xyzx) * ((input.v6).xyzx)).xyz, r4.w);
    r1 = vec4<f32>((fma((r1).yyyy, (r1).xzwx, (r3).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r4).xyzx, (r2).yzwy)).xyz, r0.w);
    let instruction_56 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v5).xyxx).xy);
    r2 = instruction_56;
    surface_diffuse = instruction_56.rgb * instruction_56.rgb;
    r2 = vec4<f32>((((r2).xyzx) * ((input.v2).xyzx)).xyz, r2.w);
    let instruction_58 = ((r2).xyzx) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_58.x, instruction_58.y, instruction_58.z, r2.w);
    surface_diffuse = instruction_58.xyz;
    r0 = vec4<f32>((fma((r2).xyzx, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r1 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v7).xyxx).xy);
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[1]).zzzz)).xyz, r1.w);
    capture_emission(((r1).xyzx).xyz * ((r1).xyzx).xyz);
    r0 = vec4<f32>((fma((r1).xyzx, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, 1.0, scene.hdr_control0.x);
}
