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
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(6) v6: vec4<f32>,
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
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    r0.x = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1 = vec4<f32>(((input.position).xyzx).xyz, r1.w);
    r1.w = (vec4<f32>(1.0)).w;
    r2.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r0.y = (fma((scene.world.fog_consts).wwww, (r2).zzzz, (scene.world.fog_consts).xxxx)).y;
    r0.z = (min((r0).yyyy, vec4<f32>(64.0))).z;
    r0.z = (((r0).zzzz) * (vec4<f32>(1.4426950216293335))).z;
    r0.z = (exp2((r0).zzzz)).z;
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).yyyy) < (vec4<f32>(0.0))))).w;
    r0.y = (((r0).yyyy) + (vec4<f32>(1.0))).y;
    r0.y = (select((r0).yyyy, (r0).zzzz, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u))).y;
    r0.y = (((r0).yyyy) + (-((scene.world.fog_consts2).xxxx))).y;
    r0.z = (((r2).zzzz) * ((scene.world.fog_consts).wwww)).z;
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).zzzz)) < (vec4<f32>(9.999999747378752e-05))))).w;
    r0.z = (select((r0).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u))).z;
    r0.y = (((r0).yyyy) / ((r0).zzzz)).y;
    r0.x = (select((r0).yyyy, (r0).xxxx, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r2.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r2.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r2.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r0.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r0.z = (sqrt((r0).yyyy)).z;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r1 = vec4<f32>((((r0).yyyy) * ((r2).xyzx)).xyz, r1.w);
    r0.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r1).xyzx).xyz))).y;
    r0.y = (clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (fma((r0).xxxx, (r0).zzzz, (scene.world.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r1 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = fma((r0).yyyy, (r1).xyzw, (scene.world.fog_color).xyzw);
    o0.w = (fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0))).w;
    o5 = vec4<f32>(((r1).xyzx).xyz, o5.w);
    o0 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o0.zw);
    o0.z = (vec4<f32>(0.0)).z;
    o1 = vec4<f32>(((object.grid_lighting_coords_and_vis).xyzx).xyz, o1.w);
    o1.w = ((input.light).wwww).w;
    r0.x = (vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r0.y = (vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r0.z = (vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>((select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r3.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0 = vec4<f32>((fma((r0).xyzx, (r0).wwww, -((r3).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((material.values[0]).xxxx, (r0).xyzx, (r3).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((((r0).wwww) * ((r0).xyzx)).xyz, r0.w);
    o2 = vec4<f32>(((r0).xyzx).xyz, o2.w);
    o2.w = (vec4<f32>(0.0)).w;
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>((select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r3.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.x = (vec4<f32>(dot(((r3).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r1 = vec4<f32>((fma(-((r0).xyzx), (r1).xxxx, (r3).xyzx)).xyz, r1.w);
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    o3 = vec4<f32>(((r1).xyzx).xyz, o3.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r1).yzxy)).xyz, r3.w);
    r1 = vec4<f32>((fma((r0).yzxy, (r1).zxyz, -((r3).xyzx))).xyz, r1.w);
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r3.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).x;
    r1.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r3).xxxx) + -(bitcast<vec4<i32>>((r1).wwww)))).w;
    r1.w = (vec4<f32>(bitcast<vec4<i32>>((r1).wwww))).w;
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    o4 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, o4.w);
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r1.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r0.x = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r1).xxxx) + ((r0).xxxx)).x;
    r0.x = (fma((object.grid_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.grid_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    r1 = vec4<f32>((((input.light).xyzx) * ((input.light).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r1.w);
    r0 = vec4<f32>((((r1).xyzx) / ((r0).xyzx)).xyz, r0.w);
    o6 = vec4<f32>((((r0).xyzx) * ((input.color).wwww)).xyz, o6.w);
    let primary_vertex = ((r2).xyzw).xyz;
    o7.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o7.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o7.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o7.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o7;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.primary = vec4<f32>(primary_vertex, o0.w);
    result.visibility = o1.w;
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    var surface_normal: vec3<f32>;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    r0.x = (vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    let instruction_2 = ((r0).xxxx) * ((input.v3).xyzx);
    r0 = vec4<f32>(instruction_2.x, instruction_2.y, instruction_2.z, r0.w);
    surface_normal = instruction_2.xyz;
    r1 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v0).xyxx).xy);
    r1 = vec4<f32>((fma((r1).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0))).xy, r1.zw);
    r0 = vec4<f32>((((r0).xyzx) * ((r1).xxxx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r0 = vec4<f32>((fma((input.v2).xyzx, (r0).wwww, (r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((input.v4).xyzx).xyz, ((input.v4).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    let instruction_11 = ((r0).wwww) * ((input.v4).xxyz);
    r1 = vec4<f32>(instruction_11.x, r1.y, instruction_11.z, instruction_11.w);
    surface_normal = instruction_11.xzw;
    r0 = vec4<f32>((fma((r1).yyyy, (r1).xzwx, (r0).xyzx)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    let instruction_15 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r0.w);
    surface_normal = instruction_15.xyz;
    r0.w = (max(abs((r0).zzzz), abs((r0).yyyy))).w;
    r0.w = (max((r0).wwww, abs((r0).xxxx))).w;
    r0 = vec4<f32>((((r0).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) / ((r0).wwww)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + ((input.v1).xyzx)).xyz, r0.w);
    r0 = textureSample(model_lighting, model_lighting_sampler, ((r0).xyzx).xyz);
    r0 = vec4<f32>((((r0).xyzx) * ((r0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((input.v6).xyzx)).xyz, r0.w);
    let instruction_24 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v0).xyxx).xy);
    r1 = instruction_24;
    surface_diffuse = instruction_24.rgb * instruction_24.rgb;
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[1]).xyzx)).xyz, r1.w);
    o0.w = (clamp(((r1).wwww) + ((r1).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    let instruction_27 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_27.x, instruction_27.y, instruction_27.z, r1.w);
    surface_diffuse = instruction_27.xyz;
    r0 = vec4<f32>((((r0).xyzx) * ((r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), -((input.v5).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v0).wwww, (r0).xyzx, (input.v5).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
