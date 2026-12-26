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
    let instruction_0 = (input.position).xyzx;
    r0 = vec4<f32>(instruction_0.x, instruction_0.y, instruction_0.z, r0.w);
    let instruction_1 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_1.w);
    let instruction_2 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_2.w);
    let instruction_3 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r1 = vec4<f32>(instruction_3.x, r1.y, r1.z, r1.w);
    let instruction_4 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, instruction_4.y, r1.z, r1.w);
    let instruction_5 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, instruction_5.z, r1.w);
    let primary_vertex = ((r1).xyzw).xyz;
    let instruction_6 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o0 = vec4<f32>(instruction_6.x, o0.y, o0.z, o0.w);
    let instruction_7 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, instruction_7.y, o0.z, o0.w);
    let instruction_8 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, o0.y, instruction_8.z, o0.w);
    let instruction_9 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_9.w);
    let instruction_10 = (input.color).xyzw;
    o1 = instruction_10;
    let instruction_11 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(instruction_11.x, r0.y, r0.z, r0.w);
    let instruction_12 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(r0.x, instruction_12.y, r0.z, r0.w);
    let instruction_13 = sqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_13.x, r0.y, r0.z, r0.w);
    let instruction_14 = ((r0).yyyy) * ((r1).xxyz);
    r0 = vec4<f32>(r0.x, instruction_14.y, instruction_14.z, instruction_14.w);
    let instruction_15 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r0).yzwy).xyz));
    r0 = vec4<f32>(r0.x, instruction_15.y, r0.z, r0.w);
    let instruction_16 = clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_16.y, r0.z, r0.w);
    let instruction_17 = (-((scene.world.fog_color).wwww)) + ((scene.world.sun_fog_color).wwww);
    r0 = vec4<f32>(r0.x, r0.y, instruction_17.z, r0.w);
    let instruction_18 = fma((r0).yyyy, (r0).zzzz, (scene.world.fog_color).wwww);
    r0 = vec4<f32>(r0.x, instruction_18.y, r0.z, r0.w);
    let instruction_19 = fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_19.z, r0.w);
    let instruction_20 = ((r1).zzzz) * ((scene.world.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_20.w);
    let instruction_21 = min((r0).zzzz, vec4<f32>(64.0));
    r1 = vec4<f32>(instruction_21.x, r1.y, r1.z, r1.w);
    let instruction_22 = ((r1).xxxx) * (vec4<f32>(1.4426950216293335));
    r1 = vec4<f32>(instruction_22.x, r1.y, r1.z, r1.w);
    let instruction_23 = exp2((r1).xxxx);
    r1 = vec4<f32>(instruction_23.x, r1.y, r1.z, r1.w);
    let instruction_24 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).zzzz) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(r1.x, instruction_24.y, r1.z, r1.w);
    let instruction_25 = ((r0).zzzz) + (vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_25.z, r0.w);
    let instruction_26 = select((r0).zzzz, (r1).xxxx, bitcast<vec4<u32>>((r1).yyyy) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, r0.y, instruction_26.z, r0.w);
    let instruction_27 = ((r0).zzzz) + (-((scene.world.fog_consts2).xxxx));
    r0 = vec4<f32>(r0.x, r0.y, instruction_27.z, r0.w);
    let instruction_28 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).wwww)) < (vec4<f32>(9.999999747378752e-05))));
    r1 = vec4<f32>(instruction_28.x, r1.y, r1.z, r1.w);
    let instruction_29 = select((r0).wwww, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_29.w);
    let instruction_30 = ((r0).zzzz) / ((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, instruction_30.z, r0.w);
    let instruction_31 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_31.w);
    let instruction_32 = select((r0).zzzz, (r0).wwww, bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, r0.y, instruction_32.z, r0.w);
    let instruction_33 = ((r0).zzzz) * ((scene.world.fog_consts).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_33.z, r0.w);
    let instruction_34 = fma((r0).zzzz, (r0).xxxx, (scene.world.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_34.x, r0.y, r0.z, r0.w);
    let instruction_35 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_35.x, r0.y, r0.z, r0.w);
    let instruction_36 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_36.x, r0.y, r0.z, r0.w);
    let instruction_37 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_37.x, r0.y, r0.z, r0.w);
    let instruction_38 = fma(-((r0).xxxx), (r0).yyyy, vec4<f32>(1.0));
    o2 = vec4<f32>(o2.x, o2.y, instruction_38.z, o2.w);
    let instruction_39 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_39.x, instruction_39.y, o2.z, o2.w);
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
    var surface_normal = normalize(input.geometric_normal);
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    let instruction_1 = fma((r0).xyzx, (input.v1).xyzx, vec4<f32>(-1.0, -1.0, -1.0, 0.0));
    r0 = vec4<f32>(instruction_1.x, instruction_1.y, instruction_1.z, r0.w);
    let instruction_2 = ((r0).wwww) * ((input.v1).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_2.w);
    let instruction_3 = ((r0).wwww) * ((input.v2).zzzz);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_3.w);
    let instruction_4 = fma((r0).wwww, (r0).xyzx, vec4<f32>(1.0, 1.0, 1.0, 0.0));
    o0 = vec4<f32>(instruction_4.x, instruction_4.y, instruction_4.z, o0.w);
    let instruction_5 = (r0).wwww;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_5.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
