struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
@group(1) @binding(2) var<uniform> draw: NativeModelDrawMatrices;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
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
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    let primary_vertex = ((r2).xyzw).xyz;
    o3.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o3.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o3.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o3.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o3;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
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
    r0.x = (fma((draw.parameter0).xxxx, vec4<f32>(0.0010000000474974513), vec4<f32>(0.0010000000474974513))).x;
    r0.x = (trunc((r0).xxxx)).x;
    r0.y = (fma(-((r0).xxxx), vec4<f32>(1000.0), (draw.parameter0).xxxx)).y;
    r0.z = (fma((r0).yyyy, vec4<f32>(0.009999999776482582), vec4<f32>(0.0010000000474974513))).z;
    r0.z = (trunc((r0).zzzz)).z;
    r0.y = (fma(-((r0).zzzz), vec4<f32>(100.0), (r0).yyyy)).y;
    r0.w = (fma((r0).yyyy, vec4<f32>(0.10000000149011612), vec4<f32>(0.0010000000474974513))).w;
    r0.w = (trunc((r0).wwww)).w;
    r0.y = (fma(-((r0).wwww), vec4<f32>(10.0), (r0).yyyy)).y;
    r1 = vec4<f32>((((input.v2).xxxx) + (vec4<f32>(-0.25, -0.5, -0.75, 0.0))).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[0]).xxxx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * (vec4<f32>(4.0, 4.0, 4.0, 0.0))).xyz, r1.w);
    r0.y = (fma((r0).yyyy, (material.values[0]).xxxx, (r1).zzzz)).y;
    r0.w = (fma((r0).wwww, (material.values[0]).xxxx, (r1).yyyy)).w;
    r0.z = (fma((r0).zzzz, (material.values[0]).xxxx, (r1).xxxx)).z;
    r1 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.v2).xxxx) < (vec4<f32>(0.25, 0.5, 0.75, 0.0))))).xyz, r1.w);
    r0.y = (select((r0).yyyy, (r0).wwww, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).y;
    r0.y = (select((r0).yyyy, (r0).zzzz, bitcast<vec4<u32>>((r1).yyyy) != vec4<u32>(0u))).y;
    r0.z = (((input.v2).xxxx) * ((material.values[0]).xxxx)).z;
    r0.z = (((r0).zzzz) * (vec4<f32>(4.0))).z;
    r0.x = (fma((r0).xxxx, (material.values[0]).xxxx, (r0).zzzz)).x;
    r0.x = (select((r0).yyyy, (r0).xxxx, bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u))).x;
    r0 = vec4<f32>(r0.xy, (dpdx((input.v2).xxxy)).zw);
    r1.x = (((material.values[0]).xxxx) * (vec4<f32>(4.0))).x;
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((r1).xxxx)).zw);
    r1 = vec4<f32>((dpdy((input.v2).xyxx)).xy, r1.zw);
    r0.y = ((input.v2).yyyy).y;
    let instruction_27 = textureSampleGrad(image_0, image_0_sampler, ((r0).xyxx).xy, ((r0).zwzz).xy, ((r1).xyxx).xy);
    r0 = instruction_27;
    surface_diffuse = instruction_27.rgb * instruction_27.rgb;
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[1]).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[0]).yyyy)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r0).xyzx, -((input.v0).xyzx))).xyz, r0.w);
    o0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
