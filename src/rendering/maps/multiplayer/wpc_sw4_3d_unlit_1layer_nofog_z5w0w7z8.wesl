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
    var r4: vec4<f32>;
    let instruction_0 = (input.position).xyzx;
    r0 = vec4<f32>(instruction_0.x, instruction_0.y, instruction_0.z, r0.w);
    let instruction_1 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_1.w);
    let instruction_2 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r1 = vec4<f32>(instruction_2.x, r1.y, r1.z, r1.w);
    let instruction_3 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, instruction_3.y, r1.z, r1.w);
    let instruction_4 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, instruction_4.z, r1.w);
    let instruction_5 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_5.w);
    let instruction_6 = (r1).xyzx;
    o0 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, o0.w);
    let instruction_7 = ((input.normal).xyzx) + ((input.normal).xyzx);
    r0 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, r0.w);
    let instruction_8 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r2 = vec4<f32>(instruction_8.x, instruction_8.y, instruction_8.z, r2.w);
    let instruction_9 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r3 = vec4<f32>(instruction_9.x, instruction_9.y, instruction_9.z, r3.w);
    let instruction_10 = select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_10.x, instruction_10.y, instruction_10.z, r0.w);
    let instruction_11 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r2 = vec4<f32>(instruction_11.x, r2.y, r2.z, r2.w);
    let instruction_12 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, instruction_12.y, r2.z, r2.w);
    let instruction_13 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, r2.y, instruction_13.z, r2.w);
    let instruction_14 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(instruction_14.x, r0.y, r0.z, r0.w);
    let instruction_15 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_15.x, r0.y, r0.z, r0.w);
    let instruction_16 = ((r0).xxxx) * ((r2).xyzx);
    r0 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r0.w);
    let instruction_17 = (r0).xyzx;
    o1 = vec4<f32>(instruction_17.x, instruction_17.y, instruction_17.z, o1.w);
    let instruction_18 = vec4<f32>(0.0);
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_18.w);
    let instruction_19 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_19.x, instruction_19.y, o2.z, o2.w);
    let instruction_20 = ((input.tangent).xyzx) + ((input.tangent).xyzx);
    r2 = vec4<f32>(instruction_20.x, instruction_20.y, instruction_20.z, r2.w);
    let instruction_21 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r3 = vec4<f32>(instruction_21.x, instruction_21.y, instruction_21.z, r3.w);
    let instruction_22 = fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r4 = vec4<f32>(instruction_22.x, instruction_22.y, instruction_22.z, r4.w);
    let instruction_23 = select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u));
    r2 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, r2.w);
    let instruction_24 = vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r3 = vec4<f32>(instruction_24.x, r3.y, r3.z, r3.w);
    let instruction_25 = vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r3 = vec4<f32>(r3.x, instruction_25.y, r3.z, r3.w);
    let instruction_26 = vec4<f32>(dot(((r2).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r3 = vec4<f32>(r3.x, r3.y, instruction_26.z, r3.w);
    let instruction_27 = vec4<f32>(dot(((r3).xyzx).xyz, ((r3).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_27.w);
    let instruction_28 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_28.w);
    let instruction_29 = ((r0).wwww) * ((r3).xyzx);
    r2 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r2.w);
    let instruction_30 = ((r0).zxyz) * ((r2).yzxy);
    r3 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r3.w);
    let instruction_31 = fma((r0).yzxy, (r2).zxyz, -((r3).xyzx));
    r3 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, r3.w);
    let instruction_32 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_32.w);
    let instruction_33 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_33.w);
    let instruction_34 = bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).wwww) + -(bitcast<vec4<i32>>((r0).wwww)));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_34.w);
    let instruction_35 = vec4<f32>(bitcast<vec4<i32>>((r0).wwww));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_35.w);
    let instruction_36 = ((r0).wwww) * ((r3).xyzx);
    r3 = vec4<f32>(instruction_36.x, instruction_36.y, instruction_36.z, r3.w);
    let instruction_37 = vec4<f32>(dot((-((r1).xyzx)).xyz, (-((r1).xyzx)).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_37.w);
    let instruction_38 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_38.w);
    let instruction_39 = ((r0).wwww) * (-((r1).xyzx));
    r4 = vec4<f32>(instruction_39.x, instruction_39.y, instruction_39.z, r4.w);
    let instruction_40 = vec4<f32>(dot(((r4).xyzx).xyz, ((r3).xyzx).xyz));
    r3 = vec4<f32>(r3.x, instruction_40.y, r3.z, r3.w);
    let instruction_41 = vec4<f32>(dot(((r4).xyzx).xyz, ((r2).xyzx).xyz));
    r3 = vec4<f32>(instruction_41.x, r3.y, r3.z, r3.w);
    let instruction_42 = vec4<f32>(dot(((r4).xyzx).xyz, ((r0).xyzx).xyz));
    r0 = vec4<f32>(instruction_42.x, r0.y, r0.z, r0.w);
    let instruction_43 = (-((r3).xxyx)) / ((r0).xxxx);
    r0 = vec4<f32>(r0.x, instruction_43.y, instruction_43.z, r0.w);
    let instruction_44 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((r0).xxxx)));
    r0 = vec4<f32>(instruction_44.x, r0.y, r0.z, r0.w);
    let instruction_45 = bitcast<vec4<f32>>(bitcast<vec4<u32>>((r0).yzyy) & bitcast<vec4<u32>>((r0).xxxx));
    r0 = vec4<f32>(instruction_45.x, instruction_45.y, r0.z, r0.w);
    let instruction_46 = ((material.values[3]).xxxx) + (vec4<f32>(9.999999747378752e-06));
    r0 = vec4<f32>(r0.x, r0.y, instruction_46.z, r0.w);
    let instruction_47 = ((r0).zzzz) * ((r0).xyxx);
    r0 = vec4<f32>(instruction_47.x, instruction_47.y, r0.z, r0.w);
    let instruction_48 = ((r0).xyxx) * ((material.values[0]).xyxx);
    r0 = vec4<f32>(instruction_48.x, instruction_48.y, r0.z, r0.w);
    let instruction_49 = ((vec4<f32>(input.uv, 0.0, 1.0)).xxxy) + (-((material.values[2]).zzzw));
    r0 = vec4<f32>(r0.x, r0.y, instruction_49.z, instruction_49.w);
    let instruction_50 = fma((r0).zwzz, (material.values[0]).xyxx, (r0).xyxx);
    r0 = vec4<f32>(instruction_50.x, instruction_50.y, r0.z, r0.w);
    let instruction_51 = fma((material.values[0]).zwzz, (material.values[0]).xyxx, (r0).xyxx);
    r0 = vec4<f32>(instruction_51.x, instruction_51.y, r0.z, r0.w);
    let instruction_52 = fma((material.values[2]).yyyy, (scene.game_time).wwww, vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_52.z, r0.w);
    let instruction_53 = ((r0).zzzz) * ((material.values[2]).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_53.z, r0.w);
    let instruction_54 = ((r0).zzzz) * (vec4<f32>(6.283185005187988));
    r0 = vec4<f32>(r0.x, r0.y, instruction_54.z, r0.w);
    let angle55 = (r0).zzzz;
    let instruction_55 = sin(angle55);
    r2 = vec4<f32>(instruction_55.x, r2.y, r2.z, r2.w);
    let instruction_56 = cos(angle55);
    r3 = vec4<f32>(instruction_56.x, r3.y, r3.z, r3.w);
    let instruction_57 = (r2).xxxx;
    r4 = vec4<f32>(r4.x, r4.y, instruction_57.z, r4.w);
    let instruction_58 = (r3).xxxx;
    r4 = vec4<f32>(r4.x, instruction_58.y, r4.z, r4.w);
    let instruction_59 = -((r2).xxxx);
    r4 = vec4<f32>(instruction_59.x, r4.y, r4.z, r4.w);
    let instruction_60 = vec4<f32>(dot(((r4).xyxx).xy, ((r0).xyxx).xy));
    r2 = vec4<f32>(r2.x, instruction_60.y, r2.z, r2.w);
    let instruction_61 = vec4<f32>(dot(((r4).yzyy).xy, ((r0).xyxx).xy));
    r2 = vec4<f32>(instruction_61.x, r2.y, r2.z, r2.w);
    let instruction_62 = ((scene.game_time).wwww) * ((material.values[1]).xyxx);
    r0 = vec4<f32>(instruction_62.x, instruction_62.y, r0.z, r0.w);
    let instruction_63 = fma((r0).xyxx, (material.values[0]).xyxx, (r2).xyxx);
    r0 = vec4<f32>(instruction_63.x, instruction_63.y, r0.z, r0.w);
    let instruction_64 = ((r0).xyxx) + ((material.values[2]).zwzz);
    o3 = vec4<f32>(instruction_64.x, instruction_64.y, o3.z, o3.w);
    let instruction_65 = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    o3 = vec4<f32>(o3.x, o3.y, instruction_65.z, instruction_65.w);
    let primary_vertex = ((r1).xyzw).xyz;
    let instruction_66 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[0]).xyzw).xyzw));
    o4 = vec4<f32>(instruction_66.x, o4.y, o4.z, o4.w);
    let instruction_67 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[1]).xyzw).xyzw));
    o4 = vec4<f32>(o4.x, instruction_67.y, o4.z, o4.w);
    let instruction_68 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[2]).xyzw).xyzw));
    o4 = vec4<f32>(o4.x, o4.y, instruction_68.z, o4.w);
    let instruction_69 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.view_projection_rows[3]).xyzw).xyzw));
    o4 = vec4<f32>(o4.x, o4.y, o4.z, instruction_69.w);
    var result: SourceVaryings;
    result.position = o4;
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
    var r1: vec4<f32>;
    let instruction_0 = clamp((object.color).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_1.x, r0.y, r0.z, r0.w);
    let instruction_2 = ((r0).xxxx) * ((material.values[4]).zzzz);
    r0 = vec4<f32>(instruction_2.x, r0.y, r0.z, r0.w);
    let instruction_3 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r1 = instruction_3;
    surface_diffuse = instruction_3.rgb * instruction_3.rgb;
    let instruction_4 = ((r0).xxxx) * ((r1).wwww);
    r0 = vec4<f32>(instruction_4.x, r0.y, r0.z, r0.w);
    let instruction_5 = ((r1).wwww) * ((r1).xxyz);
    r0 = vec4<f32>(r0.x, instruction_5.y, instruction_5.z, instruction_5.w);
    let instruction_6 = ((r0).xxxx) * ((r0).yzwy);
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, r0.w);
    let instruction_7 = ((r0).xyzx) * ((material.values[4]).wwww);
    r0 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, r0.w);
    let instruction_8 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_8.x, instruction_8.y, instruction_8.z, r0.w);
    surface_diffuse = instruction_8.xyz;
    let instruction_9 = ((r0).xyzx) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_9.x, instruction_9.y, instruction_9.z, r0.w);
    let instruction_10 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_10.x, instruction_10.y, instruction_10.z, o0.w);
    let instruction_11 = vec4<f32>(1.0);
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_11.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
