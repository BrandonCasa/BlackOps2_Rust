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
@group(2) @binding(2) var reflection_probe: texture_cube<f32>;
@group(2) @binding(3) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(4) v4: vec4<f32>,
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
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    o0 = vec4<f32>(((r1).xyzx).xyz, o0.w);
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
    o1 = vec4<f32>(((r0).xyzx).xyz, o1.w);
    o1.w = (vec4<f32>(0.0)).w;
    r2 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r2.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r2).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r2.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r2.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(1.0)).w;
    r2.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r2).zzzz) + ((r0).xxxx)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r2).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    r0.w = (((r2).xxxx) + ((r2).wwww)).w;
    r0.w = (fma((object.grid_lighting_sh0).wwww, (r2).yyyy, (r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((object.grid_lighting_sh0).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((max((r2).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r2.w);
    r3 = vec4<f32>((((input.light).xyzx) * ((input.light).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r3.w);
    r2 = vec4<f32>((((r3).xyzx) / ((r2).xyzx)).xyz, r2.w);
    o4 = vec4<f32>((((r3).xyzx) / ((r0).xyzx)).xyz, o4.w);
    o2 = vec4<f32>(o2.xy, ((r2).xxxy).zw);
    o4.w = ((r2).zzzz).w;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    o3 = vec4<f32>(((object.grid_lighting_coords_and_vis).xyzx).xyz, o3.w);
    o3.w = ((input.light).wwww).w;
    let primary_vertex = ((r1).xyzw).xyz;
    o5.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o5.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o5.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o5.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o5;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v4 = o4;
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal: vec3<f32>;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    r0.x = (((scene.world.game_time).wwww) * ((material.values[0]).xxxx)).x;
    r0.y = (((material.values[0]).zzzz) * ((material.values[0]).yyyy)).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) >= (-((r0).xxxx))))).z;
    r0.x = (fract(abs((r0).xxxx))).x;
    r0.x = (select(-((r0).xxxx), (r0).xxxx, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).yyyy) * ((r0).xxxx)).x;
    r0.x = (floor((r0).xxxx)).x;
    r0.x = (((r0).xxxx) / ((material.values[0]).yyyy)).x;
    r0.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) >= (-((r0).xxxx))))).y;
    r0.z = (fract(abs((r0).xxxx))).z;
    r1.y = (floor((r0).xxxx)).y;
    r0.x = (select(-((r0).zzzz), (r0).zzzz, bitcast<vec4<u32>>((r0).yyyy) != vec4<u32>(0u))).x;
    r1.x = (((r0).xxxx) * ((material.values[0]).yyyy)).x;
    r0 = vec4<f32>((((r1).xyxx) / ((material.values[0]).yzyy)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (fract((input.v2).xxxy)).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) + (vec4<f32>(0.0, 0.0, -0.5, -0.5))).zw);
    r0 = vec4<f32>(r0.xy, (fma((r0).zzzw, (material.values[1]).xxxx, vec4<f32>(0.0, 0.0, 0.5, 0.5))).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) / ((material.values[0]).yyyz)).zw);
    r0 = vec4<f32>((((r0).xyxx) + ((r0).zwzz)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (dpdx((input.v2).xxxy)).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((material.values[1]).xxxx)).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) / ((material.values[0]).yyyz)).zw);
    r1 = vec4<f32>((dpdy((input.v2).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * ((material.values[1]).xxxx)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) / ((material.values[0]).yzyy)).xy, r1.zw);
    let instruction_26 = textureSampleGrad(image_0, image_0_sampler, ((r0).xyxx).xy, ((r0).zwzz).xy, ((r1).xyxx).xy);
    r0 = instruction_26;
    surface_diffuse = instruction_26.rgb * instruction_26.rgb;
    r0 = ((r0).xyzw) * ((material.values[1]).yyyy);
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    let instruction_29 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r0.w);
    surface_diffuse = instruction_29.xyz;
    r0.w = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((input.v1).xyzx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((input.v0).xyzx).xyz, ((input.v0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((input.v0).xyzx)).xyz, r2.w);
    r0.w = (vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r1).xyzx).xyz;
    r1 = vec4<f32>((fma((r1).xyzx, -((r0).wwww), (r2).xyzx)).xyz, r1.w);
    r1 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r1).xyzx).xyz, probe_mip(surface_normal, (vec4<f32>(0.0)).x));
    r0.w = (((r1).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[0]).wwww)).xyz, r1.w);
    r0 = vec4<f32>((fma((r1).xyzx, (input.v4).xyzx, (r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
