@group(0) @binding(0) var color_map: texture_2d<f32>;
@group(0) @binding(1) var emission_map: texture_2d<f32>;
struct Upload {
    color_origin: vec2<u32>,
    emission_tile: u32,
    write_color: u32,
    write_emission: u32,
    mask_alpha: u32,
    scale: f32,
}
@group(0) @binding(2) var<uniform> material: Upload;
@group(0) @binding(3) var atlas: texture_storage_2d<rgba8unorm, write>;

fn glow_value(sample: vec4<f32>) -> vec3<f32> {
    let mask = select(1.0, sample.a, material.mask_alpha != 0u);
    let scale = select(0.0, material.scale, material.scale >= 0.0 && material.scale < 65504.0);
    return min(sample.rgb * (mask * scale), vec3<f32>(16.0));
}

fn tile_sample(image: texture_2d<f32>, pixel: vec2<u32>) -> vec4<f32> {
    let size = textureDimensions(image);
    let mip = min(textureNumLevels(image) - 1u, max(firstLeadingBit(max(size.x, size.y)), 6u) - 6u);
    let uv = ((pixel * 2u + 1u) * textureDimensions(image, mip)) / 128u;
    return textureLoad(image, uv, i32(mip));
}

@compute @workgroup_size(8, 8)
fn integrate(@builtin(global_invocation_id) id: vec3<u32>) {
    if material.write_color != 0u {
        textureStore(atlas, material.color_origin + id.xy, tile_sample(color_map, id.xy));
    }
    if material.write_emission != 0u {
        let index = material.emission_tile - 2u;
        let origin = vec2<u32>(index % 64u, index / 64u) * 64u;
        let glow = glow_value(tile_sample(emission_map, id.xy));
        let reciprocal = 1.0 / max(1.0, max(max(glow.r, glow.g), glow.b));
        textureStore(atlas, origin + id.xy, vec4<f32>(glow * reciprocal, reciprocal));
    }
}
