struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var image_2: texture_2d<f32>;
@group(2) @binding(5) var image_2_sampler: sampler;
@group(2) @binding(6) var image_3: texture_2d<f32>;
@group(2) @binding(7) var image_3_sampler: sampler;
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
@group(2) @binding(8) var reflection_probe: texture_cube<f32>;
@group(2) @binding(9) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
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
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
    @location(13) primary: vec4<f32>,
    @location(14) visibility: f32,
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
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    var r5: vec4<f32>;
    var r6: vec4<f32>;
    var r7: vec4<f32>;
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r1.w);
    r2 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r2.w);
    r0 = vec4<f32>((select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r1 = vec4<f32>((select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r2 = vec4<f32>(((input.position).xyzx).xyz, r2.w);
    r2.w = (vec4<f32>(1.0)).w;
    r3.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r3.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r3.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r2.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r2).xyzx)).xyz, r0.w);
    r2.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    o4 = vec4<f32>((((r1).xxxx) * ((r2).xyzx)).xyz, o4.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    r1 = vec4<f32>(r1.x, (((r0).yyzy) * ((r0).yyzy)).yz, r1.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r2 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r2.w);
    r2.w = (fma((r0).xxxx, (r0).xxxx, -((r1).yyyy))).w;
    r1.y = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).y;
    r1.y = (((r1).yyyy) + ((r1).wwww)).y;
    r1.y = (fma((object.grid_lighting_sh0).wwww, (r1).zzzz, (r1).yyyy)).y;
    r4 = vec4<f32>((((r1).yyyy) * ((object.grid_lighting_sh0).xyzx)).xyz, r4.w);
    r4 = vec4<f32>((max((r4).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r4.w);
    r0.w = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r1.y = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).y;
    r0.w = (((r0).wwww) + ((r1).yyyy)).w;
    r0.w = (fma((object.reflection_lighting_sh0).wwww, (r1).zzzz, (r0).wwww)).w;
    r1 = vec4<f32>(r1.x, (((r0).wwww) * ((object.reflection_lighting_sh0).xxyz)).yzw);
    r1 = vec4<f32>(r1.x, (max((r1).yyzw, vec4<f32>(0.0, 0.10000000149011612, 0.10000000149011612, 0.10000000149011612))).yzw);
    o7 = vec4<f32>((((r4).xyzx) / ((r1).yzwy)).xyz, o7.w);
    let instruction_46 = ((r3).xyxz) + ((vec4<f32>(scene.world.camera_origin, 0.0)).xyxz);
    r2 = vec4<f32>(instruction_46.x, instruction_46.y, r2.z, instruction_46.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.9990000128746033)) < (abs((r0).zzzz))))).w;
    if bitcast<vec4<u32>>((r0).wwww).x != 0u {
    let instruction_48 = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    r4 = vec4<f32>(instruction_48.x, r4.y, instruction_48.z, r4.w);
    let instruction_49 = (material.values[2]).zzzw;
    r4 = vec4<f32>(r4.x, instruction_49.y, r4.z, instruction_49.w);
    } else {
    r1 = vec4<f32>(r1.x, (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).zzzz)) >= (abs((r0).yyxy))))).yz, r1.w);
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<u32>>((r1).zzzz) & bitcast<vec4<u32>>((r1).yyyy))).w;
    r5 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).xyxy)) >= (vec4<f32>(0.019999999552965164, 0.019999999552965164, 0.019999999552965164, 0.019999999552965164))));
    r5 = bitcast<vec4<f32>>(bitcast<vec4<u32>>((r5).xyzw) & bitcast<vec4<u32>>(vec4<f32>(1.0, 1.0, 1.0, 1.0)));
    r6 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0, 0.0, 0.0, 0.0)) < ((r0).xyxy)));
    r7 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xyxy) < (vec4<f32>(0.0, 0.0, 0.0, 0.0))));
    r6 = bitcast<vec4<f32>>(bitcast<vec4<i32>>((r7).xyzw) + -(bitcast<vec4<i32>>((r6).xyzw)));
    r6 = vec4<f32>(bitcast<vec4<i32>>((r6).xyzw));
    r5 = ((r5).xyzw) * ((r6).xyzw);
    r1.y = (vec4<f32>(dot(((r5).zwzz).xy, ((r5).zwzz).xy))).y;
    r1.y = (inverseSqrt((r1).yyyy)).y;
    r5 = ((r1).yyyy) * ((r5).xyzw);
    r5 = ((r5).xyzw) * ((material.values[0]).xxyy);
    r1 = vec4<f32>(r1.x, (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) >= (abs((r0).zzxz))))).yz, r1.w);
    r1.y = (bitcast<vec4<f32>>(bitcast<vec4<u32>>((r1).zzzz) & bitcast<vec4<u32>>((r1).yyyy))).y;
    r2.z = (select((r2).yyyy, (r2).xxxx, bitcast<vec4<u32>>((r1).yyyy) != vec4<u32>(0u))).z;
    r2 = vec4<f32>((select((r2).zwzz, (r2).xyxx, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u))).xy, r2.zw);
    r6.x = (vec4<f32>(0.0)).x;
    let instruction_68 = -((material.values[0]).xxxy);
    r6 = vec4<f32>(r6.x, instruction_68.y, r6.z, instruction_68.w);
    r4 = select((r6).xyxw, (r5).xyzw, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    }
    r1 = vec4<f32>(r1.x, (((r4).xxyx) * ((scene.world.game_time).wwww)).yz, r1.w);
    r1 = vec4<f32>(r1.x, (((r1).yyzy) * ((material.values[1]).xxyx)).yz, r1.w);
    r1 = vec4<f32>(r1.x, (fract((r1).yyzy)).yz, r1.w);
    o8 = vec4<f32>((fma((r2).xyxx, (material.values[1]).xyxx, (r1).yzyy)).xy, o8.zw);
    r1 = vec4<f32>(r1.x, (((r4).zzwz) * ((scene.world.game_time).wwww)).yz, r1.w);
    r1 = vec4<f32>(r1.x, (((r1).yyzy) * ((material.values[0]).zzwz)).yz, r1.w);
    r1 = vec4<f32>(r1.x, (fract((r1).yyzy)).yz, r1.w);
    o8 = vec4<f32>(o8.xy, (fma((r2).xxxy, (material.values[0]).zzzw, (r1).yyyz)).zw);
    r0.w = (((r3).zzzz) * ((scene.world.fog_consts).wwww)).w;
    r1.y = (fma((scene.world.fog_consts).wwww, (r3).zzzz, (scene.world.fog_consts).xxxx)).y;
    r1.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).wwww)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r1.w = (min((r1).yyyy, vec4<f32>(64.0))).w;
    r1.w = (((r1).wwww) * (vec4<f32>(1.4426950216293335))).w;
    r1.w = (exp2((r1).wwww)).w;
    r2.x = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).yyyy) < (vec4<f32>(0.0))))).y;
    r1.y = (((r1).yyyy) + (vec4<f32>(1.0))).y;
    r1.y = (select((r1).yyyy, (r1).wwww, bitcast<vec4<u32>>((r2).yyyy) != vec4<u32>(0u))).y;
    r1.y = (((r1).yyyy) + (-((scene.world.fog_consts2).xxxx))).y;
    r0.w = (select((r0).wwww, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).w;
    r0.w = (((r1).yyyy) / ((r0).wwww)).w;
    r0.w = (select((r0).wwww, (r2).xxxx, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) * ((scene.world.fog_consts).yyyy)).w;
    r1.y = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r1.z = (sqrt((r1).yyyy)).z;
    r0.w = (fma((r0).wwww, (r1).zzzz, (scene.world.fog_consts).zzzz)).w;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (min((r0).wwww, vec4<f32>(1.0))).w;
    r1.y = (inverseSqrt((r1).yyyy)).y;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r3).xxyz)).yzw);
    r1.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.world.sun_fog).yyyy, (r1).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r2 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r2 = fma((r1).yyyy, (r2).xyzw, (scene.world.fog_color).xyzw);
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    o1.w = (fma(-((r0).wwww), (r2).wwww, vec4<f32>(1.0))).w;
    r3.w = (vec4<f32>(1.0)).w;
    let primary_vertex = ((r3).xyzw).xyz;
    o9.x = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o9.y = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o9.z = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o9.w = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r1).xxxx)))).w;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).xxxx) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    o4.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    o1 = vec4<f32>(((r3).xyzx).xyz, o1.w);
    o2 = (input.color).xyzw;
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    o3.w = (vec4<f32>(0.0)).w;
    o6 = (object.grid_lighting_coords_and_vis).xyzw;
    o0 = vec4<f32>(((r2).xyzx).xyz, o0.w);
    o5 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o5.zw);
    var result: SourceVaryings;
    result.position = o9;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.v8 = o8;
    result.primary = vec4<f32>(primary_vertex, o1.w);
    result.visibility = o6.w;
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
    r0.x = (vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0.y = (fma((input.v3).zzzz, (r0).xxxx, vec4<f32>(0.5))).y;
    let instruction_3 = ((r0).xxxx) * ((input.v3).xxyz);
    r0 = vec4<f32>(instruction_3.x, r0.y, instruction_3.z, instruction_3.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).yyyy)))).x;
    r0.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).yyyy) < (vec4<f32>(0.0))))).y;
    r0.y = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r0).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).y;
    r0.y = (vec4<f32>(bitcast<vec4<i32>>((r0).yyyy))).y;
    r0.y = (clamp((r0).yyyy, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r1 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((input.v8).zwzz).xy);
    r1 = vec4<f32>((fma((r1).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r1.zw);
    r1 = vec4<f32>((((r0).yyyy) * ((r1).xyxx)).xy, r1.zw);
    r2 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((input.v8).xyxx).xy);
    r1 = vec4<f32>(r1.xy, (fma((r2).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164))).zw);
    r1 = vec4<f32>((fma((r0).yyyy, (r1).zwzz, (r1).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * ((material.values[3]).wwww)).xy, r1.zw);
    r2 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v5).xyxx).xy);
    r1 = vec4<f32>(r1.xy, (fma((r2).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164))).zw);
    r1 = vec4<f32>((fma((material.values[3]).zzzz, (r1).zwzz, (r1).xyxx)).xy, r1.zw);
    let instruction_19 = fma((r1).xxxx, (input.v4).xxyz, (r0).xxzw);
    r1 = vec4<f32>(instruction_19.x, r1.y, instruction_19.z, instruction_19.w);
    r2 = vec4<f32>((((r0).wxzw) * ((input.v4).yzxy)).xyz, r2.w);
    r0 = vec4<f32>((fma((r0).zwxz, (input.v4).zxyz, -((r2).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((input.v4).wwww)).xyz, r0.w);
    r0 = vec4<f32>((fma((r1).yyyy, (r0).xyzx, (r1).xzwx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((input.v1).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((fma(-((input.v1).xyzx), (r0).wwww, (scene.world.sun_position).xyzx)).xyz, r2.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r3 = vec4<f32>((fma((r0).xyzx, -((r0).wwww), (r1).xyzx)).xyz, r3.w);
    r0.w = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r1).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (((r0).wwww) * (vec4<f32>(-9.279999732971191))).w;
    r0.w = (exp2((r0).wwww)).w;
    r1 = sample_material(scene.world.texture_mip_scale, image_3, image_3_sampler, ((input.v5).xyxx).xy);
    r1.y = (fma((r1).xxxx, vec4<f32>(-4.0), vec4<f32>(4.0))).y;
    r3 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r3).xyzx).xyz, probe_mip(surface_normal, ((r1).yyyy).x));
    r1.y = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).y;
    r1.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).yyyy)).y;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r3).xxyz)).yzw);
    r3 = fma((r1).xxxx, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    r0.w = (min((r0).wwww, (r3).yyyy)).w;
    r0.w = (fma((r3).xxxx, (r0).wwww, (r3).zzzz)).w;
    r2.w = ((-((r0).wwww)) + ((r3).wwww)).w;
    r3.x = (((material.values[4]).yyyy) * ((material.values[4]).yyyy)).x;
    r0.w = (clamp(fma((r3).xxxx, (r2).wwww, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1 = vec4<f32>(r1.x, (((r0).wwww) * ((r1).yyzw)).yzw);
    r1 = vec4<f32>(r1.x, (((r1).yyzw) * ((material.values[4]).xxxx)).yzw);
    r0.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((r2).xyzx)).xyz, r2.w);
    r0.w = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, ((scene.world.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r2.x = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, ((r2).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2.x = (log2((r2).xxxx)).x;
    r2.y = (((r0).wwww) * (vec4<f32>(-10.0))).y;
    r0.w = (((r0).wwww) * ((r0).wwww)).w;
    r2.y = (exp2((r2).yyyy)).y;
    r2.z = (fma(-((material.values[4]).yyyy), (material.values[4]).yyyy, vec4<f32>(1.0))).z;
    r2.y = (fma((r2).zzzz, (r2).yyyy, (r3).xxxx)).y;
    r2.z = (clamp(((r1).xxxx) + (vec4<f32>(0.5450000166893005)), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r1.x = (((r1).xxxx) * (vec4<f32>(13.0))).x;
    r1.x = (exp2((r1).xxxx)).x;
    r0.w = (fma((r0).wwww, (r2).zzzz, -((r2).zzzz))).w;
    r0.w = (((r0).wwww) + (vec4<f32>(1.0099999904632568))).w;
    r2.z = (clamp(vec4<f32>(dot(((scene.world.sun_position).xyzx).xyz, ((r0).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0.w = (((r2).zzzz) / ((r0).wwww)).w;
    r2.x = (((r2).xxxx) * ((r1).xxxx)).x;
    r1.x = (fma((r1).xxxx, vec4<f32>(0.125), vec4<f32>(0.25))).x;
    r2.x = (exp2((r2).xxxx)).x;
    r1.x = (((r1).xxxx) * ((r2).xxxx)).x;
    r0.w = (((r0).wwww) * ((r1).xxxx)).w;
    r0.w = (((r2).yyyy) * ((r0).wwww)).w;
    let instruction_75 = ((input.v6).wwww) * ((scene.world.sun_diffuse).xyxz);
    r2 = vec4<f32>(instruction_75.x, instruction_75.y, r2.z, instruction_75.w);
    r3 = vec4<f32>((((r0).wwww) * ((r2).xywx)).xyz, r3.w);
    r1 = vec4<f32>((fma((r1).yzwy, (input.v7).xyzx, (r3).xyzx)).xyz, r1.w);
    r0.w = (max(abs((r0).zzzz), abs((r0).yyyy))).w;
    r0.w = (max((r0).wwww, abs((r0).xxxx))).w;
    r0 = vec4<f32>((((r0).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) / ((r0).wwww)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + ((input.v6).xyzx)).xyz, r0.w);
    r0 = textureSample(model_lighting, model_lighting_sampler, ((r0).xyzx).xyz);
    r0 = vec4<f32>((((r0).xyzx) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r0.w);
    r0 = vec4<f32>((fma((r2).zzzz, (r2).xywx, (r0).xyzx)).xyz, r0.w);
    let instruction_87 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v5).xyxx).xy);
    r2 = instruction_87;
    surface_diffuse = instruction_87.rgb * instruction_87.rgb;
    r2 = vec4<f32>((((r2).xyzx) * ((input.v2).xyzx)).xyz, r2.w);
    let instruction_89 = ((r2).xyzx) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_89.x, instruction_89.y, instruction_89.z, r2.w);
    surface_diffuse = instruction_89.xyz;
    r0 = vec4<f32>((fma((r2).xyzx, (r0).xyzx, (r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
