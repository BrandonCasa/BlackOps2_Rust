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
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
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
    r0.x = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).x;
    r0.y = (inverseSqrt((r0).xxxx)).y;
    r0.x = (sqrt((r0).xxxx)).x;
    r0 = vec4<f32>(r0.x, (((r0).yyyy) * ((r1).xxyz)).yzw);
    r0.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r0).yzwy).xyz))).y;
    r0.y = (clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r0.z = ((-((scene.world.fog_color).wwww)) + ((scene.world.sun_fog_color).wwww)).z;
    r0.y = (fma((r0).yyyy, (r0).zzzz, (scene.world.fog_color).wwww)).y;
    r0.z = (fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx)).z;
    r0.w = (((r1).zzzz) * ((scene.world.fog_consts).wwww)).w;
    r1.x = (min((r0).zzzz, vec4<f32>(64.0))).x;
    r1.x = (((r1).xxxx) * (vec4<f32>(1.4426950216293335))).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.y = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).zzzz) < (vec4<f32>(0.0))))).y;
    r0.z = (((r0).zzzz) + (vec4<f32>(1.0))).z;
    r0.z = (select((r0).zzzz, (r1).xxxx, bitcast<vec4<u32>>((r1).yyyy) != vec4<u32>(0u))).z;
    r0.z = (((r0).zzzz) + (-((scene.world.fog_consts2).xxxx))).z;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).wwww)) < (vec4<f32>(9.999999747378752e-05))))).x;
    r0.w = (select((r0).wwww, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u))).w;
    r0.z = (((r0).zzzz) / ((r0).wwww)).z;
    r0.w = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).w;
    r0.z = (select((r0).zzzz, (r0).wwww, bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u))).z;
    r0.z = (((r0).zzzz) * ((scene.world.fog_consts).yyyy)).z;
    r0.x = (fma((r0).zzzz, (r0).xxxx, (scene.world.fog_consts).zzzz)).x;
    r0.x = (exp2((r0).xxxx)).x;
    r0.x = (min((r0).xxxx, vec4<f32>(1.0))).x;
    r0.x = ((-((r0).xxxx)) + (vec4<f32>(1.0))).x;
    o2.z = (fma(-((r0).xxxx), (r0).yyyy, vec4<f32>(1.0))).z;
    o2 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o2.zw);
    var result: SourceVaryings;
    result.position = o0;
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    r0 = vec4<f32>((fma((r0).xyzx, (input.v1).xyzx, vec4<f32>(-1.0, -1.0, -1.0, 0.0))).xyz, r0.w);
    r0.w = (((r0).wwww) * ((input.v1).wwww)).w;
    r0.w = (((r0).wwww) * ((input.v2).zzzz)).w;
    o0 = vec4<f32>((fma((r0).wwww, (r0).xyzx, vec4<f32>(1.0, 1.0, 1.0, 0.0))).xyz, o0.w);
    o0.w = ((r0).wwww).w;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
