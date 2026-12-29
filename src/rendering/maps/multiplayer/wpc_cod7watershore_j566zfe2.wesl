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
@group(2) @binding(8) var image_4: texture_2d<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
@group(2) @binding(10) var image_5: texture_2d<f32>;
@group(2) @binding(11) var image_5_sampler: sampler;
@group(2) @binding(12) var image_6: texture_2d<f32>;
@group(2) @binding(13) var image_6_sampler: sampler;
@group(2) @binding(14) var reflection_probe: texture_cube<f32>;
@group(2) @binding(15) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
    @location(9) v9: vec4<f32>,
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
    o5 = vec4<f32>(((r1).xyzx).xyz, o5.w);
    o1 = (input.color).xyzw;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    o2 = vec4<f32>(o2.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    o3 = vec4<f32>(o3.xy, (fma((input.position).xxxy, (material.values[4]).xxxy, (material.values[4]).zzzw)).zw);
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[0]).xzwx)).xyz, r0.w);
    let instruction_16 = ((r0).xxxx) * ((material.values[1]).zzzw);
    r0 = vec4<f32>(instruction_16.x, r0.y, r0.z, instruction_16.w);
    o3 = vec4<f32>((fma((input.position).xyxx, (material.values[1]).xyxx, (r0).xwxx)).xy, o3.zw);
    r0 = vec4<f32>((((r0).yyyy) * ((material.values[2]).zwzz)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzz) * ((material.values[3]).zzzw)).zw);
    o4 = vec4<f32>(o4.xy, (fma((input.position).xxxy, (material.values[3]).xxxy, (r0).zzzw)).zw);
    o4 = vec4<f32>((fma((input.position).xyxx, (material.values[2]).xyxx, (r0).xyxx)).xy, o4.zw);
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).zwzz).xy, (vec4<f32>(1.0, 1.0, 0.0, 0.0)).xy))).x;
    r0.x = (((r0).xxxx) + ((object.reflection_lighting_sh0).wwww)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o6 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o6.w);
    r0 = ((scene.game_time).wwww) * ((material.values[6]).xyzw);
    o7 = fma((input.position).xyxy, (material.values[5]).xyzw, (r0).xyzw);
    r0 = ((scene.game_time).wwww) * ((material.values[7]).xyzw);
    o8 = fma((input.position).xyxy, (material.values[9]).xyzw, (r0).xyzw);
    r0 = ((scene.game_time).wwww) * ((material.values[8]).xyzw);
    o9 = fma((input.position).xyxy, (material.values[10]).xyzw, (r0).xyzw);
    var result: SourceVaryings;
    result.position = o0;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.v8 = o8;
    result.v9 = o9;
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
    r0.x = (((input.v5).zzzz) * (vec4<f32>(0.019999999552965164))).x;
    r0.x = (log2((r0).xxxx)).x;
    r0.x = (max((r0).xxxx, vec4<f32>(0.0))).x;
    r1 = vec4<f32>((floor((r0).xxxx)).xy, r1.zw);
    r0.x = (clamp(((r0).xxxx) + (-((r1).yyyy)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1 = vec4<f32>(r1.xy, (((r1).yyyy) + (vec4<f32>(0.0, 0.0, 1.0, 1.0))).zw);
    r1 = exp2(-((r1).xyzw));
    r2 = ((r1).yyww) * ((input.v7).xyxy);
    r1 = ((r1).xyzw) * ((input.v7).zwzw);
    r3 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((r2).zwzz).xy);
    r2 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((r2).xyxx).xy);
    r3 = (-((r2).xyzw)) + ((r3).xyzw);
    r2 = fma((r0).xxxx, (r3).xyzw, (r2).xyzw);
    r3 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((r1).zwzz).xy);
    r1 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((r1).xyxx).xy);
    r3 = (-((r1).xyzw)) + ((r3).xyzw);
    r0 = fma((r0).xxxx, (r3).xyzw, (r1).xyzw);
    r0 = fma((r2).xyzw, (r0).xyzw, vec4<f32>(0.25, 0.25, 0.25, 0.25));
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, (vec4<f32>(1.0, 1.0, 1.0, 1.0)).xyzw))).x;
    r0 = ((r0).xyzw) / ((r1).xxxx);
    r1 = sample_material(scene.texture_mip_scale, image_5, image_5_sampler, ((input.v8).xyxx).xy);
    r2 = sample_material(scene.texture_mip_scale, image_5, image_5_sampler, ((input.v8).zwzz).xy);
    r1.y = ((r2).yyyy).y;
    r2 = sample_material(scene.texture_mip_scale, image_5, image_5_sampler, ((input.v9).xyxx).xy);
    r1.z = ((r2).wwww).z;
    r2 = sample_material(scene.texture_mip_scale, image_5, image_5_sampler, ((input.v9).zwzz).xy);
    r1.w = ((r2).yyyy).w;
    r0.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((r1).xyzw).xyzw))).y;
    r0.x = (sqrt((r0).yyyy)).x;
    r0.z = (((r0).yyyy) * ((r0).xxxx)).z;
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).xyxx).xy);
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).zwzz).xy);
    r1 = vec4<f32>(r1.xy, ((r2).xxxy).zw);
    r1 = fma((r1).xyzw, (material.values[11]).zzzz, (material.values[11]).wwww);
    r1 = vec4<f32>((((r1).zwzz) + ((r1).xyxx)).xy, r1.zw);
    let instruction_35 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r2 = instruction_35;
    surface_diffuse = instruction_35.rgb * instruction_35.rgb;
    r1 = vec4<f32>(r1.xy, (fma((r2).xxxy, (material.values[11]).xxxx, (material.values[11]).yyyy)).zw);
    r1 = vec4<f32>((((r1).xyxx) + ((r1).zwzz)).xy, r1.zw);
    r1.z = (vec4<f32>(1.0)).z;
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((fma((r1).xyxx, (material.values[17]).zzzz, (input.v2).xyxx)).xy, r2.zw);
    r2 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r2).xyxx).xy);
    r3.y = (clamp(fma((r0).zzzz, vec4<f32>(0.6499999761581421), (r2).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r3.x = ((r2).xxxx).x;
    r0 = vec4<f32>(r0.xy, (((r3).xxxy) + (vec4<f32>(0.0, 0.0, -0.0, -0.25))).zw);
    r0 = vec4<f32>(r0.xy, (clamp(((r0).zzzw) * (vec4<f32>(0.0, 0.0, 2.0, 1.3333333730697632)), vec4<f32>(0.0), vec4<f32>(1.0))).zw);
    let instruction_48 = fma((r0).zzwz, vec4<f32>(-2.0, 0.0, -2.0, 0.0), vec4<f32>(3.0, 0.0, 3.0, 0.0));
    r2 = vec4<f32>(instruction_48.x, r2.y, instruction_48.z, r2.w);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((r0).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((r2).xxxz)).zw);
    r0 = vec4<f32>((((r0).zwzz) * ((r0).xyxx)).xy, r0.zw);
    r0.z = (vec4<f32>(dot(((input.v5).xyzx).xyz, ((input.v5).xyzx).xyz))).z;
    r0.w = (inverseSqrt((r0).zzzz)).w;
    r0.z = (sqrt((r0).zzzz)).z;
    r3 = vec4<f32>((((r0).wwww) * ((input.v5).xyzx)).xyz, r3.w);
    r0.w = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, (-((r3).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    r1.w = (((r0).wwww) * ((r0).wwww)).w;
    r1.w = (((r1).wwww) * ((r1).wwww)).w;
    r0.w = (((r0).wwww) * ((r1).wwww)).w;
    r0.w = (fma((material.values[16]).wwww, (r0).wwww, (material.values[16]).zzzz)).w;
    r4 = vec4<f32>((fma((material.values[13]).xyzx, (r2).yyyy, (material.values[12]).xyzx)).xyz, r4.w);
    r2 = vec4<f32>((fma((material.values[15]).xyzx, (r2).yyyy, (material.values[14]).xyzx)).xyz, r2.w);
    r5 = vec4<f32>(((-((r2).xyzx)) + ((r4).xyzx)).xyz, r5.w);
    r2 = vec4<f32>((fma((r0).wwww, (r5).xyzx, (r2).xyzx)).xyz, r2.w);
    r5 = vec4<f32>((clamp(((r2).xyzx) * ((material.values[18]).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r5.w);
    r5 = vec4<f32>(((-((r2).xyzx)) + ((r5).xyzx)).xyz, r5.w);
    r2 = vec4<f32>((fma((r0).xxxx, (r5).xyzx, (r2).xyzx)).xyz, r2.w);
    r5 = vec4<f32>((clamp(fma((r0).yyyy, (material.values[18]).xyzx, (r2).xyzx), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r5.w);
    r5 = vec4<f32>(((-((r2).xyzx)) + ((r5).xyzx)).xyz, r5.w);
    r2 = vec4<f32>((fma((r0).yyyy, (r5).xyzx, (r2).xyzx)).xyz, r2.w);
    r0 = vec4<f32>((fma((input.v2).zwzz, vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.0))).xy, r0.zw);
    r5 = textureSample(image_6, image_6_sampler, ((r0).xyxx).xy);
    r0.x = (((r5).wwww) + (vec4<f32>(9.999999974752427e-07))).x;
    r0.x = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xxxx)).x;
    r5 = vec4<f32>((((r0).xxxx) * ((r5).xyzx)).xyz, r5.w);
    r5 = vec4<f32>((((r5).xyzx) * (vec4<f32>(0.25, 0.25, 0.25, 0.0))).xyz, r5.w);
    r0 = vec4<f32>((((input.v2).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0))).xy, r0.zw);
    r6 = textureSample(image_6, image_6_sampler, ((r0).xyxx).xy);
    r0.x = (((r6).wwww) + (vec4<f32>(9.999999974752427e-07))).x;
    r0.x = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xxxx)).x;
    r5 = vec4<f32>((fma((r6).xyzx, (r0).xxxx, (r5).xyzx)).xyz, r5.w);
    r2 = vec4<f32>((((r2).xyzx) * ((r5).xyzx)).xyz, r2.w);
    r0.x = (vec4<f32>(dot(((r3).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.x = (((r0).xxxx) + ((r0).xxxx)).x;
    surface_normal = ((r1).xyzx).xyz;
    r6 = vec4<f32>((fma((r1).xyzx, -((r0).xxxx), (r3).xyzx)).xyz, r6.w);
    r0 = vec4<f32>((((r1).xyxx) * ((material.values[17]).wwww)).xy, r0.zw);
    r1.x = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r3).xyzx).xyz))).x;
    r1.x = (clamp(fma((scene.sun_fog).yyyy, (r1).xxxx, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r3 = textureSampleBias(reflection_probe, reflection_probe_sampler, ((r6).xyzx).xyz, (vec4<f32>(-3.0)).x);
    r1.y = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).y;
    r1.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).yyyy)).y;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r3).xxyz)).yzw);
    r1 = vec4<f32>(r1.x, (((r5).xxyz) * ((r1).yyzw)).yzw);
    r1 = vec4<f32>(r1.x, (fma((r1).yyzw, (input.v6).xxyz, -((r2).xxyz))).yzw);
    r1 = vec4<f32>(r1.x, (fma((r0).wwww, (r1).yyzw, (r2).xxyz)).yzw);
    r0.w = (sqrt((r2).wwww)).w;
    r0 = vec4<f32>((fma((r0).xyxx, (r0).wwww, (input.v3).zwzz)).xy, r0.zw);
    r3 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((r0).xyxx).xy);
    let instruction_100 = ((r3).xyxz) * ((r3).xyxz);
    r0 = vec4<f32>(instruction_100.x, instruction_100.y, r0.z, instruction_100.w);
    let instruction_101 = ((r0).xyxw) * ((r5).xyxz);
    r0 = vec4<f32>(instruction_101.x, instruction_101.y, r0.z, instruction_101.w);
    r2 = vec4<f32>((fma((r0).xywx, (r4).xyzx, -((r0).xywx))).xyz, r2.w);
    let instruction_103 = fma((r2).wwww, (r2).xyxz, (r0).xyxw);
    r0 = vec4<f32>(instruction_103.x, instruction_103.y, r0.z, instruction_103.w);
    r1 = vec4<f32>(r1.x, ((-((r0).xxyw)) + ((r1).yyzw)).yzw);
    let instruction_105 = fma((r2).wwww, (r1).yzyw, (r0).xyxw);
    r0 = vec4<f32>(instruction_105.x, instruction_105.y, r0.z, instruction_105.w);
    r2 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r1).xxxx, (r2).xyzw, (scene.fog_color).xyzw);
    r1 = vec4<f32>(((-((r0).xywx)) + ((r1).xyzx)).xyz, r1.w);
    r2.x = (fma((scene.fog_consts).wwww, (input.v5).zzzz, (scene.fog_consts).xxxx)).x;
    r2.y = (min((r2).xxxx, vec4<f32>(64.0))).y;
    r2.y = (((r2).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r2.y = (exp2((r2).yyyy)).y;
    r2.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r2).xxxx) < (vec4<f32>(0.0))))).z;
    r2.x = (((r2).xxxx) + (vec4<f32>(1.0))).x;
    r2.x = (select((r2).xxxx, (r2).yyyy, bitcast<vec4<u32>>((r2).zzzz) != vec4<u32>(0u))).x;
    r2.x = (((r2).xxxx) + (-((scene.fog_consts2).xxxx))).x;
    r2.y = (((input.v5).zzzz) * ((scene.fog_consts).wwww)).y;
    r2.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r2).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r2.y = (select((r2).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r2).zzzz) != vec4<u32>(0u))).y;
    r2.x = (((r2).xxxx) / ((r2).yyyy)).x;
    r2.y = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r2.x = (select((r2).xxxx, (r2).yyyy, bitcast<vec4<u32>>((r2).zzzz) != vec4<u32>(0u))).x;
    r2.x = (((r2).xxxx) * ((scene.fog_consts).yyyy)).x;
    r0.z = (fma((r2).xxxx, (r0).zzzz, (scene.fog_consts).zzzz)).z;
    r0.z = (exp2((r0).zzzz)).z;
    r0.z = (min((r0).zzzz, vec4<f32>(1.0))).z;
    r0.z = ((-((r0).zzzz)) + (vec4<f32>(1.0))).z;
    r0.z = (((r1).wwww) * ((r0).zzzz)).z;
    r0 = vec4<f32>((fma((r0).zzzz, (r1).xyzx, (r0).xywx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(0.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
