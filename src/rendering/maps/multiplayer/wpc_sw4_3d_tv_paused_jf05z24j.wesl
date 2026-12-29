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
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(13) primary: vec4<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
    var o5: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    r0 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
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
    r1.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.sun_fog).yyyy, (r1).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = fma((r1).yyyy, (r0).xyzw, (scene.fog_color).xyzw);
    o0 = vec4<f32>(((r0).xyzx).xyz, o0.w);
    r0.x = (fma((scene.fog_consts).wwww, (r2).zzzz, (scene.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.fog_consts2).xxxx))).x;
    r0.y = (((r2).zzzz) * ((scene.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.fog_consts).yyyy)).x;
    r0.x = (fma((r0).xxxx, (r1).xxxx, (scene.fog_consts).zzzz)).x;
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
    o3 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o3.zw);
    o3 = vec4<f32>(o3.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r1.x = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r1).xxxx) + ((r0).xxxx)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    o4 = vec4<f32>(((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).xyzx)).xyz, o4.w);
    let primary_vertex = ((r2).xyzw).xyz;
    o5.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o5.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o5.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o5.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o5;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.primary = vec4<f32>(primary_vertex, o1.w);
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
    r0.x = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((input.v2).xyzx)).xyz, r0.w);
    r0.w = (((scene.game_time).wwww) * (vec4<f32>(15.0))).w;
    r0.w = (fract((r0).wwww)).w;
    r0.w = (fma((scene.game_time).wwww, vec4<f32>(15.0), -((r0).wwww))).w;
    r1.y = (fma((r0).wwww, vec4<f32>(0.03999999910593033), (input.v3).yyyy)).y;
    let instruction_7 = vec4<f32>(0.7825000286102295, 0.0, 0.0, 0.0);
    r1 = vec4<f32>(instruction_7.x, r1.y, instruction_7.z, r1.w);
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((r1).xyxx).xy);
    r0.w = (fma(-((r2).xxxx), vec4<f32>(0.007499999832361937), (input.v3).xxxx)).w;
    r0.w = (fma((r0).wwww, vec4<f32>(1.0075000524520874), -((input.v3).xxxx))).w;
    r1.x = (fma((material.values[1]).xxxx, (r0).wwww, (input.v3).xxxx)).x;
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.v3).yyyy) >= (-((input.v3).yyyy))))).w;
    r2.x = (fract(abs((input.v3).yyyy))).x;
    r1.y = (select(-((r2).xxxx), (r2).xxxx, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u))).y;
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).w;
    r2.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(1.0)) < ((r1).xxxx)))).x;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<u32>>((r0).wwww) | bitcast<vec4<u32>>((r2).xxxx))).w;
    r1.x = (clamp((r1).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    let instruction_19 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((r1).xyxx).xy);
    r2 = instruction_19;
    surface_diffuse = instruction_19.rgb * instruction_19.rgb;
    if bitcast<vec4<u32>>((r0).wwww).x != 0u {
    r2 = vec4<f32>((vec4<f32>(0.0, 0.0, 0.0, 0.0)).xyz, r2.w);
    }
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((scene.game_time).wwww) >= (-((scene.game_time).wwww))))).w;
    r1.x = (fract(abs((scene.game_time).wwww))).x;
    r1.w = (select(-((r1).xxxx), (r1).xxxx, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u))).w;
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((r1).zwzz).xy);
    r0.w = (clamp(((r1).xxxx) * ((material.values[0]).yyyy), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1 = vec4<f32>((((input.v3).xyxx) / ((material.values[0]).zwzz)).xy, r1.zw);
    r1.z = (vec4<f32>(dot(((scene.game_time).wwww).xyzw, (vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516)).xyzw))).z;
    r3.x = (fract((r1).zzzz)).x;
    r3.w = ((scene.game_time).wwww).w;
    r1.z = (vec4<f32>(dot(((r3).xwww).xyzw, (vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516)).xyzw))).z;
    r3.y = (fract((r1).zzzz)).y;
    r1.z = (vec4<f32>(dot(((r3).xyww).xyzw, (vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516)).xyzw))).z;
    r3.z = (fract((r1).zzzz)).z;
    r1.z = (vec4<f32>(dot(((r3).xyzw).xyzw, (vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516)).xyzw))).z;
    r3.w = (fract((r1).zzzz)).w;
    r1.z = (vec4<f32>(dot(((r3).xyzw).xyzw, (vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516)).xyzw))).z;
    r3.x = (fract((r1).zzzz)).x;
    r1.z = (vec4<f32>(dot(((r3).xyzw).xyzw, (vec4<f32>(81.23948669433594, 17.348024368286133, 37.34983825683594, 59.394840240478516)).xyzw))).z;
    r3.y = (fract((r1).zzzz)).y;
    r1 = vec4<f32>((((r1).xyxx) + ((r3).xyxx)).xy, r1.zw);
    r1 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r1).xyxx).xy);
    r1 = vec4<f32>(((-((r2).xyzx)) + ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((fma((r0).wwww, (r1).xyzx, (r2).xyzx)).xyz, r1.w);
    r0.w = ((-((input.v3).yyyy)) + ((material.values[3]).yyyy)).w;
    r0.w = (((r0).wwww) + (vec4<f32>(1.0))).w;
    r1.w = (((scene.game_time).wwww) * ((material.values[1]).yyyy)).w;
    r2.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).wwww) >= (-((r1).wwww))))).x;
    r1.w = (fract(abs((r1).wwww))).w;
    r1.w = (select(-((r1).wwww), (r1).wwww, bitcast<vec4<u32>>((r2).xxxx) != vec4<u32>(0u))).w;
    r0.w = (((r0).wwww) + ((r1).wwww)).w;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).wwww) >= (-((r0).wwww))))).w;
    r0.w = (fract(abs((r0).wwww))).w;
    r0.w = (select(-((r0).wwww), (r0).wwww, bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).w;
    r0.w = (log2((r0).wwww)).w;
    r0.w = (((r0).wwww) * ((material.values[3]).xxxx)).w;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (fma(-((r0).wwww), (material.values[2]).wwww, vec4<f32>(1.0))).w;
    r1 = vec4<f32>((((r1).xyzx) + (-((material.values[2]).xyzx))).xyz, r1.w);
    r1 = vec4<f32>((fma((r0).wwww, (r1).xyzx, (material.values[2]).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[3]).zzzz)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((input.v1).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((((input.v3).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0))).xy, r3.zw);
    r3 = textureSample(image_3, image_3_sampler, ((r3).xyxx).xy);
    r4 = fma((input.v3).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    r5 = textureSample(image_3, image_3_sampler, ((r4).xyxx).xy);
    let instruction_68 = textureSample(image_3, image_3_sampler, ((r4).zwzz).xy);
    r4 = instruction_68;
    capture_primary_visibility(instruction_68.a);
    r1.w = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r1.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).wwww)).w;
    r2.w = (((r5).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r2.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).wwww)).w;
    r5 = vec4<f32>((((r2).wwww) * ((r5).xyzx)).xyz, r5.w);
    r4 = vec4<f32>((fma((r4).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-1.0, -1.0, -1.0, 0.0))).xyz, r4.w);
    r2.w = (clamp(vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r4 = vec4<f32>((((r2).wwww) * ((r5).xyzx)).xyz, r4.w);
    r3 = vec4<f32>((fma((r3).xyzx, (r1).wwww, (r4).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * ((input.v4).xyzx)).xyz, r3.w);
    r4 = vec4<f32>((((r4).wwww) * ((scene.sun_diffuse).xyzx)).xyz, r4.w);
    r1.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r1.w = (((r1).wwww) + ((r1).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r2 = vec4<f32>((fma((r0).xyzx, -((r1).wwww), (r2).xyzx)).xyz, r2.w);
    r2 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r2).xyzx).xyz, probe_mip(surface_normal, (vec4<f32>(2.4000000953674316)).x));
    r1.w = (((r2).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r1.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).wwww)).w;
    r2 = vec4<f32>((((r1).wwww) * ((r2).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * ((material.values[0]).xxxx)).xyz, r2.w);
    r2 = vec4<f32>((((r3).xyzx) * ((r2).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((fma(-((input.v1).xyzx), (r0).wwww, (scene.sun_position).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, ((scene.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.x = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, ((r3).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.y = (clamp(vec4<f32>(dot(((r3).xyzx).xyz, ((scene.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (log2((r0).xxxx)).x;
    r0.x = (((r0).xxxx) * (vec4<f32>(36.75834655761719))).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (((r0).xxxx) * (vec4<f32>(4.844793319702148))).x;
    r0.y = (((r0).yyyy) * ((r0).yyyy)).y;
    r0.y = (fma((r0).yyyy, vec4<f32>(0.9449999928474426), vec4<f32>(0.06499999761581421))).y;
    r0.y = (((r0).wwww) / ((r0).yyyy)).y;
    r0.x = (((r0).yyyy) * ((r0).xxxx)).x;
    r0.x = (((r0).xxxx) * (vec4<f32>(0.10000000149011612))).x;
    r0 = vec4<f32>((((r4).xyzx) * ((r0).xxxx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r2).xyzx, vec4<f32>(0.8500000238418579, 0.8500000238418579, 0.8500000238418579, 0.0), (r0).xyzx)).xyz, r0.w);
    capture_emission(((r1).xyzx).xyz * ((r1).xyzx).xyz);
    r0 = vec4<f32>((fma((r1).xyzx, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, 1.0, scene.hdr_control0.x);
}
