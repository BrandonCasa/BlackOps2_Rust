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
    let instruction_37 = ((input.light).xyzx) * ((input.light).xyzx);
    r0 = vec4<f32>(instruction_37.x, instruction_37.y, instruction_37.z, r0.w);
    let instruction_38 = ((r0).xyzx) * ((input.color).wwww);
    r0 = vec4<f32>(instruction_38.x, instruction_38.y, instruction_38.z, r0.w);
    let instruction_39 = ((r0).xyzx) * (vec4<f32>(32.0, 32.0, 32.0, 0.0));
    o1 = vec4<f32>(instruction_39.x, instruction_39.y, instruction_39.z, o1.w);
    let instruction_40 = clamp(fma((object.grid_lighting_coords_and_vis).wwww, vec4<f32>(0.0010000000474974513), (input.light).wwww), vec4<f32>(0.0), vec4<f32>(1.0));
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_40.w);
    let primary_vertex = ((r2).xyzw).xyz;
    let instruction_41 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o3 = vec4<f32>(instruction_41.x, o3.y, o3.z, o3.w);
    let instruction_42 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, instruction_42.y, o3.z, o3.w);
    let instruction_43 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, instruction_43.z, o3.w);
    let instruction_44 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_44.w);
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
    let instruction_3 = ((r0).xyzx) * ((material.values[0]).xyzx);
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
