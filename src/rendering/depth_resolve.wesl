// Reverse Z stores zNear / viewDepth. Zero represents infinity.
@if(MULTISAMPLED)
@group(0) @binding(0) var source_depth: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var source_depth: texture_depth_2d;

struct FragmentInput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@fragment
fn fragment(input: FragmentInput) -> @location(0) f32 {
    let pixel = vec2<i32>(input.position.xy);
    @if(MULTISAMPLED) {
        // Effects and ray queries use the nearest covered sample at edges.
        let count = i32(textureNumSamples(source_depth));
        var nearest = textureLoad(source_depth, pixel, 0);
        for (var i = 1; i < count; i++) {
            nearest = max(nearest, textureLoad(source_depth, pixel, i));
        }
        return nearest;
    }
    @else {
        return textureLoad(source_depth, pixel, 0);
    }
}
