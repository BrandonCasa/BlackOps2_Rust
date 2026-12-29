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
@group(2) @binding(8) var image_4: texture_cube<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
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
    o3 = vec4<f32>(o3.xy, (fma((input.position).xxxy, (material.values[4]).xxxy, (material.values[4]).zzzw)).zw);
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[0]).xzwx)).xyz, r0.w);
    let instruction_15 = ((r0).xxxx) * ((material.values[1]).zzzw);
    r0 = vec4<f32>(instruction_15.x, r0.y, r0.z, instruction_15.w);
    o3 = vec4<f32>((fma((input.position).xyxx, (material.values[1]).xyxx, (r0).xwxx)).xy, o3.zw);
    r0 = vec4<f32>((((r0).yyyy) * ((material.values[2]).zwzz)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzz) * ((material.values[3]).zzzw)).zw);
    o4 = vec4<f32>(o4.xy, (fma((input.position).xxxy, (material.values[3]).xxxy, (r0).zzzw)).zw);
    o4 = vec4<f32>((fma((input.position).xyxx, (material.values[2]).xyxx, (r0).xyxx)).xy, o4.zw);
    var result: SourceVaryings;
    result.position = o0;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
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
    r0 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).xyxx).xy);
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).zwzz).xy);
    r0 = vec4<f32>(r0.xy, ((r1).xxxy).zw);
    r0 = fma((r0).xyzw, (material.values[5]).zzzz, (material.values[5]).wwww);
    r0 = vec4<f32>((((r0).zwzz) + ((r0).xyxx)).xy, r0.zw);
    let instruction_5 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r1 = instruction_5;
    surface_diffuse = instruction_5.rgb * instruction_5.rgb;
    r0 = vec4<f32>(r0.xy, (fma((r1).xxxy, (material.values[5]).xxxx, (material.values[5]).yyyy)).zw);
    r0 = vec4<f32>((((r0).xyxx) + ((r0).zwzz)).xy, r0.zw);
    r0.z = (vec4<f32>(1.0)).z;
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    let instruction_11 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_11.x, instruction_11.y, instruction_11.z, r0.w);
    surface_normal = instruction_11.xyz;
    r0.w = (vec4<f32>(dot(((input.v5).xyzx).xyz, ((input.v5).xyzx).xyz))).w;
    r1.x = (inverseSqrt((r0).wwww)).x;
    r0.w = (sqrt((r0).wwww)).w;
    r1 = vec4<f32>(r1.x, (((r1).xxxx) * ((input.v5).xxyz)).yzw);
    r2 = vec4<f32>((fma(-((input.v5).xyzx), (r1).xxxx, (scene.sun_position).xyzx)).xyz, r2.w);
    r1.x = (vec4<f32>(dot(((r1).yzwy).xyz, ((r0).xyzx).xyz))).x;
    r1.x = (((r1).xxxx) + ((r1).xxxx)).x;
    r3 = vec4<f32>((fma((r0).xyzx, -((r1).xxxx), (r1).yzwy)).xyz, r3.w);
    r3 = textureSample(image_4, image_4_sampler, ((r3).xyzx).xyz);
    r1.x = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r1).yzwy)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2.w = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, ((scene.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r3.w = (((r1).xxxx) + ((r2).wwww)).w;
    r1.x = ((-((r1).xxxx)) + (vec4<f32>(1.0))).x;
    r3.w = (((r2).wwww) / ((r3).wwww)).w;
    r4 = vec4<f32>((fma((scene.sun_diffuse).xyzx, (r3).wwww, (material.values[13]).xyzx)).xyz, r4.w);
    r3.w = (((r1).xxxx) * ((r1).xxxx)).w;
    r3 = ((r3).xyzw) * ((r3).xyzw);
    r1.x = (((r1).xxxx) * ((r3).wwww)).x;
    r1.x = (fma((material.values[10]).wwww, (r1).xxxx, (material.values[10]).zzzz)).x;
    r5 = vec4<f32>((fma((r0).xyxx, (material.values[11]).zzzz, (input.v2).xyxx)).xy, r5.zw);
    r5 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r5).xyxx).xy);
    r6 = vec4<f32>((fma((material.values[7]).xyzx, (r5).yyyy, (material.values[6]).xyzx)).xyz, r6.w);
    r5 = vec4<f32>((fma((material.values[9]).xyzx, (r5).yyyy, (material.values[8]).xyzx)).xyz, r5.w);
    r7 = vec4<f32>(((-((r5).xyzx)) + ((r6).xyzx)).xyz, r7.w);
    r5 = vec4<f32>((fma((r1).xxxx, (r7).xyzx, (r5).xyzx)).xyz, r5.w);
    r4 = vec4<f32>((((r4).xyzx) * ((r5).xyzx)).xyz, r4.w);
    r3 = vec4<f32>((fma((r3).xyzx, (material.values[12]).xyzx, -((r4).xyzx))).xyz, r3.w);
    r3 = vec4<f32>((fma((r1).xxxx, (r3).xyzx, (r4).xyzx)).xyz, r3.w);
    r4 = vec4<f32>((((r0).xyxx) * ((material.values[11]).wwww)).xy, r4.zw);
    r1.x = (sqrt((r5).wwww)).x;
    r4 = vec4<f32>((fma((r4).xyxx, (r1).xxxx, (input.v3).zwzz)).xy, r4.zw);
    r4 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((r4).xyxx).xy);
    r4 = vec4<f32>((((r4).xyzx) * ((r4).xyzx)).xyz, r4.w);
    r3.w = (((scene.sun_position).zzzz) / ((r2).zzzz)).w;
    r5 = vec4<f32>((fma((scene.sun_diffuse).xyzx, (r3).wwww, (material.values[13]).xyzx)).xyz, r5.w);
    r4 = vec4<f32>((((r4).xyzx) * ((r5).xyzx)).xyz, r4.w);
    r5 = vec4<f32>((fma((r4).xyzx, (r6).xyzx, -((r4).xyzx))).xyz, r5.w);
    r4 = vec4<f32>((fma((r5).wwww, (r5).xyzx, (r4).xyzx)).xyz, r4.w);
    r3 = vec4<f32>((((r3).xyzx) + (-((r4).xyzx))).xyz, r3.w);
    r3 = vec4<f32>((fma((r5).wwww, (r3).xyzx, (r4).xyzx)).xyz, r3.w);
    r3.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r3.w = (inverseSqrt((r3).wwww)).w;
    let instruction_54 = ((r2).xyzx) * ((r3).wwww);
    r2 = vec4<f32>(instruction_54.x, instruction_54.y, instruction_54.z, r2.w);
    surface_normal = instruction_54.xyz;
    r0.x = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, ((r2).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.x = (log2((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((material.values[10]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((exp2((r0).xyxx)).xy, r0.zw);
    r0.x = (vec4<f32>(dot(((r0).xyxx).xy, ((material.values[11]).xyxx).xy))).x;
    r0.y = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, ((scene.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.z = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, (-((r1).yzwy)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r1.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.sun_fog).yyyy, (r1).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.z = (((r0).zzzz) * (vec4<f32>(4.0))).z;
    r0.z = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).zzzz)).z;
    r0.y = ((-((r0).yyyy)) + (vec4<f32>(1.0))).y;
    r1.z = (((r0).yyyy) * ((r0).yyyy)).z;
    r1.z = (((r1).zzzz) * ((r1).zzzz)).z;
    r0.y = (((r0).yyyy) * ((r1).zzzz)).y;
    r0.y = (fma((material.values[10]).wwww, (r0).yyyy, (material.values[10]).zzzz)).y;
    r0.y = (((r2).wwww) * ((r0).yyyy)).y;
    r0.y = (((r0).zzzz) * ((r0).yyyy)).y;
    r0.x = (((r0).xxxx) * ((r0).yyyy)).x;
    r0.x = (((r0).xxxx) * (vec4<f32>(0.31839999556541443))).x;
    r0 = vec4<f32>((((r0).xxxx) * ((scene.sun_diffuse).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r1).xxxx, (r3).xyzx)).xyz, r0.w);
    r2 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r1).yyyy, (r2).xyzw, (scene.fog_color).xyzw);
    r1 = vec4<f32>(((-((r0).xyzx)) + ((r1).xyzx)).xyz, r1.w);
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
    r0.w = (fma((r2).xxxx, (r0).wwww, (scene.fog_consts).zzzz)).w;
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
