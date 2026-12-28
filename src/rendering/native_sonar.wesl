import package::rendering::native_world::{NativeWorldScene, native_world_unpack_direction, unit_direction, scene_fog};

struct NativeSonarDraw {
    world_rows: array<vec4<f32>, 4>,
    script7: vec4<f32>,
    weapon0: vec4<f32>,
    material: vec4<f32>,
}

@group(0) @binding(0) var<uniform> scene: NativeWorldScene;
@group(1) @binding(0) var<uniform> draw: NativeSonarDraw;
@group(2) @binding(0) var thermal_map: texture_2d<f32>;
@group(2) @binding(1) var thermal_sampler: sampler;
@group(2) @binding(2) var detail_map: texture_2d<f32>;
@group(2) @binding(3) var detail_sampler: sampler;
@group(2) @binding(4) var palette: texture_2d<f32>;
@group(2) @binding(5) var palette_sampler: sampler;

struct Input {
    @location(0) position: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) normal: vec4<f32>,
}

struct Thermal {
    @builtin(position) position: vec4<f32>,
    @location(0) relative: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct Overlay {
    @builtin(position) position: vec4<f32>,
    @location(0) fog: vec4<f32>,
}

fn transform(point: vec4<f32>, rows: array<vec4<f32>, 4>) -> vec4<f32> {
    return vec4<f32>(dot(point, rows[0]), dot(point, rows[1]), dot(point, rows[2]), dot(point, rows[3]));
}

fn world_normal(packed: vec3<f32>) -> vec3<f32> {
    let local = vec4<f32>(native_world_unpack_direction(packed), 0.0);
    return unit_direction(transform(local, draw.world_rows).xyz);
}

@vertex fn overlay_vertex(input: Input) -> Overlay {
    let world = transform(vec4<f32>(input.position.xyz, 1.0), draw.world_rows);
    let shell = world.xyz + world_normal(input.normal.xyz) * draw.material.x;
    let clip = transform(vec4<f32>(shell, 1.0), scene.view_projection_rows);
    return Overlay(clip, scene_fog(shell, scene));
}

@fragment fn overlay(input: Overlay) -> @location(0) vec4<f32> {
    return vec4<f32>(mix(draw.script7.rgb * draw.script7.rgb, input.fog.rgb, input.fog.a), draw.script7.a);
}

@vertex fn vertex(input: Input) -> Thermal {
    let world = transform(vec4<f32>(input.position.xyz, 1.0), draw.world_rows);
    let clip = transform(world, scene.view_projection_rows);
    return Thermal(clip, world.xyz, world_normal(input.normal.xyz), input.uv);
}

@fragment fn solid() -> @location(0) vec4<f32> {
    return vec4<f32>(draw.material.rgb * draw.material.rgb, draw.weapon0.x);
}

fn temperature(input: Thermal, character: bool) -> vec4<f32> {
    let detail = textureSample(detail_map, detail_sampler, input.uv).r;
    let base = textureSample(thermal_map, thermal_sampler, input.uv).r;
    let heat = base + (4.015748 * detail - 2.015748) * draw.material.y;
    let facing = saturate(dot(unit_direction(input.normal), unit_direction(-input.relative)));
    let rim = 0.5 * (1.0 - smoothstep(0.0, select(0.6464, 0.5, character), facing));
    var uv = vec2<f32>(saturate(heat - rim), 0.5);
    if character {
        // Character palettes run diagonally and pulse with the original scan.
        let pulse = 0.09 * (1.0 + sin(scene.game_time.w * 2.99382));
        uv = vec2<f32>(saturate(smoothstep(pulse, 1.0, heat) - rim));
    }
    let color = textureSample(palette, palette_sampler, uv).rgb;
    return vec4<f32>(color * (abs(draw.material.x) * sqrt(max(scene.hdr_control0.x, 0.0))), draw.weapon0.x);
}

@fragment fn thermal(input: Thermal) -> @location(0) vec4<f32> {
    return temperature(input, false);
}

@fragment fn character(input: Thermal) -> @location(0) vec4<f32> {
    return temperature(input, true);
}
