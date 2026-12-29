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
    var o5: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    r0.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.x = (((r0).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).xxxx))).x;
    r1.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.y = (((r1).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).yyyy))).y;
    r1.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.z = (((r1).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).zzzz))).z;
    r1.x = (vec4<f32>(dot(((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).xyxx).xy, ((input.position).xyxx).xy))).x;
    r0.w = (((r1).xxxx) + (-((vec4<f32>(scene.game_time.w * 6.28318531)).wwww))).w;
    let angle8 = (r0).xyzw;
    r0 = sin(angle8);
    r1 = cos(angle8);
    r2 = ((input.color).xxxx) * ((vec4<f32>(0.0)).xyzw);
    r3 = vec4<f32>((((r2).xxxx) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zwzz))).xy, r3.zw);
    r3 = vec4<f32>((((r0).xxxx) * ((r3).xyxx)).xy, r3.zw);
    r3 = vec4<f32>((fma((vec4<f32>(0.0)).xxxx, (r3).xyxx, (input.position).xyxx)).xy, r3.zw);
    r3 = vec4<f32>(r3.xy, (((r2).yyyy) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zzzw))).zw);
    r0 = vec4<f32>((((r0).yyyy) * ((r3).zwzz)).xy, r0.zw);
    r0 = vec4<f32>((fma((vec4<f32>(0.0)).yyyy, (r0).xyxx, (r3).xyxx)).xy, r0.zw);
    r3 = vec4<f32>((((r2).zzzz) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zwzz))).xy, r3.zw);
    r3 = vec4<f32>((((r0).zzzz) * ((r3).xyxx)).xy, r3.zw);
    r0 = vec4<f32>((fma((vec4<f32>(0.0)).zzzz, (r3).xyxx, (r0).xyxx)).xy, r0.zw);
    r3 = vec4<f32>((((r2).wwww) * (-((vec4<f32>(6.28318531, 0.0, 1.0, 0.0)).zwzz))).xy, r3.zw);
    r0.z = (vec4<f32>(dot(((r2).xyzw).xyzw, ((r1).xyzw).xyzw))).z;
    r1 = vec4<f32>((((r0).wwww) * ((r3).xyxx)).xy, r1.zw);
    r1 = vec4<f32>((fma((vec4<f32>(0.0)).wwww, (r1).xyxx, (r0).xyxx)).xy, r1.zw);
    r0.x = (((r0).zzzz) + ((input.position).zzzz)).x;
    r0.x = (((r0).xxxx) + ((vec4<f32>(0.0)).xxxx)).x;
    r0 = vec4<f32>(r0.x, (((r1).xxyx) + ((vec4<f32>(0.0)).xxyx)).yz, r0.w);
    r0.y = (vec4<f32>(dot(((r0).yzyy).xy, ((r0).yzyy).xy))).y;
    r0.y = (sqrt((r0).yyyy)).y;
    r2 = clamp(fma((r0).yyyy, (vec4<f32>(0.0)).xyzw, (vec4<f32>(0.0)).xyzw), vec4<f32>(0.0), vec4<f32>(1.0));
    r3 = ((r2).xyzw) * ((r2).xyzw);
    r2 = fma((r2).xyzw, vec4<f32>(-2.0, -2.0, -2.0, -2.0), vec4<f32>(3.0, 3.0, 3.0, 3.0));
    r2 = ((r2).xyzw) * ((r3).xyzw);
    r0 = vec4<f32>(r0.x, (((r2).zzzz) * ((vec4<f32>(0.0)).zzwz)).yz, r0.w);
    r0 = vec4<f32>(r0.x, (((r2).wwww) * ((r0).yyzy)).yz, r0.w);
    r0.y = (vec4<f32>(dot(((r2).xyxx).xy, ((r0).yzyy).xy))).y;
    r1.z = (fma((r0).yyyy, (input.color).zzzz, (r0).xxxx)).z;
    r1.w = (vec4<f32>(1.0)).w;
    r0.x = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r0.y = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r0.z = (vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r1.x = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).x;
    r1.y = (inverseSqrt((r1).xxxx)).y;
    r1.x = (sqrt((r1).xxxx)).x;
    r1 = vec4<f32>(r1.x, (((r0).xxyz) * ((r1).yyyy)).yzw);
    r1.y = (vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz))).y;
    r1.y = (clamp(fma((scene.sun_fog).yyyy, (r1).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r2 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r2 = fma((r1).yyyy, (r2).xyzw, (scene.fog_color).xyzw);
    o0 = vec4<f32>(((r2).xyzx).xyz, o0.w);
    r1.y = (fma((scene.fog_consts).wwww, (r0).zzzz, (scene.fog_consts).xxxx)).y;
    r1.z = (min((r1).yyyy, vec4<f32>(64.0))).z;
    r1.z = (((r1).zzzz) * (vec4<f32>(1.4426950216293335))).z;
    r1.z = (exp2((r1).zzzz)).z;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).yyyy) < (vec4<f32>(0.0))))).w;
    r1.y = (((r1).yyyy) + (vec4<f32>(1.0))).y;
    r1.y = (select((r1).yyyy, (r1).zzzz, bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).y;
    r1.y = (((r1).yyyy) + (-((scene.fog_consts2).xxxx))).y;
    r1.z = (((r0).zzzz) * ((scene.fog_consts).wwww)).z;
    r1.w = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r1).zzzz)) < (vec4<f32>(9.999999747378752e-05))))).w;
    r1.z = (select((r1).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).z;
    r1.y = (((r1).yyyy) / ((r1).zzzz)).y;
    r1.z = (clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).z;
    r1.y = (select((r1).yyyy, (r1).zzzz, bitcast<vec4<u32>>((r1).wwww) != vec4<u32>(0u))).y;
    r1.y = (((r1).yyyy) * ((scene.fog_consts).yyyy)).y;
    r1.x = (fma((r1).yyyy, (r1).xxxx, (scene.fog_consts).zzzz)).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.x = (min((r1).xxxx, vec4<f32>(1.0))).x;
    r1.x = ((-((r1).xxxx)) + (vec4<f32>(1.0))).x;
    o1.w = (fma(-((r1).xxxx), (r2).wwww, vec4<f32>(1.0))).w;
    o1 = vec4<f32>(((r0).xyzx).xyz, o1.w);
    o2 = (input.color).xyzw;
    o3 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o3.zw);
    r0.w = (vec4<f32>(1.0)).w;
    let primary_vertex = ((r0).xyzw).xyz;
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw))).z;
    r1.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw))).w;
    o4 = (r1).xyzw;
    o5 = (r1).xyzw;
    var result: SourceVaryings;
    result.position = o5;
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
    r0 = vec4<f32>((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xy, r0.zw);
    r0.z = (vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz))).z;
    r0.z = (sqrt((r0).zzzz)).z;
    r0.w = (clamp(((r0).zzzz) / ((material.values[2]).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.z = (fma(-((material.values[2]).yyyy), vec4<f32>(0.800000011920929), (r0).zzzz)).z;
    r0.x = (fma((r0).wwww, (r0).yyyy, (r0).xxxx)).x;
    r0.y = (((material.values[2]).yyyy) * (vec4<f32>(0.20000000298023224))).y;
    r0.y = ((vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy)).y;
    r0.y = (clamp(((r0).yyyy) * ((r0).zzzz), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.z = (fma((r0).yyyy, vec4<f32>(-2.0), vec4<f32>(3.0))).z;
    r0.y = (((r0).yyyy) * ((r0).yyyy)).y;
    r0.y = (fma(-((r0).zzzz), (r0).yyyy, vec4<f32>(1.0))).y;
    r0.x = (((r0).yyyy) * ((r0).xxxx)).x;
    r0 = vec4<f32>(r0.x, (((input.v3).xxyx) + ((vec4<f32>(0.0)).zzwz)).yz, r0.w);
    r0 = vec4<f32>(r0.x, (((r0).yyzy) * ((material.values[1]).xxyx)).yz, r0.w);
    let instruction_15 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((r0).yzyy).xy);
    r1 = instruction_15;
    surface_diffuse = instruction_15.rgb * instruction_15.rgb;
    r0 = vec4<f32>(r0.x, (fma((r1).xxyx, vec4<f32>(0.0, 2.0, 2.0, 0.0), vec4<f32>(0.0, -1.0, -1.0, 0.0))).yz, r0.w);
    r0.w = (fma((vec4<f32>(0.0)).xxxx, (material.values[0]).zzzz, (material.values[0]).zzzz)).w;
    r0 = vec4<f32>(r0.x, (fma((r0).yyzy, (r0).wwww, (input.v3).xxyx)).yz, r0.w);
    r1 = vec4<f32>((((r0).yzyy) + ((vec4<f32>(0.0)).xyxx)).xy, r1.zw);
    r2 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((r0).yzyy).xy);
    r0 = vec4<f32>(r0.x, (((r1).xxyx) * ((material.values[0]).xxyx)).yz, r0.w);
    let instruction_22 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((r0).yzyy).xy);
    r1 = instruction_22;
    surface_diffuse = instruction_22.rgb * instruction_22.rgb;
    r0.y = (((r1).wwww) * ((input.v2).wwww)).y;
    r0.z = (fma(-((r1).wwww), (input.v2).wwww, vec4<f32>(1.0))).z;
    r1 = vec4<f32>((((r2).xyzx) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((material.values[1]).zzzz)).xyz, r1.w);
    r1 = vec4<f32>((fma((r1).xyzx, (r1).xyzx, -((input.v0).xyzx))).xyz, r1.w);
    r1 = vec4<f32>((fma((input.v1).wwww, (r1).xyzx, (input.v0).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((scene.hdr_control0).xxxx)).xyz, r1.w);
    o0 = vec4<f32>((sqrt((r1).xyzx)).xyz, o0.w);
    r0.y = (fma((vec4<f32>(0.0)).yyyy, (r0).zzzz, (r0).yyyy)).y;
    r0.x = (((r0).xxxx) * ((r0).yyyy)).x;
    o0.w = (sqrt((r0).xxxx)).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
