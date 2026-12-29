import package::rendering::native_world::{NativeWorldScene, scene_fog};

struct NativeSkyUniform {
    scene: NativeWorldScene,
    world_rows: array<vec4<f32>, 4>,
    rotation_size: vec4<f32>,
    color_parms: vec4<f32>,
}

struct NativeSkyVaryings {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) cube_direction: vec3<f32>,
    @location(1) direction: vec3<f32>,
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
    output.direction = position;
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
    // Evaluate once per direction. Interpolating optical depth across a
    // sky triangle exaggerates the horizon and leaves visible diagonals.
    let fog = scene_fog(normalize(input.direction) * 20000000.0, sky.scene);
    let radiance = mix(color, fog.rgb, fog.a * sky.color_parms.w);
    return vec4<f32>(sqrt(max(radiance * sky.scene.hdr_control0.x, vec3<f32>(0.0))), 1.0);
}
