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
    @location(13) primary: vec4<f32>,
    @location(14) visibility: f32,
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
    r0.w = (vec4<f32>(1.0)).w;
    r1.x = (vec4<f32>(dot(((input.color).xyzx).xyz, (vec4<f32>(0.3333333432674408, 0.3333333432674408, 0.3333333432674408, 0.0)).xyz))).x;
    r1.x = (((r1).xxxx) * (vec4<f32>(15.0))).x;
    r1.x = (floor((r1).xxxx)).x;
    r1.x = (bitcast<vec4<f32>>(vec4<i32>((r1).xxxx))).x;
    r1 = vec4<f32>((((material.values[0]).zzzz) * (sin(vec4<f32>(scene.world.game_time.w + f32(bitcast<u32>(r1.x)) * 0.3926990817) + vec4<f32>(0.0, 1.57079633, 0.0, 3.14159265)).yzwy)).xyz, r1.w);
    let angle6 = (r1).xyzx;
    r1 = vec4<f32>((sin(angle6)).xyz, r1.w);
    r2 = vec4<f32>((cos(angle6)).xyz, r2.w);
    r3 = vec4<f32>((((r1).yzyy) * ((r1).xxxx)).xy, r3.zw);
    r1.w = (((r1).zzzz) * ((r3).xxxx)).w;
    r4.x = (fma((r2).xxxx, (r1).zzzz, -((r1).wwww))).x;
    r4.y = (fma((r2).xxxx, (r2).zzzz, -((r1).wwww))).y;
    r4.z = ((-((r1).xxxx)) * ((r2).yyyy)).z;
    r0.y = (vec4<f32>(dot(((input.position).xyzx).xyz, ((r4).xyzx).xyz))).y;
    let instruction_14 = ((r1).yyyx) * ((r2).xxxz);
    r1 = vec4<f32>(instruction_14.x, r1.y, r1.z, instruction_14.w);
    r3.x = (fma(-((r1).xxxx), (r2).zzzz, (r3).yyyy)).x;
    r3.y = (fma((r1).xxxx, (r1).zzzz, (r1).wwww)).y;
    let instruction_17 = ((r2).zzyz) * ((r2).yyxy);
    r4 = vec4<f32>(instruction_17.x, r4.y, instruction_17.z, r4.w);
    r3.z = ((r4).zzzz).z;
    r0.z = (vec4<f32>(dot(((input.position).xyzx).xyz, ((r3).xyzx).xyz))).z;
    r4.y = (((r1).zzzz) * (-((r2).yyyy))).y;
    r4.z = ((r1).yyyy).z;
    r0.x = (vec4<f32>(dot(((input.position).xyzx).xyz, ((r4).xyzx).xyz))).x;
    r1 = vec4<f32>(((input.position).xyzx).xyz, r1.w);
    r1.w = (vec4<f32>(1.0)).w;
    r0 = ((r0).xyzw) + (-((r1).xyzw));
    r2.x = ((-((vec4<f32>(input.uv, 0.0, 1.0)).yyyy)) + (vec4<f32>(1.0))).x;
    r2.x = (((r2).xxxx) * ((material.values[0]).yyyy)).x;
    r2.y = ((-((material.values[0]).xxxx)) + (vec4<f32>(1.0))).y;
    r2.x = (fma((r2).xxxx, (r2).yyyy, (material.values[0]).xxxx)).x;
    r0 = fma((r2).xxxx, (r0).xyzw, (r1).xyzw);
    r1.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw))).x;
    r1.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw))).y;
    r1.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw))).z;
    r0.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw))).w;
    r1.w = (vec4<f32>(dot(((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyzx).xyz, ((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r2 = vec4<f32>(r2.x, (((r1).wwww) * ((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xxyz)).yzw);
    r0 = vec4<f32>((fma((r2).yzwy, (r2).xxxx, (r1).xyzx)).xyz, r0.w);
    r1.x = (fma((scene.world.fog_consts).wwww, (r0).zzzz, (scene.world.fog_consts).xxxx)).x;
    r1.y = (min((r1).xxxx, vec4<f32>(64.0))).y;
    r1.y = (((r1).yyyy) * (vec4<f32>(1.4426950216293335))).y;
    r1.y = (exp2((r1).yyyy)).y;
    r1.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).z;
    r1.x = (((r1).xxxx) + (vec4<f32>(1.0))).x;
    r1.x = (select((r1).xxxx, (r1).yyyy, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).x;
    r1.x = (((r1).xxxx) + (-((scene.world.fog_consts2).xxxx))).x;
    r1.y = (((r0).zzzz) * ((scene.world.fog_consts).wwww)).y;
    r1.z = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r1).yyyy)) < (vec4<f32>(9.999999747378752e-05))))).z;
    r1.y = (select((r1).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).y;
    r1.x = (((r1).xxxx) / ((r1).yyyy)).x;
    r1.y = (clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r1.x = (select((r1).xxxx, (r1).yyyy, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u))).x;
    r1.x = (((r1).xxxx) * ((scene.world.fog_consts).yyyy)).x;
    r1.y = (vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz))).y;
    r1.z = (sqrt((r1).yyyy)).z;
    r1.y = (inverseSqrt((r1).yyyy)).y;
    r2 = vec4<f32>((((r0).xyzx) * ((r1).yyyy)).xyz, r2.w);
    r1.y = (vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz))).y;
    r1.y = (clamp(fma((scene.world.sun_fog).yyyy, (r1).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0))).y;
    r1.x = (fma((r1).xxxx, (r1).zzzz, (scene.world.fog_consts).zzzz)).x;
    r1.x = (exp2((r1).xxxx)).x;
    r1.x = (min((r1).xxxx, vec4<f32>(1.0))).x;
    r1.x = ((-((r1).xxxx)) + (vec4<f32>(1.0))).x;
    r2 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r2 = fma((r1).yyyy, (r2).xyzw, (scene.world.fog_color).xyzw);
    o0.w = (fma(-((r1).xxxx), (r2).wwww, vec4<f32>(1.0))).w;
    o3 = vec4<f32>(((r2).xyzx).xyz, o3.w);
    o0 = vec4<f32>(((vec4<f32>(input.uv, 0.0, 1.0)).xyxx).xy, o0.zw);
    o0.z = (vec4<f32>(0.0)).z;
    o1 = vec4<f32>(((object.grid_lighting_coords_and_vis).xyzx).xyz, o1.w);
    o1.w = ((input.light).wwww).w;
    r1.x = (vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r1.y = (vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r1.z = (vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r2 = vec4<f32>((((input.normal).xyzx) + ((input.normal).xyzx)).xyz, r2.w);
    r3 = vec4<f32>((bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))))).xyz, r3.w);
    r4 = vec4<f32>((fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0))).xyz, r4.w);
    r2 = vec4<f32>((select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u))).xyz, r2.w);
    r3.x = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz))).x;
    r3.y = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz))).y;
    r3.z = (vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz))).z;
    r1 = vec4<f32>((fma((r1).xyzx, (r1).wwww, -((r3).xyzx))).xyz, r1.w);
    r1 = vec4<f32>((fma((material.values[1]).xxxx, (r1).xyzx, (r3).xyzx)).xyz, r1.w);
    r1.w = (vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz))).w;
    r1.w = (inverseSqrt((r1).wwww)).w;
    r1 = vec4<f32>((((r1).wwww) * ((r1).xyzx)).xyz, r1.w);
    o2 = vec4<f32>(((r1).xyzx).xyz, o2.w);
    o2.w = (vec4<f32>(0.0)).w;
    r2 = vec4<f32>((((r1).yzyy) * ((r1).yzyy)).xy, r2.zw);
    r3.w = (fma((r1).xxxx, (r1).xxxx, -((r2).xxxx))).w;
    r3 = vec4<f32>((((r1).zyxz) * ((r1).xzyx)).xyz, r3.w);
    r2.x = (vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw))).x;
    r1.w = (vec4<f32>(1.0)).w;
    r1.x = (vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r1).xyzw).xyzw))).x;
    r1.x = (((r2).xxxx) + ((r1).xxxx)).x;
    r1.x = (fma((object.grid_lighting_sh0).wwww, (r2).yyyy, (r1).xxxx)).x;
    r1 = vec4<f32>((((r1).xxxx) * ((object.grid_lighting_sh0).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((max((r1).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0))).xyz, r1.w);
    r2 = vec4<f32>((((input.light).xyzx) * ((input.light).xyzx)).xyz, r2.w);
    r2 = vec4<f32>((((r2).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0))).xyz, r2.w);
    r1 = vec4<f32>((((r2).xyzx) / ((r1).xyzx)).xyz, r1.w);
    o4 = vec4<f32>((((r1).xyzx) * ((input.color).wwww)).xyz, o4.w);
    let primary_vertex = ((r0).xyzw).xyz;
    o5.x = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw))).x;
    o5.y = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw))).y;
    o5.z = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw))).z;
    o5.w = (vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw))).w;
    var result: SourceVaryings;
    result.position = o5;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.primary = vec4<f32>(primary_vertex, o0.w);
    result.visibility = o1.w;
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v0).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    r1.x = (((r0).wwww) + (vec4<f32>(-0.501960813999176))).x;
    r1.x = (bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))))).x;
    if bitcast<vec4<u32>>((r1).xxxx).x != 0u { discard; }
    r1.x = (vec4<f32>(dot(((input.v2).xyzx).xyz, ((input.v2).xyzx).xyz))).x;
    r1.x = (inverseSqrt((r1).xxxx)).x;
    r1 = vec4<f32>((((r1).xxxx) * ((input.v2).xyzx)).xyz, r1.w);
    r1.w = (max(abs((r1).zzzz), abs((r1).yyyy))).w;
    r1.w = (max((r1).wwww, abs((r1).xxxx))).w;
    r1 = vec4<f32>((((r1).xyzx) * ((scene.lighting_lookup_scale).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) / ((r1).wwww)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) + ((input.v1).xyzx)).xyz, r1.w);
    r1 = textureSample(model_lighting, model_lighting_sampler, ((r1).xyzx).xyz);
    r1 = vec4<f32>((((r1).xyzx) * ((r1).xyzx)).xyz, r1.w);
    r1 = vec4<f32>((((r1).xyzx) * ((input.v4).xyzx)).xyz, r1.w);
    r0 = vec4<f32>((((r0).xyzx) * ((material.values[2]).xyzx)).xyz, r0.w);
    o0.w = ((r0).wwww).w;
    let instruction_16 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r0.w);
    surface_diffuse = instruction_16.xyz;
    r0 = vec4<f32>((((r0).xyzx) * ((r1).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), -((input.v3).xyzx))).xyz, r0.w);
    r0 = vec4<f32>((fma((input.v0).wwww, (r0).xyzx, (input.v3).xyzx)).xyz, r0.w);
    r0 = vec4<f32>((((r0).xyzx) * ((scene.world.hdr_control0).xxxx)).xyz, r0.w);
    o0 = vec4<f32>((sqrt((r0).xyzx)).xyz, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
