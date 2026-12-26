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
    let instruction_0 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = (input.position).xyzx;
    r1 = vec4<f32>(instruction_1.x, instruction_1.y, instruction_1.z, r1.w);
    let instruction_2 = vec4<f32>(1.0);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_2.w);
    let instruction_3 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, instruction_3.z, r2.w);
    let instruction_4 = fma((scene.world.fog_consts).wwww, (r2).zzzz, (scene.world.fog_consts).xxxx);
    r0 = vec4<f32>(r0.x, instruction_4.y, r0.z, r0.w);
    let instruction_5 = min((r0).yyyy, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_5.z, r0.w);
    let instruction_6 = ((r0).zzzz) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, r0.y, instruction_6.z, r0.w);
    let instruction_7 = exp2((r0).zzzz);
    r0 = vec4<f32>(r0.x, r0.y, instruction_7.z, r0.w);
    let instruction_8 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).yyyy) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_8.w);
    let instruction_9 = ((r0).yyyy) + (vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_9.y, r0.z, r0.w);
    let instruction_10 = select((r0).yyyy, (r0).zzzz, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_10.y, r0.z, r0.w);
    let instruction_11 = ((r0).yyyy) + (-((scene.world.fog_consts2).xxxx));
    r0 = vec4<f32>(r0.x, instruction_11.y, r0.z, r0.w);
    let instruction_12 = ((r2).zzzz) * ((scene.world.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, r0.y, instruction_12.z, r0.w);
    let instruction_13 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).zzzz)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_13.w);
    let instruction_14 = select((r0).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, r0.y, instruction_14.z, r0.w);
    let instruction_15 = ((r0).yyyy) / ((r0).zzzz);
    r0 = vec4<f32>(r0.x, instruction_15.y, r0.z, r0.w);
    let instruction_16 = select((r0).yyyy, (r0).xxxx, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_16.x, r0.y, r0.z, r0.w);
    let instruction_17 = ((r0).xxxx) * ((scene.world.fog_consts).yyyy);
    r0 = vec4<f32>(instruction_17.x, r0.y, r0.z, r0.w);
    let instruction_18 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r2 = vec4<f32>(instruction_18.x, r2.y, r2.z, r2.w);
    let instruction_19 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, instruction_19.y, r2.z, r2.w);
    let instruction_20 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_20.w);
    let instruction_21 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_21.y, r0.z, r0.w);
    let instruction_22 = sqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_22.z, r0.w);
    let instruction_23 = inverseSqrt((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_23.y, r0.z, r0.w);
    let instruction_24 = ((r0).yyyy) * ((r2).xyzx);
    r1 = vec4<f32>(instruction_24.x, instruction_24.y, instruction_24.z, r1.w);
    let instruction_25 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_25.y, r0.z, r0.w);
    let instruction_26 = clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_26.y, r0.z, r0.w);
    let instruction_27 = fma((r0).xxxx, (r0).zzzz, (scene.world.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_27.x, r0.y, r0.z, r0.w);
    let instruction_28 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_28.x, r0.y, r0.z, r0.w);
    let instruction_29 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_29.x, r0.y, r0.z, r0.w);
    let instruction_30 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_30.x, r0.y, r0.z, r0.w);
    let instruction_31 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r1 = instruction_31;
    let instruction_32 = fma((r0).yyyy, (r1).xyzw, (scene.world.fog_color).xyzw);
    r1 = instruction_32;
    let instruction_33 = fma(-((r0).xxxx), (r1).wwww, vec4<f32>(1.0));
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_33.w);
    let instruction_34 = (r1).xyzx;
    o2 = vec4<f32>(instruction_34.x, instruction_34.y, instruction_34.z, o2.w);
    let instruction_35 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o0 = vec4<f32>(instruction_35.x, instruction_35.y, o0.z, o0.w);
    let instruction_36 = vec4<f32>(0.0);
    o0 = vec4<f32>(o0.x, o0.y, instruction_36.z, o0.w);
    let instruction_37 = vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r0 = vec4<f32>(instruction_37.x, r0.y, r0.z, r0.w);
    let instruction_38 = vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r0 = vec4<f32>(r0.x, instruction_38.y, r0.z, r0.w);
    let instruction_39 = vec4<f32>(dot(((input.position).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, instruction_39.z, r0.w);
    let instruction_40 = vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_40.w);
    let instruction_41 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_41.w);
    let instruction_42 = ((input.normal).xyzx) + ((input.normal).xyzx);
    r1 = vec4<f32>(instruction_42.x, instruction_42.y, instruction_42.z, r1.w);
    let instruction_43 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.normal).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r3 = vec4<f32>(instruction_43.x, instruction_43.y, instruction_43.z, r3.w);
    let instruction_44 = fma((input.normal).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r4 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r4.w);
    let instruction_45 = select((r1).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_45.x, instruction_45.y, instruction_45.z, r1.w);
    let instruction_46 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[0]).xyzx).xyz));
    r3 = vec4<f32>(instruction_46.x, r3.y, r3.z, r3.w);
    let instruction_47 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[1]).xyzx).xyz));
    r3 = vec4<f32>(r3.x, instruction_47.y, r3.z, r3.w);
    let instruction_48 = vec4<f32>(dot(((r1).xyzx).xyz, ((object.world_rows[2]).xyzx).xyz));
    r3 = vec4<f32>(r3.x, r3.y, instruction_48.z, r3.w);
    let instruction_49 = fma((r0).xyzx, (r0).wwww, -((r3).xyzx));
    r0 = vec4<f32>(instruction_49.x, instruction_49.y, instruction_49.z, r0.w);
    let instruction_50 = fma((material.values[0]).xxxx, (r0).xyzx, (r3).xyzx);
    r0 = vec4<f32>(instruction_50.x, instruction_50.y, instruction_50.z, r0.w);
    let instruction_51 = vec4<f32>(dot(((r0).xyzx).xyz, ((r0).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_51.w);
    let instruction_52 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_52.w);
    let instruction_53 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_53.x, instruction_53.y, instruction_53.z, r0.w);
    let instruction_54 = ((r0).yzyy) * ((r0).yzyy);
    r1 = vec4<f32>(instruction_54.x, instruction_54.y, r1.z, r1.w);
    let instruction_55 = fma((r0).xxxx, (r0).xxxx, -((r1).xxxx));
    r3 = vec4<f32>(r3.x, r3.y, r3.z, instruction_55.w);
    let instruction_56 = ((r0).zyxz) * ((r0).xzyx);
    r3 = vec4<f32>(instruction_56.x, instruction_56.y, instruction_56.z, r3.w);
    let instruction_57 = vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw));
    r1 = vec4<f32>(instruction_57.x, r1.y, r1.z, r1.w);
    let instruction_58 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_58.w);
    let instruction_59 = vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r0 = vec4<f32>(instruction_59.x, r0.y, r0.z, r0.w);
    let instruction_60 = ((r1).xxxx) + ((r0).xxxx);
    r0 = vec4<f32>(instruction_60.x, r0.y, r0.z, r0.w);
    let instruction_61 = fma((object.grid_lighting_sh0).wwww, (r1).yyyy, (r0).xxxx);
    r0 = vec4<f32>(instruction_61.x, r0.y, r0.z, r0.w);
    let instruction_62 = ((r0).xxxx) * ((object.grid_lighting_sh0).xyzx);
    r0 = vec4<f32>(instruction_62.x, instruction_62.y, instruction_62.z, r0.w);
    let instruction_63 = max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r0 = vec4<f32>(instruction_63.x, instruction_63.y, instruction_63.z, r0.w);
    let instruction_64 = ((r0).xyzx) * ((input.color).wwww);
    o1 = vec4<f32>(instruction_64.x, instruction_64.y, instruction_64.z, o1.w);
    let instruction_65 = (object.grid_lighting_coords_and_vis).wwww;
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_65.w);
    let primary_vertex = ((r2).xyzw).xyz;
    let instruction_66 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o3 = vec4<f32>(instruction_66.x, o3.y, o3.z, o3.w);
    let instruction_67 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, instruction_67.y, o3.z, o3.w);
    let instruction_68 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, instruction_68.z, o3.w);
    let instruction_69 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_69.w);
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v0).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    let instruction_1 = ((r0).xyzx) * ((material.values[1]).xyzx);
    r0 = vec4<f32>(instruction_1.x, instruction_1.y, instruction_1.z, r0.w);
    let instruction_2 = clamp(((r0).wwww) + ((r0).wwww), vec4<f32>(0.0), vec4<f32>(1.0));
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_2.w);
    let instruction_3 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_3.x, instruction_3.y, instruction_3.z, r0.w);
    surface_diffuse = instruction_3.xyz;
    let instruction_4 = fma((r0).xyzx, (input.v1).xyzx, -((input.v2).xyzx));
    r0 = vec4<f32>(instruction_4.x, instruction_4.y, instruction_4.z, r0.w);
    let instruction_5 = fma((input.v0).wwww, (r0).xyzx, (input.v2).xyzx);
    r0 = vec4<f32>(instruction_5.x, instruction_5.y, instruction_5.z, r0.w);
    let instruction_6 = ((r0).xyzx) * ((scene.world.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_6.x, instruction_6.y, instruction_6.z, r0.w);
    let instruction_7 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, input.visibility, scene.world.hdr_control0.x);
}
