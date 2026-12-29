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
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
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
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    var r5: vec4<f32>;
    var r6: vec4<f32>;
    r0 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = vec4<f32>(((-((vec4<f32>(input.uv, 0.0, 1.0)).xyxx)) + (vec4<f32>(1.0, 1.0, 0.0, 0.0))).xy, r1.zw);
    r2 = ((r1).xyxy) * (vec4<f32>(3.623051881790161, 0.2533484697341919, 8.250306129455566, -1.4547516107559204));
    r1 = vec4<f32>((((r1).xyxx) * (vec4<f32>(19.577713012695312, 5.245832443237305, 0.0, 0.0))).xy, r1.zw);
    r1.x = (((r1).yyyy) + ((r1).xxxx)).x;
    r1 = vec4<f32>(r1.x, (((r2).yywy) + ((r2).xxzx)).yz, r1.w);
    r1.w = (((scene.world.game_time).wwww) + ((material.values[1]).xxxx)).w;
    r1.w = (((r1).wwww) * ((material.values[0]).wwww)).w;
    r1 = vec4<f32>(r1.x, (fma((r1).wwww, vec4<f32>(0.0, 5.654866695404053, 9.42477798461914, 0.0), (r1).yyzy)).yz, r1.w);
    r1.x = (fma((r1).wwww, vec4<f32>(7.539822578430176), (r1).xxxx)).x;
    let angle10 = (r1).xxxx;
    r1.x = (sin(angle10)).x;
    r2.x = (cos(angle10)).x;
    let angle12 = (r1).yzyy;
    r3 = vec4<f32>((sin(angle12)).xy, r3.zw);
    r4 = vec4<f32>((cos(angle12)).xy, r4.zw);
    r1 = vec4<f32>(r1.x, (((r3).xxyx) * (vec4<f32>(0.0, 7.5, 3.0, 0.0))).yz, r1.w);
    r3 = ((r4).xxyy) * (vec4<f32>(27.172889709472656, 1.9001134634017944, 24.750919342041016, -4.364254474639893));
    r2 = vec4<f32>(r2.x, (((r3).zzwz) + ((r3).xxyx)).yz, r2.w);
    r2 = vec4<f32>((fma((r2).xxxx, vec4<f32>(33.28211212158203, 8.917915344238281, 0.0, 0.0), (r2).yzyy)).xy, r2.zw);
    r2 = vec4<f32>((((r2).xyxx) * ((input.color).wwww)).xy, r2.zw);
    r2 = vec4<f32>((((r2).xyxx) * (vec4<f32>(0.02500000037252903, 0.02500000037252903, 0.0, 0.0))).xy, r2.zw);
    r1.y = (((r1).zzzz) + ((r1).yyyy)).y;
    r1.x = (fma((r1).xxxx, vec4<f32>(1.7000000476837158), (r1).yyyy)).x;
    r1.x = (((r1).xxxx) * ((input.color).wwww)).x;
    r1 = vec4<f32>(r1.x, (((input.normal).xxyz) + ((input.normal).xxyz)).yzw);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>(r1.x, (select((r1).yyzw, (r4).xxyz, bitcast<vec4<u32>>((r3).xxyz) != vec4<u32>(0u))).yzw);
    r3.x = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.y = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r1.y = (inverseSqrt((r1).yyyy)).y;
    r4 = vec4<f32>((((r1).yyyy) * ((r3).xyzx)).xyz, r4.w);
    r5 = vec4<f32>(((input.position).xyzx).xyz, r5.w);
    r5.w = (vec4<f32>(1.0)).w;
    r6.x = (vec4<f32>(dot(((r5).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r6.y = (vec4<f32>(dot(((r5).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r6.z = (vec4<f32>(dot(((r5).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r5 = vec4<f32>((fma((r1).xxxx, (r4).xyzx, (r6).xyzx)).xyz, r5.w);
    r1.x = (vec4<f32>(dot(((r5).xyzx).xyz, ((r5).xyzx).xyz))).x;
    r1.z = (inverseSqrt((r1).xxxx)).z;
    r1.x = (sqrt((r1).xxxx)).x;
    r6 = vec4<f32>((((r1).zzzz) * ((r5).xyzx)).xyz, r6.w);
    r1.z = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r6).xyzx).xyz))).z;
    r1.z = (clamp(fma((scene.world.sun_fog).yyyy, (r1).zzzz, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0 = fma((r1).zzzz, (r0).xyzw, (scene.world.fog_color).xyzw);
    o0 = vec4<f32>(((r0).xyzx).xyz, o0.w);
    r0.x = (fma((scene.world.fog_consts).wwww, (r5).zzzz, (scene.world.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r0.y = (((r5).zzzz) * ((scene.world.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r0.x = (fma((r0).xxxx, (r1).xxxx, (scene.world.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    o1.w = (fma(-((r0).xxxx), (r0).wwww, vec4<f32>(1.0))).w;
    o1 = vec4<f32>(((r5).xyzx).xyz, o1.w);
    o2 = (input.color).xyzw;
    r0 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r0.w);
    let instruction_70 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xxyz) >= (vec4<f32>(0.5, 0.0, 0.5, 0.5))));
    r1 = vec4<f32>(instruction_70.x, r1.y, instruction_70.z, instruction_70.w);
    r6 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r6.w);
    r0 = vec4<f32>((select((r0).xyzx, (r6).xyzx, bitcast<vec4<u32>>((r1).xzwx) != vec4<u32>(0u))).xyz, r0.w);
    r6.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r6.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r6.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r6).xyzx).xyz, ((r6).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r6).xyzx)).xyz, r0.w);
    let instruction_79 = ((r0).yyzx) * ((r4).zzxy);
    r1 = vec4<f32>(instruction_79.x, r1.y, instruction_79.z, instruction_79.w);
    let instruction_80 = fma((r4).yyzx, (r0).zzxy, -((r1).xxzw));
    r1 = vec4<f32>(instruction_80.x, r1.y, instruction_80.z, instruction_80.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r2.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).z;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).zzzz) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    r0.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    let instruction_85 = ((r0).wwww) * ((r1).xxzw);
    r1 = vec4<f32>(instruction_85.x, r1.y, instruction_85.z, instruction_85.w);
    let instruction_86 = ((r1).xxzw) * ((r2).yyyy);
    r1 = vec4<f32>(instruction_86.x, r1.y, instruction_86.z, instruction_86.w);
    let instruction_87 = fma((r2).xxxx, (r0).xxyz, (r1).xxzw);
    r1 = vec4<f32>(instruction_87.x, r1.y, instruction_87.z, instruction_87.w);
    o4 = vec4<f32>(((r0).xyzx).xyz, o4.w);
    r0 = vec4<f32>((fma((r3).xyzx, (r1).yyyy, (r1).xzwx)).xyz, r0.w);
    r1.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    o3 = vec4<f32>((((r0).xyzx) * ((r1).xxxx)).xyz, o3.w);
    o3.w = (vec4<f32>(0.0)).w;
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).wwww)))).x;
    r0.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).wwww) < (vec4<f32>(0.0))))).y;
    r0.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r0).yyyy) + -(bitcast<vec4<i32>>((r0).xxxx)))).x;
    o4.w = (vec4<f32>(bitcast<vec4<i32>>((r0).xxxx))).w;
    o5 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o5.zw);
    o6 = (object.grid_lighting_coords_and_vis).xyzw;
    r0 = vec4<f32>((((r4).yzyy) * ((r4).yzyy)).xy, r0.zw);
    r1.w = (fma((r4).xxxx, (r4).xxxx, -((r0).xxxx))).w;
    r1 = vec4<f32>((((r4).zyxz) * ((r4).xzyx)).xyz, r1.w);
    r0.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r1).xyzw).xyzw))).x;
    r0.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r1).xyzw).xyzw))).z;
    r4.w = (vec4<f32>(1.0)).w;
    r0.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r4).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r4).xyzw).xyzw))).x;
    r0.z = (((r0).zzzz) + ((r1).xxxx)).z;
    r0.z = (fma((object.reflection_lighting_sh0).wwww, (r0).yyyy, (r0).zzzz)).z;
    r1 = vec4<f32>((((r0).zzzz) * ((object.reflection_lighting_sh0).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((max((r1).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r1.w);
    r0.x = (((r0).xxxx) + ((r0).wwww)).x;
    r0.x = (fma((object.grid_lighting_sh0).wwww, (r0).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.grid_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o7 = vec4<f32>((((r0).xyzx) / ((r1).xyzx)).xyz, o7.w);
    r5.w = (vec4<f32>(1.0)).w;
    let primary_vertex = ((r5).xyzw).xyz;
    o8.x = (vec4<f32>(dot(((r5).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o8.y = (vec4<f32>(dot(((r5).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o8.z = (vec4<f32>(dot(((r5).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o8.w = (vec4<f32>(dot(((r5).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o8;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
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
    let instruction_2 = ((r0).xxxx) * ((input.v3).xyzx);
    r0 = vec4<f32>(instruction_2.x, instruction_2.y, instruction_2.z, r0.w);
    surface_normal = instruction_2.xyz;
    r1 = vec4<f32>((((r0).zxyz) * ((input.v4).yzxy)).xyz, r1.w);
    r1 = vec4<f32>((fma((r0).yzxy, (input.v4).zxyz, -((r1).xyzx))).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v4).wwww)).xyz, r1.w);
    r2 = vec4<f32>((((input.v5).xyxx) * ((material.values[2]).yzyy)).xy, r2.zw);
    r2 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((r2).xyxx).xy);
    r2 = vec4<f32>((fma((r2).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r2.zw);
    r3 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v5).xyxx).xy);
    r2 = vec4<f32>(r2.xy, (fma((r3).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164))).zw);
    r2 = vec4<f32>((fma((material.values[2]).xxxx, (r2).xyxx, (r2).zwzz)).xy, r2.zw);
    r0 = vec4<f32>((fma((r2).xxxx, (input.v4).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r2).yyyy, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    let instruction_16 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r0.w);
    surface_normal = instruction_16.xyz;
    r0.w = (max(abs((r0).zzzz), abs((r0).yyyy))).w;
    r0.w = (max((r0).wwww, abs((r0).xxxx))).w;
    r1 = vec4<f32>((((r0).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r1.w);
    r0.x = (clamp(vec4<f32>(dot(((scene.world.sun_position).xyzx).xyz, ((r0).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0 = vec4<f32>(r0.x, (((r1).xxyz) / ((r0).wwww)).yzw);
    r0 = vec4<f32>(r0.x, (((r0).yyzw) + ((input.v6).xxyz)).yzw);
    r1 = textureSample(model_lighting, model_lighting_sampler, ((r0).yzwy).xyz);
    r0 = vec4<f32>(r0.x, (((r1).xxyz) * ((r1).xxyz)).yzw);
    r0 = vec4<f32>(r0.x, (((r0).yyzw) * (vec4<f32>(0.0, 32.0, 32.0, 32.0))).yzw);
    r1 = vec4<f32>((((input.v6).wwww) * ((scene.world.sun_diffuse).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((r0).xxxx, (r1).xyzx, (r0).yzwy)).xyz, r0.w);
    let instruction_28 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v5).xyxx).xy);
    r1 = instruction_28;
    surface_diffuse = instruction_28.rgb * instruction_28.rgb;
    r1 = vec4<f32>((((r1).xyzx) * ((input.v2).xyzx)).xyz, r1.w);
    let instruction_30 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r1.w);
    surface_diffuse = instruction_30.xyz;
    r0 = vec4<f32>((fma((r1).xyzx, (r0).xyzx, -((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
