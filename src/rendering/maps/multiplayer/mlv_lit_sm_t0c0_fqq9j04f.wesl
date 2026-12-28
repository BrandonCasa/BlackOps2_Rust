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
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(3) v3: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(6) v6: vec4<f32>,
    @location(7) v7: vec4<f32>,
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
    var o6: vec4<f32>;
    var o7: vec4<f32>;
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
    let instruction_11 = ((input.normal).xyzx) + ((input.normal).xyzx);
    r0 = vec4<f32>(instruction_11.x, instruction_11.y, instruction_11.z, r0.w);
    let instruction_12 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r2 = vec4<f32>(instruction_12.x, instruction_12.y, instruction_12.z, r2.w);
    let instruction_13 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r3 = vec4<f32>(instruction_13.x, instruction_13.y, instruction_13.z, r3.w);
    let instruction_14 = select((r0).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_14.x, instruction_14.y, instruction_14.z, r0.w);
    let instruction_15 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r2 = vec4<f32>(instruction_15.x, r2.y, r2.z, r2.w);
    let instruction_16 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, instruction_16.y, r2.z, r2.w);
    let instruction_17 = vec4<f32>(dot(((r0).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r2 = vec4<f32>(r2.x, r2.y, instruction_17.z, r2.w);
    let instruction_18 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(instruction_18.x, r0.y, r0.z, r0.w);
    let instruction_19 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_19.x, r0.y, r0.z, r0.w);
    let instruction_20 = ((r0).xxxx) * ((r2).xyzx);
    r0 = vec4<f32>(instruction_20.x, instruction_20.y, instruction_20.z, r0.w);
    let instruction_21 = ((r0).zyxz) * ((r0).xzyx);
    r2 = vec4<f32>(instruction_21.x, instruction_21.y, instruction_21.z, r2.w);
    let instruction_22 = ((r0).yzyy) * ((r0).yzyy);
    r3 = vec4<f32>(instruction_22.x, instruction_22.y, r3.z, r3.w);
    let instruction_23 = fma((r0).xxxx, (r0).xxxx, -((r3).xxxx));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_23.w);
    let instruction_24 = vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_24.w);
    let instruction_25 = vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw));
    r2 = vec4<f32>(instruction_25.x, r2.y, r2.z, r2.w);
    let instruction_26 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_26.w);
    let instruction_27 = vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, instruction_27.y, r2.z, r2.w);
    let instruction_28 = vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_28.w);
    let instruction_29 = (r0).xyzx;
    o3 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, o3.w);
    let instruction_30 = ((r2).xxxx) + ((r0).wwww);
    r0 = vec4<f32>(instruction_30.x, r0.y, r0.z, r0.w);
    let instruction_31 = fma((object.reflection_lighting_sh0).wwww, (r3).yyyy, (r0).xxxx);
    r0 = vec4<f32>(instruction_31.x, r0.y, r0.z, r0.w);
    let instruction_32 = ((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx);
    r0 = vec4<f32>(instruction_32.x, instruction_32.y, instruction_32.z, r0.w);
    let instruction_33 = max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r0 = vec4<f32>(instruction_33.x, instruction_33.y, instruction_33.z, r0.w);
    let instruction_34 = ((r1).wwww) + ((r2).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_34.w);
    let instruction_35 = fma((object.grid_lighting_sh0).wwww, (r3).yyyy, (r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_35.w);
    let instruction_36 = ((r0).wwww) * ((object.grid_lighting_sh0).xyzx);
    r2 = vec4<f32>(instruction_36.x, instruction_36.y, instruction_36.z, r2.w);
    let instruction_37 = max((r2).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r2 = vec4<f32>(instruction_37.x, instruction_37.y, instruction_37.z, r2.w);
    let instruction_38 = ((input.light).xyzx) * ((input.light).xyzx);
    r3 = vec4<f32>(instruction_38.x, instruction_38.y, instruction_38.z, r3.w);
    let instruction_39 = ((r3).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0));
    r3 = vec4<f32>(instruction_39.x, instruction_39.y, instruction_39.z, r3.w);
    let instruction_40 = ((r3).xyzx) / ((r2).xyzx);
    r2 = vec4<f32>(instruction_40.x, instruction_40.y, instruction_40.z, r2.w);
    let instruction_41 = ((r3).xyzx) / ((r0).xyzx);
    o7 = vec4<f32>(instruction_41.x, instruction_41.y, instruction_41.z, o7.w);
    let instruction_42 = (r2).xxxy;
    o2 = vec4<f32>(o2.x, o2.y, instruction_42.z, instruction_42.w);
    let instruction_43 = (r2).zzzz;
    o7 = vec4<f32>(o7.x, o7.y, o7.z, instruction_43.w);
    let instruction_44 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_44.x, instruction_44.y, o2.z, o2.w);
    let instruction_45 = fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx);
    r0 = vec4<f32>(instruction_45.x, r0.y, r0.z, r0.w);
    let instruction_46 = min((r0).xxxx, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, instruction_46.y, r0.z, r0.w);
    let instruction_47 = ((r0).yyyy) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, instruction_47.y, r0.z, r0.w);
    let instruction_48 = exp2((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_48.y, r0.z, r0.w);
    let instruction_49 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_49.z, r0.w);
    let instruction_50 = ((r0).xxxx) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_50.x, r0.y, r0.z, r0.w);
    let instruction_51 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_51.x, r0.y, r0.z, r0.w);
    let instruction_52 = ((r0).xxxx) + (-((scene.world.fog_consts2).xxxx));
    r0 = vec4<f32>(instruction_52.x, r0.y, r0.z, r0.w);
    let instruction_53 = ((r1).zzzz) * ((scene.world.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, instruction_53.y, r0.z, r0.w);
    let instruction_54 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_54.z, r0.w);
    let instruction_55 = select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_55.y, r0.z, r0.w);
    let instruction_56 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_56.x, r0.y, r0.z, r0.w);
    let instruction_57 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_57.y, r0.z, r0.w);
    let instruction_58 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_58.x, r0.y, r0.z, r0.w);
    let instruction_59 = ((r0).xxxx) * ((scene.world.fog_consts).yyyy);
    r0 = vec4<f32>(instruction_59.x, r0.y, r0.z, r0.w);
    let instruction_60 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_60.y, r0.z, r0.w);
    let instruction_61 = sqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_61.z, r0.w);
    let instruction_62 = inverseSqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_62.y, r0.z, r0.w);
    let instruction_63 = ((r0).yyyy) * ((r1).xyzx);
    r2 = vec4<f32>(instruction_63.x, instruction_63.y, instruction_63.z, r2.w);
    let instruction_64 = (r1).xyzx;
    o5 = vec4<f32>(instruction_64.x, instruction_64.y, instruction_64.z, o5.w);
    let instruction_65 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_65.y, r0.z, r0.w);
    let instruction_66 = clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_66.y, r0.z, r0.w);
    let instruction_67 = fma((r0).xxxx, (r0).zzzz, (scene.world.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_67.x, r0.y, r0.z, r0.w);
    let instruction_68 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_68.x, r0.y, r0.z, r0.w);
    let instruction_69 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_69.x, r0.y, r0.z, r0.w);
    let instruction_70 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_70.x, r0.y, r0.z, r0.w);
    let instruction_71 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = instruction_71;
    let instruction_72 = fma((r0).yyyy, (r1).xyzw, (scene.world.fog_color).xyzw);
    r1 = instruction_72;
    let instruction_73 = fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_73.w);
    let instruction_74 = (r1).xyzx;
    o4 = vec4<f32>(instruction_74.x, instruction_74.y, instruction_74.z, o4.w);
    let instruction_75 = vec4<f32>(0.0);
    o5 = vec4<f32>(o5.x, o5.y, o5.z, instruction_75.w);
    let instruction_76 = (object.grid_lighting_coords_and_vis).xyzx;
    o6 = vec4<f32>(instruction_76.x, instruction_76.y, instruction_76.z, o6.w);
    let instruction_77 = (input.light).wwww;
    o6 = vec4<f32>(o6.x, o6.y, o6.z, instruction_77.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v6 = o6;
    result.v7 = o7;
    result.primary = vec4<f32>(primary_vertex, o3.w);
    result.visibility = o6.w;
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    let instruction_1 = fma((r0).wwww, (input.v1).wwww, vec4<f32>(-0.501960813999176));
    r1 = vec4<f32>(instruction_1.x, r1.y, r1.z, r1.w);
    let instruction_2 = ((r0).wxyz) * ((input.v1).wxyz);
    r0 = instruction_2;
    let instruction_3 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(instruction_3.x, r1.y, r1.z, r1.w);
    if bitcast<vec4<u32>>((r1).xxxx).x != 0u { discard; }
    let instruction_4 = vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz));
    r1 = vec4<f32>(instruction_4.x, r1.y, r1.z, r1.w);
    let instruction_5 = inverseSqrt((r1).xxxx);
    r1 = vec4<f32>(instruction_5.x, r1.y, r1.z, r1.w);
    let instruction_6 = ((r1).xxxx) * ((input.v3).xyzx);
    r1 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, r1.w);
    let instruction_7 = max(abs((r1).zzzz), abs((r1).yyyy));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_7.w);
    let instruction_8 = max((r1).wwww, abs((r1).xxxx));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_8.w);
    let instruction_9 = ((r1).xyzx) * ((scene.lighting_lookup_scale).xyzx);
    r1 = vec4<f32>(instruction_9.x, instruction_9.y, instruction_9.z, r1.w);
    let instruction_10 = ((r1).xyzx) / ((r1).wwww);
    r1 = vec4<f32>(instruction_10.x, instruction_10.y, instruction_10.z, r1.w);
    let instruction_11 = ((r1).xyzx) + ((input.v6).xyzx);
    r1 = vec4<f32>(instruction_11.x, instruction_11.y, instruction_11.z, r1.w);
    let instruction_12 = textureSample(model_lighting, model_lighting_sampler, ((r1).xyzx).xyz);
    r1 = instruction_12;
    let instruction_13 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_13.x, instruction_13.y, instruction_13.z, r1.w);
    let instruction_14 = (input.v2).zwzz;
    r2 = vec4<f32>(instruction_14.x, instruction_14.y, r2.z, r2.w);
    let instruction_15 = (input.v7).wwww;
    r2 = vec4<f32>(r2.x, r2.y, instruction_15.z, r2.w);
    let instruction_16 = ((r1).xyzx) * ((r2).xyzx);
    r1 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r1.w);
    let instruction_17 = ((r0).yyzw) * ((r0).yyzw);
    r0 = vec4<f32>(r0.x, instruction_17.y, instruction_17.z, instruction_17.w);
    surface_diffuse = instruction_17.yzw;
    let instruction_18 = (r0).xxxx;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_18.w);
    let instruction_19 = ((r0).yzwy) * ((r1).xyzx);
    r0 = vec4<f32>(instruction_19.x, instruction_19.y, instruction_19.z, r0.w);
    let instruction_20 = fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), -((input.v4).xyzx));
    r0 = vec4<f32>(instruction_20.x, instruction_20.y, instruction_20.z, r0.w);
    let instruction_21 = fma((input.v3).wwww, (r0).xyzx, (input.v4).xyzx);
    r0 = vec4<f32>(instruction_21.x, instruction_21.y, instruction_21.z, r0.w);
    let instruction_22 = ((r0).xyzx) * ((scene.world.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_22.x, instruction_22.y, instruction_22.z, r0.w);
    let instruction_23 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
