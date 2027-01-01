import package::rendering::native_brdf::direct_specular;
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
var<private> has_lightmap_visibility: bool;
var<private> has_gloss: bool;
var<private> primary_f0: vec3<f32> = vec3<f32>(0.04);
var<private> primary_occlusion: f32 = 1.0;

fn capture_reflectance(f0: vec3<f32>) {
    @if(!HYBRID) { primary_f0 = f0; }
}

fn capture_specular_occlusion(value: f32) {
    @if(!HYBRID) { primary_occlusion = value; }
}

fn capture_primary_visibility(value: f32) {
    primary_visibility = value;
    has_lightmap_visibility = true;
}

fn capture_diffuse(normal: vec3<f32>, linear_albedo: vec3<f32>) {
    // Interpolated and translated normals need not be unit length. Preserve
    // zero as the unlit sentinel for both ray queries and reconstruction.
    guide_normal = normal * inverseSqrt(max(dot(normal, normal), 1e-12));
    guide_diffuse = linear_albedo;
}

// Convert the pixel's normal variance into a wider microfacet distribution.
// Limit the footprint at discontinuities so silhouettes don't acquire a matte rim.
fn pixel_variance(normal: vec3<f32>) -> f32 {
    let dx = dpdx(normal);
    let dy = dpdy(normal);
    return min(0.025, 0.08 * (dot(dx, dx) + dot(dy, dy)));
}

fn filtered_roughness(roughness: f32, variance: f32) -> f32 {
    let alpha = roughness * roughness;
    return sqrt(sqrt(min(1.0, alpha * alpha + variance)));
}

// Bound highlight loss on the Bevy material path as well. The input is
// perceptual roughness, so the distribution's squared width is r^4.
fn material_roughness(roughness: f32, normal: vec3<f32>) -> f32 {
    let alpha = roughness * roughness;
    return filtered_roughness(roughness, min(pixel_variance(normal), alpha * alpha));
}

// Convert a metallic-roughness material to T6's cosine-power scale. Pass
// native gloss maps through unchanged instead of converting them twice.
fn equipment_gloss(perceptual_roughness: f32) -> f32 {
    let roughness = clamp(perceptual_roughness, .04, 1.);
    return saturate(log2(max(1., 2. / pow(roughness, 4.) - 2.)) / 13.);
}

// T6 specifies the probe mip separately from the direct highlight. Its
// cosine power is 2^(13 * gloss). Match the peak of the normalized lobe
// (power + 2) / 8 to GGX's 1 / (4 * alpha^2) at normal incidence.
fn probe_mip(normal: vec3<f32>, level: f32) -> f32 {
    let roughness = saturate(level * 0.25);
    let variance = pixel_variance(normal);
    let power = exp2(13.0 * (1.0 - roughness));
    let alpha2 = 2.0 / (power + 2.0);
    // Limit broadening to one stop of peak loss. Keep mirror finishes
    // sharp in ray queries and reserve roughness below 0.0625 for water.
    let width = filtered_roughness(roughness, variance);
    let highlight = sqrt(sqrt(alpha2 + min(variance, alpha2)));
    guide_roughness = max(0.08, min(width, highlight));
    has_gloss = true;
    return 4.0 * width;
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
        // Negative roughness marks moving geometry for temporal reprojection.
        var roughness = guide_roughness;
        @if(ANIMATED) { roughness = -roughness; }
        output.normal_roughness = vec4<f32>(guide_normal.x, guide_normal.z, -guide_normal.y, roughness);
        output.albedo_emission = vec4<f32>(guide_diffuse, guide_emission);
    }
    return output;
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
    var surface = guide_diffuse;
    if has_gloss {
        let view = -vertex * inverseSqrt(max(dot(vertex, vertex), 1e-12));
        surface += direct_specular(guide_normal, view, direction, guide_roughness, primary_f0) * primary_occlusion;
    }
    let direct = surface * radiance * (cosine * scale);
    // LitTrans stores sqrt(opacity) and premultiplied color.
    let linear = fma(direct, vec3<f32>(encoded.a * encoded.a), encoded.rgb * encoded.rgb);
    return vec4<f32>(sqrt(max(linear, vec3<f32>(0.0))), encoded.a);
}

// The original lit passes evaluate one primary light per
// surface. The last lightmap bank (or model grid) encodes its visibility.
// Opaque RT draws receive the same light in trace instead. Translucent
// edges and cutouts drawn after that pass still need the raster lighting.
fn primary_color(
    encoded: vec4<f32>, light: array<vec4<f32>, 4>, vertex: vec3<f32>,
    fog: f32, visibility: f32, exposure: f32,
) -> vec4<f32> {
    @if(!HYBRID && !TRACED_MATERIAL) {
        if light[0].w < 0.0 && has_lightmap_visibility {
            return direct_color(encoded, vertex, light[0].xyz, light[1].rgb,
                visibility * primary_visibility * fog * exposure);
        }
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
