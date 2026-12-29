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
@group(2) @binding(8) var image_4: texture_2d<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
@group(2) @binding(10) var reflection_probe: texture_cube<f32>;
@group(2) @binding(11) var reflection_probe_sampler: sampler;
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
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    r0 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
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
    r1.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.world.sun_fog).yyyy, (r1).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = fma((r1).yyyy, (r0).xyzw, (scene.world.fog_color).xyzw);
    o0 = vec4<f32>(((r0).xyzx).xyz, o0.w);
    r0.x = (fma((scene.world.fog_consts).wwww, (r2).zzzz, (scene.world.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r0.y = (((r2).zzzz) * ((scene.world.fog_consts).wwww)).y;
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
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>((select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r3.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.x = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    o3 = vec4<f32>((((r1).xxxx) * ((r3).xyzx)).xyz, o3.w);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r1).xxxx)))).y;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).xxxx) + -(bitcast<vec4<i32>>((r1).yyyy)))).x;
    o3.w = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).w;
    o4 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o4.zw);
    o5 = (object.grid_lighting_coords_and_vis).xyzw;
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r1.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r1.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r1).zzzz) + ((r0).xxxx)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    r0.w = (((r1).xxxx) + ((r1).wwww)).w;
    r0.w = (fma((object.grid_lighting_sh0).wwww, (r1).yyyy, (r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((object.grid_lighting_sh0).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((max((r1).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r1.w);
    o6 = vec4<f32>((((r1).xyzx) / ((r0).xyzx)).xyz, o6.w);
    let primary_vertex = ((r2).xyzw).xyz;
    o7.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o7.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o7.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o7.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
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
    result.visibility = o5.w;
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v4).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    r1.x = (((r0).wwww) + (vec4<f32>(-0.501960813999176))).x;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    if bitcast<vec4<u32>>((r1).xxxx).x != 0u { discard; }
    r1.x = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    r1 = vec4<f32>(r1.x, (fma(-((input.v1).xxyz), (r1).xxxx, (scene.world.sun_position).xxyz)).yzw);
    r2 = vec4<f32>((((r1).xxxx) * ((input.v1).xyzx)).xyz, r2.w);
    r1.x = (vec4<f32>(dot(((r1).yzwy).xyz, ((r1).yzwy).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    r1 = vec4<f32>((((r1).xxxx) * ((r1).yzwy)).xyz, r1.w);
    r1.w = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r3 = vec4<f32>((((r1).wwww) * ((input.v2).xyzx)).xyz, r3.w);
    r4 = vec4<f32>((((r3).zxyz) * ((input.v3).yzxy)).xyz, r4.w);
    r4 = vec4<f32>((fma((r3).yzxy, (input.v3).zxyz, -((r4).xyzx))).xyz, r4.w);
    r4 = vec4<f32>((((r4).xyzx) * ((input.v3).wwww)).xyz, r4.w);
    r5 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v4).xyxx).xy);
    r5 = vec4<f32>((fma((r5).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r5.zw);
    r3 = vec4<f32>((fma((r5).xxxx, (input.v3).xyzx, (r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((fma((r5).yyyy, (r4).xyzx, (r3).xyzx)).xyz, r3.w);
    r1.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r3 = vec4<f32>((((r1).wwww) * ((r3).xyzx)).xyz, r3.w);
    r1.w = (clamp(vec4<f32>(dot(((r3).xyzx).xyz, ((r1).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1.x = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, ((scene.world.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1.y = (log2((r1).wwww)).y;
    r4 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((input.v4).xyxx).xy);
    r1.z = (((r4).xxxx) * ((material.values[1]).yyyy)).z;
    r1.w = (clamp(fma((r4).xxxx, (material.values[1]).yyyy, vec4<f32>(0.5450000166893005)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r2.w = (((r1).zzzz) * (vec4<f32>(13.0))).w;
    r2.w = (exp2((r2).wwww)).w;
    r1.y = (((r1).yyyy) * ((r2).wwww)).y;
    r2.w = (fma((r2).wwww, vec4<f32>(0.125), vec4<f32>(0.25))).w;
    r1.y = (exp2((r1).yyyy)).y;
    r1.y = (((r1).yyyy) * ((r2).wwww)).y;
    r2.w = (((r1).xxxx) * ((r1).xxxx)).w;
    r1.x = (((r1).xxxx) * (vec4<f32>(-10.0))).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.w = (fma((r2).wwww, (r1).wwww, -((r1).wwww))).w;
    r1.w = (((r1).wwww) + (vec4<f32>(1.0099999904632568))).w;
    r2.w = (clamp(vec4<f32>(dot(((scene.world.sun_position).xyzx).xyz, ((r3).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1.w = (((r2).wwww) / ((r1).wwww)).w;
    r1.y = (((r1).wwww) * ((r1).yyyy)).y;
    r4 = sample_material(scene.world.texture_mip_scale, image_4, image_4_sampler, ((input.v4).xyxx).xy);
    r4 = vec4<f32>((((r4).xyzx) * ((material.values[0]).wwww)).xyz, r4.w);
    r5 = vec4<f32>((fma(-((r4).xyzx), (r4).xyzx, vec4<f32>(1.0, 1.0, 1.0, 0.0))).xyz, r5.w);
    let instruction_46 = ((r4).xyzx) * ((r4).xyzx);
    r4 = vec4<f32>(instruction_46.x, instruction_46.y, instruction_46.z, r4.w);
    capture_reflectance(instruction_46.xyz);
    r5 = vec4<f32>((fma((r5).xyzx, (r1).xxxx, (r4).xyzx)).xyz, r5.w);
    let instruction_48 = ((r1).yyyy) * ((r5).xyxz);
    r1 = vec4<f32>(instruction_48.x, instruction_48.y, r1.z, instruction_48.w);
    let instruction_49 = ((r1).xyxw) * ((material.values[0]).yyyy);
    r1 = vec4<f32>(instruction_49.x, instruction_49.y, r1.z, instruction_49.w);
    r5 = vec4<f32>((((input.v5).wwww) * ((scene.world.sun_diffuse).xyzx)).xyz, r5.w);
    let instruction_51 = ((r1).xyxw) * ((r5).xyxz);
    r1 = vec4<f32>(instruction_51.x, instruction_51.y, r1.z, instruction_51.w);
    r3.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r3.w = (((r3).wwww) + ((r3).wwww)).w;
    surface_normal = ((r3).xyzx).xyz;
    r6 = vec4<f32>((fma((r3).xyzx, -((r3).wwww), (r2).xyzx)).xyz, r6.w);
    r2.x = (clamp(vec4<f32>(dot(((r3).xyzx).xyz, (-((r2).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2.x = (((r2).xxxx) * (vec4<f32>(-9.279999732971191))).x;
    r2.x = (exp2((r2).xxxx)).x;
    r2.y = (fma((r1).zzzz, vec4<f32>(-4.0), vec4<f32>(4.0))).y;
    r7 = fma((r1).zzzz, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    r6 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r6).xyzx).xyz, probe_mip(surface_normal, ((r2).yyyy).x));
    r1.z = (((r6).wwww) + (vec4<f32>(9.999999974752427e-07))).z;
    r1.z = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).zzzz)).z;
    r6 = vec4<f32>((((r1).zzzz) * ((r6).xyzx)).xyz, r6.w);
    r1.z = (min((r2).xxxx, (r7).yyyy)).z;
    r1.z = (fma((r7).xxxx, (r1).zzzz, (r7).zzzz)).z;
    r2.x = ((-((r1).zzzz)) + ((r7).wwww)).x;
    r2 = vec4<f32>((clamp(fma((r4).xyzx, (r2).xxxx, (r1).zzzz), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * ((r6).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * ((material.values[0]).xxxx)).xyz, r2.w);
    r1 = vec4<f32>((fma((r2).xyzx, (input.v6).xyzx, (r1).xywx)).xyz, r1.w);
    r1.w = (max(abs((r3).zzzz), abs((r3).yyyy))).w;
    r1.w = (max((r1).wwww, abs((r3).xxxx))).w;
    r2 = vec4<f32>((((r3).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) / ((r1).wwww)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) + ((input.v5).xyzx)).xyz, r2.w);
    r3 = textureSample(model_lighting, model_lighting_sampler, ((r2).xyzx).xyz);
    r2 = vec4<f32>((((r3).xyzx) * ((r3).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r2.w);
    r2 = vec4<f32>((fma((r2).wwww, (r5).xyzx, (r2).xyzx)).xyz, r2.w);
    let instruction_80 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_80.x, instruction_80.y, instruction_80.z, r0.w);
    surface_diffuse = instruction_80.xyz;
    o0.w = ((r0).wwww).w;
    r0 = vec4<f32>((fma((r0).xyzx, (r2).xyzx, (r1).xyzx)).xyz, r0.w);
    r1 = sample_material(scene.world.texture_mip_scale, image_3, image_3_sampler, ((input.v4).xyxx).xy);
    r1 = ((r1).xyzw) * ((material.values[1]).xxxx);
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[0]).zzzz)).xyz, r1.w);
    capture_emission(((r1).xyzx).xyz * ((r1).xyzx).xyz);
    r0 = vec4<f32>((fma((r1).xyzx, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
