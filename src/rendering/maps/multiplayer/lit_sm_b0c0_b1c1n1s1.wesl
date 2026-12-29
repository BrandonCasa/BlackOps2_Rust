struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) light: vec2<f32>,
    @location(6) layer_uv: vec2<f32>,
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
@group(2) @binding(10) var reflection_probe: texture_cube<f32>;
@group(2) @binding(11) var reflection_probe_sampler: sampler;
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
    o1 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o1.zw);
    o1 = vec4<f32>(o1.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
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
    o6 = vec4<f32>(((r1).xyzx).xyz, o6.w);
    r0.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r0.y = (clamp(fma((scene.sun_fog).yyyy, (r0).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (fma((r0).xxxx, (r0).zzzz, (scene.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r1 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r0).yyyy, (r1).xyzw, (scene.fog_color).xyzw);
    o2.w = (fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0))).w;
    o3 = vec4<f32>(((r1).xyzx).xyz, o3.w);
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
    o2 = vec4<f32>(((r0).xyzx).xyz, o2.w);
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
    o5 = vec4<f32>(((r1).xyzx).xyz, o5.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    o4 = vec4<f32>((((r1).xxxx) * ((r2).xyzx)).xyz, o4.w);
    o7 = vec4<f32>(((input.color).xyxx).xy, o7.zw);
    o7 = vec4<f32>(o7.xy, ((vec4<f32>(input.layer_uv, 0.0, 1.0)).xxxy).zw);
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
    o8 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o8.w);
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
    result.primary = vec4<f32>(primary_vertex, o2.w);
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
    r0 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v7).zwzz).xy);
    r0 = vec4<f32>((fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r0.zw);
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v7).zwzz).xy);
    r0.z = (((r1).wwww) * ((input.v7).yyyy)).z;
    r0 = vec4<f32>((((r0).xyxx) * ((r0).zzzz)).xy, r0.zw);
    r2 = vec4<f32>((fma((r0).xxxx, (input.v5).xyzx, (input.v2).xyzx)).xyz, r2.w);
    let instruction_6 = fma((r0).yyyy, (input.v4).xyxz, (r2).xyxz);
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, r0.z, instruction_6.w);
    r2.x = (vec4<f32>(dot(((r0).xywx).xyz, ((r0).xywx).xyz))).x;
    r2.x = (inverseSqrt((r2).xxxx)).x;
    let instruction_9 = ((r0).xyxw) * ((r2).xxxx);
    r0 = vec4<f32>(instruction_9.x, instruction_9.y, r0.z, instruction_9.w);
    r2.x = (vec4<f32>(dot(((input.v6).xyzx).xyz, ((input.v6).xyzx).xyz))).x;
    r2.x = (inverseSqrt((r2).xxxx)).x;
    r2 = vec4<f32>((((r2).xxxx) * ((input.v6).xyzx)).xyz, r2.w);
    r2.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r0).xywx).xyz))).w;
    r2.w = (((r2).wwww) + ((r2).wwww)).w;
    surface_normal = ((r0).xywx).xyz;
    r3 = vec4<f32>((fma((r0).xywx, -((r2).wwww), (r2).xyzx)).xyz, r3.w);
    r2.x = (clamp(vec4<f32>(dot(((r0).xywx).xyz, (-((r2).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2.x = (((r2).xxxx) * (vec4<f32>(-9.279999732971191))).x;
    r2.x = (exp2((r2).xxxx)).x;
    r4 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v7).zwzz).xy);
    r4 = ((r4).xyzw) + (vec4<f32>(-0.20000000298023224, -0.20000000298023224, -0.20000000298023224, -0.0));
    r4 = fma((r0).zzzz, (r4).xyzw, vec4<f32>(0.20000000298023224, 0.20000000298023224, 0.20000000298023224, 0.0));
    r2.y = (fma((r4).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).y;
    r3 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r3).xyzx).xyz, probe_mip(surface_normal, ((r2).yyyy).x));
    r2.y = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).y;
    r2.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).yyyy)).y;
    r2 = vec4<f32>(r2.x, (((r2).yyyy) * ((r3).xxyz)).yzw);
    r3 = fma((r4).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    let instruction_28 = ((r4).xyzx) * ((r4).xyzx);
    r4 = vec4<f32>(instruction_28.x, instruction_28.y, instruction_28.z, r4.w);
    capture_reflectance(instruction_28.xyz);
    r2.x = (min((r2).xxxx, (r3).yyyy)).x;
    r2.x = (fma((r3).xxxx, (r2).xxxx, (r3).zzzz)).x;
    r3.x = ((-((r2).xxxx)) + ((r3).wwww)).x;
    r3 = vec4<f32>((clamp(fma((r4).xyzx, (r3).xxxx, (r2).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r3.w);
    r2 = vec4<f32>((((r2).yzwy) * ((r3).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((((input.v1).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0))).xy, r3.zw);
    r3 = textureSample(image_4, image_4_sampler, ((r3).xyxx).xy);
    r2.w = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r2.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).wwww)).w;
    r3 = vec4<f32>((((r2).wwww) * ((r3).xyzx)).xyz, r3.w);
    r4 = fma((input.v1).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    r5 = textureSample(image_4, image_4_sampler, ((r4).xyxx).xy);
    let instruction_41 = textureSample(image_4, image_4_sampler, ((r4).zwzz).xy);
    r4 = instruction_41;
    capture_primary_visibility(instruction_41.a);
    r4 = vec4<f32>((fma((r4).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-1.0, -1.0, -1.0, 0.0))).xyz, r4.w);
    r2.w = (((r5).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r2.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).wwww)).w;
    r5 = vec4<f32>((((r2).wwww) * ((r5).xyzx)).xyz, r5.w);
    r2.w = (clamp(vec4<f32>(dot(((r4).xyzx).xyz, ((input.v2).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.x = (clamp(vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xywx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    let instruction_48 = fma((r5).xyxz, (r0).xxxx, (r3).xyxz);
    r0 = vec4<f32>(instruction_48.x, instruction_48.y, r0.z, instruction_48.w);
    r3 = vec4<f32>((fma((r5).xyzx, (r2).wwww, (r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * ((input.v8).xyzx)).xyz, r3.w);
    r2 = vec4<f32>((((r2).xyzx) * ((r3).xyzx)).xyz, r2.w);
    let instruction_52 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r3 = instruction_52;
    surface_diffuse = instruction_52.rgb * instruction_52.rgb;
    r1 = vec4<f32>((((r1).xyzx) + (-((r3).xyzx))).xyz, r1.w);
    r1.w = (fma(-((r1).wwww), (input.v7).yyyy, vec4<f32>(1.0))).w;
    r1 = vec4<f32>((fma((r0).zzzz, (r1).xyzx, (r3).xyzx)).xyz, r1.w);
    r0.z = (fma(-((r3).wwww), (input.v7).xxxx, vec4<f32>(1.0))).z;
    r0.z = (fma(-((r0).zzzz), (r1).wwww, vec4<f32>(1.0))).z;
    let instruction_58 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_58.x, instruction_58.y, instruction_58.z, r1.w);
    surface_diffuse = instruction_58.xyz;
    let instruction_59 = fma((r1).xyxz, (r0).xyxw, (r2).xyxz);
    r0 = vec4<f32>(instruction_59.x, instruction_59.y, r0.z, instruction_59.w);
    r1 = vec4<f32>((((r0).zzzz) * ((input.v3).xyzx)).xyz, r1.w);
    let instruction_61 = fma((r0).xyxw, (r0).zzzz, -((r1).xyxz));
    r0 = vec4<f32>(instruction_61.x, instruction_61.y, r0.z, instruction_61.w);
    let instruction_62 = fma((input.v2).wwww, (r0).xyxw, (r1).xyxz);
    r0 = vec4<f32>(instruction_62.x, instruction_62.y, r0.z, instruction_62.w);
    let instruction_63 = ((r0).xyxw) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_63.x, instruction_63.y, r0.z, instruction_63.w);
    o0 = sqrt((r0).xywz);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, 1.0, scene.hdr_control0.x);
}
