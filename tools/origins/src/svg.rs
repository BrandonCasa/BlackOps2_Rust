//! Stage Renzora SVG raster settings beside the exported HUD images.
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};

#[path = "../../../src/hud/svg_profile.rs"]
mod profile;

fn settings(svg: &str) -> Result<String> {
    let document = roxmltree::Document::parse(svg)?;
    let root = document.root_element();
    let dimension = |name| -> Result<f32> {
        let value = root
            .attribute(name)
            .with_context(|| format!("missing {name}"))?;
        let pixels = value.trim_end_matches("px").parse::<f32>()?;
        ensure!(pixels.is_finite() && pixels > 0., "invalid {name}");
        Ok(pixels)
    };
    Ok(profile::sidecar(dimension("width")?, dimension("height")?))
}

pub(super) fn stage(authored: &Path, dest: &Path) -> Result<()> {
    // The local project can have its own artwork and import settings.
    for entry in fs::read_dir(authored)? {
        let entry = entry?;
        let svg = entry.path();
        if svg.extension().is_none_or(|ext| ext != "svg") {
            continue;
        }
        stage_file(&svg, &dest.join(entry.file_name()))?;
    }
    Ok(())
}

pub(super) fn stage_file(svg: &Path, dest: &Path) -> Result<()> {
    let sidecar = dest.with_extension("svg.toml");
    let settings = settings(&fs::read_to_string(svg)?)
        .with_context(|| format!("reading HUD dimensions from {}", svg.display()))?;
    if fs::read_to_string(&sidecar).ok().as_ref() != Some(&settings) {
        super::files::replace(&sidecar, settings.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_settings_keep_small_icons_legible_and_limit_large_textures() {
        for (edge, scale) in [(8, 16.), (16, 8.), (32, 4.), (1024, 4.), (2048, 2.)] {
            let svg = format!(r#"<svg width="8" height="{edge}px"/>"#);
            let value = settings(&svg).unwrap().parse::<toml::Table>().unwrap();
            assert_eq!(value["scale"].as_float(), Some(scale));
            assert_eq!(value["mipmaps"].as_bool(), Some(true));
            assert_eq!(value["srgb"].as_bool(), Some(false));
            assert_eq!(value["premultiplied_alpha"].as_bool(), Some(false));
        }
    }

    #[test]
    fn all_authored_hud_images_have_dimensions() {
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gameplay/origins/ui");
        let mut count = 0;
        for entry in fs::read_dir(ui).unwrap() {
            let svg = entry.unwrap().path();
            if svg.extension().is_some_and(|ext| ext == "svg") {
                settings(&fs::read_to_string(&svg).unwrap())
                    .unwrap_or_else(|e| panic!("{}: {e}", svg.display()));
                count += 1;
            }
        }
        assert!(count > 0);
    }
}
