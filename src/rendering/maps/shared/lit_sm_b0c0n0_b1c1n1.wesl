struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) light: vec2<f32>,
    @location(6) layer_uv: vec2<f32>,
    @location(8) basis0: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var image_2: texture_2d<f32>;
@group(2) @binding(5) var image_2_sampler: sampler;
@group(2) @binding(6) var image_3: texture_2d<f32>;
@group(2) @binding(7) var image_3_sampler: sampler;
@group(2) @binding(8) var image_4: texture_2d<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> object: NativeWorldObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(5) v5: vec4<f32>,
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
    @location(13) primary: vec4<f32>,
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
    var o7: vec4<f32>;
    var o8: vec4<f32>;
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
    let instruction_10 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o1 = vec4<f32>(instruction_10.x, instruction_10.y, o1.z, o1.w);
    let instruction_11 = (vec4<f32>(input.light, 0.0, 1.0)).xxxy;
    o1 = vec4<f32>(o1.x, o1.y, instruction_11.z, instruction_11.w);
    let instruction_12 = fma((scene.fog_consts).wwww, (r1).zzzz, (scene.fog_consts).xxxx);
    r0 = vec4<f32>(instruction_12.x, r0.y, r0.z, r0.w);
    let instruction_13 = min((r0).xxxx, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, instruction_13.y, r0.z, r0.w);
    let instruction_14 = ((r0).yyyy) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, instruction_14.y, r0.z, r0.w);
    let instruction_15 = exp2((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_15.y, r0.z, r0.w);
    let instruction_16 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_16.z, r0.w);
    let instruction_17 = ((r0).xxxx) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_17.x, r0.y, r0.z, r0.w);
    let instruction_18 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_18.x, r0.y, r0.z, r0.w);
    let instruction_19 = ((r0).xxxx) + (-((scene.fog_consts2).xxxx));
    r0 = vec4<f32>(instruction_19.x, r0.y, r0.z, r0.w);
    let instruction_20 = ((r1).zzzz) * ((scene.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, instruction_20.y, r0.z, r0.w);
    let instruction_21 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_21.z, r0.w);
    let instruction_22 = select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_22.y, r0.z, r0.w);
    let instruction_23 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_23.x, r0.y, r0.z, r0.w);
    let instruction_24 = clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_24.y, r0.z, r0.w);
    let instruction_25 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_25.x, r0.y, r0.z, r0.w);
    let instruction_26 = ((r0).xxxx) * ((scene.fog_consts).yyyy);
    r0 = vec4<f32>(instruction_26.x, r0.y, r0.z, r0.w);
    let instruction_27 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_27.y, r0.z, r0.w);
    let instruction_28 = sqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_28.z, r0.w);
    let instruction_29 = inverseSqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_29.y, r0.z, r0.w);
    let instruction_30 = ((r0).yyyy) * ((r1).xyzx);
    r2 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r2.w);
    let instruction_31 = (r1).xyzx;
    o6 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, o6.w);
    let instruction_32 = vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_32.y, r0.z, r0.w);
    let instruction_33 = clamp(fma((scene.sun_fog).yyyy, (r0).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_33.y, r0.z, r0.w);
    let instruction_34 = fma((r0).xxxx, (r0).zzzz, (scene.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_34.x, r0.y, r0.z, r0.w);
    let instruction_35 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_35.x, r0.y, r0.z, r0.w);
    let instruction_36 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_36.x, r0.y, r0.z, r0.w);
    let instruction_37 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_37.x, r0.y, r0.z, r0.w);
    let instruction_38 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = instruction_38;
    let instruction_39 = fma((r0).yyyy, (r1).xyzw, (scene.fog_color).xyzw);
    r1 = instruction_39;
    let instruction_40 = fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0));
    o2 = vec4<f32>(o2.x, o2.y, o2.z, instruction_40.w);
    let instruction_41 = (r1).xyzx;
    o3 = vec4<f32>(instruction_41.x, instruction_41.y, instruction_41.z, o3.w);
    let instruction_42 = ((input.normal).xyzx) + ((input.normal).xyzx);
    r0 = vec4<f32>(instruction_42.x, instruction_42.y, instruction_42.z, r0.w);
    let instruction_43 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r1 = vec4<f32>(instruction_43.x, instruction_43.y, instruction_43.z, r1.w);
    let instruction_44 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r2 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r2.w);
    let instruction_45 = select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_45.x, instruction_45.y, instruction_45.z, r0.w);
    let instruction_46 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r1 = vec4<f32>(instruction_46.x, r1.y, r1.z, r1.w);
    let instruction_47 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r1 = vec4<f32>(r1.x, instruction_47.y, r1.z, r1.w);
    let instruction_48 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r1 = vec4<f32>(r1.x, r1.y, instruction_48.z, r1.w);
    let instruction_49 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(instruction_49.x, r0.y, r0.z, r0.w);
    let instruction_50 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_50.x, r0.y, r0.z, r0.w);
    let instruction_51 = ((r0).xxxx) * ((r1).xyzx);
    r0 = vec4<f32>(instruction_51.x, instruction_51.y, instruction_51.z, r0.w);
    let instruction_52 = (r0).xyzx;
    o2 = vec4<f32>(instruction_52.x, instruction_52.y, instruction_52.z, o2.w);
    let instruction_53 = ((input.tangent).xyzx) + ((input.tangent).xyzx);
    r1 = vec4<f32>(instruction_53.x, instruction_53.y, instruction_53.z, r1.w);
    let instruction_54 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r2 = vec4<f32>(instruction_54.x, instruction_54.y, instruction_54.z, r2.w);
    let instruction_55 = fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r3 = vec4<f32>(instruction_55.x, instruction_55.y, instruction_55.z, r3.w);
    let instruction_56 = select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_56.x, instruction_56.y, instruction_56.z, r1.w);
    let instruction_57 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r2 = vec4<f32>(instruction_57.x, r2.y, r2.z, r2.w);
    let instruction_58 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, instruction_58.y, r2.z, r2.w);
    let instruction_59 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, r2.y, instruction_59.z, r2.w);
    let instruction_60 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_60.w);
    let instruction_61 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_61.w);
    let instruction_62 = ((r0).wwww) * ((r2).xyzx);
    r1 = vec4<f32>(instruction_62.x, instruction_62.y, instruction_62.z, r1.w);
    let instruction_63 = ((r0).zxyz) * ((r1).yzxy);
    r2 = vec4<f32>(instruction_63.x, instruction_63.y, instruction_63.z, r2.w);
    let instruction_64 = fma((r0).yzxy, (r1).zxyz, -((r2).xyzx));
    r0 = vec4<f32>(instruction_64.x, instruction_64.y, instruction_64.z, r0.w);
    let instruction_65 = (r1).xyzx;
    o5 = vec4<f32>(instruction_65.x, instruction_65.y, instruction_65.z, o5.w);
    let instruction_66 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_66.w);
    let instruction_67 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(instruction_67.x, r1.y, r1.z, r1.w);
    let instruction_68 = bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).xxxx) + -(bitcast<vec4<i32>>((r0).wwww)));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_68.w);
    let instruction_69 = vec4<f32>(bitcast<vec4<i32>>((r0).wwww));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_69.w);
    let instruction_70 = ((r0).wwww) * ((r0).xyzx);
    o4 = vec4<f32>(instruction_70.x, instruction_70.y, instruction_70.z, o4.w);
    let instruction_71 = (input.color).xyxx;
    o7 = vec4<f32>(instruction_71.x, instruction_71.y, o7.z, o7.w);
    let instruction_72 = (vec4<f32>(input.layer_uv, 0.0, 1.0)).xxxy;
    o7 = vec4<f32>(o7.x, o7.y, instruction_72.z, instruction_72.w);
    let instruction_73 = (input.basis0).xyzw;
    o8 = instruction_73;
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v7 = o7;
    result.v8 = o8;
    result.primary = vec4<f32>(primary_vertex, o2.w);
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
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
    let instruction_0 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v7).zwzz).xy);
    r0 = instruction_0;
    let instruction_1 = fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0));
    r0 = vec4<f32>(instruction_1.x, instruction_1.y, r0.z, r0.w);
    let instruction_2 = fma((input.v8).xyzw, vec4<f32>(2.0, 2.0, 2.0, 2.0), vec4<f32>(-1.0, -1.0, -1.0, -1.0));
    r1 = instruction_2;
    let instruction_3 = vec4<f32>(dot(((r0).xyxx).xy, ((r1).xyxx).xy));
    r1 = vec4<f32>(instruction_3.x, r1.y, r1.z, r1.w);
    let instruction_4 = vec4<f32>(dot(((r0).xyxx).xy, ((r1).zwzz).xy));
    r1 = vec4<f32>(r1.x, instruction_4.y, r1.z, r1.w);
    let instruction_5 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v1).xyxx).xy);
    r0 = instruction_5;
    let instruction_6 = fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0));
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, r0.z, r0.w);
    let instruction_7 = (-((r0).xxxy)) + ((r1).xxxy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_7.z, instruction_7.w);
    let instruction_8 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v7).zwzz).xy);
    r1 = instruction_8;
    let instruction_9 = ((r1).wwww) * ((input.v7).yyyy);
    r2 = vec4<f32>(instruction_9.x, r2.y, r2.z, r2.w);
    let instruction_10 = fma((r2).xxxx, (r0).zwzz, (r0).xyxx);
    r0 = vec4<f32>(instruction_10.x, instruction_10.y, r0.z, r0.w);
    let instruction_11 = fma((r0).xxxx, (input.v5).xxyz, (input.v2).xxyz);
    r0 = vec4<f32>(instruction_11.x, r0.y, instruction_11.z, instruction_11.w);
    let instruction_12 = fma((r0).yyyy, (input.v4).xyzx, (r0).xzwx);
    r0 = vec4<f32>(instruction_12.x, instruction_12.y, instruction_12.z, r0.w);
    let instruction_13 = vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_13.w);
    let instruction_14 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_14.w);
    let instruction_15 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r0.w);
    surface_normal = instruction_15.xyz;
    let instruction_16 = fma((input.v1).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    r3 = instruction_16;
    let instruction_17 = textureSample(image_4, image_4_sampler, ((r3).zwzz).xy);
    r4 = instruction_17;
    capture_primary_visibility(instruction_17.a);
    let instruction_18 = textureSample(image_4, image_4_sampler, ((r3).xyxx).xy);
    r3 = instruction_18;
    let instruction_19 = fma((r4).xxyz, vec4<f32>(0.0, 2.0, 2.0, 2.0), vec4<f32>(0.0, -1.0, -1.0, -1.0));
    r2 = vec4<f32>(r2.x, instruction_19.y, instruction_19.z, instruction_19.w);
    let instruction_20 = clamp(vec4<f32>(dot(((r2).yzwy).xyz, ((r0).xyzx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_20.x, r0.y, r0.z, r0.w);
    let instruction_21 = ((r3).wwww) + (vec4<f32>(9.999999974752427e-07));
    r0 = vec4<f32>(r0.x, instruction_21.y, r0.z, r0.w);
    let instruction_22 = (vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_22.y, r0.z, r0.w);
    let instruction_23 = ((r0).yyyy) * ((r3).xxyz);
    r0 = vec4<f32>(r0.x, instruction_23.y, instruction_23.z, instruction_23.w);
    let instruction_24 = ((r0).xxxx) * ((r0).yzwy);
    r0 = vec4<f32>(instruction_24.x, instruction_24.y, instruction_24.z, r0.w);
    let instruction_25 = ((input.v1).zzwz) * (vec4<f32>(0.0, 1.0, 0.3333333432674408, 0.0));
    r2 = vec4<f32>(r2.x, instruction_25.y, instruction_25.z, r2.w);
    let instruction_26 = textureSample(image_4, image_4_sampler, ((r2).yzyy).xy);
    r3 = instruction_26;
    let instruction_27 = ((r3).wwww) + (vec4<f32>(9.999999974752427e-07));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_27.w);
    let instruction_28 = (vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_28.w);
    let instruction_29 = fma((r3).xyzx, (r0).wwww, (r0).xyzx);
    r0 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r0.w);
    let instruction_30 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r3 = instruction_30;
    surface_diffuse = instruction_30.rgb * instruction_30.rgb;
    let instruction_31 = ((r1).xyzx) + (-((r3).xyzx));
    r1 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, r1.w);
    let instruction_32 = fma(-((r1).wwww), (input.v7).yyyy, vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_32.w);
    let instruction_33 = fma((r2).xxxx, (r1).xyzx, (r3).xyzx);
    r1 = vec4<f32>(instruction_33.x, instruction_33.y, instruction_33.z, r1.w);
    let instruction_34 = fma(-((r3).wwww), (input.v7).xxxx, vec4<f32>(1.0));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_34.w);
    let instruction_35 = fma(-((r1).wwww), (r0).wwww, vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_35.w);
    let instruction_36 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_36.x, instruction_36.y, instruction_36.z, r1.w);
    surface_diffuse = instruction_36.xyz;
    let instruction_37 = ((r0).xyzx) * ((r1).xyzx);
    r0 = vec4<f32>(instruction_37.x, instruction_37.y, instruction_37.z, r0.w);
    let instruction_38 = ((r0).wwww) * ((input.v3).xyzx);
    r1 = vec4<f32>(instruction_38.x, instruction_38.y, instruction_38.z, r1.w);
    let instruction_39 = fma((r0).xyzx, (r0).wwww, -((r1).xyzx));
    r0 = vec4<f32>(instruction_39.x, instruction_39.y, instruction_39.z, r0.w);
    let instruction_40 = fma((input.v2).wwww, (r0).xyzx, (r1).xyzx);
    r0 = vec4<f32>(instruction_40.x, instruction_40.y, instruction_40.z, r0.w);
    let instruction_41 = ((r0).xyzx) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_41.x, instruction_41.y, instruction_41.z, r0.w);
    let instruction_42 = sqrt((r0).xyzw);
    o0 = instruction_42;
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, 1.0, scene.hdr_control0.x);
}
