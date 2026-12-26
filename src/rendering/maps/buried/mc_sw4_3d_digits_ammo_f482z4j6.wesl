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
@group(1) @binding(2) var<uniform> draw: NativeModelDrawMatrices;
struct SourceVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) v0: vec4<f32>,
    @location(1) v1: vec4<f32>,
    @location(2) v2: vec4<f32>,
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
    let instruction_0 = (-((scene.world.fog_color).xyzw)) + ((scene.world.sun_fog_color).xyzw);
    r0 = instruction_0;
    let instruction_1 = (input.position).xyzx;
    r1 = vec4<f32>(instruction_1.x, instruction_1.y, instruction_1.z, r1.w);
    let instruction_2 = vec4<f32>(1.0);
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_2.w);
    let instruction_3 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[0]).xyzw).xyzw));
    r2 = vec4<f32>(instruction_3.x, r2.y, r2.z, r2.w);
    let instruction_4 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[1]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, instruction_4.y, r2.z, r2.w);
    let instruction_5 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[2]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, instruction_5.z, r2.w);
    let instruction_6 = vec4<f32>(dot(((r1).xyzw).xyzw, ((object.world_rows[3]).xyzw).xyzw));
    r2 = vec4<f32>(r2.x, r2.y, r2.z, instruction_6.w);
    let instruction_7 = vec4<f32>(dot(((r2).xyzx).xyz, ((r2).xyzx).xyz));
    r1 = vec4<f32>(instruction_7.x, r1.y, r1.z, r1.w);
    let instruction_8 = inverseSqrt((r1).xxxx);
    r1 = vec4<f32>(r1.x, instruction_8.y, r1.z, r1.w);
    let instruction_9 = sqrt((r1).xxxx);
    r1 = vec4<f32>(instruction_9.x, r1.y, r1.z, r1.w);
    let instruction_10 = ((r1).yyyy) * ((r2).xxyz);
    r1 = vec4<f32>(r1.x, instruction_10.y, instruction_10.z, instruction_10.w);
    let instruction_11 = vec4<f32>(dot(((scene.world.sun_fog_dir).xyzx).xyz, ((r1).yzwy).xyz));
    r1 = vec4<f32>(r1.x, instruction_11.y, r1.z, r1.w);
    let instruction_12 = clamp(fma((scene.world.sun_fog).yyyy, (r1).yyyy, (scene.world.sun_fog).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r1 = vec4<f32>(r1.x, instruction_12.y, r1.z, r1.w);
    let instruction_13 = fma((r1).yyyy, (r0).xyzw, (scene.world.fog_color).xyzw);
    r0 = instruction_13;
    let instruction_14 = (r0).xyzx;
    o0 = vec4<f32>(instruction_14.x, instruction_14.y, instruction_14.z, o0.w);
    let instruction_15 = fma((scene.world.fog_consts).wwww, (r2).zzzz, (scene.world.fog_consts).xxxx);
    r0 = vec4<f32>(instruction_15.x, r0.y, r0.z, r0.w);
    let instruction_16 = min((r0).xxxx, vec4<f32>(64.0));
    r0 = vec4<f32>(r0.x, instruction_16.y, r0.z, r0.w);
    let instruction_17 = ((r0).yyyy) * (vec4<f32>(1.4426950216293335));
    r0 = vec4<f32>(r0.x, instruction_17.y, r0.z, r0.w);
    let instruction_18 = exp2((r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_18.y, r0.z, r0.w);
    let instruction_19 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((r0).xxxx) < (vec4<f32>(0.0))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_19.z, r0.w);
    let instruction_20 = ((r0).xxxx) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_20.x, r0.y, r0.z, r0.w);
    let instruction_21 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_21.x, r0.y, r0.z, r0.w);
    let instruction_22 = ((r0).xxxx) + (-((scene.world.fog_consts2).xxxx));
    r0 = vec4<f32>(instruction_22.x, r0.y, r0.z, r0.w);
    let instruction_23 = ((r2).zzzz) * ((scene.world.fog_consts).wwww);
    r0 = vec4<f32>(r0.x, instruction_23.y, r0.z, r0.w);
    let instruction_24 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (abs((r0).yyyy)) < (vec4<f32>(9.999999747378752e-05))));
    r0 = vec4<f32>(r0.x, r0.y, instruction_24.z, r0.w);
    let instruction_25 = select((r0).yyyy, vec4<f32>(1.0), bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_25.y, r0.z, r0.w);
    let instruction_26 = ((r0).xxxx) / ((r0).yyyy);
    r0 = vec4<f32>(instruction_26.x, r0.y, r0.z, r0.w);
    let instruction_27 = clamp((scene.world.fog_consts2).xxxx, vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, instruction_27.y, r0.z, r0.w);
    let instruction_28 = select((r0).xxxx, (r0).yyyy, bitcast<vec4<u32>>((r0).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_28.x, r0.y, r0.z, r0.w);
    let instruction_29 = ((r0).xxxx) * ((scene.world.fog_consts).yyyy);
    r0 = vec4<f32>(instruction_29.x, r0.y, r0.z, r0.w);
    let instruction_30 = fma((r0).xxxx, (r1).xxxx, (scene.world.fog_consts).zzzz);
    r0 = vec4<f32>(instruction_30.x, r0.y, r0.z, r0.w);
    let instruction_31 = exp2((r0).xxxx);
    r0 = vec4<f32>(instruction_31.x, r0.y, r0.z, r0.w);
    let instruction_32 = min((r0).xxxx, vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_32.x, r0.y, r0.z, r0.w);
    let instruction_33 = (-((r0).xxxx)) + (vec4<f32>(1.0));
    r0 = vec4<f32>(instruction_33.x, r0.y, r0.z, r0.w);
    let instruction_34 = fma(-((r0).xxxx), (r0).wwww, vec4<f32>(1.0));
    o1 = vec4<f32>(o1.x, o1.y, o1.z, instruction_34.w);
    let instruction_35 = (r2).xyzx;
    o1 = vec4<f32>(instruction_35.x, instruction_35.y, instruction_35.z, o1.w);
    let instruction_36 = (vec4<f32>(input.uv, 0.0, 1.0)).xyxx;
    o2 = vec4<f32>(instruction_36.x, instruction_36.y, o2.z, o2.w);
    let primary_vertex = ((r2).xyzw).xyz;
    let instruction_37 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[0]).xyzw).xyzw));
    o3 = vec4<f32>(instruction_37.x, o3.y, o3.z, o3.w);
    let instruction_38 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[1]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, instruction_38.y, o3.z, o3.w);
    let instruction_39 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[2]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, instruction_39.z, o3.w);
    let instruction_40 = vec4<f32>(dot(((r2).xyzw).xyzw, ((scene.world.view_projection_rows[3]).xyzw).xyzw));
    o3 = vec4<f32>(o3.x, o3.y, o3.z, instruction_40.w);
    var result: SourceVaryings;
    result.position = o3;
    result.v0 = o0;
    result.v1 = o1;
    result.v2 = o2;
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
    let instruction_0 = fma((draw.parameter0).xxxx, vec4<f32>(0.0010000000474974513), vec4<f32>(0.0010000000474974513));
    r0 = vec4<f32>(instruction_0.x, r0.y, r0.z, r0.w);
    let instruction_1 = trunc((r0).xxxx);
    r0 = vec4<f32>(instruction_1.x, r0.y, r0.z, r0.w);
    let instruction_2 = fma(-((r0).xxxx), vec4<f32>(1000.0), (draw.parameter0).xxxx);
    r0 = vec4<f32>(r0.x, instruction_2.y, r0.z, r0.w);
    let instruction_3 = fma((r0).yyyy, vec4<f32>(0.009999999776482582), vec4<f32>(0.0010000000474974513));
    r0 = vec4<f32>(r0.x, r0.y, instruction_3.z, r0.w);
    let instruction_4 = trunc((r0).zzzz);
    r0 = vec4<f32>(r0.x, r0.y, instruction_4.z, r0.w);
    let instruction_5 = fma(-((r0).zzzz), vec4<f32>(100.0), (r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_5.y, r0.z, r0.w);
    let instruction_6 = fma((r0).yyyy, vec4<f32>(0.10000000149011612), vec4<f32>(0.0010000000474974513));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_6.w);
    let instruction_7 = trunc((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_7.w);
    let instruction_8 = fma(-((r0).wwww), vec4<f32>(10.0), (r0).yyyy);
    r0 = vec4<f32>(r0.x, instruction_8.y, r0.z, r0.w);
    let instruction_9 = ((input.v2).xxxx) + (vec4<f32>(-0.25, -0.5, -0.75, 0.0));
    r1 = vec4<f32>(instruction_9.x, instruction_9.y, instruction_9.z, r1.w);
    let instruction_10 = ((r1).xyzx) * ((material.values[0]).xxxx);
    r1 = vec4<f32>(instruction_10.x, instruction_10.y, instruction_10.z, r1.w);
    let instruction_11 = ((r1).xyzx) * (vec4<f32>(4.0, 4.0, 4.0, 0.0));
    r1 = vec4<f32>(instruction_11.x, instruction_11.y, instruction_11.z, r1.w);
    let instruction_12 = fma((r0).yyyy, (material.values[0]).xxxx, (r1).zzzz);
    r0 = vec4<f32>(r0.x, instruction_12.y, r0.z, r0.w);
    let instruction_13 = fma((r0).wwww, (material.values[0]).xxxx, (r1).yyyy);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_13.w);
    let instruction_14 = fma((r0).zzzz, (material.values[0]).xxxx, (r1).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_14.z, r0.w);
    let instruction_15 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.v2).xxxx) < (vec4<f32>(0.25, 0.5, 0.75, 0.0))));
    r1 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r1.w);
    let instruction_16 = select((r0).yyyy, (r0).wwww, bitcast<vec4<u32>>((r1).zzzz) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_16.y, r0.z, r0.w);
    let instruction_17 = select((r0).yyyy, (r0).zzzz, bitcast<vec4<u32>>((r1).yyyy) != vec4<u32>(0u));
    r0 = vec4<f32>(r0.x, instruction_17.y, r0.z, r0.w);
    let instruction_18 = ((input.v2).xxxx) * ((material.values[0]).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_18.z, r0.w);
    let instruction_19 = ((r0).zzzz) * (vec4<f32>(4.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_19.z, r0.w);
    let instruction_20 = fma((r0).xxxx, (material.values[0]).xxxx, (r0).zzzz);
    r0 = vec4<f32>(instruction_20.x, r0.y, r0.z, r0.w);
    let instruction_21 = select((r0).yyyy, (r0).xxxx, bitcast<vec4<u32>>((r1).xxxx) != vec4<u32>(0u));
    r0 = vec4<f32>(instruction_21.x, r0.y, r0.z, r0.w);
    let instruction_22 = dpdx((input.v2).xxxy);
    r0 = vec4<f32>(r0.x, r0.y, instruction_22.z, instruction_22.w);
    let instruction_23 = ((material.values[0]).xxxx) * (vec4<f32>(4.0));
    r1 = vec4<f32>(instruction_23.x, r1.y, r1.z, r1.w);
    let instruction_24 = ((r0).zzzw) * ((r1).xxxx);
    r0 = vec4<f32>(r0.x, r0.y, instruction_24.z, instruction_24.w);
    let instruction_25 = dpdy((input.v2).xyxx);
    r1 = vec4<f32>(instruction_25.x, instruction_25.y, r1.z, r1.w);
    let instruction_26 = (input.v2).yyyy;
    r0 = vec4<f32>(r0.x, instruction_26.y, r0.z, r0.w);
    let instruction_27 = textureSampleGrad(image_0, image_0_sampler, ((r0).xyxx).xy, ((r0).zwzz).xy, ((r1).xyxx).xy);
    r0 = instruction_27;
    surface_diffuse = instruction_27.rgb * instruction_27.rgb;
    let instruction_28 = ((r0).xyzx) * ((material.values[1]).xyzx);
    r0 = vec4<f32>(instruction_28.x, instruction_28.y, instruction_28.z, r0.w);
    let instruction_29 = ((r0).xyzx) * ((material.values[0]).yyyy);
    r0 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r0.w);
    let instruction_30 = fma((r0).xyzx, (r0).xyzx, -((input.v0).xyzx));
    r0 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r0.w);
    let instruction_31 = fma((input.v1).wwww, (r0).xyzx, (input.v0).xyzx);
    o0 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, o0.w);
    let instruction_32 = vec4<f32>(1.0);
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_32.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    capture_emission(o0.rgb);
    return native_output(o0);
}
