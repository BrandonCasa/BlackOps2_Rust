// Shared by the native raster lights and the ray-query compute pass.
// T6 irradiance already includes the Lambert 1/pi, so omit it from D too.
fn direct_specular(n: vec3f, v: vec3f, l: vec3f, roughness: f32, f0: vec3f) -> vec3f {
    let nl = saturate(dot(n, l));
    let nv = saturate(dot(n, v));
    if nl <= 0.0 || nv <= 0.0 { return vec3f(0.0); }

    let h = normalize(v + l);
    let nh = saturate(dot(n, h));
    let grazing = 1.0 - saturate(dot(v, h));
    let square = grazing * grazing;
    let fresnel = mix(f0, vec3f(1.0), square * square * grazing);

    // GGX with height-correlated Smith masking. Bound the light footprint
    // for mirror finishes and keep the denominator positive at grazing angles.
    let alpha = max(roughness * roughness, 0.02);
    let a2 = alpha * alpha;
    let d = fma(nh * nh, a2 - 1.0, 1.0);
    let projected = sqrt(a2 + (1.0 - a2) * vec2f(nl * nl, nv * nv));
    let visibility = 0.5 / max(dot(projected, vec2f(nv, nl)), 1e-5);
    return fresnel * (a2 * visibility / (d * d));
}
