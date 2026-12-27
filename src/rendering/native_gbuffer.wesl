import package::rendering::native_projector::{native_projector, projected_light};

struct NativeOutput {
    @location(0) color: vec4<f32>,
    @if(HYBRID) @location(1) normal_roughness: vec4<f32>,
    @if(HYBRID) @location(2) albedo_emission: vec4<f32>,
}

var<private> guide_normal: vec3<f32>;
var<private> guide_roughness: f32 = 0.78;
var<private> guide_diffuse: vec3<f32>;
var<private> guide_emission: f32;
var<private> primary_visibility: f32 = 1.0;
var<private> primary_gloss: f32 = -1.0;
var<private> primary_f0: vec3<f32> = vec3<f32>(0.04);
var<private> primary_occlusion: f32 = 1.0;

fn capture_reflectance(f0: vec3<f32>) {
    @if(!HYBRID) { primary_f0 = f0; }
}

fn capture_specular_occlusion(value: f32) {
    @if(!HYBRID) { primary_occlusion = value; }
}

fn capture_primary_visibility(value: f32) {
    @if(!HYBRID) { primary_visibility = value; }
}

fn capture_diffuse(normal: vec3<f32>, linear_albedo: vec3<f32>) {
    guide_normal = normal;
    guide_diffuse = linear_albedo;
}

fn capture_gloss(gloss: f32) {
    @if(!HYBRID) { primary_gloss = gloss; }
    @if(HYBRID) {
        guide_roughness = clamp(1.0 - gloss, 0.08, 1.0);
    }
}

fn capture_water(normal: vec3<f32>, tint: vec3<f32>) {
    @if(HYBRID) {
        capture_diffuse(normal, tint);
        guide_roughness = 0.045;
    }
}

fn capture_emission(emission: vec3<f32>) {
    @if(HYBRID) {
        guide_emission = clamp(max(max(emission.x, emission.y), emission.z), 0.0, 1.0);
    }
}

fn native_output(encoded: vec4<f32>) -> NativeOutput {
    var output: NativeOutput;
    output.color = encoded;
    @if(HYBRID) {
        @if(ANIMATED) { guide_roughness = -guide_roughness; }
        output.normal_roughness = vec4<f32>(guide_normal.x, guide_normal.z, -guide_normal.y, guide_roughness);
        output.albedo_emission = vec4<f32>(guide_diffuse, guide_emission);
    }
    return output;
}

// Lit omni/spot use the gloss channel to shape the Blinn lobe. The
// specular map stores sqrt(F0), or a constant F0 of .04 on gloss alone.
fn primary_reflection(vertex: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    if primary_gloss < 0.0 { return vec3<f32>(0.0); }
    let half_vector = direction - vertex * inverseSqrt(max(dot(vertex, vertex), 1e-12));
    let half_direction = half_vector * inverseSqrt(max(dot(half_vector, half_vector), 1e-12));
    let nl_half = clamp(dot(half_direction, direction), 0.0, 1.0);
    let nh = clamp(dot(guide_normal, half_direction), 0.0, 1.0);
    let exponent = exp2(primary_gloss * 13.0);
    let lobe = pow(nh, exponent) * fma(exponent, 0.125, 0.25);
    let geometry = fma(nl_half * nl_half - 1.0, min(primary_gloss + 0.545, 1.0), 1.01);
    let fresnel = fma(vec3<f32>(1.0) - primary_f0, vec3<f32>(exp2(-10.0 * nl_half)), primary_f0);
    return fresnel * ((lobe / geometry) * primary_occlusion);
}

struct PrimaryRay {
    direction: vec3<f32>,
    weight: vec3<f32>,
}

fn primary_direction(light: array<vec4<f32>, 4>, vertex: vec3<f32>) -> PrimaryRay {
    let delta = light[0].xyz - vertex;
    let d2 = max(dot(delta, delta), 1e-12);
    let direction = delta * inverseSqrt(d2);
    var range = 1.0 - sqrt(d2) / light[0].w;
    var beam = vec3<f32>(1.0);
    if light[3].y > 0.0 {
        let scale = length(light[2].xyz);
        let forward = light[2].xyz / scale;
        @if(PROJECTORS) {
            beam = projected_light(-direction, forward, scale, light[2].w, light[3]);
        }
        @if(!PROJECTORS) {
            beam = vec3<f32>(native_projector(-direction, forward, scale, light[2].w, light[3]).z);
        }
        range = 1.0 + dot(delta, forward) / light[0].w;
    }
    let attenuation = min(1.0, light[1].w / d2) * smoothstep(0.0, 1.0, range);
    return PrimaryRay(direction, attenuation * beam);
}

fn direct_color(
    encoded: vec4<f32>, vertex: vec3<f32>, direction: vec3<f32>, radiance: vec3<f32>, scale: f32,
) -> vec4<f32> {
    let cosine = saturate(dot(guide_normal, direction));
    if cosine == 0.0 || scale == 0.0 { return encoded; }
    let surface = guide_diffuse + primary_reflection(vertex, direction);
    let direct = surface * radiance * (cosine * scale);
    // LitTrans stores sqrt(opacity) and premultiplied color.
    let linear = fma(direct, vec3<f32>(encoded.a * encoded.a), encoded.rgb * encoded.rgb);
    return vec4<f32>(sqrt(max(linear, vec3<f32>(0.0))), encoded.a);
}

// The original lit omni / spot passes evaluate one primary light per
// surface. The last lightmap bank (or model grid) encodes its visibility.
// Opaque RT draws receive the same light in trace instead. Translucent
// edges and cutouts drawn after that pass still need the raster lighting.
fn primary_color(
    encoded: vec4<f32>, light: array<vec4<f32>, 4>, vertex: vec3<f32>,
    fog: f32, visibility: f32, exposure: f32,
) -> vec4<f32> {
    @if(!HYBRID && !TRACED_MATERIAL) {
        if light[0].w > 0.0 && visibility * primary_visibility > 0.0 {
            let direct_light = primary_direction(light, vertex);
            return direct_color(encoded, vertex, direct_light.direction, light[1].rgb * direct_light.weight,
                visibility * primary_visibility * fog * exposure);
        }
    }
    return encoded;
}

fn primary_output(
    encoded: vec4<f32>, light: array<vec4<f32>, 4>, vertex: vec3<f32>,
    fog: f32, visibility: f32, exposure: f32,
) -> NativeOutput {
    return native_output(primary_color(encoded, light, vertex, fog, visibility, exposure));
}
