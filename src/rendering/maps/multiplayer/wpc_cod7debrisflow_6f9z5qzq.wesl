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
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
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
    o1 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o1.zw);
    o1 = vec4<f32>(o1.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r0 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r1.w);
    r2 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r2.w);
    r0 = vec4<f32>((select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    r1 = vec4<f32>((clamp(((input.color).xyzx) + (vec4<f32>(-200.0, -200.0, -200.0, 0.0)), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r1.w);
    o4 = vec4<f32>((((r1).xyzx) + ((input.position).xyzx)).xyz, o4.w);
    o5 = ((input.position).xyxy) * ((material.values[0]).xyzw);
    r1.x = (((scene.game_time).wwww) * ((material.values[1]).wwww)).x;
    r1.x = (fract((r1).xxxx)).x;
    r1.z = (((r1).xxxx) * ((material.values[1]).xxxx)).z;
    r1.x = (fma((scene.game_time).wwww, (material.values[1]).wwww, vec4<f32>(0.5))).x;
    r1.x = (fract((r1).xxxx)).x;
    r1.w = (((r1).xxxx) * ((material.values[1]).xxxx)).w;
    o6 = vec4<f32>((((r1).zwzz) + (-((material.values[1]).yyyy))).xy, o6.zw);
    o6 = vec4<f32>(o6.xy, ((r1).zzzw).zw);
    o7 = (input.color).xyzw;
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
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.v8 = o8;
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
    let instruction_11 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r1 = instruction_11;
    surface_diffuse = instruction_11.rgb * instruction_11.rgb;
    r1 = fma((r1).xwxw, vec4<f32>(2.0, 2.0, 2.0, 2.0), vec4<f32>(-1.0, -1.0, -1.0, -1.0));
    r1 = ((r1).xyzw) * ((input.v7).yyyy);
    r2 = ((r1).zwzw) * ((material.values[3]).xyxy);
    r1 = fma((r1).xyzw, (input.v6).xxyy, (input.v5).xyxy);
    r2 = fma((r2).xyzw, (input.v6).zzww, (input.v5).zwzw);
    r3 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((r2).xyxx).xy);
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((r2).zwzz).xy);
    r3 = vec4<f32>(r3.xy, ((r2).xxxy).zw);
    r2 = fma((r3).xyzw, (material.values[4]).xxxx, (material.values[4]).yyyy);
    r2 = vec4<f32>(r2.xy, ((-((r2).xxxy)) + ((r2).zzzw)).zw);
    r0.w = ((-((input.v6).zzzz)) + ((material.values[6]).zzzz)).w;
    r0.w = ((abs((r0).wwww)) * ((material.values[6]).wwww)).w;
    r2 = vec4<f32>((fma((r0).wwww, (r2).zwzz, (r2).xyxx)).xy, r2.zw);
    r2.z = (vec4<f32>(1.0)).z;
    r2.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r2.w = (inverseSqrt((r2).wwww)).w;
    r2 = vec4<f32>((((r2).wwww) * ((r2).xyzx)).xyz, r2.w);
    r2.w = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).w;
    r3.x = (inverseSqrt((r2).wwww)).x;
    r2.w = (sqrt((r2).wwww)).w;
    r3 = vec4<f32>((((r3).xxxx) * ((input.v2).xyzx)).xyz, r3.w);
    r3.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r3.w = (((r3).wwww) + ((r3).wwww)).w;
    surface_normal = ((r2).xyzx).xyz;
    r4 = vec4<f32>((fma((r2).xyzx, -((r3).wwww), (r3).xyzx)).xyz, r4.w);
    r2.x = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, (-((r3).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r2.y = (clamp(fma((scene.sun_fog).yyyy, (r2).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r2.x = ((-((r2).xxxx)) + (vec4<f32>(1.0))).x;
    r3 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r4).xyzx).xyz, probe_mip(surface_normal, (vec4<f32>(0.0)).x));
    r2.z = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).z;
    r2.z = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).zzzz)).z;
    r3 = vec4<f32>((((r2).zzzz) * ((r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r0).xyzx) * ((r3).xyzx)).xyz, r3.w);
    r4 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r1).zwzz).xy);
    r1 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r1).xyxx).xy);
    r4 = vec4<f32>(((-((r1).xyzx)) + ((r4).xyzx)).xyz, r4.w);
    r1 = vec4<f32>((fma((r0).wwww, (r4).xyzx, (r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[2]).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((((r0).xyzx) * ((r1).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((fma((r3).xyzx, (input.v8).xyzx, -((r0).xyzx))).xyz, r1.w);
    r0.w = (((r2).xxxx) * ((r2).xxxx)).w;
    r0.w = (((r0).wwww) * ((r0).wwww)).w;
    r0.w = (((r0).wwww) * ((r2).xxxx)).w;
    r0.w = (fma((material.values[5]).wwww, (r0).wwww, (material.values[5]).zzzz)).w;
    r0 = vec4<f32>((fma((r0).wwww, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r1 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r2).yyyy, (r1).xyzw, (scene.fog_color).xyzw);
    r1 = vec4<f32>(((-((r0).xyzx)) + ((r1).xyzx)).xyz, r1.w);
    r0.w = (fma((scene.fog_consts).wwww, (input.v2).zzzz, (scene.fog_consts).xxxx)).w;
    r2.x = (min((r0).wwww, vec4<f32>(64.0))).x;
    r2.x = (((r2).xxxx) * (vec4<f32>(1.4426950216293335))).x;
    r2.x = (exp2((r2).xxxx)).x;
    r2.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).wwww) < (vec4<f32>(0.0))))).y;
    r0.w = (((r0).wwww) + (vec4<f32>(1.0))).w;
    r0.w = (select((r0).wwww, (r2).xxxx, bitcast<vec4<u32>>((r2).yyyy) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) + (-((scene.fog_consts2).xxxx))).w;
    r2.x = (((input.v2).zzzz) * ((scene.fog_consts).wwww)).x;
    r2.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r2).xxxx)) < (vec4<f32>(9.999999747378752e-05))))).y;
    r2.x = (select((r2).xxxx, vec4<f32>(1.0), bitcast<vec4<u32>>((r2).yyyy) != vec4<u32>(0u))).x;
    r0.w = (((r0).wwww) / ((r2).xxxx)).w;
    r2.x = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.w = (select((r0).wwww, (r2).xxxx, bitcast<vec4<u32>>((r2).yyyy) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) * ((scene.fog_consts).yyyy)).w;
    r0.w = (fma((r0).wwww, (r2).wwww, (scene.fog_consts).zzzz)).w;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (min((r0).wwww, vec4<f32>(1.0))).w;
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    r0.w = (((r1).wwww) * ((r0).wwww)).w;
    r0 = vec4<f32>((fma((r0).wwww, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(0.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
