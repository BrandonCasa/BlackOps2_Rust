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
@group(2) @binding(4) var reflection_probe: texture_cube<f32>;
@group(2) @binding(5) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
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
    r0 = vec4<f32>(((input.position).xyzx).xyz, r0.w);
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    let primary_vertex = ((r1).xyzw).xyz;
    o0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o0.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    o1 = (input.color).xyzw;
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
    r2 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r2.w);
    r3 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r3.zw);
    r2.w = (fma((r0).xxxx, (r0).xxxx, -((r3).xxxx))).w;
    r1.w = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).w;
    r2.x = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw))).x;
    r0.w = (vec4<f32>(1.0)).w;
    r2.y = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).y;
    r0.w = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    o3 = vec4<f32>(((r0).xyzx).xyz, o3.w);
    r0.x = (((r2).xxxx) + ((r0).wwww)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r3).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    r0.w = (((r1).wwww) + ((r2).yyyy)).w;
    r0.w = (fma((object.grid_lighting_sh0).wwww, (r3).yyyy, (r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * ((object.grid_lighting_sh0).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((max((r2).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r2.w);
    r3 = vec4<f32>((((input.light).xyzx) * ((input.light).xyzx)).xyz, r3.w);
    r3 = vec4<f32>((((r3).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r3.w);
    r2 = vec4<f32>((((r3).xyzx) / ((r2).xyzx)).xyz, r2.w);
    o7 = vec4<f32>((((r3).xyzx) / ((r0).xyzx)).xyz, o7.w);
    o2 = vec4<f32>(o2.xy, ((r2).xxxy).zw);
    o7.w = ((r2).zzzz).w;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    r0.x = (fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r0.y = (((r1).zzzz) * ((scene.world.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r0.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).y;
    r0.z = (sqrt((r0).yyyy)).z;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r2 = vec4<f32>((((r0).yyyy) * ((r1).xyzx)).xyz, r2.w);
    o5 = vec4<f32>(((r1).xyzx).xyz, o5.w);
    r0.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r0.y = (clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (fma((r0).xxxx, (r0).zzzz, (scene.world.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r1 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = fma((r0).yyyy, (r1).xyzw, (scene.world.fog_color).xyzw);
    o3.w = (fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0))).w;
    o4 = vec4<f32>(((r1).xyzx).xyz, o4.w);
    o5.w = (vec4<f32>(0.0)).w;
    o6 = vec4<f32>(((object.grid_lighting_coords_and_vis).xyzx).xyz, o6.w);
    o6.w = ((input.light).wwww).w;
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.primary = vec4<f32>(primary_vertex, o3.w);
    result.visibility = o6.w;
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    r1.x = (fma((r0).wwww, (input.v1).wwww, vec4<f32>(-0.501960813999176))).x;
    r0 = ((r0).wxyz) * ((input.v1).wxyz);
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    if bitcast<vec4<u32>>((r1).xxxx).x != 0u { discard; }
    r1.x = (vec4<f32>(dot(((input.v5).xyzx).xyz, ((input.v5).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    r1 = vec4<f32>((((r1).xxxx) * ((input.v5).xyzx)).xyz, r1.w);
    r1.w = (vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r2 = vec4<f32>((((r1).wwww) * ((input.v3).xyzx)).xyz, r2.w);
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r2).xyzx).xyz))).w;
    r1.w = (((r1).wwww) + ((r1).wwww)).w;
    surface_normal = ((r2).xyzx).xyz;
    r3 = vec4<f32>((fma((r2).xyzx, -((r1).wwww), (r1).xyzx)).xyz, r3.w);
    r1.x = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, (-((r1).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1.x = (((r1).xxxx) * (vec4<f32>(-9.279999732971191))).x;
    r1.x = (exp2((r1).xxxx)).x;
    r4 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((input.v2).xyxx).xy);
    r1.y = (fma((r4).wwww, vec4<f32>(-4.0), vec4<f32>(4.0))).y;
    r3 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r3).xyzx).xyz, probe_mip(surface_normal, ((r1).yyyy).x));
    r1.y = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).y;
    r1.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r1).yyyy)).y;
    r1 = vec4<f32>(r1.x, (((r1).yyyy) * ((r3).xxyz)).yzw);
    r3 = fma((r4).wwww, vec4<f32>(1.0416667461395264, 0.4749999940395355, 0.018229199573397636, 0.25), vec4<f32>(0.0, 0.0, -0.015625, 0.75));
    let instruction_23 = ((r4).xyzx) * ((r4).xyzx);
    r4 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, r4.w);
    capture_reflectance(instruction_23.xyz);
    r1.x = (min((r1).xxxx, (r3).yyyy)).x;
    r1.x = (fma((r3).xxxx, (r1).xxxx, (r3).zzzz)).x;
    r2.w = ((-((r1).xxxx)) + ((r3).wwww)).w;
    r3 = vec4<f32>((clamp(fma((r4).xyzx, (r2).wwww, (r1).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r3.w);
    r1 = vec4<f32>((((r1).yzwy) * ((r3).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[0]).yyyy)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v7).xyzx)).xyz, r1.w);
    r1.w = (max(abs((r2).zzzz), abs((r2).yyyy))).w;
    r1.w = (max((r1).wwww, abs((r2).xxxx))).w;
    r2 = vec4<f32>((((r2).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) / ((r1).wwww)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) + ((input.v6).xyzx)).xyz, r2.w);
    r2 = textureSample(model_lighting, model_lighting_sampler, ((r2).xyzx).xyz);
    r2 = vec4<f32>((((r2).xyzx) * ((r2).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * ((material.values[0]).zzzz)).xyz, r2.w);
    r3 = vec4<f32>(((input.v2).zwzz).xy, r3.zw);
    r3.z = ((input.v7).wwww).z;
    r2 = vec4<f32>((((r2).xyzx) * ((r3).xyzx)).xyz, r2.w);
    let instruction_42 = ((r0).yyzw) * ((r0).yyzw);
    r0 = vec4<f32>(r0.x, instruction_42.y, instruction_42.z, instruction_42.w);
    surface_diffuse = instruction_42.yzw;
    o0.w = ((r0).xxxx).w;
    r0 = vec4<f32>((((r0).yzwy) * ((r2).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), (r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v4).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v3).wwww, (r0).xyzx, (input.v4).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_specular_occlusion(material.values[0].x);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
