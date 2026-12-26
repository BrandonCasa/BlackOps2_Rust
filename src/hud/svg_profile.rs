// Keep the authored 720p HUD sharp up to 4K, including very small equipment
// icons. Reticle masks and HUD colors require linear UNORM and straight alpha.
pub(super) fn scale(width: f32, height: f32) -> f32 {
    let edge = width.max(height);
    (edge * 4.).clamp(128., 4096.) / edge
}

pub(super) fn sidecar(width: f32, height: f32) -> String {
    let scale = scale(width, height);
    format!("scale = {scale:?}\nsrgb = false\nmipmaps = true\npremultiplied_alpha = false\n")
}
