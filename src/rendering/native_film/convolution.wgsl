// Padded 2D lens convolution. Two complex FFTs carry four real planes:
// red + i green, blue + i luminance. Every row transform writes a transpose
// so column transforms have contiguous access as well.
struct Controls {
    thresholds: vec4f, input_scale: vec4f, input_bias: vec4f,
    gamma: vec4f, output_scale: vec4f, output_bias: vec4f,
    rgb_high: vec4f, rgb_low: vec4f, y_high: vec4f, y_low: vec4f,
    grid: vec4u, // active width/height, power-of-two padded width/height
}
@group(0) @binding(0) var<uniform> lens: Controls;
@group(0) @binding(1) var highlights: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> src: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> dst: array<vec4f>;
@group(0) @binding(4) var<storage, read> kernels: array<vec4f>;
@group(0) @binding(5) var output_image: texture_storage_2d<rgba16float, write>;

const LANES = 128u;
var<workgroup> line: array<vec4f,1024>;

// An even point spread function has a real Fourier transform. The tight
// scattering core and diffuse skirt have independent chromatic gains. Soft
// six-blade diffraction is strongest outside the core and tapers to zero.
fn aperture(q: vec2u) -> vec4f {
    let extent = lens.grid.zw;
    let p = vec2f(min(q, extent - q));
    let radius = f32(max(1u, lens.grid.y / 6u));
    let r2 = dot(p, p) / (radius * radius);
    if r2 >= 1.0 { return vec4f(0.0); }
    let c = p.x * inverseSqrt(max(dot(p,p), 1.0));
    let triple = c * (4.0 * c * c - 3.0);
    let blades = pow(saturate(triple * triple), 6.0);
    let window = 1.0 - smoothstep(0.48, 1.0, r2);
    let tight = pow(1.0 + 300.0 * r2, -1.90);
    let wide = pow(1.0 + 23.0 * r2, -1.55);
    let diffraction = smoothstep(0.002, 0.047, r2) * blades;
    return vec4f(tight, 0.0, wide * (1.0 + 0.32 * diffraction), 0.0) * window;
}

fn reversed(k: u32, n: u32) -> u32 {
    return reverseBits(k) >> (32u - firstLeadingBit(n));
}

fn fft(lane: u32, n: u32, sign: f32) {
    workgroupBarrier();
    for (var span = 1u; span < n; span *= 2u) {
        for (var pair = lane; pair < n / 2u; pair += LANES) {
            let j = pair & (span - 1u);
            let a = (pair - j) * 2u + j;
            let b = a + span;
            let angle = sign * 3.14159265359 * f32(j) / f32(span);
            let even = line[a];
            let odd = line[b];
            let rotated = odd * cos(angle) + odd.yxwz * (sin(angle) * vec4f(-1, 1, -1, 1));
            line[a] = even + rotated;
            line[b] = even - rotated;
        }
        workgroupBarrier();
    }
}

fn transpose(lane: u32, row: u32, size: vec2u) {
    for (var x = lane; x < size.x; x += LANES) {
        dst[x * size.y + row] = line[x];
    }
}

@compute @workgroup_size(128)
fn kernel_rows(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3u) {
    let size = lens.grid.zw;
    for (var x = lane; x < size.x; x += LANES) {
        line[reversed(x, size.x)] = aperture(vec2u(x, group.x));
    }
    fft(lane, size.x, -1.0);
    transpose(lane, group.x, size);
}

@compute @workgroup_size(128)
fn image_rows(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3u) {
    let size = lens.grid.zw;
    for (var x = lane; x < size.x; x += LANES) {
        let p = vec2u(x, group.x);
        var v = vec4f(0.0);
        if all(p < lens.grid.xy) { v = textureLoad(highlights, p, 0); }
        line[reversed(x, size.x)] = v;
    }
    fft(lane, size.x, -1.0);
    transpose(lane, group.x, size);
}

@compute @workgroup_size(128)
fn columns(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3u) {
    let size = lens.grid.wz;
    for (var y = lane; y < size.x; y += LANES) {
        line[reversed(y, size.x)] = src[group.x * size.x + y];
    }
    fft(lane, size.x, -1.0);
    transpose(lane, group.x, size);
}

fn scatter(p: vec2u) -> vec4f {
    let size = lens.grid.zw;
    let k = p.y * size.x + p.x;
    // Normalize both kernels by their DC gain. The optical response remains
    // stable at different aspect ratios, independent of the transform size.
    let gain = kernels[k].xz / kernels[0].xz;
    let rgb = lens.rgb_high.rgb * gain.x + lens.rgb_low.rgb * gain.y;
    let luma = lens.y_high.rgb * gain.x + lens.y_low.rgb * gain.y;
    let opposite = (size - p) & (size - 1u);
    let a = src[k];
    let b = src[opposite.y * size.x + opposite.x] * vec4f(1, -1, 1, -1);
    let rb = (a + b) * 0.5;
    let gy = (a - b).yxwz * vec4f(0.5, -0.5, 0.5, -0.5);
    let red = rb.xy * rgb.r + gy.zw * luma.r;
    let green = gy.xy * rgb.g + gy.zw * luma.g;
    let blue = rb.zw * rgb.b + gy.zw * luma.b;
    return vec4f(red + vec2f(-green.y, green.x), blue);
}

@compute @workgroup_size(128)
fn convolve(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3u) {
    let size = lens.grid.wz;
    for (var y = lane; y < size.x; y += LANES) {
        line[reversed(y, size.x)] = scatter(vec2u(group.x, y));
    }
    fft(lane, size.x, 1.0);
    transpose(lane, group.x, size);
}

@compute @workgroup_size(128)
fn resolve(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3u) {
    let size = lens.grid.zw;
    for (var x = lane; x < size.x; x += LANES) {
        line[reversed(x, size.x)] = src[group.x * size.x + x];
    }
    fft(lane, size.x, 1.0);
    let scale = 1.0 / f32(size.x * size.y);
    for (var x = lane; x < lens.grid.x; x += LANES) {
        textureStore(output_image, vec2u(x, group.x), vec4f(line[x].rgb * scale, 1.0));
    }
}
