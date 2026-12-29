struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) light: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var image_2: texture_2d<f32>;
@group(2) @binding(5) var image_2_sampler: sampler;
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
@group(2) @binding(6) var reflection_probe: texture_cube<f32>;
@group(2) @binding(7) var reflection_probe_sampler: sampler;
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
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r2.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r2).xyzx)).xyz, r0.w);
    r2 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r2.w);
    r3 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r3.zw);
    r2.w = (fma((r0).xxxx, (r0).xxxx, -((r3).xxxx))).w;
    r1.w = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).w;
    r2.x = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r2.y = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).y;
    r0.w = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.w = (((r2).xxxx) + ((r0).wwww)).w;
    r0.w = (fma((object.reflection_lighting_sh0).wwww, (r3).yyyy, (r0).wwww)).w;
    let instruction_31 = ((r0).wwww) * ((object.reflection_lighting_sh0).xxyz);
    r2 = vec4<f32>(instruction_31.x, r2.y, instruction_31.z, instruction_31.w);
    let instruction_32 = max((r2).xxzw, vec4<f32>(0.10000000149011612, 0.0, 0.10000000149011612, 0.10000000149011612));
    r2 = vec4<f32>(instruction_32.x, r2.y, instruction_32.z, instruction_32.w);
    r0.w = (((r1).wwww) + ((r2).yyyy)).w;
    r0.w = (fma((object.grid_lighting_sh0).wwww, (r3).yyyy, (r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((object.grid_lighting_sh0).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((max((r3).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r3.w);
    r4 = vec4<f32>((((input.light).xyzx) * ((input.light).xyzx)).xyz, r4.w);
    r4 = vec4<f32>((((r4).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r4.w);
    r3 = vec4<f32>((((r4).xyzx) / ((r3).xyzx)).xyz, r3.w);
    o9 = vec4<f32>((((r4).xyzx) / ((r2).xzwx)).xyz, o9.w);
    o2 = vec4<f32>(o2.xy, ((r3).xxxy).zw);
    o9.w = ((r3).zzzz).w;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    r0.w = (fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx)).w;
    r1.w = (min((r0).wwww, vec4<f32>(64.0))).w;
    r1.w = (((r1).wwww) * (vec4<f32>(1.4426950216293335))).w;
    r1.w = (exp2((r1).wwww)).w;
    r2.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).wwww) < (vec4<f32>(0.0))))).x;
    r0.w = (((r0).wwww) + (vec4<f32>(1.0))).w;
    r0.w = (select((r0).wwww, (r1).wwww, bitcast<vec4<u32>>((r2).xxxx) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) + (-((scene.world.fog_consts2).xxxx))).w;
    r1.w = (((r1).zzzz) * ((scene.world.fog_consts).wwww)).w;
    r2.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r1).wwww)) < (vec4<f32>(9.999999747378752e-05))))).x;
    r1.w = (select((r1).wwww, vec4<f32>(1.0), bitcast<vec4<u32>>((r2).xxxx) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) / ((r1).wwww)).w;
    r1.w = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = (select((r0).wwww, (r1).wwww, bitcast<vec4<u32>>((r2).xxxx) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) * ((scene.world.fog_consts).yyyy)).w;
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r2.x = (sqrt((r1).wwww)).x;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r2 = vec4<f32>(r2.x, (((r1).wwww) * ((r1).xxyz)).yzw);
    o7 = vec4<f32>(((r1).xyzx).xyz, o7.w);
    r1.x = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).yzwy).xyz))).x;
    r1.x = (clamp(fma((scene.world.sun_fog).yyyy, (r1).xxxx, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.w = (fma((r0).wwww, (r2).xxxx, (scene.world.fog_consts).zzzz)).w;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (min((r0).wwww, vec4<f32>(1.0))).w;
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    r2 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = fma((r1).xxxx, (r2).xyzw, (scene.world.fog_color).xyzw);
    o3.w = (fma(-((r0).wwww), (r1).wwww, vec4<f32>(1.0))).w;
    o4 = vec4<f32>(((r1).xyzx).xyz, o4.w);
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r1 = vec4<f32>((select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r2.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r2).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((((r0).zxyz) * ((r1).yzxy)).xyz, r2.w);
    r0 = vec4<f32>((fma((r0).yzxy, (r1).zxyz, -((r2).xyzx))).xyz, r0.w);
    o6 = vec4<f32>(((r1).xyzx).xyz, o6.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).x;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).xxxx) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    r0.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    o5 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, o5.w);
    o7.w = (vec4<f32>(0.0)).w;
    o8 = vec4<f32>(((object.grid_lighting_coords_and_vis).xyzx).xyz, o8.w);
    o8.w = ((input.light).wwww).w;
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
    r0 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v2).xyxx).xy);
    r0 = vec4<f32>((fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r0.zw);
    let instruction_2 = fma((r0).xxxx, (input.v6).xxyz, (input.v3).xxyz);
    r0 = vec4<f32>(instruction_2.x, r0.y, instruction_2.z, instruction_2.w);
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
    r1 = sample_material(scene.world.texture_mip_scale, image_2, image_2_sampler, ((input.v2).xyxx).xy);
    r2.w = (fma((r1).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).w;
    r2 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r2).xyzx).xyz, probe_mip(surface_normal, ((r2).wwww).x));
    r2.w = (((r2).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r2.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).wwww)).w;
    r2 = vec4<f32>((((r2).wwww) * ((r2).xyzx)).xyz, r2.w);
    r3 = fma((r1).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    let instruction_23 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, r1.w);
    capture_reflectance(instruction_23.xyz);
    r0.w = (min((r0).wwww, (r3).yyyy)).w;
    r0.w = (fma((r3).xxxx, (r0).wwww, (r3).zzzz)).w;
    r1.w = ((-((r0).wwww)) + ((r3).wwww)).w;
    r1 = vec4<f32>((clamp(fma((r1).xyzx, (r1).wwww, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((r2).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[0]).yyyy)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v9).xyzx)).xyz, r1.w);
    r0.w = (max(abs((r0).zzzz), abs((r0).yyyy))).w;
    r0.w = (max((r0).wwww, abs((r0).xxxx))).w;
    r0 = vec4<f32>((((r0).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) / ((r0).wwww)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + ((input.v8).xyzx)).xyz, r0.w);
    r0 = textureSample(model_lighting, model_lighting_sampler, ((r0).xyzx).xyz);
    r0 = vec4<f32>((((r0).xyzx) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[0]).zzzz)).xyz, r0.w);
    r2 = vec4<f32>(((input.v2).zwzz).xy, r2.zw);
    r2.z = ((input.v9).wwww).z;
    r0 = vec4<f32>((((r0).xyzx) * ((r2).xyzx)).xyz, r0.w);
    let instruction_42 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r2 = instruction_42;
    surface_diffuse = instruction_42.rgb * instruction_42.rgb;
    r2 = vec4<f32>((((r2).xyzx) * ((input.v1).xyzx)).xyz, r2.w);
    let instruction_44 = ((r2).xyzx) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r2.w);
    surface_diffuse = instruction_44.xyz;
    r0 = vec4<f32>((((r0).xyzx) * ((r2).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), (r1).xyzx)).xyz, r0.w);
    r0.w = (fma((input.v1).wwww, vec4<f32>(0.9980000257492065), vec4<f32>(0.0010000000474974513))).w;
    r1.x = (log2((r0).wwww)).x;
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    r1.x = (((r1).xxxx) * ((material.values[1]).yyyy)).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.x = (-((r1).xxxx)).x;
    r1.z = (log2((r0).wwww)).z;
    r1.z = (((r1).zzzz) * ((material.values[1]).yyyy)).z;
    r1.y = (exp2((r1).zzzz)).y;
    r1 = vec4<f32>((clamp(fma((material.values[1]).xxxx, (r1).xyxx, (r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).xy, r1.zw);
    r0.w = ((-((r1).xxxx)) + ((r2).wwww)).w;
    r1.x = ((-((r1).xxxx)) + ((r1).yyyy)).x;
    r0.w = (clamp(((r0).wwww) / ((r1).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1 = vec4<f32>((((r0).wwww) * ((input.v4).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r0).wwww, -((r1).xyzx))).xyz, r0.w);
    o0.w = (sqrt((r0).wwww)).w;
    r0 = vec4<f32>((fma((input.v3).wwww, (r0).xyzx, (r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_specular_occlusion(material.values[0].x);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
