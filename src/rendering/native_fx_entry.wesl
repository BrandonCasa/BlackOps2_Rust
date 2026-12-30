import package::rendering::native_fx::{
    NativeFxFrame, NativeFxObject, NativeFxVertexInput, NativeFxVaryings,
    native_fx_vertex, native_fx_fragment, particle_fade,
};

struct NativeEffectTransform {
    world_rows: array<vec4<f32>, 4>,
    outdoor_rows: array<vec4<f32>, 3>,
}
struct NativeEffectConstants {
    feather_parms: vec4<f32>,
    additive_parms: array<vec4<f32>, 4>,
    alpha_dissolve_parms: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: NativeFxFrame;
@group(0) @binding(1) var float_z: texture_2d<f32>;
@group(0) @binding(2) var float_z_sampler: sampler;
@group(1) @binding(0) var<uniform> transform: NativeEffectTransform;
@group(2) @binding(0) var color_map: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;
@group(2) @binding(2) var<uniform> material: NativeEffectConstants;
@group(3) @binding(1) var outdoor_map: texture_2d<f32>;
@group(3) @binding(2) var outdoor_sampler: sampler;

struct VertexInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) fog_color: vec3<f32>,
    @location(2) uv_depth_fog: vec4<f32>,
}

fn source_object() -> NativeFxObject {
    return NativeFxObject(transform.world_rows, material.feather_parms,
        material.alpha_dissolve_parms.x);
}

@vertex
fn vertex(input: VertexInput) -> Varyings {
    let source = NativeFxVertexInput(input.position.xyz, input.color, input.uv);
    let result = native_fx_vertex(source, frame, source_object(), true);
    return Varyings(result.clip_position, result.color, result.fog_color,
        result.uv_depth_fog);
}

@fragment
fn fragment(input: Varyings) -> @location(0) vec4<f32> {
    let source = NativeFxVaryings(input.position, input.color, input.fog_color,
        input.uv_depth_fog);
    let result = native_fx_fragment(source, input.position, frame, source_object(),
        color_map, color_sampler, float_z, float_z_sampler, false);
    if !(result.a > 0.0) { discard; }
    return result;
}

@fragment
fn fragment_dissolve(input: Varyings) -> @location(0) vec4<f32> {
    let source = NativeFxVaryings(input.position, input.color, input.fog_color,
        input.uv_depth_fog);
    let result = native_fx_fragment(source, input.position, frame, source_object(),
        color_map, color_sampler, float_z, float_z_sampler, true);
    if !(result.a > 0.0) { discard; }
    return result;
}

@vertex
fn vertex_simple_fog(input: VertexInput) -> Varyings {
    let source = NativeFxVertexInput(input.position.xyz, input.color, input.uv);
    let result = native_fx_vertex(source, frame, source_object(), false);
    return Varyings(result.clip_position, result.color, result.fog_color,
        result.uv_depth_fog);
}
fn simple_fog_fragment(input: Varyings, dissolve: bool) -> vec4<f32> {
    let sample = textureSample(color_map, color_sampler, input.uv_depth_fog.xy);
    var alpha = sample.a * input.color.a;
    if dissolve {
        alpha = clamp(fma(sample.a + input.color.a, material.alpha_dissolve_parms.x,
            -material.alpha_dissolve_parms.x), 0.0, 1.0);
    }
    if !(alpha > 0.0) { discard; }
    let color = fma(vec3<f32>(input.uv_depth_fog.w),
        fma(input.color.rgb, sample.rgb, -input.fog_color), input.fog_color);
    return vec4<f32>(color, alpha);
}
@fragment
fn fragment_simple_fog(input: Varyings) -> @location(0) vec4<f32> {
    return simple_fog_fragment(input, false);
}
@fragment
fn fragment_simple_fog_dissolve(input: Varyings) -> @location(0) vec4<f32> {
    return simple_fog_fragment(input, true);
}

struct AdditiveInput {
    @location(0) position: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: u32,
}
struct AdditiveVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv_depth: vec3<f32>,
}
fn additive_vertex(input: AdditiveInput, feather: bool, local_normal: bool, eye_offset: bool) -> AdditiveVaryings {
    let local = vec4<f32>(input.position.xyz, 1.0);
    let world = vec4<f32>(dot(local, transform.world_rows[0]),
        dot(local, transform.world_rows[1]), dot(local, transform.world_rows[2]),
        dot(local, transform.world_rows[3]));
    let rows = frame.scene.view_projection_rows;
    var clip = vec4<f32>(dot(world, rows[0]), dot(world, rows[1]),
        dot(world, rows[2]), dot(world, rows[3]));
    let offset_w = max(clip.w - material.additive_parms[3].x, clip.z);
    let xy_scale = max(offset_w / clip.w, 0.5);
    if eye_offset && allow_eye_offset() && clip.z < clip.w {
        clip = vec4<f32>(clip.xy * xy_scale, clip.z, offset_w);
    }
    let original_depth = clip.w;
    let packed = vec3<u32>(input.normal, input.normal >> 10u, input.normal >> 20u) & vec3<u32>(1023u);
    let normal_unorm = vec3<f32>(packed) / 1023.0;
    // Decode UNORM10 as signed without rescaling to unit length.
    var normal = select(normal_unorm * 2.0, normal_unorm * 2.0 - 2.0,
        normal_unorm >= vec3<f32>(0.5));
    if local_normal {
        normal = vec3<f32>(dot(normal, transform.world_rows[0].xyz),
            dot(normal, transform.world_rows[1].xyz),
            dot(normal, transform.world_rows[2].xyz));
    }
    let facing = dot(normalize(world.xyz), normal);
    let falloff = clamp(fma(facing * facing, material.additive_parms[0].z,
        material.additive_parms[0].w), 0.0, 1.0);
    let tint = fma(vec3<f32>(falloff),
        material.additive_parms[1].xyz - material.additive_parms[2].xyz,
        material.additive_parms[2].xyz);
    let alpha = select(input.color.a, clamp(original_depth * material.feather_parms.x, 0.0, 1.0) * input.color.a, feather);
    return AdditiveVaryings(clip, vec4<f32>((falloff * input.color.xyz) * tint, alpha), vec3<f32>(input.uv, original_depth));
}
@fragment
fn fragment_additive(input: AdditiveVaryings) -> @location(0) vec4<f32> {
    let color = textureSample(color_map, color_sampler, input.uv_depth.xy) * input.color;
    return vec4<f32>(color.rgb * color.a, color.a);
}

@vertex
fn vertex_additive(input: AdditiveInput) -> AdditiveVaryings {
    return additive_vertex(input, false, false, true);
}
@vertex
fn vertex_additive_feather(input: AdditiveInput) -> AdditiveVaryings {
    return additive_vertex(input, true, false, false);
}
@fragment
fn fragment_additive_feather(input: AdditiveVaryings) -> @location(0) vec4<f32> {
    let uv = input.position.xy * frame.render_target_size.zw;
    let sampled_depth = textureSample(float_z, float_z_sampler, uv).x;
    let fade = particle_fade(sampled_depth, frame.z_near.x, input.uv_depth.z, material.feather_parms.x);
    let color = textureSample(color_map, color_sampler, input.uv_depth.xy) * input.color;
    let alpha = fade * color.a;
    return vec4<f32>(alpha * color.rgb, alpha);
}

struct OutdoorVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv_depth: vec3<f32>,
    @location(2) outdoor: vec3<f32>,
}
// Keep the real emitter depth for attached first-person sprites. The same
// material used for a world light retains its authored displacement.
fn allow_eye_offset() -> bool {
    @if(MUZZLE_DEPTH) { return false; }
    @else { return true; }
}

fn simple_vertex(input: VertexInput, eye_offset: bool, feather: bool) -> AdditiveVaryings {
    let local = vec4<f32>(input.position.xyz, 1.0);
    let world = vec4<f32>(dot(local, transform.world_rows[0]),
        dot(local, transform.world_rows[1]), dot(local, transform.world_rows[2]),
        dot(local, transform.world_rows[3]));
    let rows = frame.scene.view_projection_rows;
    var clip = vec4<f32>(dot(world, rows[0]), dot(world, rows[1]),
        dot(world, rows[2]), dot(world, rows[3]));
    if eye_offset && allow_eye_offset() && clip.z < clip.w {
        let offset_w = max(clip.w - material.additive_parms[3].x, clip.z);
        let xy_scale = max(offset_w / clip.w, 0.5);
        clip = vec4<f32>(clip.xy * xy_scale, clip.z, offset_w);
    }
    let alpha = select(input.color.a, clamp(clip.w * material.feather_parms.x, 0.0, 1.0) * input.color.a, feather);
    return AdditiveVaryings(clip, vec4<f32>(input.color.rgb, alpha), vec3<f32>(input.uv, clip.w));
}
@vertex
fn vertex_simple_feather(input: VertexInput) -> AdditiveVaryings {
    return simple_vertex(input, false, true);
}
@vertex
fn vertex_eye_feather(input: VertexInput) -> AdditiveVaryings {
    return simple_vertex(input, true, true);
}
@vertex
fn vertex_simple_additive(input: VertexInput) -> AdditiveVaryings {
    return simple_vertex(input, false, false);
}
@vertex
fn vertex_eye_additive(input: VertexInput) -> AdditiveVaryings {
    return simple_vertex(input, true, false);
}
@vertex
fn vertex_outdoor_feather(input: VertexInput) -> OutdoorVaryings {
    let source = simple_vertex(input, false, true);
    let local = vec4<f32>(input.position.xyz, 1.0);
    let outdoor = vec3<f32>(dot(local, transform.outdoor_rows[0]),
        dot(local, transform.outdoor_rows[1]), dot(local, transform.outdoor_rows[2]));
    return OutdoorVaryings(source.position, source.color, source.uv_depth, outdoor);
}
@fragment
fn fragment_outdoor_feather(input: OutdoorVaryings) -> @location(0) vec4<f32> {
    let uv = input.position.xy * frame.render_target_size.zw;
    let sampled_depth = textureSample(float_z, float_z_sampler, uv).x;
    let fade = particle_fade(sampled_depth, frame.z_near.x, input.uv_depth.z, material.feather_parms.x);
    let color = textureSample(color_map, color_sampler, input.uv_depth.xy) * input.color;
    let height = textureSample(outdoor_map, outdoor_sampler, input.outdoor.xy).a;
    let outdoor_fade = saturate((input.outdoor.z - height) * 8.0);
    let alpha = outdoor_fade * (fade * color.a);
    return vec4<f32>(alpha * color.rgb, alpha);
}

@vertex
fn vertex_local_additive_feather(input: AdditiveInput) -> AdditiveVaryings {
    return additive_vertex(input, true, true, false);
}

@vertex
fn vertex_eye_local_additive(input: AdditiveInput) -> AdditiveVaryings {
    return additive_vertex(input, false, true, true);
}

@vertex
fn vertex_eye_local_feather(input: AdditiveInput) -> AdditiveVaryings {
    return additive_vertex(input, true, true, true);
}

@vertex
fn vertex_fog_local_feather(input: AdditiveInput) -> Varyings {
    let source = NativeFxVertexInput(input.position.xyz, input.color, input.uv);
    var result = native_fx_vertex(source, frame, source_object(), true);
    let local = vec4<f32>(input.position.xyz, 1.0);
    let world = vec3<f32>(dot(local, transform.world_rows[0]),
        dot(local, transform.world_rows[1]), dot(local, transform.world_rows[2]));
    let packed = vec3<u32>(input.normal, input.normal >> 10u, input.normal >> 20u) & vec3<u32>(1023u);
    let packed_unit = vec3<f32>(packed) / 1023.0;
    let normal = select(packed_unit * 2.0, packed_unit * 2.0 - 2.0, packed_unit >= vec3<f32>(0.5));
    let transformed = vec3<f32>(dot(normal, transform.world_rows[0].xyz),
        dot(normal, transform.world_rows[1].xyz), dot(normal, transform.world_rows[2].xyz));
    let facing = dot(normalize(world), transformed);
    let falloff = clamp(fma(facing * facing, material.additive_parms[0].z,
        material.additive_parms[0].w), 0.0, 1.0);
    let tint = fma(vec3<f32>(falloff), material.additive_parms[1].xyz - material.additive_parms[2].xyz,
        material.additive_parms[2].xyz);
    result.color = vec4<f32>(tint * input.color.rgb, falloff * result.color.a);
    return Varyings(result.clip_position, result.color, result.fog_color, result.uv_depth_fog);
}

@vertex
fn vertex_eye_fog_feather(input: VertexInput) -> Varyings {
    let result = native_fx_vertex(NativeFxVertexInput(input.position.xyz, input.color, input.uv),
        frame, source_object(), false);
    let offset = simple_vertex(input, true, true);
    return Varyings(offset.position, offset.color, result.fog_color,
        vec4<f32>(result.uv_depth_fog.xy, offset.uv_depth.z, result.uv_depth_fog.w));
}

struct OutdoorFogVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) fog_color: vec3<f32>,
    @location(2) uv_depth_fog: vec4<f32>,
    @location(3) outdoor: vec3<f32>,
}
@vertex
fn vertex_outdoor_fog_feather(input: VertexInput) -> OutdoorFogVaryings {
    let source = NativeFxVertexInput(input.position.xyz, input.color, input.uv);
    let result = native_fx_vertex(source, frame, source_object(), true);
    let local = vec4<f32>(input.position.xyz, 1.0);
    let outdoor = vec3<f32>(dot(local, transform.outdoor_rows[0]),
        dot(local, transform.outdoor_rows[1]), dot(local, transform.outdoor_rows[2]));
    return OutdoorFogVaryings(result.clip_position, result.color, result.fog_color,
        result.uv_depth_fog, outdoor);
}
@fragment
fn fragment_outdoor_fog_feather(input: OutdoorFogVaryings) -> @location(0) vec4<f32> {
    let source = NativeFxVaryings(input.position, input.color, input.fog_color,
        input.uv_depth_fog);
    let result = native_fx_fragment(source, input.position, frame, source_object(),
        color_map, color_sampler, float_z, float_z_sampler, false);
    let height = textureSample(outdoor_map, outdoor_sampler, input.outdoor.xy).a;
    let outdoor_fade = saturate((input.outdoor.z - height) * 8.0);
    let alpha = outdoor_fade * result.a;
    if !(alpha > 0.0) { discard; }
    return vec4<f32>(result.rgb, alpha);
}
