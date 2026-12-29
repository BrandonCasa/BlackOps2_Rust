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
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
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
    o1 = vec4<f32>((((r0).xxxx) * ((r2).xyzx)).xyz, o1.w);
    o1.w = (vec4<f32>(0.0)).w;
    r0 = vec4<f32>((((input.tangent).xyzx) + ((input.tangent).xyzx)).xyz, r0.w);
    r2 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r2.w);
    r3 = vec4<f32>((fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u))).xyz, r0.w);
    r2.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r2.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r2.z = (vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r0.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    o2 = vec4<f32>((((r0).xxxx) * ((r2).xyzx)).xyz, o2.w);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)))).x;
    r0.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))))).y;
    r0.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r0).yyyy) + -(bitcast<vec4<i32>>((r0).xxxx)))).x;
    r0.x = (vec4<f32>(bitcast<vec4<i32>>((r0).xxxx))).x;
    r0.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).y;
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))))).x;
    r0.x = (bitcast<vec4<f32>>(bitcast<vec4<i32>>((r0).xxxx) + -(bitcast<vec4<i32>>((r0).yyyy)))).x;
    o2.w = (vec4<f32>(bitcast<vec4<i32>>((r0).xxxx))).w;
    o3 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o3.zw);
    let primary_vertex = ((r1).xyzw).xyz;
    o4.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    o4.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    o4.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    o4.w = (vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o4;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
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
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    var r5: vec4<f32>;
    var r6: vec4<f32>;
    r0.x = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).x;
    r0.x = (inverseSqrt((r0).xxxx)).x;
    r0 = vec4<f32>((((r0).xxxx) * ((input.v1).xyzx)).xyz, r0.w);
    r1 = vec4<f32>((((r0).zxyz) * ((input.v2).yzxy)).xyz, r1.w);
    r1 = vec4<f32>((fma((r0).yzxy, (input.v2).zxyz, -((r1).xyzx))).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v2).wwww)).xyz, r1.w);
    r0.w = (vec4<f32>(dot((-((input.v0).xyzx)).xyz, (-((input.v0).xyzx)).xyz))).w;
    r0.w = (inverseSqrt((r0).wwww)).w;
    r2 = vec4<f32>((((r0).wwww) * (-((input.v0).xyzx))).xyz, r2.w);
    r1.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz))).y;
    r1.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((input.v2).xyzx).xyz))).x;
    r0.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r1 = (-((r1).xyxy)) / ((r0).xxxx);
    r0.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)))).x;
    r0 = bitcast<vec4<f32>>(bitcast<vec4<u32>>((r1).xyzw) & bitcast<vec4<u32>>((r0).xxxx));
    r1 = vec4<f32>((((r0).zwzz) * ((material.values[9]).xxxx)).xy, r1.zw);
    r0 = ((r0).xyzw) * ((material.values[8]).wwzz);
    r1 = vec4<f32>((((r1).xyxx) * ((material.values[3]).xyxx)).xy, r1.zw);
    r2 = ((input.v3).xyxy) + (-((material.values[7]).xyzw));
    r1 = vec4<f32>((fma((r2).xyxx, (material.values[3]).xyxx, (r1).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((fma((material.values[3]).zwzz, (material.values[3]).xyxx, (r1).xyxx)).xy, r1.zw);
    r1 = vec4<f32>(r1.xy, (fma((material.values[6]).wwwy, (scene.game_time).wwww, vec4<f32>(0.0, 0.0, 1.0, 1.0))).zw);
    r1 = vec4<f32>(r1.xy, (((r1).zzzw) * ((material.values[6]).zzzx)).zw);
    r1 = vec4<f32>(r1.xy, (((r1).zzzw) * (vec4<f32>(0.0, 0.0, 6.283185005187988, 6.283185005187988))).zw);
    let angle24 = (r1).zzzz;
    r2.x = (sin(angle24)).x;
    r3.x = (cos(angle24)).x;
    let angle26 = (r1).wwww;
    r4.x = (sin(angle26)).x;
    r5.x = (cos(angle26)).x;
    r6.z = ((r2).xxxx).z;
    r6.y = ((r3).xxxx).y;
    r6.x = (-((r2).xxxx)).x;
    r2.y = (vec4<f32>(dot(((r6).xyxx).xy, ((r1).xyxx).xy))).y;
    r2.x = (vec4<f32>(dot(((r6).yzyy).xy, ((r1).xyxx).xy))).x;
    r1 = vec4<f32>((((scene.game_time).wwww) * ((material.values[4]).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((fma((r1).xyxx, (material.values[3]).xyxx, (r2).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((((r1).xyxx) + ((material.values[7]).xyxx)).xy, r1.zw);
    r1 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((r1).xyxx).xy);
    r0 = vec4<f32>((((r0).xyxx) * ((material.values[1]).zwzz)).xy, r0.zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) * ((material.values[0]).xxxy)).zw);
    r0 = vec4<f32>((fma((r2).zwzz, (material.values[1]).zwzz, (r0).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((material.values[2]).zwzz, (material.values[1]).zwzz, (r0).xyxx)).xy, r0.zw);
    r2.z = ((r4).xxxx).z;
    r2.y = ((r5).xxxx).y;
    r2.x = (-((r4).xxxx)).x;
    r3.y = (vec4<f32>(dot(((r2).xyxx).xy, ((r0).xyxx).xy))).y;
    r3.x = (vec4<f32>(dot(((r2).yzyy).xy, ((r0).xyxx).xy))).x;
    r0 = vec4<f32>((((scene.game_time).wwww) * ((material.values[2]).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((fma((r0).xyxx, (material.values[1]).zwzz, (r3).xyxx)).xy, r0.zw);
    r0 = vec4<f32>((((r0).xyxx) + ((material.values[7]).zwzz)).xy, r0.zw);
    r2 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((r0).xyxx).xy);
    r2 = vec4<f32>((fma(-((r1).xyzx), (r1).wwww, (r2).xyzx)).xyz, r2.w);
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    r3 = vec4<f32>((clamp((object.color).zyxz, vec4<f32>(0.0), vec4<f32>(1.0))).xyz, r3.w);
    r3 = vec4<f32>(((-((r3).xyzx)) + (vec4<f32>(1.0, 1.0, 1.0, 0.0))).xyz, r3.w);
    r0 = vec4<f32>((((r3).yzyy) * ((material.values[4]).wzww)).xy, r0.zw);
    r3.x = (((r3).xxxx) * ((material.values[5]).xxxx)).x;
    r0.x = (((r0).xxxx) * ((r2).wwww)).x;
    r1 = vec4<f32>((fma((r0).xxxx, (r2).xyzx, (r1).xyzx)).xyz, r1.w);
    r0.x = (clamp(fma((r1).wwww, (r3).xxxx, (r0).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r2 = vec4<f32>((((input.v3).xyxx) + (-((material.values[8]).xyxx))).xy, r2.zw);
    r0 = vec4<f32>(r0.xy, (fma((r2).xxxy, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r0 = vec4<f32>(r0.xy, (fma((material.values[0]).zzzw, (material.values[0]).xxxy, (r0).zzzw)).zw);
    r1.w = (fma((material.values[5]).zzzz, (scene.game_time).wwww, vec4<f32>(1.0))).w;
    r1.w = (((r1).wwww) * ((material.values[5]).yyyy)).w;
    r1.w = (((r1).wwww) * (vec4<f32>(6.283185005187988))).w;
    let angle65 = (r1).wwww;
    r2.x = (sin(angle65)).x;
    r3.x = (cos(angle65)).x;
    r4.z = ((r2).xxxx).z;
    r4.y = ((r3).xxxx).y;
    r4.x = (-((r2).xxxx)).x;
    r2.y = (vec4<f32>(dot(((r4).xyxx).xy, ((r0).zwzz).xy))).y;
    r2.x = (vec4<f32>(dot(((r4).yzyy).xy, ((r0).zwzz).xy))).x;
    r0 = vec4<f32>(r0.xy, (((scene.game_time).wwww) * ((material.values[1]).xxxy)).zw);
    r0 = vec4<f32>(r0.xy, (fma((r0).zzzw, (material.values[0]).xxxy, (r2).xxxy)).zw);
    r0 = vec4<f32>(r0.xy, (((r0).zzzw) + ((material.values[8]).xxxy)).zw);
    let instruction_75 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((r0).zwzz).xy);
    r2 = instruction_75;
    surface_diffuse = instruction_75.rgb * instruction_75.rgb;
    r2 = vec4<f32>(((-((r1).xyzx)) + ((r2).xyzx)).xyz, r2.w);
    r0.z = (((r0).yyyy) * ((r2).wwww)).z;
    r0.x = (clamp(fma((r2).wwww, (r0).yyyy, (r0).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).x;
    r0 = vec4<f32>(r0.x, (fma((r0).zzzz, (r2).xxyz, (r1).xxyz)).yzw);
    r0 = vec4<f32>((((r0).xxxx) * ((r0).yzwy)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[9]).zzzz)).xyz, r0.w);
    let instruction_82 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_82.x, instruction_82.y, instruction_82.z, r0.w);
    surface_diffuse = instruction_82.xyz;
    r0 = vec4<f32>((((r0).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    o0.w = (vec4<f32>(1.0)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
