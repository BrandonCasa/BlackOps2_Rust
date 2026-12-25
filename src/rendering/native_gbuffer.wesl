// Fragment-local scratch shared by the source material helpers. Capture the
// *same* texture samples as the native path, after layer and cutout decisions.
// The original renderer compiles out the writes and both extra outputs.
struct NativeOutput {
    @location(0) color: vec4<f32>,
    @if(HYBRID) @location(1) normal_roughness: vec4<f32>,
    @if(HYBRID) @location(2) albedo_emission: vec4<f32>,
}

var<private> guide_normal: vec3<f32>;
var<private> guide_roughness: f32 = 0.78;
var<private> guide_diffuse: vec3<f32>;
var<private> guide_emission: f32;

fn capture_diffuse(normal: vec3<f32>, linear_albedo: vec3<f32>) {
    @if(HYBRID) {
        // Convert source Z-up to the Y-up frame used by the TLAS.
        guide_normal = vec3<f32>(normal.x, normal.z, -normal.y);
        guide_diffuse = linear_albedo;
    }
}

fn capture_gloss(gloss: f32) {
    @if(HYBRID) {
        // Inverse gloss convention, reserving the low end for water.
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
        output.normal_roughness = vec4<f32>(guide_normal, guide_roughness);
        output.albedo_emission = vec4<f32>(guide_diffuse, guide_emission);
    }
    return output;
}
