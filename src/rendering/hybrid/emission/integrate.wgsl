// One workgroup estimates emitted radiance over a material tile. Sampling in
// UV space keeps off-screen and translucent lamps independent of the camera.
@group(0) @binding(0) var front: texture_2d<f32>;
@group(0) @binding(1) var middle: texture_2d<f32>;
@group(0) @binding(2) var back: texture_2d<f32>;
@group(0) @binding(3) var repeat_linear: sampler;
struct Params {
    source: array<vec4f, 11>,
    cues: array<vec4f, 4>,
    time: f32,
    program: u32,
    slot: u32,
    pad: u32,
}
@group(0) @binding(4) var<uniform> params: Params;
@group(0) @binding(5) var radiance: texture_storage_2d<rgba16float, write>;

fn layer_uv(uv: vec2f, scale: vec2f, offset: vec2f, scroll: vec2f,
            origin: vec2f, rotation: vec2f) -> vec2f {
    let p = (uv - origin + offset) * scale;
    let angle = (1.0 + rotation.y * params.time) * rotation.x * 6.28318548;
    let sc = vec2f(sin(angle), cos(angle));
    let rotated = vec2f(dot(sc.yx, p), dot(vec2f(-sc.x, sc.y), p));
    return rotated + origin + params.time * scroll * scale;
}

fn sample_layer(image: texture_2d<f32>, uv: vec2f) -> vec4f {
    // Resolve fine details before integrating. Retain enough local contrast
    // for a scrolling mask or a narrow emissive stripe to change its energy.
    let lod = max(0.0, f32(textureNumLevels(image)) - 6.0);
    return textureSampleLevel(image, repeat_linear, uv, lod);
}

fn layered(uv: vec2f) -> vec3f {
    let c = params.source;
    let gates = select(1.0 - saturate(params.cues[0].xyz), vec3f(1), params.program == 18u);
    var a: vec4f;
    var b: vec4f;
    var d: vec4f;
    var weights: vec2f;
    var scale: f32;
    if params.program == 6u {
        a = sample_layer(front, layer_uv(uv, c[0].xy, c[0].zw, c[1].xy, c[2].zw, c[2].xy));
        b = sample_layer(middle, layer_uv(uv, c[3].xy, c[3].zw, c[4].xy, c[5].zw, c[5].xy));
        d = sample_layer(back, layer_uv(uv, c[6].xy, c[6].zw, c[7].xy, c[8].zw, c[8].xy));
        weights = vec2f(c[1].z, c[4].z);
        scale = c[1].w;
    } else {
        a = sample_layer(front, layer_uv(uv, c[0].xy, c[0].zw, c[1].xy, c[8].xy, c[5].yz));
        b = sample_layer(middle, layer_uv(uv, c[1].zw, c[2].zw, c[2].xy, c[7].zw, c[6].xy));
        d = sample_layer(back, layer_uv(uv, c[3].xy, c[3].zw, c[4].xy, c[7].xy, c[6].zw));
        weights = c[4].zw;
        scale = c[9].z;
    }
    let alpha = vec2f(a.a, b.a) * weights * gates.xy;
    let combined = mix(mix(d.rgb * d.a, b.rgb, alpha.y), a.rgb, alpha.x);
    if params.program == 4u {
        let coverage = saturate(alpha.x + alpha.y + d.a * gates.z * c[5].x);
        return combined * coverage * c[9].y * c[9].w;
    }
    return combined * gates.x * scale;
}

fn noise(seed: f32) -> f32 {
    let k = vec4f(81.2394867, 17.3480244, 37.3498383, 59.3948402);
    var n = vec4f(seed);
    for (var i = 0; i < 8; i++) { n[i % 4] = fract(dot(n, k)); }
    return n.w;
}

fn scroll(uv: vec2f, scale: vec2f, speed: vec2f) -> vec2f {
    return (uv + params.time * speed) * scale;
}

fn emitted(uv: vec2f) -> vec3f {
    let c = params.source[0];
    switch params.program {
        case 2u: {
            let column = vec2f(params.source[1].x, params.time * c.y);
            let flicker = textureSampleLevel(middle, repeat_linear, column, 0.0).r;
            let glow = sample_layer(front, uv);
            return glow.rgb * glow.a * c.x * mix(c.z, c.w, flicker) * saturate(1.0 - params.cues[1].x);
        }
        case 3u, 4u, 6u, 18u: { return layered(uv); }
        case 5u: {
            let control = sample_layer(middle, uv);
            let fire = sample_layer(front, (uv + params.time * c.yz) * c.x);
            let frame = noise(floor(params.time * 10.0) * 0.1 + params.source[1].y);
            return fire.rgb * (6.0 * control.r * control.g * mix(params.source[1].x, c.w, frame));
        }
        case 9u: {
            let f = params.source[1];
            let rate = max(f.z, 0.001);
            let flicker = noise(floor(params.time * rate) / rate + f.w);
            return sample_layer(front, uv).rgb * c.x * mix(f.x, f.y, flicker);
        }
        case 10u: {
            let sheet = params.source[1];
            let grid = max(sheet.yz, vec2f(1.0));
            let frame = floor(params.time * sheet.x) % (grid.x * grid.y);
            let tile = vec2f(frame % grid.x, floor(frame / grid.x));
            let padded = (uv - 0.5) * params.source[2].x + 0.5;
            return sample_layer(front, (tile + padded) / grid).rgb * c.x;
        }
        case 11u: {
            let motion = params.source[1];
            let rotation = params.source[2];
            let coord = layer_uv(uv, c.xy, c.zw, motion.xy, rotation.zw, rotation.xy);
            let layer = sample_layer(front, coord);
            let coverage = saturate(1.0 - params.cues[0].x) * motion.z;
            return layer.rgb * layer.a * motion.w * sqrt(max(coverage * layer.a, 0.0));
        }
        case 12u: {
            let mask = sample_layer(front, uv);
            let orb = sample_layer(middle, scroll(uv, c.zz, c.xy));
            let energy = orb * mask * params.source[1].x;
            return energy.rgb * sqrt(saturate(energy.a));
        }
        case 13u: {
            // Integrate the portal's pulsing core, swirl and body without
            // camera-dependent parallax or its thin, depth-faded fringe.
            let s = params.source;
            let period = select(s[9].w, 1.0, s[9].w == 0.0);
            let pulse = sin((params.time + vec2f(0.0, 1.875)) / period * s[10].x * 6.0);
            let bounds = min(max(pulse, s[9].zz), s[9].yy);
            let zoom = 0.5 + 0.5 * (bounds.x + bounds.y);
            let core = sample_layer(front, (uv - 0.5) * zoom + 0.5) * s[6].z;
            let swirl = sample_layer(middle, uv);
            let body = sample_layer(back, uv);
            let glow = swirl.rgb * clamp(pulse.x + pulse.y, 0.5, 1.25);
            let background = mix(core.rgb * core.a, glow, 1.25 * swirl.a * s[4].z);
            return mix(background, body.rgb, body.a * s[4].y) * s[7].rgb * s[4].w;
        }
        case 14u: {
            let s = params.source;
            let cloud = sample_layer(front, scroll(uv, s[2].zw, s[2].xy)).rg;
            let warped = scroll(uv + (2.0 * cloud - 1.0) * s[3].x, s[4].xy, s[3].yz);
            let arc = sample_layer(middle, warped).rgb * s[4].z;
            let opacity = sample_layer(back, warped).r * s[4].z * s[1].a;
            return arc * s[1].rgb * opacity * c.x;
        }
        case 15u: {
            let s = params.source;
            let p = uv + s[5].xy;
            let glow = sample_layer(front, scroll(p, s[2].zw, s[2].xy)).rgb;
            let coverage = sample_layer(middle, scroll(p, c.xy, c.zw)).r;
            let arc = sample_layer(back, scroll(uv, s[9].xy, s[8].yz)).rgb * s[9].z;
            return (glow + arc) * s[6].rgb * s[6].a * coverage * s[1].x;
        }
        case 16u: {
            return sample_layer(front, scroll(uv, c.xy, c.zw)).rgb * params.source[1].x;
        }
        case 17u: {
            let s = params.source;
            let mask = sample_layer(middle, (uv + s[2].xy) * c.xy).r;
            let p = scroll(uv + s[4].xy, s[1].zw, s[1].xy);
            let glow = sample_layer(front, p).rgb * s[3].rgb;
            return glow * sample_layer(back, p).r * mask * s[3].a * c.z;
        }
        case 19u: {
            let s = params.source;
            let frame = noise(floor(params.time * 10.0) * 0.1 + s[2].w);
            let flicker = mix(s[2].z, s[2].y, frame);
            let heat = sample_layer(front, scroll(uv, c.ww, s[1].xy));
            let ember = sample_layer(middle, scroll(uv, s[2].xx, s[1].zw));
            let glow = heat * ember * sample_layer(back, uv);
            return glow.rgb * glow.a * (6.0 * flicker * flicker * s[3].x);
        }
        case 20u: {
            let s = params.source;
            let cue = params.cues[3];
            let delta = sample_layer(back, uv).r - cue.x;
            let reveal = smoothstep(-0.03, 0.03, delta);
            let edge = 1.0 - smoothstep(-0.06, 0.06, delta);
            let tint = mix(c.yzw, s[1].rgb, cue.y);
            let pulse = 0.5 + 0.5 * sin(params.time * s[4].x);
            let diffuse = sample_layer(middle, uv).rgb * sample_layer(front, uv).rgb;
            return (diffuse * mix(1.0, s[3].w, pulse) + edge * tint) * reveal * c.x;
        }
        case 21u: {
            // The warp redistributes a small area of the tile. Integrate its
            // diffuse and moving sparkle contributions in unwarped UV space.
            let cue = params.cues[0];
            let glow = sample_layer(front, uv);
            var color = glow.rgb;
            if cue.x > 0.0 {
                let s = params.source;
                let diffuse = sample_layer(middle, uv).rgb;
                let luma = dot(diffuse, vec3f(0.3, 0.59, 0.11));
                let sparkle = sample_layer(back, scroll(uv, s[1].zz, s[1].xy));
                let highlight = mix(vec3f(luma * luma * s[2].y), sparkle.rgb,
                                    uv.y * uv.y * uv.y * sparkle.a);
                color = mix(diffuse, highlight, cue.x);
            }
            return color * glow.a * c.z * cue.y;
        }
        case 22u: { return sample_layer(front, uv).rgb * c.x; }
        default: {
            if params.program == 8u && params.cues[0].z < c.w { return vec3f(0); }
            var glow = sample_layer(front, uv);
            if params.program == 7u { glow *= params.cues[3]; }
            return glow.rgb * c.x * select(1.0, glow.a, params.program != 0u);
        }
    }
}

var<workgroup> samples: array<vec3f, 64>;
@compute @workgroup_size(8, 8)
fn integrate(@builtin(local_invocation_id) id: vec3u, @builtin(local_invocation_index) i: u32) {
    let gamma = clamp(emitted((vec2f(id.xy) + 0.5) / 8.0), vec3f(0.0), vec3f(16.0));
    samples[i] = gamma * gamma;
    for (var stride = 32u; stride > 0u; stride >>= 1u) {
        workgroupBarrier();
        if i < stride { samples[i] += samples[i + stride]; }
    }
    if i == 0u {
        let pixel = vec2u(params.slot % 256u, params.slot / 256u);
        textureStore(radiance, pixel, vec4f(samples[0] / 64.0, 1.0));
    }
}
