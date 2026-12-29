struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(2) @binding(2) var reflection_probe: texture_cube<f32>;
@group(2) @binding(3) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
@group(1) @binding(1) var<uniform> scripts: NativeModelScriptInputs;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(3) v3: vec4<f32>,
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
    var r4: vec4<f32>;
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    o0 = vec4<f32>(((r1).xyzx).xyz, o0.w);
    o1.w = (vec4<f32>(0.0)).w;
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
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    r2 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r2.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r2).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r2.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r2.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(1.0)).w;
    r2.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.w = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.w = (((r2).zzzz) + ((r0).wwww)).w;
    r0.w = (fma((object.reflection_lighting_sh0).wwww, (r2).yyyy, (r0).wwww)).w;
    r3 = vec4<f32>((((r0).wwww) * ((object.reflection_lighting_sh0).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((max((r3).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r3.w);
    r0.w = (((r2).xxxx) + ((r2).wwww)).w;
    r0.w = (fma((object.grid_lighting_sh0).wwww, (r2).yyyy, (r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((object.grid_lighting_sh0).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((max((r2).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r2.w);
    o3 = vec4<f32>((((r2).xyzx) / ((r3).xyzx)).xyz, o3.w);
    r2 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r2 = vec4<f32>((select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r2.w);
    r3.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r2).yzxy)).xyz, r3.w);
    r3 = vec4<f32>((fma((r0).yzxy, (r2).zxyz, -((r3).xyzx))).xyz, r3.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r2.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).w;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).wwww) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    r0.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot((-((r1).xyzx)).xyz, (-((r1).xyzx)).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r4 = vec4<f32>((((r0).wwww) * (-((r1).xyzx))).xyz, r4.w);
    r3.y = (vec4<f32>(dot(((r4).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r3.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r0 = vec4<f32>(r0.x, ((-((r3).xxyx)) / ((r0).xxxx)).yz, r0.w);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).x;
    r0 = vec4<f32>((bitcast<vec4<f32>>(bitcast<vec4<u32>>((r0).yzyy) & bitcast<vec4<u32>>((r0).xxxx))).xy, r0.zw);
    r0.z = (((material.values[3]).xxxx) + (vec4<f32>(9.999999747378752e-06))).z;
    r0 = vec4<f32>((((r0).zzzz) * ((r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((((r0).xyxx) * ((material.values[0]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((vec4<f32>(input.uv, 0.0, 1.0)).xxxy) + (-((material.values[2]).zzzw))).zw);
    r0 = vec4<f32>((fma((r0).zwzz, (material.values[0]).xyxx, (r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((material.values[0]).zwzz, (material.values[0]).xyxx, (r0).xyxx)).xy, r0.zw);
    r0.z = (fma((material.values[2]).yyyy, (scene.world.game_time).wwww, vec4<f32>(1.0))).z;
    r0.z = (((r0).zzzz) * ((material.values[2]).xxxx)).z;
    r0.z = (((r0).zzzz) * (vec4<f32>(6.283185005187988))).z;
    let angle72 = (r0).zzzz;
    r2.x = (sin(angle72)).x;
    r3.x = (cos(angle72)).x;
    r4.z = ((r2).xxxx).z;
    r4.y = ((r3).xxxx).y;
    r4.x = (-((r2).xxxx)).x;
    r2.y = (vec4<f32>(dot(((r4).xyxx).xy, ((r0).xyxx).xy))).y;
    r2.x = (vec4<f32>(dot(((r4).yzyy).xy, ((r0).xyxx).xy))).x;
    r0 = vec4<f32>((((scene.world.game_time).wwww) * ((material.values[1]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((r0).xyxx, (material.values[0]).xyxx, (r2).xyxx)).xy, r0.zw);
    o4 = vec4<f32>((((r0).xyxx) + ((material.values[2]).zwzz)).xy, o4.zw);
    o4 = vec4<f32>(o4.xy, (vec4<f32>(0.0, 0.0, 0.0, 0.0)).zw);
    let primary_vertex = ((r1).xyzw).xyz;
    o5.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o5.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o5.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o5.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o5;
    result.v0 = o0;
    result.v1 = o1;
    result.v3 = o3;
    result.v4 = o4;
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal: vec3<f32>;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    r0.x = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((input.v1).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v0).xyzx).xyz, ((input.v0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((input.v0).xyzx)).xyz, r1.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (((r0).wwww) + ((r0).wwww)).w;
    surface_normal = ((r0).xyzx).xyz;
    r0 = vec4<f32>((fma((r0).xyzx, -((r0).wwww), (r1).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((fma((material.values[5]).yyyy, vec4<f32>(0.25, -4.0, 0.0, 0.0), vec4<f32>(0.75, 4.0, 0.0, 0.0))).xy, r1.zw);
    r0 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r0).xyzx).xyz, probe_mip(surface_normal, ((r1).yyyy).x));
    r1.x = (clamp((r1).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.w = (((r0).wwww) + (vec4<f32>(9.999999974752427e-07))).w;
    r0.w = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r1).xxxx) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[5]).zzzz)).xyz, r0.w);
    r0.w = (clamp((scripts.vectors[0]).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.w = ((-((r0).wwww)) + (vec4<f32>(1.0))).w;
    r0.w = (((r0).wwww) * ((material.values[4]).zzzz)).w;
    let instruction_20 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v4).xyxx).xy);
    r1 = instruction_20;
    surface_diffuse = instruction_20.rgb * instruction_20.rgb;
    r0.w = (((r0).wwww) * ((r1).wwww)).w;
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[4]).wwww)).xyz, r1.w);
    let instruction_25 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_25.x, instruction_25.y, instruction_25.z, r1.w);
    surface_diffuse = instruction_25.xyz;
    r0 = vec4<f32>((fma((r0).xyzx, (input.v3).xyzx, (r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
