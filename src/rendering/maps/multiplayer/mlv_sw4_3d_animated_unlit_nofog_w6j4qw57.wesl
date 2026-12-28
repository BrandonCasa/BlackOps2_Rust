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
@group(2) @binding(2) var reflection_probe: texture_cube<f32>;
@group(2) @binding(3) var reflection_probe_sampler: sampler;
@group(0) @binding(0) var<uniform> scene: NativeModelScene;
@group(1) @binding(0) var<uniform> object: NativeModelObject;
struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
    @location(4) v4: vec4<f32>,
    @location(12) geometric_normal: vec3<f32>,
}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
    var o0: vec4<f32>;
    var o1: vec4<f32>;
    var o2: vec4<f32>;
    var o3: vec4<f32>;
    var o4: vec4<f32>;
    var o5: vec4<f32>;
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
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
    let instruction_19 = ((r0).yzyy) * ((r0).yzyy);
    r2 = vec4<f32>(instruction_19.x, instruction_19.y, r2.z, r2.w);
    let instruction_20 = fma((r0).xxxx, (r0).xxxx, -((r2).xxxx));
    r3 = vec4<f32>(r3.x, r3.y, r3.z, instruction_20.w);
    let instruction_21 = ((r0).zyxz) * ((r0).xzyx);
    r3 = vec4<f32>(instruction_21.x, instruction_21.y, instruction_21.z, r3.w);
    let instruction_22 = vec4<f32>(dot(((object.grid_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw));
    r2 = vec4<f32>(instruction_22.x, r2.y, r2.z, r2.w);
    let instruction_23 = vec4<f32>(dot(((object.reflection_lighting_sh2).xyzw).xyzw, ((r3).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, instruction_23.z, r2.w);
    let instruction_24 = vec4<f32>(1.0);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_24.w);
    let instruction_25 = vec4<f32>(dot(((object.grid_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_25.w);
    let instruction_26 = vec4<f32>(dot(((object.reflection_lighting_sh1).xyzw).xyzw, ((r0).xyzw).xyzw));
    r0 = vec4<f32>(instruction_26.x, r0.y, r0.z, r0.w);
    let instruction_27 = ((r2).zzzz) + ((r0).xxxx);
    r0 = vec4<f32>(instruction_27.x, r0.y, r0.z, r0.w);
    let instruction_28 = fma((object.reflection_lighting_sh0).wwww, (r2).yyyy, (r0).xxxx);
    r0 = vec4<f32>(instruction_28.x, r0.y, r0.z, r0.w);
    let instruction_29 = ((r0).xxxx) * ((object.reflection_lighting_sh0).xyzx);
    r0 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r0.w);
    let instruction_30 = max((r0).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r0 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r0.w);
    let instruction_31 = ((r2).xxxx) + ((r2).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_31.w);
    let instruction_32 = fma((object.grid_lighting_sh0).wwww, (r2).yyyy, (r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_32.w);
    let instruction_33 = ((r0).wwww) * ((object.grid_lighting_sh0).xyzx);
    r2 = vec4<f32>(instruction_33.x, instruction_33.y, instruction_33.z, r2.w);
    let instruction_34 = max((r2).xyzx, vec4<f32>(0.10000000149011612, 0.10000000149011612, 0.10000000149011612, 0.0));
    r2 = vec4<f32>(instruction_34.x, instruction_34.y, instruction_34.z, r2.w);
    let instruction_35 = ((input.light).xyzx) * ((input.light).xyzx);
    r3 = vec4<f32>(instruction_35.x, instruction_35.y, instruction_35.z, r3.w);
    let instruction_36 = ((r3).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0));
    r3 = vec4<f32>(instruction_36.x, instruction_36.y, instruction_36.z, r3.w);
    let instruction_37 = ((r3).xyzx) / ((r2).xyzx);
    r2 = vec4<f32>(instruction_37.x, instruction_37.y, instruction_37.z, r2.w);
    let instruction_38 = ((r3).xyzx) / ((r0).xyzx);
    o4 = vec4<f32>(instruction_38.x, instruction_38.y, instruction_38.z, o4.w);
    let instruction_39 = (r2).xxxy;
    o2 = vec4<f32>(o2.x, o2.y, instruction_39.z, instruction_39.w);
    let instruction_40 = (r2).zzzz;
    o4 = vec4<f32>(o4.x, o4.y, o4.z, instruction_40.w);
    let instruction_41 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_41.x, instruction_41.y, o2.z, o2.w);
    let instruction_42 = (object.grid_lighting_coords_and_vis).xyzx;
    o3 = vec4<f32>(instruction_42.x, instruction_42.y, instruction_42.z, o3.w);
    let instruction_43 = (input.light).wwww;
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_43.w);
    let primary_vertex = ((r1).xyzw).xyz;
    let instruction_44 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o5 = vec4<f32>(instruction_44.x, o5.y, o5.z, o5.w);
    let instruction_45 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o5 = vec4<f32>(o5.x, instruction_45.y, o5.z, o5.w);
    let instruction_46 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o5 = vec4<f32>(o5.x, o5.y, instruction_46.z, o5.w);
    let instruction_47 = vec4<f32>(dot(((r1).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o5 = vec4<f32>(o5.x, o5.y, o5.z, instruction_47.w);
    var result: SourceVaryings;
    result.position = o5;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v4 = o4;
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
    let instruction_0 = ((scene.world.game_time).wwww) * ((material.values[0]).xxxx);
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = ((material.values[0]).zzzz) * ((material.values[0]).yyyy);
    r0 = vec4<f32>(r0.x, instruction_1.y, r0.z, r0.w);
    let instruction_2 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_2.x, r0.y, r0.z, r0.w);
    let instruction_3 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) >= (-((r0).xxxx))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_3.z, r0.w);
    let instruction_4 = fract(abs((r0).xxxx));
    r0 = vec4<f32>(instruction_4.x, r0.y, r0.z, r0.w);
    let instruction_5 = select(-((r0).xxxx), (r0).xxxx, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_5.x, r0.y, r0.z, r0.w);
    let instruction_6 = ((r0).yyyy) * ((r0).xxxx);
    r0 = vec4<f32>(instruction_6.x, r0.y, r0.z, r0.w);
    let instruction_7 = floor((r0).xxxx);
    r0 = vec4<f32>(instruction_7.x, r0.y, r0.z, r0.w);
    let instruction_8 = ((r0).xxxx) / ((material.values[0]).yyyy);
    r0 = vec4<f32>(instruction_8.x, r0.y, r0.z, r0.w);
    let instruction_9 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) >= (-((r0).xxxx))));
    r0 = vec4<f32>(r0.x, instruction_9.y, r0.z, r0.w);
    let instruction_10 = fract(abs((r0).xxxx));
    r0 = vec4<f32>(r0.x, r0.y, instruction_10.z, r0.w);
    let instruction_11 = floor((r0).xxxx);
    r1 = vec4<f32>(r1.x, instruction_11.y, r1.z, r1.w);
    let instruction_12 = select(-((r0).zzzz), (r0).zzzz, bitcast<vec4<u32>>((r0).yyyy) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_12.x, r0.y, r0.z, r0.w);
    let instruction_13 = ((r0).xxxx) * ((material.values[0]).yyyy);
    r1 = vec4<f32>(instruction_13.x, r1.y, r1.z, r1.w);
    let instruction_14 = ((r1).xyxx) / ((material.values[0]).yzyy);
    r0 = vec4<f32>(instruction_14.x, instruction_14.y, r0.z, r0.w);
    let instruction_15 = fract((input.v2).xxxy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_15.z, instruction_15.w);
    let instruction_16 = ((r0).zzzw) + (vec4<f32>(0.0, 0.0, -0.5, -0.5));
    r0 = vec4<f32>(r0.x, r0.y, instruction_16.z, instruction_16.w);
    let instruction_17 = fma((r0).zzzw, (material.values[1]).xxxx, vec4<f32>(0.0, 0.0, 0.5, 0.5));
    r0 = vec4<f32>(r0.x, r0.y, instruction_17.z, instruction_17.w);
    let instruction_18 = ((r0).zzzw) / ((material.values[0]).yyyz);
    r0 = vec4<f32>(r0.x, r0.y, instruction_18.z, instruction_18.w);
    let instruction_19 = ((r0).xyxx) + ((r0).zwzz);
    r0 = vec4<f32>(instruction_19.x, instruction_19.y, r0.z, r0.w);
    let instruction_20 = dpdx((input.v2).xxxy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_20.z, instruction_20.w);
    let instruction_21 = ((r0).zzzw) * ((material.values[1]).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_21.z, instruction_21.w);
    let instruction_22 = ((r0).zzzw) / ((material.values[0]).yyyz);
    r0 = vec4<f32>(r0.x, r0.y, instruction_22.z, instruction_22.w);
    let instruction_23 = dpdy((input.v2).xyxx);
    r1 = vec4<f32>(instruction_23.x, instruction_23.y, r1.z, r1.w);
    let instruction_24 = ((r1).xyxx) * ((material.values[1]).xxxx);
    r1 = vec4<f32>(instruction_24.x, instruction_24.y, r1.z, r1.w);
    let instruction_25 = ((r1).xyxx) / ((material.values[0]).yzyy);
    r1 = vec4<f32>(instruction_25.x, instruction_25.y, r1.z, r1.w);
    let instruction_26 = textureSampleGrad(image_0, image_0_sampler, ((r0).xyxx).xy, ((r0).zwzz).xy, ((r1).xyxx).xy);
    r0 = instruction_26;
    surface_diffuse = instruction_26.rgb * instruction_26.rgb;
    let instruction_27 = ((r0).xyzw) * ((material.values[1]).yyyy);
    r0 = instruction_27;
    let instruction_28 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_28.x, instruction_28.y, instruction_28.z, r0.w);
    let instruction_29 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r0.w);
    surface_diffuse = instruction_29.xyz;
    let instruction_30 = vec4<f32>(dot(((input.v1).xyzx).xyz, ((input.v1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_30.w);
    let instruction_31 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_31.w);
    let instruction_32 = ((r0).wwww) * ((input.v1).xyzx);
    r1 = vec4<f32>(instruction_32.x, instruction_32.y, instruction_32.z, r1.w);
    let instruction_33 = vec4<f32>(dot(((input.v0).xyzx).xyz, ((input.v0).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_33.w);
    let instruction_34 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_34.w);
    let instruction_35 = ((r0).wwww) * ((input.v0).xyzx);
    r2 = vec4<f32>(instruction_35.x, instruction_35.y, instruction_35.z, r2.w);
    let instruction_36 = vec4<f32>(dot(((r2).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_36.w);
    let instruction_37 = ((r0).wwww) + ((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_37.w);
    surface_normal = ((r1).xyzx).xyz;
    let instruction_38 = fma((r1).xyzx, -((r0).wwww), (r2).xyzx);
    r1 = vec4<f32>(instruction_38.x, instruction_38.y, instruction_38.z, r1.w);
    capture_gloss(1.0 - ((vec4<f32>(0.0)).x) * 0.25);
    let instruction_39 = textureSampleLevel(reflection_probe, reflection_probe_sampler, ((r1).xyzx).xyz, (vec4<f32>(0.0)).x);
    r1 = instruction_39;
    let instruction_40 = ((r1).wwww) + (vec4<f32>(9.999999974752427e-07));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_40.w);
    let instruction_41 = (vec4<f32>(1.0, 1.0, 1.0, 1.0)) / ((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_41.w);
    let instruction_42 = ((r0).wwww) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_42.x, instruction_42.y, instruction_42.z, r1.w);
    let instruction_43 = ((r1).xyzx) * ((material.values[0]).wwww);
    r1 = vec4<f32>(instruction_43.x, instruction_43.y, instruction_43.z, r1.w);
    let instruction_44 = fma((r1).xyzx, (input.v4).xyzx, (r0).xyzx);
    r0 = vec4<f32>(instruction_44.x, instruction_44.y, instruction_44.z, r0.w);
    let instruction_45 = ((r0).xyzx) * ((scene.world.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_45.x, instruction_45.y, instruction_45.z, r0.w);
    let instruction_46 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_46.x, instruction_46.y, instruction_46.z, o0.w);
    let instruction_47 = vec4<f32>(1.0);
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_47.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
