import package::rendering::native_world::NativeWorldScene;

struct NativeSkyUniform {
    scene: NativeWorldScene,
    world_rows: array<vec4<f32>, 4>,
    rotation_size: vec4<f32>,
    color_parms: vec4<f32>,
}

struct NativeSkyVaryings {
    clip_position: vec4<f32>,
    cube_direction: vec3<f32>,
    far_position: vec3<f32>,
    fog_color_amount: vec4<f32>,
}

fn native_sky_fog_amount(position: vec3<f32>, scene: NativeWorldScene) -> f32 {
    let height_term = fma(scene.fog_consts.w, position.z, scene.fog_consts.x);
    let height_exp = exp2(min(height_term, 64.0) * 1.4426950216293335);
    let height_integral = select(height_term + 1.0, height_exp, height_term < 0.0);
    let delta = position.z * scene.fog_consts.w;
    let horizontal = abs(delta) < 9.999999747378752e-05;
    let denominator = select(delta, 1.0, horizontal);
    let integral = select((height_integral - scene.fog_consts2.x) / denominator,
        clamp(scene.fog_consts2.x, 0.0, 1.0), horizontal) * scene.fog_consts.y;
    return 1.0 - min(exp2(fma(integral, sqrt(dot(position, position)), scene.fog_consts.z)), 1.0);
}

fn native_sky_vertex(position: vec3<f32>, sky: NativeSkyUniform) -> NativeSkyVaryings {
    let world = vec4<f32>(dot(position, sky.world_rows[0].xyz),
        dot(position, sky.world_rows[1].xyz), dot(position, sky.world_rows[2].xyz),
        dot(position, sky.world_rows[3].xyz));
    var output: NativeSkyVaryings;
    output.clip_position = vec4<f32>(dot(world, sky.scene.view_projection_rows[0]),
        dot(world, sky.scene.view_projection_rows[1]), dot(world, sky.scene.view_projection_rows[2]),
        dot(world, sky.scene.view_projection_rows[3]));
    let z = select(position.z, -position.z, sky.rotation_size.w < 0.0);
    output.cube_direction = vec3<f32>(dot(position.xy, sky.rotation_size.yz),
        dot(position.xy, sky.rotation_size.xy), z);
    let far_position = inverseSqrt(dot(position, position)) * position * 20000000.0;
    output.far_position = far_position;
    let direction = inverseSqrt(dot(far_position, far_position)) * far_position;
    let sun_amount = clamp(fma(sky.scene.sun_fog.y,
        dot(sky.scene.sun_fog_dir.xyz, direction), sky.scene.sun_fog.x), 0.0, 1.0);
    let fog = fma(vec4<f32>(sun_amount), sky.scene.sun_fog_color - sky.scene.fog_color, sky.scene.fog_color);
    let amount = native_sky_fog_amount(far_position, sky.scene);
    output.fog_color_amount = vec4<f32>(fog.xyz, 1.0 - fma(-amount, fog.w, 1.0));
    return output;
}

fn native_sky_fragment(input: NativeSkyVaryings, sky: NativeSkyUniform,
    cube: texture_cube<f32>, cube_sampler: sampler) -> vec4<f32> {
    let texel = textureSample(cube, cube_sampler, input.cube_direction);
    var decoded: vec3<f32>;
    if sky.color_parms.x > 0.0 {
        decoded = texel.rgb / (texel.a + 9.999999974752427e-07);
    } else {
        decoded = texel.rgb * texel.rgb;
    }
    let color = decoded * sky.color_parms.y;
    let pixel_fog = native_sky_fog_amount(input.far_position, sky.scene);
    let amount = pixel_fog * input.fog_color_amount.w;
    let fog_delta = fma(-color, vec3<f32>(1.0), input.fog_color_amount.rgb) * amount;
    let radiance = fma(vec3<f32>(sky.color_parms.w), fog_delta, color);
    return vec4<f32>(sqrt(radiance * sky.scene.hdr_control0.x), 1.0);
}
