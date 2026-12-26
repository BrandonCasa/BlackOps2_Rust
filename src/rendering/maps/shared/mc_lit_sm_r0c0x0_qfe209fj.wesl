struct SourceVertex {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) tangent: vec4<f32>,
}
@group(2) @binding(0) var image_0: texture_2d<f32>;
@group(2) @binding(1) var image_0_sampler: sampler;
@group(3) @binding(0) var model_lighting: texture_3d<f32>;
@group(3) @binding(1) var model_lighting_sampler: sampler;
@group(2) @binding(2) var reflection_probe: texture_cube<f32>;
@group(2) @binding(3) var reflection_probe_sampler: sampler;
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
    @location(5) v5: vec4<f32>,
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
    let instruction_11 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_11.x, instruction_11.y, o2.z, o2.w);
    let instruction_12 = fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx);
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
    let instruction_19 = ((r0).xxxx) + (-((scene.world.fog_consts2).xxxx));
    r0 = vec4<f32>(instruction_19.x, r0.y, r0.z, r0.w);
    let instruction_20 = ((r1).zzzz) * ((scene.world.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, instruction_20.y, r0.z, r0.w);
    let instruction_21 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_21.z, r0.w);
    let instruction_22 = select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_22.y, r0.z, r0.w);
    let instruction_23 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_23.x, r0.y, r0.z, r0.w);
    let instruction_24 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_24.y, r0.z, r0.w);
    let instruction_25 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_25.x, r0.y, r0.z, r0.w);
    let instruction_26 = ((r0).xxxx) * ((scene.world.fog_consts).yyyy);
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
    o5 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, o5.w);
    let instruction_32 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_32.y, r0.z, r0.w);
    let instruction_33 = clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_33.y, r0.z, r0.w);
    let instruction_34 = fma((r0).xxxx, (r0).zzzz, (scene.world.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_34.x, r0.y, r0.z, r0.w);
    let instruction_35 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_35.x, r0.y, r0.z, r0.w);
    let instruction_36 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_36.x, r0.y, r0.z, r0.w);
    let instruction_37 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_37.x, r0.y, r0.z, r0.w);
    let instruction_38 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = instruction_38;
    let instruction_39 = fma((r0).yyyy, (r1).xyzw, (scene.world.fog_color).xyzw);
    r1 = instruction_39;
    let instruction_40 = fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_40.w);
    let instruction_41 = (r1).xyzx;
    o4 = vec4<f32>(instruction_41.x, instruction_41.y, instruction_41.z, o4.w);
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
    o3 = vec4<f32>(instruction_52.x, instruction_52.y, instruction_52.z, o3.w);
    let instruction_53 = vec4<f32>(0.0);
    o5 = vec4<f32>(o5.x, o5.y, o5.z, instruction_53.w);
    let instruction_54 = (object.grid_lighting_coords_and_vis).xyzw;
    o6 = instruction_54;
    let instruction_55 = ((r0).yzyy) * ((r0).yzyy);
    r1 = vec4<f32>(instruction_55.x, instruction_55.y, r1.z, r1.w);
    let instruction_56 = fma((r0).xxxx, (r0).xxxx, -((r1).xxxx));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_56.w);
    let instruction_57 = ((r0).zyxz) * ((r0).xzyx);
    r2 = vec4<f32>(instruction_57.x, instruction_57.y, instruction_57.z, r2.w);
    let instruction_58 = vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw));
    r1 = vec4<f32>(instruction_58.x, r1.y, r1.z, r1.w);
    let instruction_59 = vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r2).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, instruction_59.z, r1.w);
    let instruction_60 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_60.w);
    let instruction_61 = vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_61.w);
    let instruction_62 = vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r0 = vec4<f32>(instruction_62.x, r0.y, r0.z, r0.w);
    let instruction_63 = ((r1).zzzz) + ((r0).xxxx);
    r0 = vec4<f32>(instruction_63.x, r0.y, r0.z, r0.w);
    let instruction_64 = fma((object.reflection_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx);
    r0 = vec4<f32>(instruction_64.x, r0.y, r0.z, r0.w);
    let instruction_65 = ((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx);
    r0 = vec4<f32>(instruction_65.x, instruction_65.y, instruction_65.z, r0.w);
    let instruction_66 = max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r0 = vec4<f32>(instruction_66.x, instruction_66.y, instruction_66.z, r0.w);
    let instruction_67 = ((r1).xxxx) + ((r1).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_67.w);
    let instruction_68 = fma((object.grid_lighting_sh0).wwww, (r1).yyyy, (r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_68.w);
    let instruction_69 = ((r0).wwww) * ((object.grid_lighting_sh0).xyzx);
    r1 = vec4<f32>(instruction_69.x, instruction_69.y, instruction_69.z, r1.w);
    let instruction_70 = max((r1).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r1 = vec4<f32>(instruction_70.x, instruction_70.y, instruction_70.z, r1.w);
    let instruction_71 = ((r1).xyzx) / ((r0).xyzx);
    o7 = vec4<f32>(instruction_71.x, instruction_71.y, instruction_71.z, o7.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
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
    var r3: vec4<f32>;
    let instruction_0 = vec4<f32>(dot(((input.v5).xyzx).xyz, ((input.v5).xyzx).xyz));
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_1.x, r0.y, r0.z, r0.w);
    let instruction_2 = ((r0).xxxx) * ((input.v5).xyzx);
    r0 = vec4<f32>(instruction_2.x, instruction_2.y, instruction_2.z, r0.w);
    let instruction_3 = vec4<f32>(dot(((input.v3).xyzx).xyz, ((input.v3).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_3.w);
    let instruction_4 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_4.w);
    let instruction_5 = ((r0).wwww) * ((input.v3).xyzx);
    r1 = vec4<f32>(instruction_5.x, instruction_5.y, instruction_5.z, r1.w);
    let instruction_6 = vec4<f32>(dot(((r0).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_6.w);
    let instruction_7 = ((r0).wwww) + ((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_7.w);
    surface_normal = ((r1).xyzx).xyz;
    let instruction_8 = fma((r1).xyzx, -((r0).wwww), (r0).xyzx);
    r2 = vec4<f32>(instruction_8.x, instruction_8.y, instruction_8.z, r2.w);
    let instruction_9 = clamp(vec4<f32>(dot(((r1).xyzx).xyz, (-((r0).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_9.x, r0.y, r0.z, r0.w);
    let instruction_10 = ((r0).xxxx) * (vec4<f32>(-9.279999732971191));
    r0 = vec4<f32>(instruction_10.x, r0.y, r0.z, r0.w);
    let instruction_11 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_11.x, r0.y, r0.z, r0.w);
    let instruction_12 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v2).xyxx).xy);
    r3 = instruction_12;
    surface_diffuse = instruction_12.rgb * instruction_12.rgb;
    let instruction_13 = fma((r3).wwww, vec4<f32>(0.0, 0.4749999940395355, 0.027499999850988388, -4.0), vec4<f32>(0.0, 0.0, 0.014999999664723873, 4.0));
    r0 = vec4<f32>(r0.x, instruction_13.y, instruction_13.z, instruction_13.w);
    capture_gloss(1.0 - (((r0).wwww).x) * 0.25);
    let instruction_14 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r2).xyzx).xyz, ((r0).wwww).x);
    r2 = instruction_14;
    let instruction_15 = ((r2).wwww) + (vec4<f32>(9.999999974752427e-07));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_15.w);
    let instruction_16 = (vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_16.w);
    let instruction_17 = ((r0).wwww) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_17.x, instruction_17.y, instruction_17.z, r2.w);
    let instruction_18 = min((r0).xxxx, (r0).yyyy);
    r0 = vec4<f32>(instruction_18.x, r0.y, r0.z, r0.w);
    let instruction_19 = fma((r3).wwww, (r0).xxxx, (r0).zzzz);
    r0 = vec4<f32>(instruction_19.x, r0.y, r0.z, r0.w);
    let instruction_20 = ((r3).xxyz) * ((input.v1).xxyz);
    r0 = vec4<f32>(r0.x, instruction_20.y, instruction_20.z, instruction_20.w);
    let instruction_21 = ((r0).yyzw) * ((r0).yyzw);
    r0 = vec4<f32>(r0.x, instruction_21.y, instruction_21.z, instruction_21.w);
    surface_diffuse = instruction_21.yzw;
    let instruction_22 = ((r0).xxxx) * ((r2).xyzx);
    r2 = vec4<f32>(instruction_22.x, instruction_22.y, instruction_22.z, r2.w);
    let instruction_23 = ((r2).xyzx) * ((input.v7).xyzx);
    r2 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, r2.w);
    let instruction_24 = max(abs((r1).zzzz), abs((r1).yyyy));
    r0 = vec4<f32>(instruction_24.x, r0.y, r0.z, r0.w);
    let instruction_25 = max((r0).xxxx, abs((r1).xxxx));
    r0 = vec4<f32>(instruction_25.x, r0.y, r0.z, r0.w);
    let instruction_26 = ((r1).xyzx) * ((scene.lighting_lookup_scale).xyzx);
    r1 = vec4<f32>(instruction_26.x, instruction_26.y, instruction_26.z, r1.w);
    let instruction_27 = ((r1).xyzx) / ((r0).xxxx);
    r1 = vec4<f32>(instruction_27.x, instruction_27.y, instruction_27.z, r1.w);
    let instruction_28 = ((r1).xyzx) + ((input.v6).xyzx);
    r1 = vec4<f32>(instruction_28.x, instruction_28.y, instruction_28.z, r1.w);
    let instruction_29 = textureSample(model_lighting, model_lighting_sampler, ((r1).xyzx).xyz);
    r1 = instruction_29;
    let instruction_30 = ((r1).xyzx) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r1.w);
    let instruction_31 = ((r0).yzwy) * ((r1).xyzx);
    r0 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, r0.w);
    let instruction_32 = fma((r0).xyzx, vec4<f32>(32.0, 32.0, 32.0, 0.0), (r2).xyzx);
    r0 = vec4<f32>(instruction_32.x, instruction_32.y, instruction_32.z, r0.w);
    let instruction_33 = ((r0).xyzx) + (-((input.v4).xyzx));
    r0 = vec4<f32>(instruction_33.x, instruction_33.y, instruction_33.z, r0.w);
    let instruction_34 = fma((input.v3).wwww, (r0).xyzx, (input.v4).xyzx);
    r0 = vec4<f32>(instruction_34.x, instruction_34.y, instruction_34.z, r0.w);
    let instruction_35 = ((r0).xyzx) * ((scene.world.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_35.x, instruction_35.y, instruction_35.z, r0.w);
    let instruction_36 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_36.x, instruction_36.y, instruction_36.z, o0.w);
    let instruction_37 = vec4<f32>(1.0);
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_37.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
