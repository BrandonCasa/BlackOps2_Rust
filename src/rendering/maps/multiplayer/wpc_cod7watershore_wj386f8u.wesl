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
@group(3) @binding(0) var<uniform> frame: NativeFxFrame;
@group(3) @binding(1) var float_z: texture_2d<f32>;
@group(3) @binding(2) var float_z_sampler: sampler;
@group(2) @binding(8) var image_4: texture_2d<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
@group(2) @binding(10) var image_5: texture_cube<f32>;
@group(2) @binding(11) var image_5_sampler: sampler;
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
    r0.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.x = (((r0).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).xxxx))).x;
    r1.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.y = (((r1).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).yyyy))).y;
    r1.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.z = (((r1).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).zzzz))).z;
    r1.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.w = (((r1).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).wwww))).w;
    let angle8 = (r0).xyzw;
    r0 = sin(angle8);
    r1 = cos(angle8);
    r2 = ((input.color).xxxx) * ((vec4<f32>(0.0)).xyzw);
    r3 = vec4<f32>((((r2).xxxx) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zwzz))).xy, r3.zw);
    r3 = vec4<f32>((((r0).xxxx) * ((r3).xyxx)).xy, r3.zw);
    r3 = vec4<f32>((fma((vec4<f32>(0.0)).xxxx, (r3).xyxx, (input.position).xyxx)).xy, r3.zw);
    r3 = vec4<f32>(r3.xy, (((r2).yyyy) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zzzw))).zw);
    r0 = vec4<f32>((((r0).yyyy) * ((r3).zwzz)).xy, r0.zw);
    r0 = vec4<f32>((fma((vec4<f32>(0.0)).yyyy, (r0).xyxx, (r3).xyxx)).xy, r0.zw);
    r3 = vec4<f32>((((r2).zzzz) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zwzz))).xy, r3.zw);
    r3 = vec4<f32>((((r0).zzzz) * ((r3).xyxx)).xy, r3.zw);
    r0 = vec4<f32>((fma((vec4<f32>(0.0)).zzzz, (r3).xyxx, (r0).xyxx)).xy, r0.zw);
    r3 = vec4<f32>((((r2).wwww) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zwzz))).xy, r3.zw);
    r0.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((r1).xyzw).xyzw))).z;
    r1 = vec4<f32>((((r0).wwww) * ((r3).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((fma((vec4<f32>(0.0)).wwww, (r1).xyxx, (r0).xyxx)).xy, r1.zw);
    r1.z = (((r0).zzzz) + ((input.position).zzzz)).z;
    r1.w = (vec4<f32>(1.0)).w;
    r0.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    let primary_vertex = ((r0).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    o0.w = ((r0).wwww).w;
    o5 = (r0).xyzw;
    o1 = (input.color).xyzw;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    o2 = vec4<f32>(o2.xy, ((vec4<f32>(input.light, 0.0, 1.0)).xxxy).zw);
    o3 = vec4<f32>(o3.xy, (fma((r1).xxxy, (material.values[4]).xxxy, (material.values[4]).zzzw)).zw);
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[0]).xzwx)).xyz, r0.w);
    let instruction_41 = ((r0).xxxx) * ((material.values[1]).zzzw);
    r0 = vec4<f32>(instruction_41.x, r0.y, r0.z, instruction_41.w);
    o3 = vec4<f32>((fma((r1).xyxx, (material.values[1]).xyxx, (r0).xwxx)).xy, o3.zw);
    r0 = vec4<f32>((((r0).yyyy) * ((material.values[2]).zwzz)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzz) * ((material.values[3]).zzzw)).zw);
    o4 = vec4<f32>(o4.xy, (fma((r1).xxxy, (material.values[3]).xxxy, (r0).zzzw)).zw);
    o4 = vec4<f32>((fma((r1).xyxx, (material.values[2]).xyxx, (r0).xyxx)).xy, o4.zw);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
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
    r1 = vec4<f32>((((r1).xxxx) * ((input.v5).xyzx)).xyz, r1.w);
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r1.w = (((r1).wwww) + ((r1).wwww)).w;
    r2 = vec4<f32>((fma((r0).xyzx, -((r1).wwww), (r1).xyzx)).xyz, r2.w);
    r2 = textureSample(image_5, image_5_sampler, ((r2).xyzx).xyz);
    r2 = vec4<f32>((fma((r2).xyzx, (r2).xyzx, -((material.values[13]).xyzx))).xyz, r2.w);
    r1.w = (fma((r0).wwww, (material.values[6]).wwww, (material.values[7]).wwww)).w;
    r1.w = (exp2((r1).wwww)).w;
    r1.w = (min((r1).wwww, vec4<f32>(1.0))).w;
    r2 = vec4<f32>((fma((r1).wwww, (r2).xyzx, (material.values[13]).xyzx)).xyz, r2.w);
    r0.z = (clamp(vec4<f32>(dot(((r0).xyzx).xyz, (-((r1).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r1.x = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r1.x = (clamp(fma((scene.sun_fog).yyyy, (r1).xxxx, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.z = ((-((r0).zzzz)) + (vec4<f32>(1.0))).z;
    r1.y = (((r0).zzzz) * ((r0).zzzz)).y;
    r1.y = (((r1).yyyy) * ((r1).yyyy)).y;
    r0.z = (((r0).zzzz) * ((r1).yyyy)).z;
    r0.z = (fma((material.values[10]).wwww, (r0).zzzz, (material.values[10]).zzzz)).z;
    r1 = vec4<f32>(r1.x, (fma((r0).xxyx, (material.values[11]).zzzz, (input.v2).xxyx)).yz, r1.w);
    r3 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r1).yzyy).xy);
    r1 = vec4<f32>(r1.x, (fma((material.values[7]).xxyz, (r3).yyyy, (material.values[6]).xxyz)).yzw);
    r3 = vec4<f32>((fma((material.values[9]).xyzx, (r3).yyyy, (material.values[8]).xyzx)).xyz, r3.w);
    r4 = vec4<f32>((((r1).yzwy) + (-((r3).xyzx))).xyz, r4.w);
    r3 = vec4<f32>((fma((r0).zzzz, (r4).xyzx, (r3).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * ((material.values[14]).xyzx)).xyz, r3.w);
    r2 = vec4<f32>((fma((r2).xyzx, (material.values[12]).xyzx, -((r3).xyzx))).xyz, r2.w);
    r2 = vec4<f32>((fma((r0).zzzz, (r2).xyzx, (r3).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((((r0).xyxx) * ((material.values[11]).wwww)).xy, r3.zw);
    r0 = vec4<f32>((((r0).xyxx) * ((material.values[15]).yyyy)).xy, r0.zw);
    r0.z = (sqrt((r3).wwww)).z;
    r3 = vec4<f32>((fma((r3).xyxx, (r0).zzzz, (input.v3).zwzz)).xy, r3.zw);
    r4 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((r3).xyxx).xy);
    r3 = vec4<f32>((((r4).xyzx) * ((r4).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * ((material.values[14]).xyzx)).xyz, r3.w);
    r1 = vec4<f32>(r1.x, (fma((r3).xxyz, (r1).yyzw, -((r3).xxyz))).yzw);
    r1 = vec4<f32>(r1.x, (fma((r3).wwww, (r1).yyzw, (r3).xxyz)).yzw);
    r2 = vec4<f32>(((-((r1).yzwy)) + ((r2).xyzx)).xyz, r2.w);
    r1 = vec4<f32>(r1.x, (fma((r3).wwww, (r2).xxyz, (r1).yyzw)).yzw);
    r2 = vec4<f32>((((input.position).xyxx) * ((frame.render_target_size).zwzz)).xy, r2.zw);
    r2 = textureSample(float_z, float_z_sampler, ((r2).xyxx).xy);
    r0.z = (max(abs((r2).xxxx), vec4<f32>(9.99999993922529e-09))).z;
    r0.z = (((frame.z_near).xxxx) / ((r0).zzzz)).z;
    r0.z = (((r0).zzzz) + (-((input.v5).wwww))).z;
    r0.z = (clamp(((r0).zzzz) * ((material.values[15]).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0 = vec4<f32>((fma((r0).xyxx, (r0).zzzz, (input.position).xyxx)).xy, r0.zw);
    r0.z = (clamp(fma((input.v5).wwww, vec4<f32>(0.00039999998989515007), (r0).zzzz), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0 = vec4<f32>((((r0).xyxx) * ((frame.render_target_size).zwzz)).xy, r0.zw);
    r2 = textureSample(image_4, image_4_sampler, ((r0).xyxx).xy);
    r2 = vec4<f32>((((r2).xyzx) * ((r2).xyzx)).xyz, r2.w);
    r1 = vec4<f32>(r1.x, (fma(-((r2).xxyz), (scene.hdr_control0).zzzz, (r1).yyzw)).yzw);
    r2 = vec4<f32>((((r2).xyzx) * ((scene.hdr_control0).zzzz)).xyz, r2.w);
    r0.x = (((input.v1).wwww) * ((material.values[15]).wwww)).x;
    r0.x = (((r0).zzzz) * ((r0).xxxx)).x;
    r0 = vec4<f32>((fma((r0).xxxx, (r1).yzwy, (r2).xyzx)).xyz, r0.w);
    r2 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = fma((r1).xxxx, (r2).xyzw, (scene.fog_color).xyzw);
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
