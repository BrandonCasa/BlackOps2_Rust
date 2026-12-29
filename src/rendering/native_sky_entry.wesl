import package::rendering::native_sky::{NativeSkyUniform, NativeSkyVaryings, native_sky_vertex, native_sky_fragment};

@group(0) @binding(0) var<uniform> sky: NativeSkyUniform;
@group(0) @binding(1) var cube: texture_cube<f32>;
@group(0) @binding(2) var cube_sampler: sampler;

@vertex
fn vertex(@location(0) position: vec3<f32>) -> NativeSkyVaryings {
    return native_sky_vertex(position, sky);
}

@fragment
fn fragment(input: NativeSkyVaryings) -> @location(0) vec4<f32> {
    return native_sky_fragment(input, sky, cube, cube_sampler);
}
