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
@group(2) @binding(2) var image_1: texture_2d<f32>;
@group(2) @binding(3) var image_1_sampler: sampler;
@group(2) @binding(4) var image_2: texture_2d<f32>;
@group(2) @binding(5) var image_2_sampler: sampler;
@group(2) @binding(6) var image_3: texture_2d<f32>;
@group(2) @binding(7) var image_3_sampler: sampler;
@group(2) @binding(8) var image_4: texture_2d<f32>;
@group(2) @binding(9) var image_4_sampler: sampler;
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
    @location(7) v7: vec4<f32>,
    @location(8) v8: vec4<f32>,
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
    var r0: vec4<f32>;
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    var r3: vec4<f32>;
    var r4: vec4<f32>;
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
    let instruction_10 = (r1).xyzx;
    o6 = vec4<f32>(instruction_10.x, instruction_10.y, instruction_10.z, o6.w);
    let instruction_11 = ((vec4<f32>(input.uv, 0.0, 1.0)).xyxy) * ((material.values[0]).xyxy);
    r0 = instruction_11;
    let instruction_12 = fma((material.values[0]).zwzz, (scene.game_time).wwww, (r0).zwzz);
    r1 = vec4<f32>(instruction_12.x, instruction_12.y, r1.z, r1.w);
    let instruction_13 = (r1).xyxx;
    o1 = vec4<f32>(instruction_13.x, instruction_13.y, o1.z, o1.w);
    let instruction_14 = ((r1).xyxy) * ((material.values[3]).xyzw);
    o7 = instruction_14;
    let instruction_15 = ((vec4<f32>(input.light, 0.0, 1.0)).xyzx) + ((vec4<f32>(input.light, 0.0, 1.0)).xyzx);
    r1 = vec4<f32>(instruction_15.x, instruction_15.y, instruction_15.z, r1.w);
    let instruction_16 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((vec4<f32>(input.light, 0.0, 1.0)).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r2 = vec4<f32>(instruction_16.x, instruction_16.y, instruction_16.z, r2.w);
    let instruction_17 = fma((vec4<f32>(input.light, 0.0, 1.0)).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r3 = vec4<f32>(instruction_17.x, instruction_17.y, instruction_17.z, r3.w);
    let instruction_18 = select((r1).xyzx, (r3).xyzx, bitcast<vec4<u32>>((r2).xyzx) != vec4<u32>(0u));
    r1 = vec4<f32>(instruction_18.x, instruction_18.y, instruction_18.z, r1.w);
    let instruction_19 = (r1).xyzx;
    o2 = vec4<f32>(instruction_19.x, instruction_19.y, instruction_19.z, o2.w);
    let instruction_20 = ((input.tangent).xyzx) + ((input.tangent).xyzx);
    r2 = vec4<f32>(instruction_20.x, instruction_20.y, instruction_20.z, r2.w);
    let instruction_21 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.tangent).xyzx) >= (vec4<f32>(0.5, 0.5, 0.5, 0.0))));
    r3 = vec4<f32>(instruction_21.x, instruction_21.y, instruction_21.z, r3.w);
    let instruction_22 = fma((input.tangent).xyzx, vec4<f32>(2.0, 2.0, 2.0, 0.0), vec4<f32>(-2.0, -2.0, -2.0, 0.0));
    r4 = vec4<f32>(instruction_22.x, instruction_22.y, instruction_22.z, r4.w);
    let instruction_23 = select((r2).xyzx, (r4).xyzx, bitcast<vec4<u32>>((r3).xyzx) != vec4<u32>(0u));
    r2 = vec4<f32>(instruction_23.x, instruction_23.y, instruction_23.z, r2.w);
    let instruction_24 = (r2).xyzx;
    o3 = vec4<f32>(instruction_24.x, instruction_24.y, instruction_24.z, o3.w);
    let instruction_25 = ((r1).zxyz) * ((r2).yzxy);
    r3 = vec4<f32>(instruction_25.x, instruction_25.y, instruction_25.z, r3.w);
    let instruction_26 = fma((r1).yzxy, (r2).zxyz, -((r3).xyzx));
    r1 = vec4<f32>(instruction_26.x, instruction_26.y, instruction_26.z, r1.w);
    let instruction_27 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), (vec4<f32>(0.0)) < ((input.position).wwww)));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_27.w);
    let instruction_28 = bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), ((input.position).wwww) < (vec4<f32>(0.0))));
    r2 = vec4<f32>(instruction_28.x, r2.y, r2.z, r2.w);
    let instruction_29 = bitcast<vec4<f32>>(bitcast<vec4<i32>>((r2).xxxx) + -(bitcast<vec4<i32>>((r1).wwww)));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_29.w);
    let instruction_30 = vec4<f32>(bitcast<vec4<i32>>((r1).wwww));
    r1 = vec4<f32>(r1.x, r1.y, r1.z, instruction_30.w);
    let instruction_31 = ((r1).wwww) * ((r1).xyzx);
    o4 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, o4.w);
    let instruction_32 = ((scene.game_time).wwww) * ((material.values[2]).xyzw);
    r1 = instruction_32;
    let instruction_33 = fma((r0).xyzw, (material.values[1]).xyzw, (r1).xyzw);
    o5 = instruction_33;
    let instruction_34 = (input.color).xyzw;
    o8 = instruction_34;
    var result: SourceVaryings;
    result.position = o0;
    result.v1 = o1;
    result.v2 = o2;
    result.v3 = o3;
    result.v4 = o4;
    result.v5 = o5;
    result.v6 = o6;
    result.v7 = o7;
    result.v8 = o8;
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
    let instruction_0 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v7).xyxx).xy);
    r0 = instruction_0;
    let instruction_1 = ((r0).yyyy) * ((input.v8).zzzz);
    r0 = vec4<f32>(instruction_1.x, r0.y, r0.z, r0.w);
    let instruction_2 = ((r0).xxxx) * ((material.values[6]).wwww);
    r0 = vec4<f32>(instruction_2.x, r0.y, r0.z, r0.w);
    let instruction_3 = sample_material(scene.texture_mip_scale, image_1, image_1_sampler, ((input.v5).xyxx).xy);
    r1 = instruction_3;
    let instruction_4 = sample_material(scene.texture_mip_scale, image_2, image_2_sampler, ((input.v5).zwzz).xy);
    r2 = instruction_4;
    let instruction_5 = fma((r1).wwww, (r2).wwww, (r0).xxxx);
    r0 = vec4<f32>(instruction_5.x, r0.y, r0.z, r0.w);
    let instruction_6 = sample_material(scene.texture_mip_scale, image_3, image_3_sampler, ((input.v7).zwzz).xy);
    r1 = instruction_6;
    let instruction_7 = ((r1).wwww) + (vec4<f32>(-0.5));
    r0 = vec4<f32>(r0.x, r0.y, instruction_7.z, r0.w);
    let instruction_8 = clamp(fma((r0).zzzz, vec4<f32>(0.25), (input.v8).xxxx), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, instruction_8.z, r0.w);
    let instruction_9 = fma((r0).zzzz, vec4<f32>(-2.0), vec4<f32>(3.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_9.w);
    let instruction_10 = ((r0).zzzz) * ((r0).zzzz);
    r0 = vec4<f32>(r0.x, r0.y, instruction_10.z, r0.w);
    let instruction_11 = ((r0).zzzz) * ((r0).wwww);
    r0 = vec4<f32>(r0.x, instruction_11.y, r0.z, r0.w);
    let instruction_12 = fma((r0).xyxx, (material.values[5]).xyxx, (material.values[5]).zwzz);
    r0 = vec4<f32>(instruction_12.x, instruction_12.y, r0.z, r0.w);
    let instruction_13 = sample_material(scene.texture_mip_scale, image_4, image_4_sampler, ((r0).xyxx).xy);
    r0 = instruction_13;
    let instruction_14 = sample_material(scene.texture_mip_scale, image_0, image_0_sampler, ((input.v1).xyxx).xy);
    r1 = instruction_14;
    surface_diffuse = instruction_14.rgb * instruction_14.rgb;
    let instruction_15 = fma((r1).xyxx, (material.values[4]).xxxx, (material.values[4]).yyyy);
    r1 = vec4<f32>(instruction_15.x, instruction_15.y, r1.z, r1.w);
    let instruction_16 = ((r0).wwww) * ((r1).xyxx);
    r1 = vec4<f32>(instruction_16.x, instruction_16.y, r1.z, r1.w);
    let instruction_17 = ((r0).xyzx) * ((r0).xyzx);
    r0 = vec4<f32>(instruction_17.x, instruction_17.y, instruction_17.z, r0.w);
    let instruction_18 = fma((r1).xxxx, (input.v3).xxyz, (input.v2).xxyz);
    r1 = vec4<f32>(instruction_18.x, r1.y, instruction_18.z, instruction_18.w);
    let instruction_19 = fma((r1).yyyy, (input.v4).xyzx, (r1).xzwx);
    r1 = vec4<f32>(instruction_19.x, instruction_19.y, instruction_19.z, r1.w);
    let instruction_20 = vec4<f32>(dot(((r1).xyzx).xyz, ((r1).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_20.w);
    let instruction_21 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_21.w);
    let instruction_22 = ((r0).wwww) * ((r1).xyzx);
    r1 = vec4<f32>(instruction_22.x, instruction_22.y, instruction_22.z, r1.w);
    surface_normal = instruction_22.xyz;
    let instruction_23 = vec4<f32>(dot(((input.v6).xyzx).xyz, ((input.v6).xyzx).xyz));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_23.w);
    let instruction_24 = inverseSqrt((r0).wwww);
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_24.w);
    let instruction_25 = ((r0).wwww) * ((input.v6).xyzx);
    r2 = vec4<f32>(instruction_25.x, instruction_25.y, instruction_25.z, r2.w);
    surface_normal = instruction_25.xyz;
    let instruction_26 = clamp(vec4<f32>(dot(((r1).xyzx).xyz, (-((r2).xyzx)).xyz)), vec4<f32>(0.0), vec4<f32>(1.0));
    r0 = vec4<f32>(r0.x, r0.y, r0.z, instruction_26.w);
    let instruction_27 = ((r0).xyzx) * ((material.values[6]).xyzx);
    r1 = vec4<f32>(instruction_27.x, instruction_27.y, instruction_27.z, r1.w);
    let instruction_28 = ((r0).xyzx) * ((material.values[7]).xyzx);
    r0 = vec4<f32>(instruction_28.x, instruction_28.y, instruction_28.z, r0.w);
    let instruction_29 = fma((r1).xyzx, (r0).wwww, (r0).xyzx);
    r0 = vec4<f32>(instruction_29.x, instruction_29.y, instruction_29.z, r0.w);
    let instruction_30 = ((r0).xyzx) * ((scene.hdr_control0).xxxx);
    r0 = vec4<f32>(instruction_30.x, instruction_30.y, instruction_30.z, r0.w);
    let instruction_31 = sqrt((r0).xyzx);
    o0 = vec4<f32>(instruction_31.x, instruction_31.y, instruction_31.z, o0.w);
    let instruction_32 = vec4<f32>(0.0);
    o0 = vec4<f32>(o0.x, o0.y, o0.z, instruction_32.w);
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
    return native_output(o0);
}
