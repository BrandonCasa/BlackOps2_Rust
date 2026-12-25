// Diffuse ray hits can cover large, unknown texture footprints. Integrate a
// stratified grid from the small mips in linear light, once per changed slot.
@group(0) @binding(0) var color_map: texture_2d<f32>;
@group(0) @binding(1) var emission_map: texture_2d<f32>;
struct HitMaterial {
    color: vec4<f32>,
    tile: vec4<u32>,
}
struct Upload {
    record: u32,
    emission_tile: u32,
    color_origin: vec2<u32>,
    write_color: u32,
    write_emission: u32,
    mask_alpha: u32,
    scale: f32,
    cutoff: u32,
}
@group(0) @binding(2) var<uniform> material: Upload;
@group(0) @binding(3) var<storage, read_write> table: array<HitMaterial>;
@group(0) @binding(4) var atlas: texture_storage_2d<rgba8unorm, write>;

fn glow_value(sample: vec4<f32>) -> vec3<f32> {
    let mask = select(1.0, sample.a, material.mask_alpha != 0u);
    // Cap the encoded domain before quantization. Non-finite source
    // parameters cannot contribute energy to the radiance cache.
    let scale = select(0.0, material.scale, material.scale >= 0.0 && material.scale < 65504.0);
    return min(sample.rgb * (mask * scale), vec3<f32>(16.0));
}

fn average(image: texture_2d<f32>, emissive: bool) -> vec3<f32> {
    let mip = max(0, i32(textureNumLevels(image)) - 3);
    let size = textureDimensions(image, mip);
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < 16u; i++) {
        let uv = (vec2<u32>(i & 3u, i >> 2u) * 2u + 1u) * size / 8u;
        let sample = textureLoad(image, uv, mip);
        let encoded = select(sample.rgb, glow_value(sample), emissive);
        sum += encoded * encoded;
    }
    return sum * (1.0 / 16.0);
}

fn tile_sample(image: texture_2d<f32>, pixel: vec2<u32>) -> vec4<f32> {
    let size = textureDimensions(image);
    let mip = min(textureNumLevels(image) - 1u, max(firstLeadingBit(max(size.x, size.y)), 6u) - 6u);
    let uv = ((pixel * 2u + 1u) * textureDimensions(image, mip)) / 128u;
    return textureLoad(image, uv, i32(mip));
}

@compute @workgroup_size(8, 8)
fn integrate(@builtin(global_invocation_id) id: vec3<u32>) {
    // Every geometry receives a record. Only the first user of a texture
    // dispatches a full tile. Others retain the same texture coordinates.
    if all(id.xy == vec2<u32>(0u)) {
        let albedo = average(color_map, false);
        var emission = 0.0;
        if material.emission_tile >= 2u {
            let glow = average(emission_map, true);
            emission = max(max(glow.r, glow.g), glow.b);
        }
        table[material.record] = HitMaterial(vec4<f32>(albedo, emission),
            vec4<u32>(material.color_origin, material.emission_tile, material.cutoff));
    }
    if material.write_color != 0u {
        textureStore(atlas, material.color_origin + id.xy, tile_sample(color_map, id.xy));
    }
    if material.write_emission != 0u {
        let index = material.emission_tile - 2u;
        let origin = vec2<u32>(index % 64u, index / 64u) * 64u;
        let glow = glow_value(tile_sample(emission_map, id.xy));
        // Use reciprocal peak in alpha so high-radiance material constants
        // survive storage in UNORM8. The ray hit decodes before squaring.
        let reciprocal = 1.0 / max(1.0, max(max(glow.r, glow.g), glow.b));
        textureStore(atlas, origin + id.xy, vec4<f32>(glow * reciprocal, reciprocal));
    }
}
