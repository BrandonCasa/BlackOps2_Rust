import package::rendering::native_fx::NativeFxFrame;
import package::rendering::native_cloud::{NativeCloudObject, NativeCloudVaryings,
    cloud_streak, native_cloud_snow_vertex, native_cloud_fragment,
    native_cloud_simple_vertex, native_cloud_simple_fragment, native_cloud_additive_fragment};

@group(0) @binding(0) var<uniform> frame: NativeFxFrame;
@group(0) @binding(1) var outdoor_map: texture_2d<f32>;
@group(0) @binding(2) var outdoor_sampler: sampler;
@group(1) @binding(0) var<uniform> object: NativeCloudObject;
@group(2) @binding(0) var color_map: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;

struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) outdoor: vec3<f32>,
}

struct SimpleOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

fn output(source: NativeCloudVaryings) -> Output {
    return Output(source.clip_position, source.uv, source.outdoor);
}

@vertex
fn vertex_rain(@location(0) packed: vec4<f32>) -> Output {
    return output(cloud_streak(packed, frame, object, object.velocity_world.xyz));
}

@vertex
fn vertex_snow(@location(0) packed: vec4<f32>) -> Output {
    return output(native_cloud_snow_vertex(packed, frame, object));
}

@vertex
fn vertex_simple(@location(0) packed: vec4<f32>) -> SimpleOutput {
    let source = native_cloud_simple_vertex(packed, frame, object);
    return SimpleOutput(source.clip_position, source.uv);
}

@vertex
fn vertex_vertical(@location(0) packed: vec4<f32>) -> SimpleOutput {
    let source = cloud_streak(packed, frame, object, object.view_up.xyz);
    return SimpleOutput(source.clip_position, source.uv);
}

@fragment
fn fragment_simple(input: SimpleOutput) -> @location(0) vec4<f32> {
    let result = native_cloud_simple_fragment(input.uv, object, color_map, color_sampler);
    if result.w <= 0.0 { discard; }
    return result;
}

@fragment
fn fragment_additive(input: SimpleOutput) -> @location(0) vec4<f32> {
    return native_cloud_additive_fragment(input.uv, object, color_map, color_sampler);
}

@fragment
fn fragment(input: Output) -> @location(0) vec4<f32> {
    let result = native_cloud_fragment(NativeCloudVaryings(input.position, input.uv, input.outdoor),
        object, color_map, color_sampler, outdoor_map, outdoor_sampler);
    if result.w <= 0.0 { discard; }
    return result;
}

@fragment
fn fragment_outdoor_additive(input: Output) -> @location(0) vec4<f32> {
    let result = native_cloud_fragment(NativeCloudVaryings(input.position, input.uv, input.outdoor),
        object, color_map, color_sampler, outdoor_map, outdoor_sampler);
    return vec4<f32>(result.rgb * result.a, result.a);
}
