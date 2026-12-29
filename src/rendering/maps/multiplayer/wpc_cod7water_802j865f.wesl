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
@group(3) @binding(0) var<uniform> frame: NativeFxFrame;
@group(3) @binding(1) var float_z: texture_2d<f32>;
@group(3) @binding(2) var float_z_sampler: sampler;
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
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
    var o5: vec4<f32>;
    var o6: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).x;
    o0.w = ((r0).xxxx).w;
    o2.w = ((r0).xxxx).w;
    let primary_vertex = ((r1).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o2 = vec4<f32>(((r1).xyzx).xyz, o2.w);
    o1 = vec4<f32>(((input.position).xyxx).xy, o1.zw);
    o1 = vec4<f32>(o1.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r0 = ((scene.game_time).wwww) * ((material.values[1]).xyzw);
    r0 = ((r0).xyzw) * ((material.values[3]).xxyy);
    o3 = fma((input.position).xyxy, (material.values[0]).xxyy, (r0).xyzw);
    r0 = ((scene.game_time).wwww) * ((material.values[2]).xyzw);
    r0 = ((r0).xyzw) * ((material.values[3]).zzww);
    o4 = fma((input.position).xyxy, (material.values[0]).zzww, (r0).xyzw);
    o5 = (input.color).xyzw;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).zwzz).xy, (vec4<f32>(1.0, 1.0, 0.0, 0.0)).xy))).x;
    r0.x = (((r0).xxxx) + ((object.reflection_lighting_sh0).wwww)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o6 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o6.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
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
    r0 = vec4<f32>((fma((input.v1).zwzz, vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.0))).xy, r0.zw);
    r0 = textureSample(image_3, image_3_sampler, ((r0).xyxx).xy);
    r0.w = (((r0).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * (vec4<f32>(0.25, 0.25, 0.25, 0.0))).xyz, r0.w);
    r1 = vec4<f32>((((input.v1).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0))).xy, r1.zw);
    r1 = textureSample(image_3, image_3_sampler, ((r1).xyxx).xy);
    r0.w = (((r1).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r0 = vec4<f32>((fma((r1).xyzx, (r0).wwww, (r0).xyzx)).xyz, r0.w);
    let instruction_11 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r1 = instruction_11;
    surface_diffuse = instruction_11.rgb * instruction_11.rgb;
    let instruction_12 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).zwzz).xy);
    r2 = instruction_12;
    surface_diffuse = instruction_12.rgb * instruction_12.rgb;
    r1 = vec4<f32>(r1.xy, ((r2).xxxy).zw);
    r1 = fma((r1).xyzw, (material.values[8]).xxxx, (material.values[8]).yyyy);
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).xyxx).xy);
    r3 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).zwzz).xy);
    r2 = vec4<f32>(r2.xy, ((r3).xxxy).zw);
    r2 = fma((r2).xyzw, (material.values[8]).zzzz, (material.values[8]).wwww);
    r1 = ((r1).xyzw) + ((r2).xyzw);
    r1 = vec4<f32>((((r1).zwzz) + ((r1).xyxx)).xy, r1.zw);
    r1.z = (vec4<f32>(1.0)).z;
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r0).wwww)).w;
    r0.w = (sqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r1).wwww) * ((input.v2).xyzx)).xyz, r2.w);
    r1.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r1.w = (((r1).wwww) + ((r1).wwww)).w;
    surface_normal = ((r1).xyzx).xyz;
    r3 = vec4<f32>((fma((r1).xyzx, -((r1).wwww), (r2).xyzx)).xyz, r3.w);
    r3 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r3).xyzx).xyz, probe_mip(surface_normal, (vec4<f32>(0.0)).x));
    r1.w = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r1.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).wwww)).w;
    r3 = vec4<f32>((((r1).wwww) * ((r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r0).xyzx) * ((r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * ((input.v6).xyzx)).xyz, r3.w);
    r1.z = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, (-((r2).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r1 = vec4<f32>((((r1).xyxx) * (vec4<f32>(8.0, 8.0, 0.0, 0.0))).xy, r1.zw);
    r1.w = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r1.w = (clamp(fma((scene.sun_fog).yyyy, (r1).wwww, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r2.x = ((-((r1).zzzz)) + (vec4<f32>(1.0))).x;
    r2.y = (((r2).xxxx) * ((r2).xxxx)).y;
    r2.y = (((r2).yyyy) * ((r2).yyyy)).y;
    r2.x = (((r2).yyyy) * ((r2).xxxx)).x;
    r2.x = (fma((material.values[4]).wwww, (r2).xxxx, (material.values[4]).zzzz)).x;
    r2 = vec4<f32>(r2.x, (((r2).xxxx) * ((r3).xxyz)).yzw);
    r2.x = ((-((r2).xxxx)) + (vec4<f32>(1.0))).x;
    r3 = (-((material.values[6]).xyzw)) + ((material.values[7]).xyzw);
    r3 = fma((r1).zzzz, (r3).xyzw, (material.values[6]).xyzw);
    r3 = vec4<f32>((((r2).xxxx) * ((r3).xyzx)).xyz, r3.w);
    r1.z = (((r3).wwww) * ((input.v5).wwww)).z;
    r4 = vec4<f32>((((input.position).xyxx) * ((frame.render_target_size).zwzz)).xy, r4.zw);
    r4 = textureSample(float_z, float_z_sampler, ((r4).xyxx).xy);
    r2.x = (max(abs((r4).xxxx), vec4<f32>(9.99999993922529e-09))).x;
    r2.x = (((frame.z_near).xxxx) / ((r2).xxxx)).x;
    r2.x = (((r2).xxxx) + (-((input.v2).wwww))).x;
    r2.x = (clamp(((r2).xxxx) * ((material.values[5]).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r3.w = (sqrt((r2).xxxx)).w;
    r1 = vec4<f32>((fma((r1).xyxx, (r3).wwww, (input.position).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * ((frame.render_target_size).zwzz)).xy, r1.zw);
    r4 = textureSample(image_2, image_2_sampler, ((r1).xyxx).xy);
    r4 = vec4<f32>((((r4).xyzx) * ((r4).xyzx)).xyz, r4.w);
    r4 = vec4<f32>((((r4).xyzx) / ((scene.hdr_control0).xxxx)).xyz, r4.w);
    r0 = vec4<f32>((fma((r3).xyzx, (r0).xyzx, -((r4).xyzx))).xyz, r0.w);
    r1.x = (((r1).zzzz) * ((r2).xxxx)).x;
    r0 = vec4<f32>((fma((r1).xxxx, (r0).xyzx, (r4).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((material.values[9]).xyzx, (r2).xxxx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r2).yzwy, (r2).xxxx, (r0).xyzx)).xyz, r0.w);
    r3 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r1).wwww, (r3).xyzw, (scene.fog_color).xyzw);
    r1 = vec4<f32>(((-((r0).xyzx)) + ((r1).xyzx)).xyz, r1.w);
    r2.y = (fma((scene.fog_consts).wwww, (input.v2).zzzz, (scene.fog_consts).xxxx)).y;
    r2.z = (min((r2).yyyy, vec4<f32>(64.0))).z;
    r2.z = (((r2).zzzz) * (vec4<f32>(1.4426950216293335))).z;
    r2.z = (exp2((r2).zzzz)).z;
    r2.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r2).yyyy) < (vec4<f32>(0.0))))).w;
    r2.y = (((r2).yyyy) + (vec4<f32>(1.0))).y;
    r2.y = (select((r2).yyyy, (r2).zzzz, bitcast<vec4<u32>>((r2).wwww) != vec4<u32>(0u))).y;
    r2.y = (((r2).yyyy) + (-((scene.fog_consts2).xxxx))).y;
    r2.z = (((input.v2).zzzz) * ((scene.fog_consts).wwww)).z;
    r2.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r2).zzzz)) < (vec4<f32>(9.999999747378752e-05))))).w;
    r2.z = (select((r2).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r2).wwww) != vec4<u32>(0u))).z;
    r2.y = (((r2).yyyy) / ((r2).zzzz)).y;
    r2.z = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r2.y = (select((r2).yyyy, (r2).zzzz, bitcast<vec4<u32>>((r2).wwww) != vec4<u32>(0u))).y;
    r2.y = (((r2).yyyy) * ((scene.fog_consts).yyyy)).y;
    r0.w = (fma((r2).yyyy, (r0).wwww, (scene.fog_consts).zzzz)).w;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (min((r0).wwww, vec4<f32>(1.0))).w;
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    r0.w = (((r1).wwww) * ((r0).wwww)).w;
    r0.w = (((r2).xxxx) * ((r0).wwww)).w;
    r0 = vec4<f32>((fma((r0).wwww, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(0.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
