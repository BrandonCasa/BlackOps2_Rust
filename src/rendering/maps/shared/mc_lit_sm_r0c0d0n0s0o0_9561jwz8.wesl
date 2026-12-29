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
@group(2) @binding(10) var image_5: texture_2d<f32>;
@group(2) @binding(11) var image_5_sampler: sampler;
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
@group(2) @binding(12) var reflection_probe: texture_cube<f32>;
@group(2) @binding(13) var reflection_probe_sampler: sampler;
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
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    let primary_vertex = ((r1).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o0.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    o1 = (input.color).xyzw;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    r0.x = (fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r0.y = (((r1).zzzz) * ((scene.world.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r0.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).y;
    r0.z = (sqrt((r0).yyyy)).z;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r2 = vec4<f32>((((r0).yyyy) * ((r1).xyzx)).xyz, r2.w);
    o7 = vec4<f32>(((r1).xyzx).xyz, o7.w);
    r0.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r0.y = (clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (fma((r0).xxxx, (r0).zzzz, (scene.world.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r1 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = fma((r0).yyyy, (r1).xyzw, (scene.world.fog_color).xyzw);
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
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r1.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).yyyy) + -(bitcast<vec4<i32>>((r1).xxxx)))).x;
    r1.x = (vec4<f32>(bitcast<vec4<i32>>((r1).xxxx))).x;
    r1 = vec4<f32>(r1.x, (((input.tangent).xxyz) + ((input.tangent).xxyz)).yzw);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r1 = vec4<f32>(r1.x, (select((r1).yyzw, (r3).xxyz, bitcast<vec4<u32>>((r2).xxyz) != vec4<u32>(0u))).yzw);
    r2.x = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r1).yzwy).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r1.y = (inverseSqrt((r1).yyyy)).y;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r2).xxyz)).yzw);
    r2 = vec4<f32>((((r0).zxyz) * ((r1).zwyz)).xyz, r2.w);
    r2 = vec4<f32>((fma((r0).yzxy, (r1).wyzw, -((r2).xyzx))).xyz, r2.w);
    o6 = vec4<f32>(((r1).yzwy).xyz, o6.w);
    o5 = vec4<f32>((((r1).xxxx) * ((r2).xyzx)).xyz, o5.w);
    o7.w = (vec4<f32>(0.0)).w;
    o8 = (object.grid_lighting_coords_and_vis).xyzw;
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r2.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r2 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r2.w);
    r1.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).x;
    r1.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).z;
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
    o9 = vec4<f32>((((r1).xyzx) / ((r0).xyzx)).xyz, o9.w);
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
    var r4: vec4<f32>;
    var r5: vec4<f32>;
    r0 = vec4<f32>((((input.v2).xyxx) * ((material.values[0]).xyxx)).xy, r0.zw);
    r0 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((r0).xyxx).xy);
    r0 = vec4<f32>((fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r0.zw);
    r1 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v2).xyxx).xy);
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164))).zw);
    r0 = vec4<f32>((fma((material.values[0]).zzzz, (r0).xyxx, (r0).zwzz)).xy, r0.zw);
    let instruction_6 = fma((r0).xxxx, (input.v6).xxyz, (input.v3).xxyz);
    r0 = vec4<f32>(instruction_6.x, r0.y, instruction_6.z, instruction_6.w);
    r0 = vec4<f32>((fma((r0).yyyy, (input.v5).xyzx, (r0).xzwx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0.w = (max(abs((r0).zzzz), abs((r0).yyyy))).w;
    r0.w = (max((r0).wwww, abs((r0).xxxx))).w;
    r1 = vec4<f32>((((r0).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) / ((r0).wwww)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) + ((input.v8).xyzx)).xyz, r1.w);
    r1 = textureSample(model_lighting, model_lighting_sampler, ((r1).xyzx).xyz);
    r1 = vec4<f32>((((r1).xyzx) * ((r1).xyzx)).xyz, r1.w);
    let instruction_18 = sample_material(scene.world.texture_mip_scale, image_4, image_4_sampler, ((input.v2).xyxx).xy);
    r2 = instruction_18;
    capture_specular_occlusion(instruction_18.r);
    r1 = vec4<f32>((((r1).xyzx) * ((r2).xxxx)).xyz, r1.w);
    let instruction_20 = ((input.v2).xxxy) + (vec4<f32>(-0.5, 0.0, 0.0, -0.5));
    r2 = vec4<f32>(instruction_20.x, r2.y, r2.z, instruction_20.w);
    let instruction_21 = fma((r2).xxxw, (vec4<f32>(0.0)).zzzz, (vec4<f32>(0.0)).xxxy);
    r2 = vec4<f32>(instruction_21.x, r2.y, r2.z, instruction_21.w);
    let instruction_22 = ((r2).xxxw) + (vec4<f32>(0.5, 0.0, 0.0, 0.5));
    r2 = vec4<f32>(instruction_22.x, r2.y, r2.z, instruction_22.w);
    r3 = sample_material(scene.world.texture_mip_scale, image_5, image_5_sampler, ((r2).xwxx).xy);
    let instruction_24 = ((r2).zzzz) + ((r3).xxyz);
    r2 = vec4<f32>(instruction_24.x, r2.y, instruction_24.z, instruction_24.w);
    r0.w = (((r3).wwww) + (vec4<f32>(-0.5))).w;
    let instruction_26 = clamp(((r2).xxzw) + (vec4<f32>(-0.5, 0.0, -0.5, -0.5)), vec4<f32>(0.0), vec4<f32>(1.0));
    r2 = vec4<f32>(instruction_26.x, r2.y, instruction_26.z, instruction_26.w);
    let instruction_27 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r3 = instruction_27;
    surface_diffuse = instruction_27.rgb * instruction_27.rgb;
    r4 = vec4<f32>(((-((r2).xzwx)) + ((r3).xyzx)).xyz, r4.w);
    let instruction_29 = fma((r3).wwww, (r4).xxyz, (r2).xxzw);
    r2 = vec4<f32>(instruction_29.x, r2.y, instruction_29.z, instruction_29.w);
    let instruction_30 = (-((r3).xxyz)) + ((r2).xxzw);
    r2 = vec4<f32>(instruction_30.x, r2.y, instruction_30.z, instruction_30.w);
    let instruction_31 = fma((vec4<f32>(0.0)).wwww, (r2).xxzw, (r3).xxyz);
    r2 = vec4<f32>(instruction_31.x, r2.y, instruction_31.z, instruction_31.w);
    let instruction_32 = ((r2).xxzw) * ((input.v1).xxyz);
    r2 = vec4<f32>(instruction_32.x, r2.y, instruction_32.z, instruction_32.w);
    let instruction_33 = ((r2).xxzw) * ((r2).xxzw);
    r2 = vec4<f32>(instruction_33.x, r2.y, instruction_33.z, instruction_33.w);
    surface_diffuse = instruction_33.xzw;
    r1 = vec4<f32>((((r1).xyzx) * ((r2).xzwx)).xyz, r1.w);
    r4 = sample_material(scene.world.texture_mip_scale, image_3, image_3_sampler, ((input.v2).xyxx).xy);
    let instruction_36 = clamp(((r0).wwww) + ((r4).xxyz), vec4<f32>(0.0), vec4<f32>(1.0));
    r2 = vec4<f32>(instruction_36.x, r2.y, instruction_36.z, instruction_36.w);
    r3 = vec4<f32>(((-((r2).xzwx)) + ((r4).xyzx)).xyz, r3.w);
    let instruction_38 = fma((r3).wwww, (r3).xxyz, (r2).xxzw);
    r2 = vec4<f32>(instruction_38.x, r2.y, instruction_38.z, instruction_38.w);
    let instruction_39 = (-((r4).xxyz)) + ((r2).xxzw);
    r2 = vec4<f32>(instruction_39.x, r2.y, instruction_39.z, instruction_39.w);
    let instruction_40 = fma((vec4<f32>(0.0)).wwww, (r2).xxzw, (r4).xxyz);
    r2 = vec4<f32>(instruction_40.x, r2.y, instruction_40.z, instruction_40.w);
    let instruction_41 = ((r2).xxzw) * ((r2).xxzw);
    r2 = vec4<f32>(instruction_41.x, r2.y, instruction_41.z, instruction_41.w);
    capture_reflectance(instruction_41.xzw);
    r0.w = (vec4<f32>(dot(((input.v7).xyzx).xyz, ((input.v7).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((input.v7).xyzx)).xyz, r3.w);
    r0.w = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r3).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (((r0).wwww) * (vec4<f32>(-9.279999732971191))).w;
    r0.w = (exp2((r0).wwww)).w;
    r5 = fma((r4).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    r1.w = (fma((r4).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).w;
    r0.w = (min((r0).wwww, (r5).yyyy)).w;
    r0.w = (fma((r5).xxxx, (r0).wwww, (r5).zzzz)).w;
    r3.w = ((-((r0).wwww)) + ((r5).wwww)).w;
    let instruction_53 = clamp(fma((r2).xxzw, (r3).wwww, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0));
    r2 = vec4<f32>(instruction_53.x, r2.y, instruction_53.z, instruction_53.w);
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r0 = vec4<f32>((fma((r0).xyzx, -((r0).wwww), (r3).xyzx)).xyz, r0.w);
    r0 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r0).xyzx).xyz, probe_mip(surface_normal, ((r1).wwww).x));
    r0.w = (((r0).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r2).xzwx) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r2).yyyy) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((input.v9).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r1).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v4).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v3).wwww, (r0).xyzx, (input.v4).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
