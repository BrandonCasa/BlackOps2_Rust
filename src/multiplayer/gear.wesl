import package::rendering::native_gbuffer::material_roughness;
import package::multiplayer::gear_light::{frame, shade, weapon_normal};
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
};

struct GearSettings {
    reticle: array<vec4f, 3>,
    channels: vec4u,
    detail_and_emission: vec4f,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> gear: GearSettings;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var reticle_noise: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var reticle_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normal_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var normal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var specular_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var specular_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var occlusion_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var detail_map: texture_2d<f32>;

// The glTF reticle planes carry positions and UVs but no tangent stream.
// Recover their two UV directions in world space, then project the sight's
// eye ray as in native_weapon_model_reticle_entry::vertex_reticle_dynamic.
@if(OPTIC_RETICLE)
fn projected_mask(in: VertexOutput, scale: f32) -> vec2f {
    let dx = dpdx(in.world_position.xyz);
    let dy = dpdy(in.world_position.xyz);
    let u = dpdx(in.uv);
    let v = dpdy(in.uv);
    let sign_uv = sign(u.x * v.y - u.y * v.x);
    let n = normalize(in.world_normal);
    let du = dx * v.y - dy * u.y;
    let b = dy * u.x - dx * v.x;
    // At a close sight the difference between neighboring world positions
    // can be less than a tenth of a millimeter. Reject its out-of-plane
    // rounding error before the 47x ACOG projection magnifies it.
    let t = du - n * dot(du, n);
    let tangent = t * inverseSqrt(max(dot(t, t), 1e-24));
    let cross_axis = cross(n, tangent);
    let bitangent = cross_axis * sign(dot(cross_axis, b));
    let ray = normalize(in.world_position.xyz - view.world_position.xyz);
    let offset = vec2f(dot(ray, tangent), dot(ray, bitangent)) * sign_uv;
    return select(in.uv, vec2f(0.5) + scale * offset, scale > 0.);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var out: FragmentOutput;
    @if(OPTIC_RETICLE) {
        let glow = gear.reticle[0];
        let controls = gear.reticle[1];
        let tint = gear.reticle[2];
        var projected = in;
        let uv = projected_mask(in, controls.y);
        projected.uv = saturate(uv);
        let surface = pbr_input_from_standard_material(projected, front);
        // All three channels are data: mark, halo and background coverage.
        let mask = surface.material.base_color.rgb;
        let dynamic = controls.y > 0.;
        let noise_uv = select(in.position.xy / view.viewport.zw, in.uv, dynamic) * controls.x;
        let noise = textureSample(reticle_noise, reticle_sampler, noise_uv).r;
        let halo = pow(saturate(mask.g), max(0., controls.z)) * glow.rgb * noise;
        let mark = mask.r * tint.yzw * (1. - noise * controls.w);
        let fade = select(1., saturate(frame.parameters.z * 2.), dynamic);
        let inside = all(abs(uv - vec2f(0.5)) <= vec2f(0.5));
        let light = (halo + mark) * glow.w * sqrt(frame.parameters.x * fade);
        out.color = select(vec4f(0.), vec4f(light, mask.b * tint.x * fade), inside);
    }
    @if(OPTIC_SCANNER) {
        // Add a faint display grain with zero destination attenuation.
        let surface = pbr_input_from_standard_material(in, front);
        out.color = vec4<f32>(surface.material.base_color.rgb * 0.035, 0.0);
    }
    @if(OPTIC_LENS) {
        // Optical lenses have a separate gloss map and fade reflections
        // head-on. Other transparent viewmodel parts pack gloss in alpha.
        var surface = pbr_input_from_standard_material(in, front);
        let lens = gear.detail_and_emission.xyz;
        let color = surface.material.base_color;
        let facing = dot(normalize(surface.world_normal), surface.V);
        let optical = lens.z > 0.;
        let decay = select(1., smoothstep(0., max(lens.z, 1e-6), 1. - facing), optical);
        @if(VERTEX_TANGENTS) {
            surface.N = weapon_normal(in.uv, surface.world_normal, in.world_tangent,
                normal_map, detail_map, normal_sampler, vec3f(0.));
        }
        let spec = textureSampleBias(specular_map, specular_sampler, in.uv, view.mip_bias);
        var gloss = spec.a;
        if optical {
            gloss = textureSampleBias(detail_map, specular_sampler, in.uv, view.mip_bias).r;
        }
        surface.material.base_color = vec4f(color.rgb * color.rgb, sqrt(color.a));
        surface.material.metallic = 0.;
        surface.material.reflectance = spec.rgb / .4;
        out.color = shade(surface, gloss, lens.xy * (decay / max(color.a, 1. / 255.)));
        if color.a <= 0. { discard; }
    }
    @if(ADDITIVE_SIGHT) {
        let surface = pbr_input_from_standard_material(in, front);
        let light = surface.material.base_color.rgb * sqrt(gear.detail_and_emission.w * frame.parameters.x);
        out.color = vec4f(light, 0.);
    }
    @if(!OPTIC_RETICLE && !OPTIC_SCANNER && !OPTIC_LENS && !ADDITIVE_SIGHT) {
        var surface = pbr_input_from_standard_material(in, front);
        var gloss = -1.;
        @if(VERTEX_UVS_A) {
            let channels = gear.channels;
            let controls = gear.detail_and_emission;
            if channels.x != 0u {
                let encoded = surface.material.base_color.rgb;
                if controls.w >= 0. {
                    // Tritium dots are opaque. Crosshairs use sqrt(alpha),
                    // while the scope shade uses the original coverage.
                    let emission = encoded * controls.w;
                    var alpha = 1.;
                    if controls.x > 0. {
                        let coverage = surface.material.base_color.a;
                        alpha = select(coverage, sqrt(coverage), controls.x == 0.5);
                    }
                    out.color = vec4f(emission * emission, alpha);
                    return out;
                }
                // Alpha stores the optional camo mask on bare metal.
                @if(WORLD_GLASS || MAY_DISCARD)
                let alpha = surface.material.base_color.a;
                @else
                let alpha = 1.;
                surface.material.base_color = vec4f(encoded * encoded, alpha);
            }
            @if(VERTEX_TANGENTS) {
                if channels.y != 0u {
                    surface.N = weapon_normal(in.uv, surface.world_normal, in.world_tangent,
                        normal_map, detail_map, normal_sampler, controls.xyz);
                }
            }
            if channels.z != 0u {
                let spec = textureSampleBias(specular_map, specular_sampler, in.uv, view.mip_bias);
                surface.material.metallic = 0.;
                surface.material.reflectance = spec.rgb / .4;
                gloss = spec.a;
            }
            if channels.w != 0u {
                let occ = textureSampleBias(occlusion_map, specular_sampler, in.uv, view.mip_bias);
                surface.diffuse_occlusion *= occ.r;
                surface.specular_occlusion *= occ.g;
            }
        }
        if gloss < 0. {
            surface.material.perceptual_roughness = material_roughness(
                surface.material.perceptual_roughness, surface.N);
        }
        surface.material.base_color = alpha_discard(surface.material.flags, surface.material.alpha_cutoff, surface.material.base_color);
        @if(WORLD_GLASS) {
            // Native shield glass keeps its environment reflection when the
            // diffuse layer is nearly transparent. EMP glass attenuates both.
            if (gear.channels.x & 2u) != 0u {
                surface.specular_occlusion /= max(surface.material.base_color.a, 1e-6);
            }
        }
        out.color = shade(surface, gloss, vec2f(1.));
        @if(WORLD_GLASS) {
            // Premultiply in scene-linear space before encoding for film.
            if out.color.a <= 0. { discard; }
            let coverage = sqrt(out.color.a);
            out.color = vec4f(out.color.rgb * coverage, coverage);
        }
    }
    return out;
}
