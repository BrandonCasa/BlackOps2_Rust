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
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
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
    o1 = (input.color).xyzw;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    o2 = vec4<f32>(o2.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    r2 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r2 = vec4<f32>((select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r2.w);
    o4 = vec4<f32>(((r2).xyzx).xyz, o4.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r2).yzxy)).xyz, r3.w);
    r2 = vec4<f32>((fma((r0).yzxy, (r2).zxyz, -((r3).xyzx))).xyz, r2.w);
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r2.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).w;
    r1.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).wwww) + -(bitcast<vec4<i32>>((r1).wwww)))).w;
    r1.w = (vec4<f32>(bitcast<vec4<i32>>((r1).wwww))).w;
    o5 = vec4<f32>((((r1).wwww) * ((r2).xyzx)).xyz, o5.w);
    o6 = vec4<f32>(((r1).xyzx).xyz, o6.w);
    r2 = fma((vec4<f32>(input.uv, 0.0, 1.0)).xyxy, (material.values[0]).xyzw, (material.values[1]).xyzw);
    o7 = fma((material.values[2]).xyzw, (scene.game_time).wwww, (r2).xyzw);
    r2 = fma((vec4<f32>(input.uv, 0.0, 1.0)).xyxy, (material.values[3]).xyzw, (material.values[4]).xyzw);
    o8 = fma((material.values[5]).xyzw, (scene.game_time).wwww, (r2).xyzw);
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r2.x = (inverseSqrt((r1).wwww)).x;
    r1.w = (sqrt((r1).wwww)).w;
    r2 = vec4<f32>((((r1).xyzx) * ((r2).xxxx)).xyz, r2.w);
    r1.x = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r1.x = (clamp(fma((scene.sun_fog).yyyy, (r1).xxxx, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r2 = fma((r1).xxxx, (r2).xyzw, (scene.fog_color).xyzw);
    r1.x = (fma((scene.fog_consts).wwww, (r1).zzzz, (scene.fog_consts).xxxx)).x;
    r1.y = (((r1).zzzz) * ((scene.fog_consts).wwww)).y;
    r1.z = (min((r1).xxxx, vec4<f32>(64.0))).z;
    r1.z = (((r1).zzzz) * (vec4<f32>(1.4426950216293335))).z;
    r1.z = (exp2((r1).zzzz)).z;
    r3.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    r1.x = (((r1).xxxx) + (vec4<f32>(1.0))).x;
    r1.x = (select((r1).xxxx, (r1).zzzz, bitcast<vec4<u32>>((r3).xxxx) != vec4<u32>(0u))).x;
    r1.x = (((r1).xxxx) + (-((scene.fog_consts2).xxxx))).x;
    r1.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r1).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r1.y = (select((r1).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).y;
    r1.x = (((r1).xxxx) / ((r1).yyyy)).x;
    r1.y = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r1.x = (select((r1).xxxx, (r1).yyyy, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).x;
    r1.x = (((r1).xxxx) * ((scene.fog_consts).yyyy)).x;
    r1.x = (fma((r1).xxxx, (r1).wwww, (scene.fog_consts).zzzz)).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.x = (min((r1).xxxx, vec4<f32>(1.0))).x;
    r1.x = ((-((r1).xxxx)) + (vec4<f32>(1.0))).x;
    o9.w = (((r1).xxxx) * ((r2).wwww)).w;
    o9 = vec4<f32>(((r2).xyzx).xyz, o9.w);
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
    o10 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o10.w);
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
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal: vec3<f32>;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    r0 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v7).xyxx).xy);
    r1 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v7).zwzz).xy);
    r0 = vec4<f32>(r0.xy, ((r1).xxxy).zw);
    r0 = fma((r0).xyzw, (material.values[7]).xxzz, (material.values[7]).yyww);
    r0 = vec4<f32>((((r0).zwzz) + ((r0).xyxx)).xy, r0.zw);
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v8).xyxx).xy);
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, (material.values[6]).xxxx, (material.values[6]).yyyy)).zw);
    r0 = vec4<f32>(((-((r0).zwzz)) + ((r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((material.values[8]).xxxx, (r0).xyxx, (r0).zwzz)).xy, r0.zw);
    let instruction_9 = fma((r0).xxxx, (input.v4).xxyz, (input.v3).xxyz);
    r0 = vec4<f32>(instruction_9.x, r0.y, instruction_9.z, instruction_9.w);
    r0 = vec4<f32>((fma((r0).yyyy, (input.v5).xyzx, (r0).xzwx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v6).xyzx).xyz, ((input.v6).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((input.v6).xyzx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r2 = vec4<f32>((fma((r0).xyzx, -((r0).wwww), (r1).xyzx)).xyz, r2.w);
    r0.x = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r1).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r2).xyzx).xyz, probe_mip(surface_normal, (vec4<f32>(0.0)).x));
    r0.y = (((r1).wwww) + (vec4<f32>(9.999999974752427e-07))).y;
    r0.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy)).y;
    r0 = vec4<f32>(r0.x, (((r0).yyyy) * ((r1).xxyz)).yzw);
    r1 = vec4<f32>((fma((input.v2).zwzz, vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.0))).xy, r1.zw);
    r1 = textureSample(image_3, image_3_sampler, ((r1).xyxx).xy);
    r1.w = (((r1).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r1.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).wwww)).w;
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * (vec4<f32>(0.25, 0.25, 0.25, 0.0))).xyz, r1.w);
    r2 = vec4<f32>((((input.v2).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0))).xy, r2.zw);
    r2 = textureSample(image_3, image_3_sampler, ((r2).xyxx).xy);
    r1.w = (((r2).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r1.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).wwww)).w;
    r1 = vec4<f32>((fma((r2).xyzx, (r1).wwww, (r1).xyzx)).xyz, r1.w);
    r0 = vec4<f32>(r0.x, (((r0).yyzw) * ((r1).xxyz)).yzw);
    r0 = vec4<f32>(r0.x, (((r0).yyzw) * ((input.v10).xxyz)).yzw);
    r1.w = (fma((r0).xxxx, vec4<f32>(-5.55472993850708), vec4<f32>(-6.983160018920898))).w;
    r0.x = (((r0).xxxx) * ((r1).wwww)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (fma((r0).xxxx, vec4<f32>(0.9796000123023987), vec4<f32>(0.020400000736117363))).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r0).yzwy)).xyz, r0.w);
    let instruction_43 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v8).xyxx).xy);
    r2 = instruction_43;
    surface_diffuse = instruction_43.rgb * instruction_43.rgb;
    let instruction_44 = ((r2).xyzx) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r2.w);
    surface_diffuse = instruction_44.xyz;
    r0 = vec4<f32>((fma((r1).xyzx, (r2).xyzx, (r0).xyzx)).xyz, r0.w);
    r1 = vec4<f32>(((-((r0).xyzx)) + ((input.v9).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((input.v9).wwww, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(0.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
