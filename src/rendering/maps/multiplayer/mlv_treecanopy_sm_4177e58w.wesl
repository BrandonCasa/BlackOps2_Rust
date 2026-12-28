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
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(13) primary: vec4<f32>,
    @location(14) visibility: f32,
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
    var r4: vec4<f32>;
    let instruction_0 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_0.w);
    let instruction_1 = vec4<f32>(dot(((input.color).xyzx).xyz, (vec4<f32>(0.3333333432674408, 0.3333333432674408, 0.3333333432674408, 0.0)).xyz));
    r1 = vec4<f32>(instruction_1.x, r1.y, r1.z, r1.w);
    let instruction_2 = ((r1).xxxx) * (vec4<f32>(15.0));
    r1 = vec4<f32>(instruction_2.x, r1.y, r1.z, r1.w);
    let instruction_3 = floor((r1).xxxx);
    r1 = vec4<f32>(instruction_3.x, r1.y, r1.z, r1.w);
    let instruction_4 = bitcast<vec4<f32>>(vec4<i32>((r1).xxxx));
    r1 = vec4<f32>(instruction_4.x, r1.y, r1.z, r1.w);
    let instruction_5 = ((material.values[0]).zzzz) * (sin(vec4<f32>(scene.world.game_time.w + f32(bitcast<u32>(r1.x)) * 0.3926990817) + vec4<f32>(0.0, 1.57079633, 0.0, 3.14159265)).yzwy);
    r1 = vec4<f32>(instruction_5.x, instruction_5.y, instruction_5.z, r1.w);
    let angle6 = (r1).xyzx;
    let instruction_6 = sin(angle6);
    r1 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, r1.w);
    let instruction_7 = cos(angle6);
    r2 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, r2.w);
    let instruction_8 = ((r1).yzyy) * ((r1).xxxx);
    r3 = vec4<f32>(instruction_8.x, instruction_8.y, r3.z, r3.w);
    let instruction_9 = ((r1).zzzz) * ((r3).xxxx);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_9.w);
    let instruction_10 = fma((r2).xxxx, (r1).zzzz, -((r1).wwww));
    r4 = vec4<f32>(instruction_10.x, r4.y, r4.z, r4.w);
    let instruction_11 = fma((r2).xxxx, (r2).zzzz, -((r1).wwww));
    r4 = vec4<f32>(r4.x, instruction_11.y, r4.z, r4.w);
    let instruction_12 = (-((r1).xxxx)) * ((r2).yyyy);
    r4 = vec4<f32>(r4.x, r4.y, instruction_12.z, r4.w);
    let instruction_13 = vec4<f32>(dot(((input.position).xyzx).xyz, ((r4).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_13.y, r0.z, r0.w);
    let instruction_14 = ((r1).yyyx) * ((r2).xxxz);
    r1 = vec4<f32>(instruction_14.x, r1.y, r1.z, instruction_14.w);
    let instruction_15 = fma(-((r1).xxxx), (r2).zzzz, (r3).yyyy);
    r3 = vec4<f32>(instruction_15.x, r3.y, r3.z, r3.w);
    let instruction_16 = fma((r1).xxxx, (r1).zzzz, (r1).wwww);
    r3 = vec4<f32>(r3.x, instruction_16.y, r3.z, r3.w);
    let instruction_17 = ((r2).zzyz) * ((r2).yyxy);
    r4 = vec4<f32>(instruction_17.x, r4.y, instruction_17.z, r4.w);
    let instruction_18 = (r4).zzzz;
    r3 = vec4<f32>(r3.x, r3.y, instruction_18.z, r3.w);
    let instruction_19 = vec4<f32>(dot(((input.position).xyzx).xyz, ((r3).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, instruction_19.z, r0.w);
    let instruction_20 = ((r1).zzzz) * (-((r2).yyyy));
    r4 = vec4<f32>(r4.x, instruction_20.y, r4.z, r4.w);
    let instruction_21 = (r1).yyyy;
    r4 = vec4<f32>(r4.x, r4.y, instruction_21.z, r4.w);
    let instruction_22 = vec4<f32>(dot(((input.position).xyzx).xyz, ((r4).xyzx).xyz));
    r0 = vec4<f32>(instruction_22.x, r0.y, r0.z, r0.w);
    let instruction_23 = (input.position).xyzx;
    r1 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, r1.w);
    let instruction_24 = vec4<f32>(1.0);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_24.w);
    let instruction_25 = ((r0).xyzw) + (-((r1).xyzw));
    r0 = instruction_25;
    let instruction_26 = (-((vec4<f32>(input.uv, 0.0, 1.0)).yyyy)) + (vec4<f32>(1.0));
    r2 = vec4<f32>(instruction_26.x, r2.y, r2.z, r2.w);
    let instruction_27 = ((r2).xxxx) * ((material.values[0]).yyyy);
    r2 = vec4<f32>(instruction_27.x, r2.y, r2.z, r2.w);
    let instruction_28 = (-((material.values[0]).xxxx)) + (vec4<f32>(1.0));
    r2 = vec4<f32>(r2.x, instruction_28.y, r2.z, r2.w);
    let instruction_29 = fma((r2).xxxx, (r2).yyyy, (material.values[0]).xxxx);
    r2 = vec4<f32>(instruction_29.x, r2.y, r2.z, r2.w);
    let instruction_30 = fma((r2).xxxx, (r0).xyzw, (r1).xyzw);
    r0 = instruction_30;
    let instruction_31 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r1 = vec4<f32>(instruction_31.x, r1.y, r1.z, r1.w);
    let instruction_32 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, instruction_32.y, r1.z, r1.w);
    let instruction_33 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r1 = vec4<f32>(r1.x, r1.y, instruction_33.z, r1.w);
    let instruction_34 = vec4<f32>(dot(((r0).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_34.w);
    let instruction_35 = vec4<f32>(dot(((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyzx).xyz, ((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyzx).xyz));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_35.w);
    let instruction_36 = inverseSqrt((r1).wwww);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_36.w);
    let instruction_37 = ((r1).wwww) * ((vec4<f32>(1.0, 0.0, 0.0, 0.0)).xxyz);
    r2 = vec4<f32>(r2.x, instruction_37.y, instruction_37.z, instruction_37.w);
    let instruction_38 = fma((r2).yzwy, (r2).xxxx, (r1).xyzx);
    r0 = vec4<f32>(instruction_38.x, instruction_38.y, instruction_38.z, r0.w);
    let instruction_39 = fma((scene.world.fog_consts).wwww, (r0).zzzz, (scene.world.fog_consts).xxxx);
    r1 = vec4<f32>(instruction_39.x, r1.y, r1.z, r1.w);
    let instruction_40 = min((r1).xxxx, vec4<f32>(64.0));
    r1 = vec4<f32>(r1.x, instruction_40.y, r1.z, r1.w);
    let instruction_41 = ((r1).yyyy) * (vec4<f32>(1.4426950216293335));
    r1 = vec4<f32>(r1.x, instruction_41.y, r1.z, r1.w);
    let instruction_42 = exp2((r1).yyyy);
    r1 = vec4<f32>(r1.x, instruction_42.y, r1.z, r1.w);
    let instruction_43 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(r1.x, r1.y, instruction_43.z, r1.w);
    let instruction_44 = ((r1).xxxx) + (vec4<f32>(1.0));
    r1 = vec4<f32>(instruction_44.x, r1.y, r1.z, r1.w);
    let instruction_45 = select((r1).xxxx, (r1).yyyy, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_45.x, r1.y, r1.z, r1.w);
    let instruction_46 = ((r1).xxxx) + (-((scene.world.fog_consts2).xxxx));
    r1 = vec4<f32>(instruction_46.x, r1.y, r1.z, r1.w);
    let instruction_47 = ((r0).zzzz) * ((scene.world.fog_consts).wwww);
    r1 = vec4<f32>(r1.x, instruction_47.y, r1.z, r1.w);
    let instruction_48 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r1).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r1 = vec4<f32>(r1.x, r1.y, instruction_48.z, r1.w);
    let instruction_49 = select((r1).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u));
    r1 = vec4<f32>(r1.x, instruction_49.y, r1.z, r1.w);
    let instruction_50 = ((r1).xxxx) / ((r1).yyyy);
    r1 = vec4<f32>(instruction_50.x, r1.y, r1.z, r1.w);
    let instruction_51 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r1 = vec4<f32>(r1.x, instruction_51.y, r1.z, r1.w);
    let instruction_52 = select((r1).xxxx, (r1).yyyy, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_52.x, r1.y, r1.z, r1.w);
    let instruction_53 = ((r1).xxxx) * ((scene.world.fog_consts).yyyy);
    r1 = vec4<f32>(instruction_53.x, r1.y, r1.z, r1.w);
    let instruction_54 = vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz));
    r1 = vec4<f32>(r1.x, instruction_54.y, r1.z, r1.w);
    let instruction_55 = sqrt((r1).yyyy);
    r1 = vec4<f32>(r1.x, r1.y, instruction_55.z, r1.w);
    let instruction_56 = inverseSqrt((r1).yyyy);
    r1 = vec4<f32>(r1.x, instruction_56.y, r1.z, r1.w);
    let instruction_57 = ((r0).xyzx) * ((r1).yyyy);
    r2 = vec4<f32>(instruction_57.x, instruction_57.y, instruction_57.z, r2.w);
    let instruction_58 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r2).xyzx).xyz));
    r1 = vec4<f32>(r1.x, instruction_58.y, r1.z, r1.w);
    let instruction_59 = clamp(fma((scene.world.sun_fog).yyyy, (r1).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r1 = vec4<f32>(r1.x, instruction_59.y, r1.z, r1.w);
    let instruction_60 = fma((r1).xxxx, (r1).zzzz, (scene.world.fog_consts).zzzz);
    r1 = vec4<f32>(instruction_60.x, r1.y, r1.z, r1.w);
    let instruction_61 = exp2((r1).xxxx);
    r1 = vec4<f32>(instruction_61.x, r1.y, r1.z, r1.w);
    let instruction_62 = min((r1).xxxx, vec4<f32>(1.0));
    r1 = vec4<f32>(instruction_62.x, r1.y, r1.z, r1.w);
    let instruction_63 = (-((r1).xxxx)) + (vec4<f32>(1.0));
    r1 = vec4<f32>(instruction_63.x, r1.y, r1.z, r1.w);
    let instruction_64 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r2 = instruction_64;
    let instruction_65 = fma((r1).yyyy, (r2).xyzw, (scene.world.fog_color).xyzw);
    r2 = instruction_65;
    let instruction_66 = fma(-((r1).xxxx), (r2).wwww, vec4<f32>(1.0));
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_66.w);
    let instruction_67 = (r2).xyzx;
    o2 = vec4<f32>(instruction_67.x, instruction_67.y, instruction_67.z, o2.w);
    let instruction_68 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o0 = vec4<f32>(instruction_68.x, instruction_68.y, o0.z, o0.w);
    let instruction_69 = vec4<f32>(0.0);
    o0 = vec4<f32>(o0.x, o0.y, instruction_69.z, o0.w);
    let instruction_70 = ((input.light).xyzx) * ((input.light).xyzx);
    r1 = vec4<f32>(instruction_70.x, instruction_70.y, instruction_70.z, r1.w);
    let instruction_71 = ((r1).xyzx) * ((input.color).wwww);
    r1 = vec4<f32>(instruction_71.x, instruction_71.y, instruction_71.z, r1.w);
    let instruction_72 = ((r1).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0));
    o1 = vec4<f32>(instruction_72.x, instruction_72.y, instruction_72.z, o1.w);
    let instruction_73 = clamp(fma((object.grid_lighting_coords_and_vis).wwww, vec4<f32>(0.0010000000474974513), (input.light).wwww), vec4<f32>(0.0), vec4<f32>(1.0));
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_73.w);
    let primary_vertex = ((r0).xyzw).xyz;
    let instruction_74 = vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o3 = vec4<f32>(instruction_74.x, o3.y, o3.z, o3.w);
    let instruction_75 = vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, instruction_75.y, o3.z, o3.w);
    let instruction_76 = vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, instruction_76.z, o3.w);
    let instruction_77 = vec4<f32>(dot(((r0).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_77.w);
    var result: SourceVaryings;
    result.position = o3;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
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
    var surface_normal = normalize(input.geometric_normal);
    var o0: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v0).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    let instruction_1 = ((r0).wwww) + (vec4<f32>(-0.501960813999176));
    r1 = vec4<f32>(instruction_1.x, r1.y, r1.z, r1.w);
    let instruction_2 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r1).xxxx) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(instruction_2.x, r1.y, r1.z, r1.w);
    if bitcast<vec4<u32>>((r1).xxxx).x != 0u { discard; }
    let instruction_3 = ((r0).xyzx) * ((material.values[1]).xyzx);
    r0 = vec4<f32>(instruction_3.x, instruction_3.y, instruction_3.z, r0.w);
    let instruction_4 = (r0).wwww;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_4.w);
    let instruction_5 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_5.x, instruction_5.y, instruction_5.z, r0.w);
    surface_diffuse = instruction_5.xyz;
    let instruction_6 = fma((r0).xyzx, (input.v1).xyzx, -((input.v2).xyzx));
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, r0.w);
    let instruction_7 = fma((input.v0).wwww, (r0).xyzx, (input.v2).xyzx);
    r0 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, r0.w);
    let instruction_8 = ((r0).xyzx) * ((scene.world.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_8.x, instruction_8.y, instruction_8.z, r0.w);
    let instruction_9 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_9.x, instruction_9.y, instruction_9.z, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
