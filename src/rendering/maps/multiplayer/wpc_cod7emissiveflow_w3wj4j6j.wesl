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
    var r3: vec4<f32>;
    var r4: vec4<f32>;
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
    o6 = vec4<f32>(((r1).xyzx).xyz, o6.w);
    r0 = ((vec4<f32>(input.uv, 0.0, 1.0)).xyxy) * ((material.values[0]).xyxy);
    r1 = vec4<f32>((fma((material.values[0]).zwzz, (scene.game_time).wwww, (r0).zwzz)).xy, r1.zw);
    o1 = vec4<f32>(((r1).xyxx).xy, o1.zw);
    o7 = ((r1).xyxy) * ((material.values[3]).xyzw);
    r1 = vec4<f32>((((vec4<f32>(input.light, 0.0, 1.0)).xyzx) + ((vec4<f32>(input.light, 0.0, 1.0)).xyzx)).xyz, r1.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((vec4<f32>(input.light, 0.0, 1.0)).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((vec4<f32>(input.light, 0.0, 1.0)).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r1 = vec4<f32>((select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    o2 = vec4<f32>(((r1).xyzx).xyz, o2.w);
    r2 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r2 = vec4<f32>((select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r2.w);
    o3 = vec4<f32>(((r2).xyzx).xyz, o3.w);
    r3 = vec4<f32>((((r1).zxyz) * ((r2).yzxy)).xyz, r3.w);
    r1 = vec4<f32>((fma((r1).yzxy, (r2).zxyz, -((r3).xyzx))).xyz, r1.w);
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r2.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).x;
    r1.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).xxxx) + -(bitcast<vec4<i32>>((r1).wwww)))).w;
    r1.w = (vec4<f32>(bitcast<vec4<i32>>((r1).wwww))).w;
    o4 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, o4.w);
    r1 = ((scene.game_time).wwww) * ((material.values[2]).xyzw);
    o5 = fma((r0).xyzw, (material.values[1]).xyzw, (r1).xyzw);
    o8 = (input.color).xyzw;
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
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal: vec3<f32>;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    r0 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v7).xyxx).xy);
    r0.x = (((r0).yyyy) * ((input.v8).zzzz)).x;
    r0.x = (((r0).xxxx) * ((material.values[6]).wwww)).x;
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v5).xyxx).xy);
    r2 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v5).zwzz).xy);
    r0.x = (fma((r1).wwww, (r2).wwww, (r0).xxxx)).x;
    r1 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v7).zwzz).xy);
    r0.z = (((r1).wwww) + (vec4<f32>(-0.5))).z;
    r0.z = (clamp(fma((r0).zzzz, vec4<f32>(0.25), (input.v8).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0.w = (fma((r0).zzzz, vec4<f32>(-2.0), vec4<f32>(3.0))).w;
    r0.z = (((r0).zzzz) * ((r0).zzzz)).z;
    r0.y = (((r0).zzzz) * ((r0).wwww)).y;
    r0 = vec4<f32>((fma((r0).xyxx, (material.values[5]).xyxx, (material.values[5]).zwzz)).xy, r0.zw);
    r0 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((r0).xyxx).xy);
    let instruction_14 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r1 = instruction_14;
    surface_diffuse = instruction_14.rgb * instruction_14.rgb;
    r1 = vec4<f32>((fma((r1).xyxx, (material.values[4]).xxxx, (material.values[4]).yyyy)).xy, r1.zw);
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyxx)).xy, r1.zw);
    r0 = vec4<f32>((((r0).xyzx) * ((r0).xyzx)).xyz, r0.w);
    let instruction_18 = fma((r1).xxxx, (input.v3).xxyz, (input.v2).xxyz);
    r1 = vec4<f32>(instruction_18.x, r1.y, instruction_18.z, instruction_18.w);
    r1 = vec4<f32>((fma((r1).yyyy, (input.v4).xyzx, (r1).xzwx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    let instruction_22 = ((r0).wwww) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_22.x, instruction_22.y, instruction_22.z, r1.w);
    surface_normal = instruction_22.xyz;
    r0.w = (vec4<f32>(dot(((input.v6).xyzx).xyz, ((input.v6).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    let instruction_25 = ((r0).wwww) * ((input.v6).xyzx);
    r2 = vec4<f32>(instruction_25.x, instruction_25.y, instruction_25.z, r2.w);
    surface_normal = instruction_25.xyz;
    r0.w = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, (-((r2).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1 = vec4<f32>((((r0).xyzx) * ((material.values[6]).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[7]).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r1).xyzx, (r0).wwww, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(0.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
