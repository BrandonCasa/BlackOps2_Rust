struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var reflection_probe: texture_cube<f32>;
@group(2) @binding(5) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
@group(1) @binding(1) var<uniform> scripts: NativeModelScriptInputs;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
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
    var o6: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    r0 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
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
    r1.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.world.sun_fog).yyyy, (r1).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = fma((r1).yyyy, (r0).xyzw, (scene.world.fog_color).xyzw);
    o0 = vec4<f32>(((r0).xyzx).xyz, o0.w);
    r0.x = (fma((scene.world.fog_consts).wwww, (r2).zzzz, (scene.world.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r0.y = (((r2).zzzz) * ((scene.world.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r0.x = (fma((r0).xxxx, (r1).xxxx, (scene.world.fog_consts).zzzz)).x;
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
    o4 = (object.grid_lighting_coords_and_vis).xyzw;
    r1 = vec4<f32>((((r0).yzyy) * ((r0).yzyy)).xy, r1.zw);
    r3.w = (fma((r0).xxxx, (r0).xxxx, -((r1).xxxx))).w;
    r3 = vec4<f32>((((r0).zyxz) * ((r0).xzyx)).xyz, r3.w);
    r1.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r1.z = (vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(1.0)).w;
    r1.w = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).w;
    r0.x = (vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw))).x;
    r0.x = (((r1).zzzz) + ((r0).xxxx)).x;
    r0.x = (fma((object.reflection_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r0.w);
    r0.w = (((r1).xxxx) + ((r1).wwww)).w;
    r0.w = (fma((object.grid_lighting_sh0).wwww, (r1).yyyy, (r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((object.grid_lighting_sh0).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((max((r1).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r1.w);
    o5 = vec4<f32>((((r1).xyzx) / ((r0).xyzx)).xyz, o5.w);
    let primary_vertex = ((r2).xyzw).xyz;
    o6.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o6.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o6.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o6.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o6;
    result.v0 = o0;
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
    r0.x = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>(r0.x, (((r0).xxxx) * ((input.v1).xxyz)).yzw);
    r1 = vec4<f32>((fma(-((input.v1).xyzx), (r0).xxxx, (scene.world.sun_position).xyzx)).xyz, r1.w);
    r0.x = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r2 = vec4<f32>((((r0).xxxx) * ((input.v2).xyzx)).xyz, r2.w);
    r0.x = (vec4<f32>(dot(((r0).yzwy).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (((r0).xxxx) + ((r0).xxxx)).x;
    surface_normal = ((r2).xyzx).xyz;
    r3 = vec4<f32>((fma((r2).xyzx, -((r0).xxxx), (r0).yzwy)).xyz, r3.w);
    r0.x = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, (-((r0).yzwy)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.x = (((r0).xxxx) * (vec4<f32>(-9.279999732971191))).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(0.4749999940395355))).x;
    r0.x = (fma((r0).xxxx, vec4<f32>(1.0416667461395264), vec4<f32>(0.0026042000390589237))).x;
    r3 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r3).xyzx).xyz, probe_mip(surface_normal, (vec4<f32>(0.0)).x));
    r0.y = (((r3).wwww) + (vec4<f32>(9.999999974752427e-07))).y;
    r0.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy)).y;
    r0 = vec4<f32>(r0.x, (((r0).yyyy) * ((r3).xxyz)).yzw);
    r1.w = ((-((r0).xxxx)) + (vec4<f32>(1.0))).w;
    r0.x = (fma((r1).wwww, vec4<f32>(0.03999999910593033), (r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((r0).yzwy)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[0]).wwww)).xyz, r0.w);
    r0.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r0.w = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r1.x = (clamp(vec4<f32>(dot(((r1).xyzx).xyz, ((scene.world.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r1.y = (clamp(vec4<f32>(dot(((r2).xyzx).xyz, ((scene.world.sun_position).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.w = (log2((r0).wwww)).w;
    r0.w = (((r0).wwww) * (vec4<f32>(8192.0))).w;
    r0.w = (exp2((r0).wwww)).w;
    r0.w = (((r0).wwww) * (vec4<f32>(1024.25))).w;
    r1.z = (fma((r1).xxxx, (r1).xxxx, vec4<f32>(0.009999999776482582))).z;
    r1.x = (((r1).xxxx) * (vec4<f32>(-10.0))).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.x = (fma((r1).xxxx, vec4<f32>(0.9599999785423279), vec4<f32>(0.03999999910593033))).x;
    r1.y = (((r1).yyyy) / ((r1).zzzz)).y;
    r0.w = (((r0).wwww) * ((r1).yyyy)).w;
    r0.w = (((r1).xxxx) * ((r0).wwww)).w;
    r1 = vec4<f32>((((input.v4).wwww) * ((scene.world.sun_diffuse).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r0).wwww) * ((r1).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((r0).xyzx, (input.v5).xyzx, (r1).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((((scene.world.game_time).wwww) * ((material.values[0]).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * ((material.values[0]).zzzz)).xy, r1.zw);
    r1 = vec4<f32>((fract((r1).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((fma((input.v3).xyxx, (material.values[0]).zzzz, (r1).xyxx)).xy, r1.zw);
    r1 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((r1).xyxx).xy);
    let instruction_48 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r2 = instruction_48;
    surface_diffuse = instruction_48.rgb * instruction_48.rgb;
    r3 = ((r1).xyzw) * ((r2).xyzw);
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, (vec4<f32>(0.30000001192092896, 0.5899999737739563, 0.10999999940395355, 0.0)).xyz))).w;
    r1 = vec4<f32>((fma(-((r2).xyzx), (r1).xyzx, (r0).wwww)).xyz, r1.w);
    r1.w = (vec4<f32>(0.0)).w;
    r1 = fma((scripts.vectors[0]).xxxx, (r1).xyzw, (r3).xyzw);
    r0.w = ((-((material.values[1]).xxxx)) + ((material.values[1]).yyyy)).w;
    r0.w = (fma((scripts.vectors[0]).xxxx, (r0).wwww, (material.values[1]).xxxx)).w;
    r1 = ((r0).wwww) * ((r1).xyzw);
    capture_emission(((r1).xyzx).xyz * ((r1).xyzx).xyz);
    r0 = vec4<f32>((fma((r1).xyzx, (r1).xyzx, (r0).xyzx)).xyz, r0.w);
    o0.w = (sqrt((r1).wwww)).w;
    r0 = vec4<f32>((((r0).xyzx) + (-((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
