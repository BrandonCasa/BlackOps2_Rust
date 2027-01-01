import package::multiplayer::gear_light::{frame, shade, shade_emissive, weapon_normal};
import package::rendering::native_gbuffer::material_roughness;
import package::rendering::native_world::{normal_slope, slope_normal, layered_color, parallax_ray, ember_flicker};
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{globals, view},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::calculate_tbn_mikktspace,
};

struct Finish {
    parameters: vec4<f32>,
    channels: vec4<u32>,
    shape: vec4<f32>,
    intensity: vec4<f32>,
    movement_or_tint: vec4<f32>,
    detail_scale: vec4<f32>,
    lighting: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> finish: Finish;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var pattern: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var pattern_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var secondary: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var reveal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var distortion: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var weapon_specular: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var weapon_occlusion: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var finish_specular: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var finish_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var base_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var base_detail: texture_2d<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var surface = pbr_input_from_standard_material(in, front);
    let finish_type = finish.channels.x;
    let paint = finish_type == 0u;
    let diamond = finish_type == 2u;
    let p = finish.parameters;
    let intensity = finish.intensity;
    let shape = finish.shape;
    let motion = finish.movement_or_tint;
    if finish_type == 5u {
        // The native three-layer camo displaces each layer along the
        // tangent-space eye ray. All MP scroll and rotation terms are zero.
        var ray = vec2f(0.);
        @if(VERTEX_TANGENTS) {
            let basis = calculate_tbn_mikktspace(surface.world_normal, in.world_tangent);
            ray = parallax_ray(-surface.V, basis[2], basis[0], basis[1]);
            if (finish.channels.w & 2u) != 0u {
                let slopes = normal_slope(textureSampleBias(finish_normal, pattern_sampler,
                    in.uv * p.xy, view.mip_bias).rg);
                surface.N = slope_normal(slopes * (p.w * finish.lighting.w), basis[2], basis[0], basis[1]);
            }
        }
        let a = textureSampleBias(pattern, pattern_sampler, (in.uv + ray * motion.x) * shape.xy * p.xy, view.mip_bias);
        let b = textureSampleBias(secondary, pattern_sampler, (in.uv + ray * motion.y) * shape.zw * p.xy, view.mip_bias);
        let c = textureSampleBias(reveal, pattern_sampler, (in.uv + ray * motion.z) * intensity.xy * p.xy, view.mip_bias);
        let glow = layered_color(a, b, c, intensity.zw) * finish.lighting.z;
        var luminous: FragmentOutput;
        luminous.color = shade_emissive(surface, glow * glow, finish.lighting.xy);
        return luminous;
    }
    let uv = in.uv * p.xy + select(vec2<f32>(0.0), p.zw, paint);
    let mip = exp2(view.mip_bias);
    let dx = dpdx(uv) * mip;
    let dy = dpdy(uv) * mip;
    var sample_color = vec4f(0.);
    if !diamond {
        sample_color = textureSampleGrad(pattern, pattern_sampler, uv, dx, dy);
    }
    let base = surface.material.base_color;
    @if(VERTEX_TANGENTS) {
        if (finish.channels.w & 8u) != 0u && (!diamond || (finish.channels.w & 2u) == 0u) {
            surface.N = weapon_normal(in.uv, surface.world_normal, in.world_tangent,
                base_normal, base_detail, pattern_sampler, finish.detail_scale.xyz);
        }
    }
    var color = sample_color.rgb * sample_color.rgb;
    var radiance = vec3<f32>(0.);
    var gloss = -1.;
    var amounts = finish.lighting.xy;
    var weapon_gloss = vec4<f32>(0.5);
    if finish.channels.y != 0u && (paint || (!diamond && p.z > 0.)) {
        weapon_gloss = textureSampleBias(weapon_specular, pattern_sampler, in.uv, view.mip_bias);
    }
    if paint {
        // The shared color map stays encoded. A glTF-only install has
        // already decoded sRGB. Alpha preserves the bare weapon in both.
        var occ = vec3<f32>(1.0, 1.0, 0.5);
        if finish.channels.z != 0u {
            occ = textureSampleBias(weapon_occlusion, pattern_sampler, in.uv, view.mip_bias).rgb;
        }
        let detail = saturate(sample_color.rgb + vec3<f32>(occ.b - 0.5));
        let bare = select(sqrt(max(base.rgb, vec3<f32>(0.0))), base.rgb, (finish.channels.w & 4u) != 0u);
        let encoded = mix(detail, bare, base.a);
        color = encoded * encoded;
        surface.diffuse_occlusion *= occ.r;
        surface.specular_occlusion *= occ.g;
        if finish.channels.y != 0u {
            let painted_spec = saturate(weapon_gloss.rgb + vec3<f32>(sample_color.a - 0.5));
            let spec = mix(painted_spec, weapon_gloss.rgb, base.a);
            // Bevy uses F0 = 0.16 * reflectance^2 for a dielectric.
            surface.material.reflectance = spec / 0.4;
            surface.material.metallic = 0.0;
            gloss = weapon_gloss.a;
        } else {
            let spec = surface.material.reflectance * 0.4;
            let painted_spec = saturate(spec + vec3<f32>(sample_color.a - 0.5));
            surface.material.reflectance = mix(painted_spec, spec, base.a) / 0.4;
            surface.material.metallic *= base.a;
        }
    } else {
        let metal = finish_type == 1u;
        // Match native_camo's separate diffuse and specular lobes. The
        // metal tint belongs entirely to the reflection, never the diffuse.
        surface.material.metallic = 0.0;
        surface.material.perceptual_roughness = select(0.38, 0.31, metal);
        if (finish.channels.w & 1u) != 0u {
            let spec = textureSampleGrad(finish_specular, pattern_sampler, uv, dx, dy);
            let blend = !diamond && finish.channels.y != 0u;
            gloss = select(spec.a, mix(spec.a, weapon_gloss.a, saturate(p.z)), blend);
            surface.material.reflectance = spec.rgb / 0.4;
        }
        @if(VERTEX_TANGENTS) {
            if (finish.channels.w & 2u) != 0u {
                let slope = normal_slope(textureSampleGrad(finish_normal, pattern_sampler, uv, dx, dy).rg);
                let basis = calculate_tbn_mikktspace(surface.world_normal, in.world_tangent);
                // The mapped weapon normal is a unit vector. Restore its
                // tangent slope before adding the finish slope. Sparkles
                // have their own normal map and no underlying weapon slot.
                let weapon = surface.N / max(dot(surface.N, basis[2]), 0.01);
                surface.N = slope_normal(slope * select(p.w, 1.0, diamond),
                    select(weapon, basis[2], diamond), basis[0], basis[1]);
            }
        }
    }
    if diamond {
        // SparkleMap carries a distribution of facet directions, not
        // diffuse color. Keep glints narrow and dependent on viewing angle.
        let warp = textureSampleGrad(secondary, pattern_sampler, uv, dx, dy).rg - vec2<f32>(0.5);
        // SparkleMap is a repeated, nearest-filtered lookup with mipmaps
        // disabled. Averaging its random directions erases individual facets.
        let texel = vec2i(fract(uv * shape.xy + warp) * vec2f(textureDimensions(pattern, 0)));
        let sparkle = textureLoad(pattern, texel, 0).rgb;
        let facet = normalize(sparkle * 2.0 - vec3<f32>(1.0) + vec3<f32>(0., 0., 0.001));
        let alignment = abs(dot(facet, reflect(-surface.V, surface.N)));
        let glint = pow(saturate(alignment), shape.z) * shape.w;
        let spec = surface.material.reflectance * 0.4;
        color = motion.rgb * motion.rgb * intensity.y * spec;
        // SparkleProbeAmount and SparkleSpecAmount scale the two light
        // sources independently. A dark room cannot emit a full sun glint.
        amounts += glint * intensity.x * intensity.wz;
    } else if finish_type == 3u {
        let glow = textureSampleGrad(secondary, pattern_sampler, uv, dx, dy).rgb * shape.x;
        radiance = glow * glow;
    } else if finish_type == 4u {
        let heat_uv = uv * shape.x + fract(globals.time * motion.xy * shape.x);
        let ember_uv = uv * shape.y + fract(globals.time * motion.zw * shape.y);
        let heat = textureSampleGrad(distortion, pattern_sampler, heat_uv, dx * shape.x, dy * shape.x).rgb;
        let embers = textureSampleGrad(secondary, pattern_sampler, ember_uv, dx * shape.y, dy * shape.y).rgb;
        let mask = textureSampleGrad(reveal, pattern_sampler, uv, dx, dy).rgb;
        let flicker = ember_flicker(globals.time, shape.z, intensity.x, intensity.y);
        let glow = (heat * intensity.z) * (embers * intensity.w) * (mask * flicker);
        radiance = glow * glow;
    }
    surface.material.base_color = vec4<f32>(color, 1.);
    // The native film input uses the map's HDR scale for emitted light
    // as well as reflected light (native_scripted_reflection_finish).
    surface.material.emissive = vec4<f32>(radiance * frame.parameters.x, 0.);
    if gloss < 0. {
        surface.material.perceptual_roughness = material_roughness(
            surface.material.perceptual_roughness, surface.N);
    }
    var out: FragmentOutput;
    out.color = shade(surface, gloss, amounts);
    return out;
}
