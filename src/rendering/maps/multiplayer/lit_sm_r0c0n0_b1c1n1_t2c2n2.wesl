struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) light: vec2<f32>,
    @location(6) layer_uv: vec4<f32>,
    @location(8) basis0: vec4<f32>,
    @location(9) basis1: vec4<f32>,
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
@group(2) @binding(10) var image_5: texture_2d<f32>;
@group(2) @binding(11) var image_5_sampler: sampler;
@group(2) @binding(12) var image_6: texture_2d<f32>;
@group(2) @binding(13) var image_6_sampler: sampler;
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
    @location(6) v6: vec4<f32>,
    @location(8) v8: vec4<f32>,
    @location(9) v9: vec4<f32>,
    @location(10) v10: vec4<f32>,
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
    var o9: vec4<f32>;
    var o10: vec4<f32>;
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
    let instruction_10 = (input.color).xyzx;
    o1 = vec4<f32>(instruction_10.x, instruction_10.y, instruction_10.z, o1.w);
    let instruction_11 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_11.x, instruction_11.y, o2.z, o2.w);
    let instruction_12 = (vec4<f32>(input.light, 0.0, 1.0)).xxxy;
    o2 = vec4<f32>(o2.x, o2.y, instruction_12.z, instruction_12.w);
    let instruction_13 = fma((scene.fog_consts).wwww, (r1).zzzz, (scene.fog_consts).xxxx);
    r0 = vec4<f32>(instruction_13.x, r0.y, r0.z, r0.w);
    let instruction_14 = min((r0).xxxx, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, instruction_14.y, r0.z, r0.w);
    let instruction_15 = ((r0).yyyy) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, instruction_15.y, r0.z, r0.w);
    let instruction_16 = exp2((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_16.y, r0.z, r0.w);
    let instruction_17 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_17.z, r0.w);
    let instruction_18 = ((r0).xxxx) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_18.x, r0.y, r0.z, r0.w);
    let instruction_19 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_19.x, r0.y, r0.z, r0.w);
    let instruction_20 = ((r0).xxxx) + (-((scene.fog_consts2).xxxx));
    r0 = vec4<f32>(instruction_20.x, r0.y, r0.z, r0.w);
    let instruction_21 = ((r1).zzzz) * ((scene.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, instruction_21.y, r0.z, r0.w);
    let instruction_22 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_22.z, r0.w);
    let instruction_23 = select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_23.y, r0.z, r0.w);
    let instruction_24 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_24.x, r0.y, r0.z, r0.w);
    let instruction_25 = clamp((scene.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_25.y, r0.z, r0.w);
    let instruction_26 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_26.x, r0.y, r0.z, r0.w);
    let instruction_27 = ((r0).xxxx) * ((scene.fog_consts).yyyy);
    r0 = vec4<f32>(instruction_27.x, r0.y, r0.z, r0.w);
    let instruction_28 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_28.y, r0.z, r0.w);
    let instruction_29 = sqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_29.z, r0.w);
    let instruction_30 = inverseSqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_30.y, r0.z, r0.w);
    let instruction_31 = ((r0).yyyy) * ((r1).xyzx);
    r2 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, r2.w);
    let instruction_32 = (r1).xyzx;
    o7 = vec4<f32>(instruction_32.x, instruction_32.y, instruction_32.z, o7.w);
    let instruction_33 = vec4<f32>(dot(((scene.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_33.y, r0.z, r0.w);
    let instruction_34 = clamp(fma((scene.sun_fog).yyyy, (r0).yyyy, (scene.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_34.y, r0.z, r0.w);
    let instruction_35 = fma((r0).xxxx, (r0).zzzz, (scene.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_35.x, r0.y, r0.z, r0.w);
    let instruction_36 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_36.x, r0.y, r0.z, r0.w);
    let instruction_37 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_37.x, r0.y, r0.z, r0.w);
    let instruction_38 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_38.x, r0.y, r0.z, r0.w);
    let instruction_39 = (-((scene.fog_color).xyzw)) + ((scene.sun_fog_color).xyzw);
    r1 = instruction_39;
    let instruction_40 = fma((r0).yyyy, (r1).xyzw, (scene.fog_color).xyzw);
    r1 = instruction_40;
    let instruction_41 = fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_41.w);
    let instruction_42 = (r1).xyzx;
    o4 = vec4<f32>(instruction_42.x, instruction_42.y, instruction_42.z, o4.w);
    let instruction_43 = ((input.normal).xyzx) + ((input.normal).xyzx);
    r0 = vec4<f32>(instruction_43.x, instruction_43.y, instruction_43.z, r0.w);
    let instruction_44 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r1 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r1.w);
    let instruction_45 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r2 = vec4<f32>(instruction_45.x, instruction_45.y, instruction_45.z, r2.w);
    let instruction_46 = select((r0).xyzx, (r2).xyzx, bitcast<vec4<u32>>((r1).xyzx) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_46.x, instruction_46.y, instruction_46.z, r0.w);
    let instruction_47 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r1 = vec4<f32>(instruction_47.x, r1.y, r1.z, r1.w);
    let instruction_48 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r1 = vec4<f32>(r1.x, instruction_48.y, r1.z, r1.w);
    let instruction_49 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r1 = vec4<f32>(r1.x, r1.y, instruction_49.z, r1.w);
    let instruction_50 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(instruction_50.x, r0.y, r0.z, r0.w);
    let instruction_51 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_51.x, r0.y, r0.z, r0.w);
    let instruction_52 = ((r0).xxxx) * ((r1).xyzx);
    r0 = vec4<f32>(instruction_52.x, instruction_52.y, instruction_52.z, r0.w);
    let instruction_53 = (r0).xyzx;
    o3 = vec4<f32>(instruction_53.x, instruction_53.y, instruction_53.z, o3.w);
    let instruction_54 = ((input.tangent).xyzx) + ((input.tangent).xyzx);
    r1 = vec4<f32>(instruction_54.x, instruction_54.y, instruction_54.z, r1.w);
    let instruction_55 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r2 = vec4<f32>(instruction_55.x, instruction_55.y, instruction_55.z, r2.w);
    let instruction_56 = fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r3 = vec4<f32>(instruction_56.x, instruction_56.y, instruction_56.z, r3.w);
    let instruction_57 = select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_57.x, instruction_57.y, instruction_57.z, r1.w);
    let instruction_58 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r2 = vec4<f32>(instruction_58.x, r2.y, r2.z, r2.w);
    let instruction_59 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, instruction_59.y, r2.z, r2.w);
    let instruction_60 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, r2.y, instruction_60.z, r2.w);
    let instruction_61 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_61.w);
    let instruction_62 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_62.w);
    let instruction_63 = ((r0).wwww) * ((r2).xyzx);
    r1 = vec4<f32>(instruction_63.x, instruction_63.y, instruction_63.z, r1.w);
    let instruction_64 = ((r0).zxyz) * ((r1).yzxy);
    r2 = vec4<f32>(instruction_64.x, instruction_64.y, instruction_64.z, r2.w);
    let instruction_65 = fma((r0).yzxy, (r1).zxyz, -((r2).xyzx));
    r0 = vec4<f32>(instruction_65.x, instruction_65.y, instruction_65.z, r0.w);
    let instruction_66 = (r1).xyzx;
    o6 = vec4<f32>(instruction_66.x, instruction_66.y, instruction_66.z, o6.w);
    let instruction_67 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_67.w);
    let instruction_68 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(instruction_68.x, r1.y, r1.z, r1.w);
    let instruction_69 = bitcast<vec4<f32>>(bitcast<vec4<i32>>((r1).xxxx) + -(bitcast<vec4<i32>>((r0).wwww)));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_69.w);
    let instruction_70 = vec4<f32>(bitcast<vec4<i32>>((r0).wwww));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_70.w);
    let instruction_71 = ((r0).wwww) * ((r0).xyzx);
    o5 = vec4<f32>(instruction_71.x, instruction_71.y, instruction_71.z, o5.w);
    let instruction_72 = (input.layer_uv).xyzw;
    o8 = instruction_72;
    let instruction_73 = (input.basis0).xyzw;
    o9 = instruction_73;
    let instruction_74 = (input.basis1).xyzw;
    o10 = instruction_74;
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.v8 = o8;
    result.v9 = o9;
    result.v10 = o10;
    result.primary = vec4<f32>(primary_vertex, o3.w);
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
    let instruction_0 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v8).xyxx).xy);
    r0 = instruction_0;
    let instruction_1 = fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0));
    r0 = vec4<f32>(instruction_1.x, instruction_1.y, r0.z, r0.w);
    let instruction_2 = fma((input.v9).xyzw, vec4<f32>(2.0, 2.0, 2.0, 2.0), vec4<f32>(-1.0, -1.0, -1.0, -1.0));
    r1 = instruction_2;
    let instruction_3 = vec4<f32>(dot(((r0).xyxx).xy, ((r1).xyxx).xy));
    r1 = vec4<f32>(instruction_3.x, r1.y, r1.z, r1.w);
    let instruction_4 = vec4<f32>(dot(((r0).xyxx).xy, ((r1).zwzz).xy));
    r1 = vec4<f32>(r1.x, instruction_4.y, r1.z, r1.w);
    let instruction_5 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v2).xyxx).xy);
    r0 = instruction_5;
    let instruction_6 = fma((r0).xyxx, vec4<f32>(4.015748023986816, 4.015748023986816, 0.0, 0.0), vec4<f32>(-2.0157480239868164, -2.0157480239868164, 0.0, 0.0));
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, r0.z, r0.w);
    let instruction_7 = (-((r0).xxxy)) + ((r1).xxxy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_7.z, instruction_7.w);
    let instruction_8 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v8).xyxx).xy);
    r1 = instruction_8;
    let instruction_9 = ((r1).wwww) * ((input.v1).yyyy);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_9.w);
    let instruction_10 = fma((r1).wwww, (r0).zwzz, (r0).xyxx);
    r0 = vec4<f32>(instruction_10.x, instruction_10.y, r0.z, r0.w);
    let instruction_11 = sample_material(scene.texture_mip_scale, image_5, image_5_sampler, ((input.v8).zwzz).xy);
    r2 = instruction_11;
    let instruction_12 = fma((r2).xxxy, vec4<f32>(0.0, 0.0, 4.015748023986816, 4.015748023986816), vec4<f32>(0.0, 0.0, -2.0157480239868164, -2.0157480239868164));
    r0 = vec4<f32>(r0.x, r0.y, instruction_12.z, instruction_12.w);
    let instruction_13 = fma((input.v10).xyzw, vec4<f32>(2.0, 2.0, 2.0, 2.0), vec4<f32>(-1.0, -1.0, -1.0, -1.0));
    r2 = instruction_13;
    let instruction_14 = vec4<f32>(dot(((r0).zwzz).xy, ((r2).xyxx).xy));
    r2 = vec4<f32>(instruction_14.x, r2.y, r2.z, r2.w);
    let instruction_15 = vec4<f32>(dot(((r0).zwzz).xy, ((r2).zwzz).xy));
    r2 = vec4<f32>(r2.x, instruction_15.y, r2.z, r2.w);
    let instruction_16 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((input.v8).zwzz).xy);
    r3 = instruction_16;
    let instruction_17 = ((r3).wwww) * ((input.v1).zzzz);
    r3 = vec4<f32>(r3.x, r3.y, r3.z, instruction_17.w);
    let instruction_18 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r3).wwww) >= (vec4<f32>(0.5))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_18.z, r0.w);
    let instruction_19 = select((r0).xyxx, (r2).xyxx, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_19.x, instruction_19.y, r0.z, r0.w);
    let instruction_20 = fma((r0).xxxx, (input.v6).xyzx, (input.v3).xyzx);
    r2 = vec4<f32>(instruction_20.x, instruction_20.y, instruction_20.z, r2.w);
    let instruction_21 = fma((r0).yyyy, (input.v5).xyxz, (r2).xyxz);
    r0 = vec4<f32>(instruction_21.x, instruction_21.y, r0.z, instruction_21.w);
    let instruction_22 = vec4<f32>(dot(((r0).xywx).xyz, ((r0).xywx).xyz));
    r2 = vec4<f32>(instruction_22.x, r2.y, r2.z, r2.w);
    let instruction_23 = inverseSqrt((r2).xxxx);
    r2 = vec4<f32>(instruction_23.x, r2.y, r2.z, r2.w);
    let instruction_24 = ((r0).xyxw) * ((r2).xxxx);
    r0 = vec4<f32>(instruction_24.x, instruction_24.y, r0.z, instruction_24.w);
    surface_normal = instruction_24.xyw;
    let instruction_25 = fma((input.v2).zwzw, vec4<f32>(1.0, 0.3333333432674408, 1.0, 0.3333333432674408), vec4<f32>(0.0, 0.3333333432674408, 0.0, 0.6666666865348816));
    r2 = instruction_25;
    let instruction_26 = textureSample(image_6, image_6_sampler, ((r2).zwzz).xy);
    r4 = instruction_26;
    capture_primary_visibility(instruction_26.a);
    let instruction_27 = textureSample(image_6, image_6_sampler, ((r2).xyxx).xy);
    r2 = instruction_27;
    let instruction_28 = fma((r4).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-1.0, -1.0, -1.0, 0.0));
    r4 = vec4<f32>(instruction_28.x, instruction_28.y, instruction_28.z, r4.w);
    let instruction_29 = clamp(vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xywx).xyz)), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_29.x, r0.y, r0.z, r0.w);
    let instruction_30 = ((r2).wwww) + (vec4<f32>(9.999999974752427e-07));
    r0 = vec4<f32>(r0.x, instruction_30.y, r0.z, r0.w);
    let instruction_31 = (vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_31.y, r0.z, r0.w);
    let instruction_32 = ((r0).yyyy) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_32.x, instruction_32.y, instruction_32.z, r2.w);
    let instruction_33 = ((r0).xxxx) * ((r2).xyxz);
    r0 = vec4<f32>(instruction_33.x, instruction_33.y, r0.z, instruction_33.w);
    let instruction_34 = ((input.v2).zwzz) * (vec4<f32>(1.0, 0.3333333432674408, 0.0, 0.0));
    r2 = vec4<f32>(instruction_34.x, instruction_34.y, r2.z, r2.w);
    let instruction_35 = textureSample(image_6, image_6_sampler, ((r2).xyxx).xy);
    r2 = instruction_35;
    let instruction_36 = ((r2).wwww) + (vec4<f32>(9.999999974752427e-07));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_36.w);
    let instruction_37 = (vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r2).wwww);
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_37.w);
    let instruction_38 = fma((r2).xyxz, (r2).wwww, (r0).xyxw);
    r0 = vec4<f32>(instruction_38.x, instruction_38.y, r0.z, instruction_38.w);
    let instruction_39 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r2 = instruction_39;
    surface_diffuse = instruction_39.rgb * instruction_39.rgb;
    let instruction_40 = ((r1).xyzx) + (-((r2).xyzx));
    r1 = vec4<f32>(instruction_40.x, instruction_40.y, instruction_40.z, r1.w);
    let instruction_41 = fma((r1).wwww, (r1).xyzx, (r2).xyzx);
    r1 = vec4<f32>(instruction_41.x, instruction_41.y, instruction_41.z, r1.w);
    let instruction_42 = vec4<f32>(1.0);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_42.w);
    let instruction_43 = select((r1).xyzw, (r3).xyzw, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r1 = instruction_43;
    let instruction_44 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r1.w);
    surface_diffuse = instruction_44.xyz;
    let instruction_45 = (r1).wwww;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_45.w);
    let instruction_46 = fma((r1).xyzx, (r0).xywx, -((input.v4).xyzx));
    r0 = vec4<f32>(instruction_46.x, instruction_46.y, instruction_46.z, r0.w);
    let instruction_47 = fma((input.v3).wwww, (r0).xyzx, (input.v4).xyzx);
    r0 = vec4<f32>(instruction_47.x, instruction_47.y, instruction_47.z, r0.w);
    let instruction_48 = ((r0).xyzx) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_48.x, instruction_48.y, instruction_48.z, r0.w);
    let instruction_49 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_49.x, instruction_49.y, instruction_49.z, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, 1.0, scene.hdr_control0.x);
}
