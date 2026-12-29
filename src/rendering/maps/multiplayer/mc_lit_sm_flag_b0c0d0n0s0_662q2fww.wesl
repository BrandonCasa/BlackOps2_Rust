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
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
    @location(9) v9: vec4<f32>,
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
    r0 = vec4<f32>(((-((vec4<f32>(input.uv, 0.0, 1.0)).xyxx)) + (vec4<f32>(1.0, 1.0, 0.0, 0.0))).xy, r0.zw);
    r1 = ((r0).xyxy) * (vec4<f32>(3.623051881790161, 0.2533484697341919, 8.250306129455566, -1.4547516107559204));
    r0 = vec4<f32>((((r0).xyxx) * (vec4<f32>(19.577713012695312, 5.245832443237305, 0.0, 0.0))).xy, r0.zw);
    r0.x = (((r0).yyyy) + ((r0).xxxx)).x;
    r0 = vec4<f32>(r0.x, (((r1).yywy) + ((r1).xxzx)).yz, r0.w);
    r0.w = (((scene.world.game_time).wwww) + ((material.values[0]).yyyy)).w;
    r0.w = (((r0).wwww) * ((material.values[0]).xxxx)).w;
    r0 = vec4<f32>(r0.x, (fma((r0).wwww, vec4<f32>(0.0, 5.654866695404053, 9.42477798461914, 0.0), (r0).yyzy)).yz, r0.w);
    r0.x = (fma((r0).wwww, vec4<f32>(7.539822578430176), (r0).xxxx)).x;
    let angle9 = (r0).xxxx;
    r0.x = (sin(angle9)).x;
    r1.x = (cos(angle9)).x;
    let angle11 = (r0).yzyy;
    r2 = vec4<f32>((sin(angle11)).xy, r2.zw);
    r3 = vec4<f32>((cos(angle11)).xy, r3.zw);
    r0 = vec4<f32>(r0.x, (((r2).xxyx) * (vec4<f32>(0.0, 7.5, 3.0, 0.0))).yz, r0.w);
    r2 = ((r3).xxyy) * (vec4<f32>(27.172889709472656, 1.9001134634017944, 24.750919342041016, -4.364254474639893));
    r1 = vec4<f32>(r1.x, (((r2).zzwz) + ((r2).xxyx)).yz, r1.w);
    r1 = vec4<f32>((fma((r1).xxxx, vec4<f32>(33.28211212158203, 8.917915344238281, 0.0, 0.0), (r1).yzyy)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * ((input.color).wwww)).xy, r1.zw);
    r0.y = (((r0).zzzz) + ((r0).yyyy)).y;
    r0.x = (fma((r0).xxxx, vec4<f32>(1.7000000476837158), (r0).yyyy)).x;
    r0.x = (((r0).xxxx) * ((input.color).wwww)).x;
    r0 = vec4<f32>(r0.x, (((input.normal).xxyz) + ((input.normal).xxyz)).yzw);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>(r0.x, (select((r0).yyzw, (r3).xxyz, bitcast<vec4<u32>>((r2).xxyz) != vec4<u32>(0u))).yzw);
    r2 = vec4<f32>((fma((r0).xxxx, (r0).yzwy, (input.position).xyzx)).xyz, r2.w);
    r2.w = (vec4<f32>(1.0)).w;
    r3.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r3.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r3.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r3.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    let primary_vertex = ((r3).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o0.w = (vec4<f32>(dot(((r3).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    o1 = vec4<f32>(((input.color).xyzx).xyz, o1.w);
    o1.w = (vec4<f32>(1.0)).w;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    r0.x = (fma((scene.world.fog_consts).wwww, (r3).zzzz, (scene.world.fog_consts).xxxx)).x;
    r1.z = (min((r0).xxxx, vec4<f32>(64.0))).z;
    r1 = vec4<f32>((((r1).xyzx) * (vec4<f32>(0.02500000037252903, 0.02500000037252903, 1.4426950216293335, 0.0))).xyz, r1.w);
    r1.z = (exp2((r1).zzzz)).z;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).w;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r1).zzzz, bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r1.z = (((r3).zzzz) * ((scene.world.fog_consts).wwww)).z;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r1).zzzz)) < (vec4<f32>(9.999999747378752e-05))))).w;
    r1.z = (select((r1).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).z;
    r0.x = (((r0).xxxx) / ((r1).zzzz)).x;
    r1.z = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0.x = (select((r0).xxxx, (r1).zzzz, bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r1.z = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).z;
    r1.w = (sqrt((r1).zzzz)).w;
    r1.z = (inverseSqrt((r1).zzzz)).z;
    r2 = vec4<f32>((((r1).zzzz) * ((r3).xyzx)).xyz, r2.w);
    o7 = vec4<f32>(((r3).xyzx).xyz, o7.w);
    r1.z = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).z;
    r1.z = (clamp(fma((scene.world.sun_fog).yyyy, (r1).zzzz, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0.x = (fma((r0).xxxx, (r1).wwww, (scene.world.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r2 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r2 = fma((r1).zzzz, (r2).xyzw, (scene.world.fog_color).xyzw);
    o3.w = (fma(-((r0).xxxx), (r2).wwww, vec4<f32>(1.0))).w;
    o4 = vec4<f32>(((r2).xyzx).xyz, o4.w);
    r2 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r2 = vec4<f32>((select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r2.w);
    r3 = vec4<f32>((((r0).wyzw) * ((r2).yzxy)).xyz, r3.w);
    r3 = vec4<f32>((fma((r0).zwyz, (r2).zxyz, -((r3).xyzx))).xyz, r3.w);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).z;
    r0.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).zzzz) + -(bitcast<vec4<i32>>((r0).xxxx)))).x;
    r0.x = (vec4<f32>(bitcast<vec4<i32>>((r0).xxxx))).x;
    r3 = vec4<f32>((((r0).xxxx) * ((r3).xyzx)).xyz, r3.w);
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r3).xxyz)).yzw);
    r1 = vec4<f32>((fma((r1).xxxx, (r2).xyzx, (r1).yzwy)).xyz, r1.w);
    r0 = vec4<f32>(r0.x, (((r0).yyzw) + ((r1).xxyz)).yzw);
    r1.x = (vec4<f32>(dot(((r0).yzwy).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r1.y = (vec4<f32>(dot(((r0).yzwy).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r1.z = (vec4<f32>(dot(((r0).yzwy).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).y;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r1 = vec4<f32>((((r0).yyyy) * ((r1).xyzx)).xyz, r1.w);
    o3 = vec4<f32>(((r1).xyzx).xyz, o3.w);
    r3.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.y = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r0 = vec4<f32>(r0.x, (((r0).yyyy) * ((r3).xxyz)).yzw);
    r2 = vec4<f32>((((r0).zwyz) * ((r1).zxyz)).xyz, r2.w);
    r2 = vec4<f32>((fma((r1).yzxy, (r0).wyzw, -((r2).xyzx))).xyz, r2.w);
    o6 = vec4<f32>(((r0).yzwy).xyz, o6.w);
    o5 = vec4<f32>((((r0).xxxx) * ((r2).xyzx)).xyz, o5.w);
    o7.w = (vec4<f32>(0.5)).w;
    o8 = (object.grid_lighting_coords_and_vis).xyzw;
    r0 = vec4<f32>((((r1).yzyy) * ((r1).yzyy)).xy, r0.zw);
    r2.w = (fma((r1).xxxx, (r1).xxxx, -((r0).xxxx))).w;
    r2 = vec4<f32>((((r1).zyxz) * ((r1).xzyx)).xyz, r2.w);
    r0.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).x;
    r0.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).z;
    r1.w = (vec4<f32>(1.0)).w;
    r0.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r1).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r1).xyzw).xyzw))).x;
    r0.z = (((r0).zzzz) + ((r1).xxxx)).z;
    r0.z = (fma((object.reflection_lighting_sh0).wwww, (r0).yyyy, (r0).zzzz)).z;
    r1 = vec4<f32>((((r0).zzzz) * ((object.reflection_lighting_sh0).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((max((r1).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r1.w);
    r0.x = (((r0).xxxx) + ((r0).wwww)).x;
    r0.x = (fma((object.grid_lighting_sh0).wwww, (r0).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.grid_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o9 = vec4<f32>((((r0).xyzx) / ((r1).xyzx)).xyz, o9.w);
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
    result.primary = vec4<f32>(primary_vertex, o3.w);
    result.visibility = o8.w;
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
    r0 = vec4<f32>((((input.v2).xyxx) * ((material.values[2]).xyxx)).xy, r0.zw);
    r0 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((r0).xyxx).xy);
    r0 = vec4<f32>((fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r0.zw);
    r1 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v2).xyxx).xy);
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164))).zw);
    r0 = vec4<f32>((fma((material.values[2]).zzzz, (r0).xyxx, (r0).zwzz)).xy, r0.zw);
    let instruction_6 = fma((r0).xxxx, (input.v6).xxyz, (input.v3).xxyz);
    r0 = vec4<f32>(instruction_6.x, r0.y, instruction_6.z, instruction_6.w);
    r0 = vec4<f32>((fma((r0).yyyy, (input.v5).xyzx, (r0).xzwx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v7).xyzx).xyz, ((input.v7).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((input.v7).xyzx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r2 = vec4<f32>((fma((r0).xyzx, -((r0).wwww), (r1).xyzx)).xyz, r2.w);
    r0.w = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r1).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (((r0).wwww) * (vec4<f32>(-9.279999732971191))).w;
    r0.w = (exp2((r0).wwww)).w;
    r1 = sample_material(scene.world.texture_mip_scale, image_3, image_3_sampler, ((input.v2).xyxx).xy);
    r2.w = (fma((r1).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).w;
    r2 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r2).xyzx).xyz, probe_mip(surface_normal, ((r2).wwww).x));
    r2.w = (((r2).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r2.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).wwww)).w;
    r2 = vec4<f32>((((r2).wwww) * ((r2).xyzx)).xyz, r2.w);
    r3 = fma((r1).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    let instruction_27 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_27.x, instruction_27.y, instruction_27.z, r1.w);
    capture_reflectance(instruction_27.xyz);
    r0.w = (min((r0).wwww, (r3).yyyy)).w;
    r0.w = (fma((r3).xxxx, (r0).wwww, (r3).zzzz)).w;
    r1.w = ((-((r0).wwww)) + ((r3).wwww)).w;
    r1 = vec4<f32>((clamp(fma((r1).xyzx, (r1).wwww, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((r2).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[1]).yyyy)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v9).xyzx)).xyz, r1.w);
    r0.w = (max(abs((r0).zzzz), abs((r0).yyyy))).w;
    r0.w = (max((r0).wwww, abs((r0).xxxx))).w;
    r0 = vec4<f32>((((r0).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) / ((r0).wwww)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + ((input.v8).xyzx)).xyz, r0.w);
    r0 = textureSample(model_lighting, model_lighting_sampler, ((r0).xyzx).xyz);
    r0 = vec4<f32>((((r0).xyzx) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[1]).zzzz)).xyz, r0.w);
    let instruction_43 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r2 = instruction_43;
    surface_diffuse = instruction_43.rgb * instruction_43.rgb;
    r2 = ((r2).wxyz) * ((input.v1).wxyz);
    let instruction_45 = ((r2).yyzw) * ((r2).yyzw);
    r2 = vec4<f32>(r2.x, instruction_45.y, instruction_45.z, instruction_45.w);
    surface_diffuse = instruction_45.yzw;
    r0 = vec4<f32>((((r0).xyzx) * ((r2).yzwy)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), (r1).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((((r2).xxxx) * ((input.v4).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r2).xxxx, -((r1).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v3).wwww, (r0).xyzx, (r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (sqrt((r2).xxxx)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_specular_occlusion(material.values[1].x);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
