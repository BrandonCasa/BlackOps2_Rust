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
@group(3) @binding(0) var<uniform> frame: NativeFxFrame;
@group(3) @binding(1) var float_z: texture_2d<f32>;
@group(3) @binding(2) var float_z_sampler: sampler;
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
    @location(12) geometric_normal: vec3<f32>,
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
    o2 = (input.color).xyzw;
    r0 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r1.w);
    r3 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r1.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    o3 = vec4<f32>((((r0).xxxx) * ((r1).xyzx)).xyz, o3.w);
    o3.w = (vec4<f32>(0.0)).w;
    o4 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o4.zw);
    let primary_vertex = ((r2).xyzw).xyz;
    r0.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    r0.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    r0.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    o5 = (r0).xyzw;
    o6 = (r0).xyzw;
    var result: SourceVaryings;
    result.position = o6;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    let decoded = select(2.0 * input.normal.xyz, 2.0 * input.normal.xyz - vec3<f32>(2.0),
        input.normal.xyz >= vec3<f32>(0.5));
    result.geometric_normal = vec3<f32>(dot(decoded, object.world_rows[0].xyz),
        dot(decoded, object.world_rows[1].xyz), dot(decoded, object.world_rows[2].xyz));
    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
    let surface_normal = input.geometric_normal;
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    r0 = vec4<f32>((((input.position).xyxx) / ((scene.target_size).xyxx)).xy, r0.zw);
    r0 = textureSample(float_z, float_z_sampler, ((r0).xyxx).xy);
    r0.x = (max(abs((r0).xxxx), vec4<f32>(9.99999993922529e-09))).x;
    r0.x = (((frame.z_near).xxxx) / ((r0).xxxx)).x;
    r0.x = (((r0).xxxx) + (-((input.v5).wwww))).x;
    r0.y = (max((material.values[4]).yyyy, vec4<f32>(9.999999747378752e-05))).y;
    r0.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy)).y;
    r0.y = (min((r0).yyyy, vec4<f32>(1.0))).y;
    r0.x = (clamp(((r0).yyyy) * ((r0).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.y = ((-((r0).xxxx)) + (vec4<f32>(1.0))).y;
    r0.z = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).z;
    r0.w = (sqrt((r0).zzzz)).w;
    r0.z = (inverseSqrt((r0).zzzz)).z;
    r1 = vec4<f32>((((r0).zzzz) * ((input.v1).xyzx)).xyz, r1.w);
    r0.z = (clamp(((r0).wwww) / ((material.values[4]).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r0.w = (fma(-((material.values[4]).zzzz), vec4<f32>(0.800000011920929), (r0).wwww)).w;
    r0.x = (fma((r0).zzzz, (r0).yyyy, (r0).xxxx)).x;
    r0.y = (((material.values[4]).zzzz) * (vec4<f32>(0.20000000298023224))).y;
    r0.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy)).y;
    r0.y = (clamp(((r0).yyyy) * ((r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.z = (fma((r0).yyyy, vec4<f32>(-2.0), vec4<f32>(3.0))).z;
    r0.y = (((r0).yyyy) * ((r0).yyyy)).y;
    r0.y = (fma(-((r0).zzzz), (r0).yyyy, vec4<f32>(1.0))).y;
    r0.x = (((r0).yyyy) * ((r0).xxxx)).x;
    r0.y = (vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz))).y;
    r0.y = (inverseSqrt((r0).yyyy)).y;
    r0 = vec4<f32>(r0.x, (((r0).yyyy) * ((input.v3).xxyz)).yzw);
    r0.y = (clamp(vec4<f32>(dot((-((r1).xyzx)).xyz, ((r0).yzwy).xyz)), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.y = (log2((r0).yyyy)).y;
    r0.y = (((r0).yyyy) * ((material.values[2]).yyyy)).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.y = (((r0).yyyy) * ((material.values[2]).zzzz)).y;
    r0 = vec4<f32>(r0.xy, (((scene.world.game_time).wwww) * ((material.values[0]).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((material.values[0]).xxxy)).zw);
    r0 = vec4<f32>(r0.xy, (fract((r0).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (fma((input.v4).xxxy, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r1 = sample_material(scene.world.texture_mip_scale, image_1, image_1_sampler, ((r0).zwzz).xy);
    r1.w = (((r0).yyyy) * ((r1).yyyy)).w;
    r0 = vec4<f32>(r0.x, (((scene.world.game_time).wwww) * ((material.values[3]).zzwz)).yz, r0.w);
    r0 = vec4<f32>(r0.x, (((r0).yyzy) * ((material.values[3]).xxyx)).yz, r0.w);
    r0 = vec4<f32>(r0.x, (fract((r0).yyzy)).yz, r0.w);
    r0 = vec4<f32>(r0.x, (fma((input.v4).xxyx, (material.values[3]).xxyx, (r0).yyzy)).yz, r0.w);
    let instruction_42 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((r0).yzyy).xy);
    r2 = instruction_42;
    surface_diffuse = instruction_42.rgb * instruction_42.rgb;
    r0 = vec4<f32>(r0.x, (fma((r2).xxyx, vec4<f32>(0.0, 2.0, 2.0, 0.0), vec4<f32>(0.0, -1.0, -1.0, 0.0))).yz, r0.w);
    r0 = vec4<f32>(r0.x, (fma((r0).yyzy, (material.values[2]).wwww, (input.v4).xxyx)).yz, r0.w);
    r2 = vec4<f32>((((scene.world.game_time).wwww) * ((material.values[1]).zwzz)).xy, r2.zw);
    r2 = vec4<f32>((((r2).xyxx) * ((material.values[1]).xyxx)).xy, r2.zw);
    r2 = vec4<f32>((fract((r2).xyxx)).xy, r2.zw);
    r0 = vec4<f32>(r0.x, (fma((r0).yyzy, (material.values[1]).xxyx, (r2).xxyx)).yz, r0.w);
    let instruction_49 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((r0).yzyy).xy);
    r2 = instruction_49;
    surface_diffuse = instruction_49.rgb * instruction_49.rgb;
    r1 = vec4<f32>(((r2).xyzx).xyz, r1.w);
    r1 = ((r1).xyzw) * ((input.v2).xyzw);
    r0.x = (((r0).xxxx) * ((r1).wwww)).x;
    r0 = vec4<f32>(r0.x, (((r1).xxyz) * ((material.values[2]).xxxx)).yzw);
    r0 = vec4<f32>(r0.x, (fma((r0).yyzw, (r0).yyzw, -((input.v0).xxyz))).yzw);
    r0 = vec4<f32>(r0.x, (fma((input.v1).wwww, (r0).yyzw, (input.v0).xxyz)).yzw);
    r0 = vec4<f32>(r0.x, (((r0).yyzw) * ((scene.world.hdr_control0).xxxx)).yzw);
    o0 = sqrt((r0).yzwx);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
