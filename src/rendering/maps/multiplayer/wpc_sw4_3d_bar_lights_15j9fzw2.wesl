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
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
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
    let instruction_0 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r0 = instruction_0;
    let instruction_1 = (input.position).xyzx;
    r1 = vec4<f32>(instruction_1.x, instruction_1.y, instruction_1.z, r1.w);
    let instruction_2 = vec4<f32>(1.0);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_2.w);
    let instruction_3 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r2 = vec4<f32>(instruction_3.x, r2.y, r2.z, r2.w);
    let instruction_4 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, instruction_4.y, r2.z, r2.w);
    let instruction_5 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, instruction_5.z, r2.w);
    let instruction_6 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_6.w);
    let instruction_7 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r1 = vec4<f32>(instruction_7.x, r1.y, r1.z, r1.w);
    let instruction_8 = inverseSqrt((r1).xxxx);
    r1 = vec4<f32>(r1.x, instruction_8.y, r1.z, r1.w);
    let instruction_9 = sqrt((r1).xxxx);
    r1 = vec4<f32>(instruction_9.x, r1.y, r1.z, r1.w);
    let instruction_10 = ((r1).yyyy) * ((r2).xxyz);
    r1 = vec4<f32>(r1.x, instruction_10.y, instruction_10.z, instruction_10.w);
    let instruction_11 = vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz));
    r1 = vec4<f32>(r1.x, instruction_11.y, r1.z, r1.w);
    let instruction_12 = clamp(fma((scene.sun_fog).yyyy, (r1).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r1 = vec4<f32>(r1.x, instruction_12.y, r1.z, r1.w);
    let instruction_13 = fma((r1).yyyy, (r0).xyzw, (scene.fog_color).xyzw);
    r0 = instruction_13;
    let instruction_14 = (r0).xyzx;
    o0 = vec4<f32>(instruction_14.x, instruction_14.y, instruction_14.z, o0.w);
    let instruction_15 = fma((scene.fog_consts).wwww, (r2).zzzz, (scene.fog_consts).xxxx);
    r0 = vec4<f32>(instruction_15.x, r0.y, r0.z, r0.w);
    let instruction_16 = min((r0).xxxx, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, instruction_16.y, r0.z, r0.w);
    let instruction_17 = ((r0).yyyy) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, instruction_17.y, r0.z, r0.w);
    let instruction_18 = exp2((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_18.y, r0.z, r0.w);
    let instruction_19 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_19.z, r0.w);
    let instruction_20 = ((r0).xxxx) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_20.x, r0.y, r0.z, r0.w);
    let instruction_21 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_21.x, r0.y, r0.z, r0.w);
    let instruction_22 = ((r0).xxxx) + (-((scene.fog_consts2).xxxx));
    r0 = vec4<f32>(instruction_22.x, r0.y, r0.z, r0.w);
    let instruction_23 = ((r2).zzzz) * ((scene.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, instruction_23.y, r0.z, r0.w);
    let instruction_24 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_24.z, r0.w);
    let instruction_25 = select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_25.y, r0.z, r0.w);
    let instruction_26 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_26.x, r0.y, r0.z, r0.w);
    let instruction_27 = clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_27.y, r0.z, r0.w);
    let instruction_28 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_28.x, r0.y, r0.z, r0.w);
    let instruction_29 = ((r0).xxxx) * ((scene.fog_consts).yyyy);
    r0 = vec4<f32>(instruction_29.x, r0.y, r0.z, r0.w);
    let instruction_30 = fma((r0).xxxx, (r1).xxxx, (scene.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_30.x, r0.y, r0.z, r0.w);
    let instruction_31 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_31.x, r0.y, r0.z, r0.w);
    let instruction_32 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_32.x, r0.y, r0.z, r0.w);
    let instruction_33 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_33.x, r0.y, r0.z, r0.w);
    let instruction_34 = fma(-((r0).xxxx), (r0).wwww, vec4<f32>(1.0));
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_34.w);
    let instruction_35 = (r2).xyzx;
    o1 = vec4<f32>(instruction_35.x, instruction_35.y, instruction_35.z, o1.w);
    let instruction_36 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_36.x, instruction_36.y, o2.z, o2.w);
    let primary_vertex = ((r2).xyzw).xyz;
    let instruction_37 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw));
    o3 = vec4<f32>(instruction_37.x, o3.y, o3.z, o3.w);
    let instruction_38 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, instruction_38.y, o3.z, o3.w);
    let instruction_39 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, instruction_39.z, o3.w);
    let instruction_40 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_40.w);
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
    var surface_normal = normalize(input.geometric_normal);
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    let instruction_0 = ((scene.game_time).wwww) * ((material.values[0]).yyyy);
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = ((r0).xxxx) * (vec4<f32>(3.1415927410125732));
    r0 = vec4<f32>(instruction_1.x, r0.y, r0.z, r0.w);
    let angle2 = (r0).xxxx;
    let instruction_2 = sin(angle2);
    r0 = vec4<f32>(instruction_2.x, r0.y, r0.z, r0.w);
    let instruction_3 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)));
    r0 = vec4<f32>(r0.x, instruction_3.y, r0.z, r0.w);
    let instruction_4 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_4.z, r0.w);
    let instruction_5 = log2(abs((r0).xxxx));
    r0 = vec4<f32>(instruction_5.x, r0.y, r0.z, r0.w);
    let instruction_6 = ((r0).xxxx) * ((material.values[0]).zzzz);
    r0 = vec4<f32>(instruction_6.x, r0.y, r0.z, r0.w);
    let instruction_7 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_7.x, r0.y, r0.z, r0.w);
    let instruction_8 = bitcast<vec4<f32>>(bitcast<vec4<i32>>((r0).zzzz) + -(bitcast<vec4<i32>>((r0).yyyy)));
    r0 = vec4<f32>(r0.x, instruction_8.y, r0.z, r0.w);
    let instruction_9 = vec4<f32>(bitcast<vec4<i32>>((r0).yyyy));
    r0 = vec4<f32>(r0.x, instruction_9.y, r0.z, r0.w);
    let instruction_10 = ((r0).yyyy) * ((r0).xxxx);
    r0 = vec4<f32>(instruction_10.x, r0.y, r0.z, r0.w);
    let instruction_11 = fma((r0).xxxx, vec4<f32>(0.5), vec4<f32>(0.5));
    r0 = vec4<f32>(instruction_11.x, r0.y, r0.z, r0.w);
    let instruction_12 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r1 = instruction_12;
    surface_diffuse = instruction_12.rgb * instruction_12.rgb;
    let instruction_13 = ((r1).xxyz) * ((material.values[1]).xxyz);
    r0 = vec4<f32>(r0.x, instruction_13.y, instruction_13.z, instruction_13.w);
    let instruction_14 = fma((r1).xyzx, (material.values[2]).xyzx, -((r0).yzwy));
    r1 = vec4<f32>(instruction_14.x, instruction_14.y, instruction_14.z, r1.w);
    let instruction_15 = fma((r0).xxxx, (r1).xyzx, (r0).yzwy);
    r0 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r0.w);
    let instruction_16 = ((r0).xyzx) * ((material.values[0]).xxxx);
    r0 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r0.w);
    let instruction_17 = fma((r0).xyzx, (r0).xyzx, -((input.v0).xyzx));
    r0 = vec4<f32>(instruction_17.x, instruction_17.y, instruction_17.z, r0.w);
    let instruction_18 = fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx);
    r0 = vec4<f32>(instruction_18.x, instruction_18.y, instruction_18.z, r0.w);
    let instruction_19 = ((r0).xyzx) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_19.x, instruction_19.y, instruction_19.z, r0.w);
    let instruction_20 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_20.x, instruction_20.y, instruction_20.z, o0.w);
    let instruction_21 = vec4<f32>(1.0);
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_21.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
