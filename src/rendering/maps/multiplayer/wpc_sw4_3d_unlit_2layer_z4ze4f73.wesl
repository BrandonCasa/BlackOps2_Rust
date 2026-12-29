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
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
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
    var r5: vec4<f32>;
    var r6: vec4<f32>;
    r0 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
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
    r1.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.sun_fog).yyyy, (r1).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0 = fma((r1).yyyy, (r0).xyzw, (scene.fog_color).xyzw);
    o0 = vec4<f32>(((r0).xyzx).xyz, o0.w);
    r0.x = (fma((scene.fog_consts).wwww, (r2).zzzz, (scene.fog_consts).xxxx)).x;
    r0.y = (min((r0).xxxx, vec4<f32>(64.0))).y;
    r0.y = (((r0).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r0.y = (exp2((r0).yyyy)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).z;
    r0.x = (((r0).xxxx) + (vec4<f32>(1.0))).x;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) + (-((scene.fog_consts2).xxxx))).x;
    r0.y = (((r2).zzzz) * ((scene.fog_consts).wwww)).y;
    r0.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r0.y = (select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).y;
    r0.x = (((r0).xxxx) / ((r0).yyyy)).x;
    r0.y = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.x = (select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u))).x;
    r0.x = (((r0).xxxx) * ((scene.fog_consts).yyyy)).x;
    r0.x = (fma((r0).xxxx, (r1).xxxx, (scene.fog_consts).zzzz)).x;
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
    r1 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r1 = vec4<f32>((select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r1.w);
    r3.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.w = (vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r1 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((((r0).zxyz) * ((r1).yzxy)).xyz, r3.w);
    r3 = vec4<f32>((fma((r0).yzxy, (r1).zxyz, -((r3).xyzx))).xyz, r3.w);
    r0.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).w;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).w;
    r0.w = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).wwww) + -(bitcast<vec4<i32>>((r0).wwww)))).w;
    r0.w = (vec4<f32>(bitcast<vec4<i32>>((r0).wwww))).w;
    r3 = vec4<f32>((((r0).wwww) * ((r3).xyzx)).xyz, r3.w);
    r0.w = (vec4<f32>(dot((-((r2).xyzx)).xyz, (-((r2).xyzx)).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r4 = vec4<f32>((((r0).wwww) * (-((r2).xyzx))).xyz, r4.w);
    r3.y = (vec4<f32>(dot(((r4).xyzx).xyz, ((r3).xyzx).xyz))).y;
    r3.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.x = (vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r1 = (-((r3).xyxy)) / ((r0).xxxx);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).x;
    r0 = bitcast<vec4<f32>>(bitcast<vec4<u32>>((r1).xyzw) & bitcast<vec4<u32>>((r0).xxxx));
    r1 = ((material.values[5]).yyxx) + (vec4<f32>(9.999999747378752e-06, 9.999999747378752e-06, 9.999999747378752e-06, 9.999999747378752e-06));
    r0 = ((r0).xyzw) * ((r1).xyzw);
    r0 = vec4<f32>((((r0).xyxx) * ((material.values[1]).zwzz)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((material.values[0]).xxxy)).zw);
    r1 = ((vec4<f32>(input.uv, 0.0, 1.0)).xyxy) + (-((material.values[4]).xyzw));
    r0 = vec4<f32>((fma((r1).xyxx, (material.values[1]).zwzz, (r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (fma((r1).zzzw, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (fma((material.values[0]).zzzw, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r0 = vec4<f32>((fma((material.values[2]).zwzz, (material.values[1]).zwzz, (r0).xyxx)).xy, r0.zw);
    r1 = vec4<f32>((fma((material.values[3]).wyww, (scene.game_time).wwww, vec4<f32>(1.0, 1.0, 0.0, 0.0))).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * ((material.values[3]).zxzz)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) * (vec4<f32>(6.283185005187988, 6.283185005187988, 0.0, 0.0))).xy, r1.zw);
    let angle87 = (r1).xxxx;
    r1.x = (sin(angle87)).x;
    r3.x = (cos(angle87)).x;
    let angle89 = (r1).yyyy;
    r4.x = (sin(angle89)).x;
    r5.x = (cos(angle89)).x;
    r6.z = ((r1).xxxx).z;
    r6.y = ((r3).xxxx).y;
    r6.x = (-((r1).xxxx)).x;
    r1.y = (vec4<f32>(dot(((r6).xyxx).xy, ((r0).xyxx).xy))).y;
    r1.x = (vec4<f32>(dot(((r6).yzyy).xy, ((r0).xyxx).xy))).x;
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[2]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((r0).xyxx, (material.values[1]).zwzz, (r1).xyxx)).xy, r0.zw);
    o4 = vec4<f32>((((r0).xyxx) + ((material.values[4]).xyxx)).xy, o4.zw);
    r1.z = ((r4).xxxx).z;
    r1.y = ((r5).xxxx).y;
    r1.x = (-((r4).xxxx)).x;
    r3.w = (vec4<f32>(dot(((r1).xyxx).xy, ((r0).zwzz).xy))).w;
    r3.z = (vec4<f32>(dot(((r1).yzyy).xy, ((r0).zwzz).xy))).z;
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[1]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((r0).xyxx, (material.values[0]).xyxx, (r3).zwzz)).xy, r0.zw);
    o4 = vec4<f32>(o4.xy, (((r0).xxxy) + ((material.values[4]).zzzw)).zw);
    let primary_vertex = ((r2).xyzw).xyz;
    o5.x = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o5.y = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o5.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o5.w = (vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o5;
    result.v0 = o0;
    result.v1 = o1;
    result.v4 = o4;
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
    r0.x = (clamp((object.color).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    r0.x = (((r0).xxxx) * ((material.values[6]).xxxx)).x;
    let instruction_3 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v4).zwzz).xy);
    r1 = instruction_3;
    surface_diffuse = instruction_3.rgb * instruction_3.rgb;
    r0.x = (((r0).xxxx) * ((r1).wwww)).x;
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v4).xyxx).xy);
    r0 = vec4<f32>(r0.x, (((r2).wwww) * ((r2).xxyz)).yzw);
    r1 = vec4<f32>((fma(-((r2).xyzx), (r2).wwww, (r1).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((fma((r0).xxxx, (r1).xyzx, (r0).yzwy)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[6]).zzzz)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, (r0).xyzx, -((input.v0).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
