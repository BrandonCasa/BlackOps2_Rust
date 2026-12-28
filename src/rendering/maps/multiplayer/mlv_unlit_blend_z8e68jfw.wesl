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
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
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
    let instruction_11 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(instruction_11.x, r0.y, r0.z, r0.w);
    let instruction_12 = inverseSqrt((r0).xxxx);
    r0 = vec4<f32>(r0.x, instruction_12.y, r0.z, r0.w);
    let instruction_13 = sqrt((r0).xxxx);
    r0 = vec4<f32>(instruction_13.x, r0.y, r0.z, r0.w);
    let instruction_14 = ((r0).yyyy) * ((r1).xxyz);
    r0 = vec4<f32>(r0.x, instruction_14.y, instruction_14.z, instruction_14.w);
    let instruction_15 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r0).yzwy).xyz));
    r0 = vec4<f32>(r0.x, instruction_15.y, r0.z, r0.w);
    let instruction_16 = clamp(fma((scene.world.sun_fog).yyyy, (r0).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_16.y, r0.z, r0.w);
    let instruction_17 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r2 = instruction_17;
    let instruction_18 = fma((r0).yyyy, (r2).xyzw, (scene.world.fog_color).xyzw);
    r2 = instruction_18;
    let instruction_19 = (r2).xyzx;
    o2 = vec4<f32>(instruction_19.x, instruction_19.y, instruction_19.z, o2.w);
    let instruction_20 = fma((scene.world.fog_consts).wwww, (r1).zzzz, (scene.world.fog_consts).xxxx);
    r0 = vec4<f32>(r0.x, instruction_20.y, r0.z, r0.w);
    let instruction_21 = ((r1).zzzz) * ((scene.world.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, r0.y, instruction_21.z, r0.w);
    let instruction_22 = min((r0).yyyy, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_22.w);
    let instruction_23 = ((r0).wwww) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_23.w);
    let instruction_24 = exp2((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_24.w);
    let instruction_25 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).yyyy) < (vec4<f32>(0.0))));
    r1 = vec4<f32>(instruction_25.x, r1.y, r1.z, r1.w);
    let instruction_26 = ((r0).yyyy) + (vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_26.y, r0.z, r0.w);
    let instruction_27 = select((r0).yyyy, (r0).wwww, bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_27.y, r0.z, r0.w);
    let instruction_28 = ((r0).yyyy) + (-((scene.world.fog_consts2).xxxx));
    r0 = vec4<f32>(r0.x, instruction_28.y, r0.z, r0.w);
    let instruction_29 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).zzzz)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_29.w);
    let instruction_30 = select((r0).zzzz, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, r0.y, instruction_30.z, r0.w);
    let instruction_31 = ((r0).yyyy) / ((r0).zzzz);
    r0 = vec4<f32>(r0.x, instruction_31.y, r0.z, r0.w);
    let instruction_32 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_32.z, r0.w);
    let instruction_33 = select((r0).yyyy, (r0).zzzz, bitcast<vec4<u32>>((r0).wwww) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_33.y, r0.z, r0.w);
    let instruction_34 = ((r0).yyyy) * ((scene.world.fog_consts).yyyy);
    r0 = vec4<f32>(r0.x, instruction_34.y, r0.z, r0.w);
    let instruction_35 = fma((r0).yyyy, (r0).xxxx, (scene.world.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_35.x, r0.y, r0.z, r0.w);
    let instruction_36 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_36.x, r0.y, r0.z, r0.w);
    let instruction_37 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_37.x, r0.y, r0.z, r0.w);
    let instruction_38 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_38.x, r0.y, r0.z, r0.w);
    let instruction_39 = fma(-((r0).xxxx), (r2).wwww, vec4<f32>(1.0));
    o3 = vec4<f32>(o3.x, o3.y, instruction_39.z, o3.w);
    let instruction_40 = ((scene.world.game_time).wwww) * ((material.values[0]).zzzz);
    r0 = vec4<f32>(instruction_40.x, r0.y, r0.z, r0.w);
    let angle41 = (r0).xxxx;
    let instruction_41 = sin(angle41);
    r0 = vec4<f32>(instruction_41.x, r0.y, r0.z, r0.w);
    let instruction_42 = cos(angle41);
    r1 = vec4<f32>(instruction_42.x, r1.y, r1.z, r1.w);
    let instruction_43 = ((vec4<f32>(input.uv, 0.0, 1.0)).yyxy) + (vec4<f32>(0.0, -0.5, -0.5, 0.0));
    r0 = vec4<f32>(r0.x, instruction_43.y, instruction_43.z, r0.w);
    let instruction_44 = ((r0).yyyz) * ((r0).xxxx);
    r0 = vec4<f32>(instruction_44.x, r0.y, r0.z, instruction_44.w);
    let instruction_45 = fma((r1).xxxx, (r0).zzzz, -((r0).xxxx));
    r2 = vec4<f32>(instruction_45.x, r2.y, r2.z, r2.w);
    let instruction_46 = fma((r1).xxxx, (r0).yyyy, (r0).wwww);
    r2 = vec4<f32>(r2.x, instruction_46.y, r2.z, r2.w);
    let instruction_47 = ((r2).xyxx) + (vec4<f32>(0.5, 0.5, 0.0, 0.0));
    r0 = vec4<f32>(instruction_47.x, instruction_47.y, r0.z, r0.w);
    let instruction_48 = fma((material.values[0]).xyxx, (scene.world.game_time).wwww, (r0).xyxx);
    o3 = vec4<f32>(instruction_48.x, instruction_48.y, o3.z, o3.w);
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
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
    let instruction_0 = sample_material(scene.world.texture_mip_scale, image_0, image_0_sampler, ((input.v3).xyxx).xy);
    r0 = instruction_0;
    surface_diffuse = instruction_0.rgb * instruction_0.rgb;
    let instruction_1 = ((r0).xyzw) * ((input.v1).xyzw);
    r0 = instruction_1;
    let instruction_2 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_2.x, instruction_2.y, instruction_2.z, r0.w);
    surface_diffuse = instruction_2.xyz;
    let instruction_3 = fma((r0).xyzx, (material.values[1]).xxxx, -((input.v2).xyzx));
    r0 = vec4<f32>(instruction_3.x, instruction_3.y, instruction_3.z, r0.w);
    let instruction_4 = fma((input.v3).zzzz, (r0).xyzx, (input.v2).xyzx);
    r0 = vec4<f32>(instruction_4.x, instruction_4.y, instruction_4.z, r0.w);
    let instruction_5 = ((r0).wwww) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_5.x, instruction_5.y, instruction_5.z, r0.w);
    let instruction_6 = (r0).wwww;
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_6.w);
    let instruction_7 = ((r0).xyzx) * ((scene.world.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_7.x, instruction_7.y, instruction_7.z, r0.w);
    let instruction_8 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_8.x, instruction_8.y, instruction_8.z, o0.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
