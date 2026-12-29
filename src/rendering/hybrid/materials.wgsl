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

fn linear_sample(image: texture_2d<f32>, pixel: vec2<u32>, mip: u32, mask: bool) -> vec3<f32> {
    let sample = textureLoad(image, pixel, i32(mip));
    let color = sample.rgb * select(1.0, sample.a, mask);
    return color * color;
}

fn tile_sample(image: texture_2d<f32>, pixel: vec2<u32>, mask: bool) -> vec4<f32> {
    let size = textureDimensions(image);
    let mip = min(textureNumLevels(image) - 1u, max(firstLeadingBit(max(size.x, size.y)), 6u) - 6u);
    let extent = textureDimensions(image, mip);
    let center = ((pixel * 2u + 1u) * extent) / 128u;
    let sample = textureLoad(image, center, i32(mip));
    if all(extent <= vec2<u32>(64u)) {
        return vec4<f32>(sample.rgb * select(1.0, sample.a, mask), sample.a);
    }

    // Some assets stop short of a 64px mip. Integrate those once on upload
    // in linear light. Keep the center alpha used for ray cutout tests.
    let a = select(center, ((pixel * 4u + 1u) * extent) / 256u, extent > vec2<u32>(64u));
    let b = select(center, ((pixel * 4u + 3u) * extent) / 256u, extent > vec2<u32>(64u));
    let total = linear_sample(image, a, mip, mask) + linear_sample(image, b, mip, mask)
        + linear_sample(image, vec2<u32>(a.x, b.y), mip, mask)
        + linear_sample(image, vec2<u32>(b.x, a.y), mip, mask);
    return vec4<f32>(sqrt(total * 0.25), sample.a);
}

@compute @workgroup_size(8, 8)
fn integrate(@builtin(global_invocation_id) id: vec3<u32>) {
    if material.write_color != 0u {
        textureStore(atlas, material.color_origin + id.xy, tile_sample(color_map, id.xy, false));
    }
    if material.write_emission != 0u {
        let index = material.emission_tile - 2u;
        let origin = vec2<u32>(index % 64u, index / 64u) * 64u;
        let emission = tile_sample(emission_map, id.xy, material.mask_alpha != 0u);
        let scale = select(0.0, material.scale, material.scale >= 0.0 && material.scale < 65504.0);
        let glow = min(emission.rgb * scale, vec3<f32>(16.0));
        let reciprocal = 1.0 / max(1.0, max(max(glow.r, glow.g), glow.b));
        textureStore(atlas, origin + id.xy, vec4<f32>(glow * reciprocal, reciprocal));
    }
}
