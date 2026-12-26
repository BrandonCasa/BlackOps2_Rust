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
    @location(1) v1: vec4<f32>,
    @location(3) v3: vec4<f32>,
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
    var r3: vec4<f32>;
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
    let instruction_6 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw));
    o0 = vec4<f32>(instruction_6.x, o0.y, o0.z, o0.w);
    let instruction_7 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, instruction_7.y, o0.z, o0.w);
    let instruction_8 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, o0.y, instruction_8.z, o0.w);
    let instruction_9 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw));
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_9.w);
    let instruction_10 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(instruction_10.x, r0.y, r0.z, r0.w);
    let instruction_11 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(r0.x, instruction_11.y, r0.z, r0.w);
    let instruction_12 = sqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_12.x, r0.y, r0.z, r0.w);
    let instruction_13 = ((r0).yyyy) * ((r1).xxyz);
    r0 = vec4<f32>(r0.x, instruction_13.y, instruction_13.z, instruction_13.w);
    let instruction_14 = ((input.normal).xyxz) + ((input.normal).xyxz);
    r1 = vec4<f32>(instruction_14.x, instruction_14.y, r1.z, instruction_14.w);
    let instruction_15 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r2 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r2.w);
    let instruction_16 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r3 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r3.w);
    let instruction_17 = select((r1).xyxw, (r3).xyxz, bitcast<vec4<u32>>((r2).xyxz) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_17.x, instruction_17.y, r1.z, instruction_17.w);
    let instruction_18 = vec4<f32>(dot(((r1).xywx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r2 = vec4<f32>(instruction_18.x, r2.y, r2.z, r2.w);
    let instruction_19 = vec4<f32>(dot(((r1).xywx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, instruction_19.y, r2.z, r2.w);
    let instruction_20 = vec4<f32>(dot(((r1).xywx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, r2.y, instruction_20.z, r2.w);
    let instruction_21 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r1 = vec4<f32>(instruction_21.x, r1.y, r1.z, r1.w);
    let instruction_22 = inverseSqrt((r1).xxxx);
    r1 = vec4<f32>(instruction_22.x, r1.y, r1.z, r1.w);
    let instruction_23 = ((r1).xxxx) * ((r2).xyxz);
    r1 = vec4<f32>(instruction_23.x, instruction_23.y, r1.z, instruction_23.w);
    let instruction_24 = vec4<f32>(dot(((r0).yzwy).xyz, ((r1).xywx).xyz));
    r1 = vec4<f32>(instruction_24.x, r1.y, r1.z, r1.w);
    let instruction_25 = vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r0).yzwy).xyz));
    r0 = vec4<f32>(r0.x, instruction_25.y, r0.z, r0.w);
    let instruction_26 = clamp(fma((scene.sun_fog).yyyy, (r0).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_26.y, r0.z, r0.w);
    let instruction_27 = ((r1).xxxx) * ((r1).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_27.z, r0.w);
    let instruction_28 = clamp(fma((r0).zzzz, (material.values[1]).zzzz, (material.values[1]).wwww), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_28.z, r0.w);
    let instruction_29 = ((r0).zzzz) * ((input.color).xyxz);
    r1 = vec4<f32>(instruction_29.x, instruction_29.y, r1.z, instruction_29.w);
    let instruction_30 = ((material.values[2]).xyzx) + (-((material.values[3]).xyzx));
    r2 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r2.w);
    let instruction_31 = fma((r0).zzzz, (r2).xyzx, (material.values[3]).xyzx);
    r2 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, r2.w);
    let instruction_32 = ((r1).xywx) * ((r2).xyzx);
    o1 = vec4<f32>(instruction_32.x, instruction_32.y, instruction_32.z, o1.w);
    let instruction_33 = (input.color).wwww;
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_33.w);
    let instruction_34 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r2 = instruction_34;
    let instruction_35 = fma((r0).yyyy, (r2).xyzw, (scene.fog_color).xyzw);
    r2 = instruction_35;
    let instruction_36 = (r2).xyzx;
    o2 = vec4<f32>(instruction_36.x, instruction_36.y, instruction_36.z, o2.w);
    let instruction_37 = fma((scene.fog_consts).wwww, (r1).zzzz, (scene.fog_consts).xxxx);
    r0 = vec4<f32>(r0.x, instruction_37.y, r0.z, r0.w);
    let instruction_38 = ((r1).zzzz) * ((scene.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, r0.y, instruction_38.z, r0.w);
    let instruction_39 = min((r0).yyyy, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_39.w);
    let instruction_40 = ((r0).wwww) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_40.w);
    let instruction_41 = exp2((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_41.w);
    let instruction_42 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).yyyy) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(instruction_42.x, r1.y, r1.z, r1.w);
    let instruction_43 = ((r0).yyyy) + (vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_43.y, r0.z, r0.w);
    let instruction_44 = select((r0).yyyy, (r0).wwww, bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_44.y, r0.z, r0.w);
    let instruction_45 = ((r0).yyyy) + (-((scene.fog_consts2).xxxx));
    r0 = vec4<f32>(r0.x, instruction_45.y, r0.z, r0.w);
    let instruction_46 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).zzzz)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_46.w);
    let instruction_47 = select((r0).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, r0.y, instruction_47.z, r0.w);
    let instruction_48 = ((r0).yyyy) / ((r0).zzzz);
    r0 = vec4<f32>(r0.x, instruction_48.y, r0.z, r0.w);
    let instruction_49 = clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_49.z, r0.w);
    let instruction_50 = select((r0).yyyy, (r0).zzzz, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_50.y, r0.z, r0.w);
    let instruction_51 = ((r0).yyyy) * ((scene.fog_consts).yyyy);
    r0 = vec4<f32>(r0.x, instruction_51.y, r0.z, r0.w);
    let instruction_52 = fma((r0).yyyy, (r0).xxxx, (scene.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_52.x, r0.y, r0.z, r0.w);
    let instruction_53 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_53.x, r0.y, r0.z, r0.w);
    let instruction_54 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_54.x, r0.y, r0.z, r0.w);
    let instruction_55 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_55.x, r0.y, r0.z, r0.w);
    let instruction_56 = fma(-((r0).xxxx), (r2).wwww, vec4<f32>(1.0));
    o3 = vec4<f32>(o3.x, o3.y, instruction_56.z, o3.w);
    let instruction_57 = ((scene.game_time).wwww) * ((material.values[0]).zzzz);
    r0 = vec4<f32>(instruction_57.x, r0.y, r0.z, r0.w);
    let angle58 = (r0).xxxx;
    let instruction_58 = sin(angle58);
    r0 = vec4<f32>(instruction_58.x, r0.y, r0.z, r0.w);
    let instruction_59 = cos(angle58);
    r1 = vec4<f32>(instruction_59.x, r1.y, r1.z, r1.w);
    let instruction_60 = ((vec4<f32>(input.uv, 0.0, 1.0)).yyxy) + (vec4<f32>(0.0, -0.5, -0.5, 0.0));
    r0 = vec4<f32>(r0.x, instruction_60.y, instruction_60.z, r0.w);
    let instruction_61 = ((r0).yyyz) * ((r0).xxxx);
    r0 = vec4<f32>(instruction_61.x, r0.y, r0.z, instruction_61.w);
    let instruction_62 = fma((r1).xxxx, (r0).zzzz, -((r0).xxxx));
    r2 = vec4<f32>(instruction_62.x, r2.y, r2.z, r2.w);
    let instruction_63 = fma((r1).xxxx, (r0).yyyy, (r0).wwww);
    r2 = vec4<f32>(r2.x, instruction_63.y, r2.z, r2.w);
    let instruction_64 = ((r2).xyxx) + (vec4<f32>(0.5, 0.5, 0.0, 0.0));
    r0 = vec4<f32>(instruction_64.x, instruction_64.y, r0.z, r0.w);
    let instruction_65 = fma((material.values[0]).xyxx, (scene.game_time).wwww, (r0).xyxx);
    o3 = vec4<f32>(instruction_65.x, instruction_65.y, o3.z, o3.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v3 = o3;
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
    let instruction_0 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    let instruction_1 = ((r0).xyzw) * ((input.v1).xyzw);
    r0 = instruction_1;
    let instruction_2 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_2.x, instruction_2.y, instruction_2.z, r0.w);
    surface_diffuse = instruction_2.xyz;
    let instruction_3 = (r0).wwww;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_3.w);
    let instruction_4 = ((r0).xyzx) * ((material.values[4]).xxxx);
    r0 = vec4<f32>(instruction_4.x, instruction_4.y, instruction_4.z, r0.w);
    let instruction_5 = ((r0).xyzx) * ((input.v3).zzzz);
    r0 = vec4<f32>(instruction_5.x, instruction_5.y, instruction_5.z, r0.w);
    let instruction_6 = ((r0).xyzx) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, r0.w);
    let instruction_7 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
