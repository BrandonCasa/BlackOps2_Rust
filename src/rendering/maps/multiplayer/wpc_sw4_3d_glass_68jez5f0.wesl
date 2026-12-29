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
@group(2) @binding(6) var image_3: texture_2d<f32>;
@group(2) @binding(7) var image_3_sampler: sampler;
@group(2) @binding(8) var reflection_probe: texture_cube<f32>;
@group(2) @binding(9) var reflection_probe_sampler: sampler;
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
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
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
    o3.w = (vec4<f32>(0.0)).w;
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>((select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r3.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.x = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    o4 = vec4<f32>((((r1).xxxx) * ((r3).xyzx)).xyz, o4.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r1).xxxx)))).y;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).xxxx) + -(bitcast<vec4<i32>>((r1).yyyy)))).x;
    o4.w = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).w;
    o5 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o5.zw);
    o5 = vec4<f32>(o5.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r1.x = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r1).xxxx) + ((r0).xxxx)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o6 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o6.w);
    let primary_vertex = ((r2).xyzw).xyz;
    o7.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o7.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o7.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o7.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o7;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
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
    var r5: vec4<f32>;
    var r6: vec4<f32>;
    r0.x = (vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((input.v3).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((((r0).zxyz) * ((input.v4).yzxy)).xyz, r1.w);
    r1 = vec4<f32>((fma((r0).yzxy, (input.v4).zxyz, -((r1).xyzx))).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v4).wwww)).xyz, r1.w);
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v5).xyxx).xy);
    r2 = vec4<f32>((fma((r2).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r2.zw);
    let instruction_8 = fma((r2).xxxx, (input.v4).xxyz, (r0).xxyz);
    r2 = vec4<f32>(instruction_8.x, r2.y, instruction_8.z, instruction_8.w);
    r1 = vec4<f32>((fma((r2).yyyy, (r1).xyzx, (r2).xzwx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((input.v1).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((fma(-((input.v1).xyzx), (r0).wwww, (scene.sun_position).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r1).xyzx).xyz;
    r4 = vec4<f32>((fma((r1).xyzx, -((r0).wwww), (r2).xyzx)).xyz, r4.w);
    r0.w = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, (-((r2).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (((r0).wwww) * (vec4<f32>(-9.279999732971191))).w;
    r0.w = (exp2((r0).wwww)).w;
    r2 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v5).xyxx).xy);
    r1.w = (fma((r2).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).w;
    r4 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r4).xyzx).xyz, probe_mip(surface_normal, ((r1).wwww).x));
    r1.w = (((r4).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r1.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).wwww)).w;
    r4 = vec4<f32>((((r1).wwww) * ((r4).xyzx)).xyz, r4.w);
    r5 = fma((r2).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    r0.w = (min((r0).wwww, (r5).yyyy)).w;
    r0.w = (fma((r5).xxxx, (r0).wwww, (r5).zzzz)).w;
    r1.w = ((-((r0).wwww)) + ((r5).wwww)).w;
    let instruction_33 = ((r2).xyzx) * ((r2).xyzx);
    r5 = vec4<f32>(instruction_33.x, instruction_33.y, instruction_33.z, r5.w);
    capture_reflectance(instruction_33.xyz);
    r6 = vec4<f32>((clamp(fma((r5).xyzx, (r1).wwww, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r6.w);
    r4 = vec4<f32>((((r4).xyzx) * ((r6).xyzx)).xyz, r4.w);
    r4 = vec4<f32>((((r4).xyzx) * ((material.values[0]).xxxx)).xyz, r4.w);
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, ((r3).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1.w = (clamp(vec4<f32>(dot(((r3).xyzx).xyz, ((scene.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (log2((r0).wwww)).w;
    r3.x = (((r2).wwww) * (vec4<f32>(13.0))).x;
    r3.x = (exp2((r3).xxxx)).x;
    r0.w = (((r0).wwww) * ((r3).xxxx)).w;
    r3.x = (fma((r3).xxxx, vec4<f32>(0.125), vec4<f32>(0.25))).x;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (((r0).wwww) * ((r3).xxxx)).w;
    r3.x = (((r1).wwww) * ((r1).wwww)).x;
    r1.w = (((r1).wwww) * (vec4<f32>(-10.0))).w;
    r1.w = (exp2((r1).wwww)).w;
    r2.w = (clamp(((r2).wwww) + (vec4<f32>(0.5450000166893005)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r2 = vec4<f32>((fma(-((r2).xyzx), (r2).xyzx, vec4<f32>(1.0, 1.0, 1.0, 0.0))).xyz, r2.w);
    r2 = vec4<f32>((fma((r2).xyzx, (r1).wwww, (r5).xyzx)).xyz, r2.w);
    r1.w = (fma((r3).xxxx, (r2).wwww, -((r2).wwww))).w;
    r1.w = (((r1).wwww) + (vec4<f32>(1.0099999904632568))).w;
    r2.w = (clamp(vec4<f32>(dot(((scene.sun_position).xyzx).xyz, ((r1).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1.w = (((r2).wwww) / ((r1).wwww)).w;
    r0.w = (((r0).wwww) * ((r1).wwww)).w;
    r2 = vec4<f32>((((r2).xyzx) * ((r0).wwww)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * ((material.values[0]).yyyy)).xyz, r2.w);
    r3 = fma((input.v5).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    let instruction_63 = textureSample(image_3, image_3_sampler, ((r3).zwzz).xy);
    r5 = instruction_63;
    capture_primary_visibility(instruction_63.a);
    r3 = textureSample(image_3, image_3_sampler, ((r3).xyxx).xy);
    r6 = vec4<f32>((((r5).wwww) * ((scene.sun_diffuse).xyzx)).xyz, r6.w);
    r5 = vec4<f32>((fma((r5).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-1.0, -1.0, -1.0, 0.0))).xyz, r5.w);
    r2 = vec4<f32>((((r2).xyzx) * ((r6).xyzx)).xyz, r2.w);
    r0.w = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.x = (clamp(vec4<f32>(dot(((r5).xyzx).xyz, ((r0).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.y = (clamp(vec4<f32>(dot(((r5).xyzx).xyz, ((r1).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = vec4<f32>(r0.xy, (((input.v5).zzzw) * (vec4<f32>(0.0, 0.0, 1.0, 0.3333333432674408))).zw);
    r1 = textureSample(image_3, image_3_sampler, ((r0).zwzz).xy);
    r0.z = (((r1).wwww) + (vec4<f32>(9.999999974752427e-07))).z;
    r0.z = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).zzzz)).z;
    r1 = vec4<f32>((((r0).zzzz) * ((r1).xyzx)).xyz, r1.w);
    let instruction_78 = fma((r3).xxyz, (r0).xxxx, (r1).xxyz);
    r0 = vec4<f32>(instruction_78.x, r0.y, instruction_78.z, instruction_78.w);
    r1 = vec4<f32>((fma((r3).xyzx, (r0).yyyy, (r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((fma((r2).wwww, (r6).xyzx, (r1).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((((r0).xzwx) * ((input.v6).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r4).xyzx, (r0).xyzx, (r2).xyzx)).xyz, r0.w);
    let instruction_83 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v5).xyxx).xy);
    r2 = instruction_83;
    surface_diffuse = instruction_83.rgb * instruction_83.rgb;
    r2 = vec4<f32>((((r2).xyzx) * ((input.v2).xyzx)).xyz, r2.w);
    let instruction_85 = ((r2).xyzx) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_85.x, instruction_85.y, instruction_85.z, r2.w);
    surface_diffuse = instruction_85.xyz;
    r0 = vec4<f32>((fma((r2).xyzx, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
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
