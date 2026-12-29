struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) light: vec2<f32>,
    @location(6) layer_uv: vec4<f32>,
    @location(8) basis0: vec4<f32>,
    @location(9) basis1: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var image_2: texture_2d<f32>;
@group(2) @binding(5) var image_2_sampler: sampler;
@group(2) @binding(6) var image_3: texture_2d<f32>;
@group(2) @binding(7) var image_3_sampler: sampler;
@group(2) @binding(8) var image_4: texture_2d<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
@group(2) @binding(10) var image_5: texture_2d<f32>;
@group(2) @binding(11) var image_5_sampler: sampler;
@group(2) @binding(12) var image_6: texture_2d<f32>;
@group(2) @binding(13) var image_6_sampler: sampler;
@group(2) @binding(14) var image_7: texture_2d<f32>;
@group(2) @binding(15) var image_7_sampler: sampler;
@group(2) @binding(16) var image_8: texture_2d<f32>;
@group(2) @binding(17) var image_8_sampler: sampler;
@group(2) @binding(18) var reflection_probe: texture_cube<f32>;
@group(2) @binding(19) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
    @location(9) v9: vec4<f32>,
    @location(10) v10: vec4<f32>,
    @location(11) v11: vec4<f32>,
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
    var o9: vec4<f32>;
    var o10: vec4<f32>;
    var o11: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    let primary_vertex = ((r1).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o0.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    o1 = vec4<f32>(((input.color).xyzx).xyz, o1.w);
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    o2 = vec4<f32>(o2.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r0.x = (fma((scene.fog_consts).wwww, (r1).zzzz, (scene.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.fog_consts2).xxxx))).x;
    r0.y = (((r1).zzzz) * ((scene.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.fog_consts).yyyy)).x;
    r0.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).y;
    r0.z = (sqrt((r0).yyyy)).z;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r2 = vec4<f32>((((r0).yyyy) * ((r1).xyzx)).xyz, r2.w);
    o7 = vec4<f32>(((r1).xyzx).xyz, o7.w);
    r0.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r0.y = (clamp(fma((scene.sun_fog).yyyy, (r0).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (fma((r0).xxxx, (r0).zzzz, (scene.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r1 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r0).yyyy, (r1).xyzw, (scene.fog_color).xyzw);
    o3.w = (fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0))).w;
    o4 = vec4<f32>(((r1).xyzx).xyz, o4.w);
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r1.w);
    r2 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r2.w);
    r0 = vec4<f32>((select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r1.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r1).xyzx)).xyz, r0.w);
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r1 = vec4<f32>((select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r2.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    r1 = vec4<f32>((((r1).xxxx) * ((r2).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((((r0).zxyz) * ((r1).yzxy)).xyz, r2.w);
    r2 = vec4<f32>((fma((r0).yzxy, (r1).zxyz, -((r2).xyzx))).xyz, r2.w);
    o6 = vec4<f32>(((r1).xyzx).xyz, o6.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    o5 = vec4<f32>((((r1).xxxx) * ((r2).xyzx)).xyz, o5.w);
    o8 = (input.layer_uv).xyzw;
    o9 = (input.basis0).xyzw;
    o10 = (input.basis1).xyzw;
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r2.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r2 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r2.w);
    r1.x = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r1).xxxx) + ((r0).xxxx)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o11 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o11.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.v8 = o8;
    result.v9 = o9;
    result.v10 = o10;
    result.v11 = o11;
    result.primary = vec4<f32>(primary_vertex, o3.w);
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
    var r7: vec4<f32>;
    r0 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v8).xyxx).xy);
    r0 = vec4<f32>((fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r0.zw);
    r1 = fma((input.v9).xyzw, vec4<f32>(2.0, 2.0, 2.0, 2.0), vec4<f32>(-1.0, -1.0, -1.0, -1.0));
    r1.x = (vec4<f32>(dot(((r0).xyxx).xy, ((r1).xyxx).xy))).x;
    r1.y = (vec4<f32>(dot(((r0).xyxx).xy, ((r1).zwzz).xy))).y;
    r0 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v2).xyxx).xy);
    r0 = vec4<f32>((fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, ((-((r0).xxxy)) + ((r1).xxxy)).zw);
    r1 = vec4<f32>((fma((input.v1).yzyy, vec4<f32>(0.9980000257492065, 0.9980000257492065, 0.0, 0.0), vec4<f32>(0.0010000000474974513, 0.0010000000474974513, 0.0, 0.0))).xy, r1.zw);
    r1 = vec4<f32>(r1.xy, (log2((r1).xxxy)).zw);
    r1 = vec4<f32>(((-((r1).xyxx)) + (vec4<f32>(1.0, 1.0, 0.0, 0.0))).xy, r1.zw);
    r1.z = (((r1).zzzz) * ((material.values[0]).yyyy)).z;
    r1.w = (((r1).wwww) * ((material.values[1]).yyyy)).w;
    r1.w = (exp2((r1).wwww)).w;
    r2.x = (-((r1).wwww)).x;
    r1.z = (exp2((r1).zzzz)).z;
    r3.x = (-((r1).zzzz)).x;
    r1 = vec4<f32>(r1.xy, (log2((r1).xxxy)).zw);
    r1.z = (((r1).zzzz) * ((material.values[0]).yyyy)).z;
    r1.w = (((r1).wwww) * ((material.values[1]).yyyy)).w;
    r2.y = (exp2((r1).wwww)).y;
    let instruction_21 = clamp(fma((material.values[1]).xxxx, (r2).xxxy, (r1).yyyy), vec4<f32>(0.0), vec4<f32>(1.0));
    r1 = vec4<f32>(r1.x, instruction_21.y, r1.z, instruction_21.w);
    r3.y = (exp2((r1).zzzz)).y;
    let instruction_23 = clamp(fma((material.values[0]).xxxx, (r3).xxyx, (r1).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r1 = vec4<f32>(instruction_23.x, r1.y, instruction_23.z, r1.w);
    r1.z = ((-((r1).xxxx)) + ((r1).zzzz)).z;
    r2 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v8).xyxx).xy);
    r1.x = ((-((r1).xxxx)) + ((r2).wwww)).x;
    r1.x = (clamp(((r1).xxxx) / ((r1).zzzz), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0 = vec4<f32>((fma((r1).xxxx, (r0).zwzz, (r0).xyxx)).xy, r0.zw);
    r3 = sample_material(scene.texture_mip_scale, image_6, image_6_sampler, ((input.v8).zwzz).xy);
    r0 = vec4<f32>(r0.xy, (fma((r3).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164))).zw);
    r3 = fma((input.v10).xyzw, vec4<f32>(2.0, 2.0, 2.0, 2.0), vec4<f32>(-1.0, -1.0, -1.0, -1.0));
    r3.x = (vec4<f32>(dot(((r0).zwzz).xy, ((r3).xyxx).xy))).x;
    r3.y = (vec4<f32>(dot(((r0).zwzz).xy, ((r3).zwzz).xy))).y;
    r0 = vec4<f32>(r0.xy, ((-((r0).xxxy)) + ((r3).xxxy)).zw);
    r1.z = ((-((r1).yyyy)) + ((r1).wwww)).z;
    r3 = sample_material(scene.texture_mip_scale, image_5, image_5_sampler, ((input.v8).zwzz).xy);
    r1.y = ((-((r1).yyyy)) + ((r3).wwww)).y;
    r1.y = (clamp(((r1).yyyy) / ((r1).zzzz), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = vec4<f32>((fma((r1).yyyy, (r0).zwzz, (r0).xyxx)).xy, r0.zw);
    let instruction_40 = fma((r0).xxxx, (input.v6).xxyz, (input.v3).xxyz);
    r0 = vec4<f32>(instruction_40.x, r0.y, instruction_40.z, instruction_40.w);
    r0 = vec4<f32>((fma((r0).yyyy, (input.v5).xyzx, (r0).xzwx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v7).xyzx).xyz, ((input.v7).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r4 = vec4<f32>((((r0).wwww) * ((input.v7).xyzx)).xyz, r4.w);
    r0.w = (vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r5 = vec4<f32>((fma((r0).xyzx, -((r0).wwww), (r4).xyzx)).xyz, r5.w);
    r0.w = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r4).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (((r0).wwww) * (vec4<f32>(-9.279999732971191))).w;
    r0.w = (exp2((r0).wwww)).w;
    r4 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((input.v8).xyxx).xy);
    r4 = ((r4).xyzw) + (vec4<f32>(-0.20000000298023224, -0.20000000298023224, -0.20000000298023224, -0.0));
    r4 = fma((r1).xxxx, (r4).xyzw, vec4<f32>(0.20000000298023224, 0.20000000298023224, 0.20000000298023224, 0.0));
    r6 = sample_material(scene.texture_mip_scale, image_7, image_7_sampler, ((input.v8).zwzz).xy);
    r6 = (-((r4).xyzw)) + ((r6).xyzw);
    r4 = fma((r1).yyyy, (r6).xyzw, (r4).xyzw);
    r1.z = (fma((r4).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).z;
    r5 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r5).xyzx).xyz, probe_mip(surface_normal, ((r1).zzzz).x));
    r1.z = (((r5).wwww) + (vec4<f32>(9.999999974752427e-07))).z;
    r1.z = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).zzzz)).z;
    r5 = vec4<f32>((((r1).zzzz) * ((r5).xyzx)).xyz, r5.w);
    r6 = fma((r4).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    let instruction_66 = ((r4).xyzx) * ((r4).xyzx);
    r4 = vec4<f32>(instruction_66.x, instruction_66.y, instruction_66.z, r4.w);
    capture_reflectance(instruction_66.xyz);
    r0.w = (min((r0).wwww, (r6).yyyy)).w;
    r0.w = (fma((r6).xxxx, (r0).wwww, (r6).zzzz)).w;
    r1.z = ((-((r0).wwww)) + ((r6).wwww)).z;
    r4 = vec4<f32>((clamp(fma((r4).xyzx, (r1).zzzz, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r4.w);
    r4 = vec4<f32>((((r4).xyzx) * ((r5).xyzx)).xyz, r4.w);
    r1 = vec4<f32>(r1.xy, (((input.v2).zzzw) * (vec4<f32>(0.0, 0.0, 1.0, 0.3333333432674408))).zw);
    r5 = textureSample(image_8, image_8_sampler, ((r1).zwzz).xy);
    r0.w = (((r5).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r5 = vec4<f32>((((r0).wwww) * ((r5).xyzx)).xyz, r5.w);
    r6 = fma((input.v2).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    r7 = textureSample(image_8, image_8_sampler, ((r6).xyxx).xy);
    let instruction_79 = textureSample(image_8, image_8_sampler, ((r6).zwzz).xy);
    r6 = instruction_79;
    capture_primary_visibility(instruction_79.a);
    r6 = vec4<f32>((fma((r6).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-1.0, -1.0, -1.0, 0.0))).xyz, r6.w);
    r0.w = (((r7).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r7 = vec4<f32>((((r0).wwww) * ((r7).xyzx)).xyz, r7.w);
    r0.w = (clamp(vec4<f32>(dot(((r6).xyzx).xyz, ((input.v3).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.x = (clamp(vec4<f32>(dot(((r6).xyzx).xyz, ((r0).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0 = vec4<f32>((fma((r7).xyzx, (r0).xxxx, (r5).xyzx)).xyz, r0.w);
    r5 = vec4<f32>((fma((r7).xyzx, (r0).wwww, (r5).xyzx)).xyz, r5.w);
    r5 = vec4<f32>((((r5).xyzx) * ((input.v11).xyzx)).xyz, r5.w);
    r4 = vec4<f32>((((r4).xyzx) * ((r5).xyzx)).xyz, r4.w);
    let instruction_90 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r5 = instruction_90;
    surface_diffuse = instruction_90.rgb * instruction_90.rgb;
    r2 = vec4<f32>((((r2).xyzx) + (-((r5).xyzx))).xyz, r2.w);
    let instruction_92 = fma((r1).xxxx, (r2).xxyz, (r5).xxyz);
    r1 = vec4<f32>(instruction_92.x, r1.y, instruction_92.z, instruction_92.w);
    r2 = vec4<f32>(((-((r1).xzwx)) + ((r3).xyzx)).xyz, r2.w);
    r1 = vec4<f32>((fma((r1).yyyy, (r2).xyzx, (r1).xzwx)).xyz, r1.w);
    let instruction_95 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_95.x, instruction_95.y, instruction_95.z, r1.w);
    surface_diffuse = instruction_95.xyz;
    r0 = vec4<f32>((fma((r1).xyzx, (r0).xyzx, (r4).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v4).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v3).wwww, (r0).xyzx, (input.v4).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, 1.0, scene.hdr_control0.x);
}
