use bevy::prelude::*;
#[cfg(not(feature = "renzora"))]
use bevy::{
    asset::{AssetLoader, LoadContext, RenderAssetUsages, io::Reader},
    image::ImageSampler,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
#[cfg(not(feature = "renzora"))]
use resvg::{
    tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform},
    usvg,
};
#[cfg(not(feature = "renzora"))]
use std::io::{Error, ErrorKind};

#[cfg(not(feature = "renzora"))]
#[derive(Default, TypePath)]
pub(super) struct SvgLoader;

#[cfg(not(feature = "renzora"))]
impl AssetLoader for SvgLoader {
    type Asset = Image;
    type Settings = ();
    type Error = Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Image, Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        render(&bytes)
    }

    fn extensions(&self) -> &[&str] {
        &["svg"]
    }
}

#[cfg(not(feature = "renzora"))]
fn render(bytes: &[u8]) -> Result<Image, Error> {
    let tree = usvg::Tree::from_data(
        bytes,
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )
    .map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    let size = tree.size();
    // Supply enough detail for the 720p canvas at 4K, including tiny equipment
    // icons. The shared 512 × 1024 font atlas tops out at 2048 × 4096.
    let edge = size.width().max(size.height());
    let scale = (edge * 4.).clamp(128., 4096.) / edge;
    let width = (size.width() * scale).round() as u32;
    let height = (size.height() * scale).round() as u32;
    let mut pixels = Pixmap::new(width, height)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "invalid SVG dimensions"))?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );

    // Filter premultiplied pixels before converting each level to Bevy UI's
    // straight alpha. The source HUD colors and reticle masks use linear UNORM.
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    let mut data = Vec::with_capacity(width as usize * height as usize * 16 / 3);
    loop {
        append_straight_rgba(&mut data, &pixels);
        let (w, h) = (pixels.width(), pixels.height());
        if w.min(h) <= 8 {
            break;
        }
        let mut next = Pixmap::new(w / 2, h / 2).unwrap();
        next.draw_pixmap(
            0,
            0,
            pixels.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..default()
            },
            Transform::from_scale(
                next.width() as f32 / w as f32,
                next.height() as f32 / h as f32,
            ),
            None,
        );
        pixels = next;
        image.texture_descriptor.mip_level_count += 1;
    }
    image.data = Some(data);
    image.sampler = ImageSampler::linear();
    Ok(image)
}

// Mip generation still needs the premultiplied source. Copy RGBA once
// and only divide at translucent pixels. Tiny-skia uses f64 and rounds
// half up, which matters at sprite and font edges.
#[cfg(not(feature = "renzora"))]
fn append_straight_rgba(data: &mut Vec<u8>, pixels: &Pixmap) {
    let start = data.len();
    data.extend_from_slice(pixels.data());
    for pixel in data[start..].as_chunks_mut::<4>().0 {
        if !matches!(pixel[3], 0 | 255) {
            let alpha = f64::from(pixel[3]) / 255.;
            for channel in &mut pixel[..3] {
                *channel = (f64::from(*channel) / alpha + 0.5) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, fs, path::Path};

    #[cfg(not(feature = "renzora"))]
    #[test]
    fn every_premultiplied_channel_matches_the_rasterizer() {
        use resvg::tiny_skia::PremultipliedColorU8;
        let mut pixels = Pixmap::new(256, 256).unwrap();
        for (index, pixel) in pixels.pixels_mut().iter_mut().enumerate() {
            let alpha = (index / 256) as u8;
            let value = (index as u8).min(alpha);
            *pixel = PremultipliedColorU8::from_rgba(value, alpha - value, alpha, alpha).unwrap();
        }
        let mut data = vec![11, 22, 33, 44];
        append_straight_rgba(&mut data, &pixels);
        assert_eq!(&data[..4], [11, 22, 33, 44]);
        assert_eq!(data.len(), 4 + pixels.data().len());
        for (pixel, rgba) in pixels.pixels().iter().zip(data[4..].as_chunks::<4>().0) {
            let c = pixel.demultiply();
            assert_eq!(*rgba, [c.red(), c.green(), c.blue(), c.alpha()]);
        }
    }

    #[cfg(not(feature = "renzora"))]
    #[test]
    fn standalone_hud_registers_svg_as_an_image_loader() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        crate::hud::native::install(&mut app);
        let server = app.world().resource::<AssetServer>();
        let loader = bevy::tasks::block_on(server.get_asset_loader_with_extension("svg")).unwrap();
        assert_eq!(loader.asset_type_id(), std::any::TypeId::of::<Image>());
    }

    #[cfg(feature = "renzora")]
    fn render(bytes: &[u8]) -> Result<Image, String> {
        use renzora_svg::{SvgRasterSettings, fonts::base_database, raster};

        let svg = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        let images = raster::FetchedImages::new();
        let tree = raster::parse(svg, &images, base_database()).map_err(|e| e.to_string())?;
        let size = tree.size();
        let sidecar = crate::hud::svg_profile::sidecar(size.width(), size.height());
        let settings = SvgRasterSettings::from_toml(&sidecar)?;
        raster::rasterize(svg, &images, base_database(), &settings, &default())
            .map_err(|e| e.to_string())
    }

    #[test]
    fn multiplayer_ui_renders_as_local_vector_images() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("gameplay/multiplayer/ui");
        for name in [
            "ammo",
            "arrow",
            "board_footer",
            "board_header",
            "board_row",
            "damage",
            "digits",
            "hit",
            "locked",
            "player",
            "point",
            "point_empty",
            "radar",
            "rank",
            "reticle",
            "score",
            "selection",
            "streak",
            "target",
            "waypoint",
        ] {
            let path = root.join(format!("{name}.svg"));
            let svg = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            assert!(!svg.contains("<image") && !svg.contains("<text"), "{name}");
            let image = render(svg.as_bytes()).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            let size = image.size();
            let pixels = image.data.unwrap();
            let base = &pixels[..(size.x * size.y * 4) as usize];
            let coverage = base.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
            assert!(coverage > 0 && coverage < base.len() / 4, "{name}");
            assert!(image.texture_descriptor.mip_level_count > 1, "{name}");
        }
    }

    #[test]
    fn authored_ui_renders_and_matches_catalogs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("gameplay/origins");
        let mut paths = BTreeSet::from([root.join("ui/mtl_t6_attach_rfo_reticle.svg")]);
        use crate::test_support::{ARSENAL, GAME};
        for entry in GAME.content.ui_assets.iter().chain(&ARSENAL.ui_assets) {
            let path = entry.path.as_str();
            match entry.id.0.as_str() {
                "ui.hud_homing_beacon" => assert_eq!(path, "ui/hud_homing_beacon.svg"),
                "ui.menu_zm_map_tomb" | "ui.loadscreen_zombie_le_tombeau" => {
                    assert!(path.ends_with(".ktx2"))
                }
                _ => {}
            }
            if path.ends_with(".svg") {
                paths.insert(root.join(path));
            }
        }
        for entry in fs::read_dir(root.join("ui")).unwrap() {
            let file = entry.unwrap().path();
            if file.extension().is_some_and(|ext| ext == "svg") {
                assert!(paths.contains(&file), "unused {file:?}");
            }
        }
        for path in paths {
            let svg = fs::read_to_string(&path).unwrap();
            assert!(
                !svg.contains("<image") && !svg.contains("<text"),
                "{path:?}"
            );
            let image = render(svg.as_bytes()).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            assert_eq!(
                image.texture_descriptor.format,
                bevy::render::render_resource::TextureFormat::Rgba8Unorm,
                "{path:?}"
            );
            let data = image.data.unwrap();
            let (w, h) = (
                image.texture_descriptor.size.width,
                image.texture_descriptor.size.height,
            );
            let bytes: u32 = (0..image.texture_descriptor.mip_level_count)
                .map(|level| 4 * (w >> level).max(1) * (h >> level).max(1))
                .sum();
            assert_eq!(data.len(), bytes as usize, "{path:?}");
            let base = &data[..(4 * w * h) as usize];
            assert!(
                base.as_chunks::<4>().0.iter().any(|p| p[3] != 0),
                "empty {path:?}"
            );
            // The reticle stores two additive masks. All other HUD sprites
            // must let the world show through around the artwork.
            if !path.ends_with("mtl_t6_attach_rfo_reticle.svg") {
                assert!(
                    base.as_chunks::<4>().0.iter().any(|p| p[3] == 0),
                    "opaque background on {path:?}"
                );
            }
        }
    }

    #[test]
    fn coverage_is_converted_to_straight_alpha_at_every_level() {
        let image = render(br#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="32" height="16" fill="red" opacity=".5"/></svg>"#).unwrap();
        assert_eq!(image.size(), UVec2::new(128, 64));
        assert!(image.texture_descriptor.mip_level_count > 1);
        assert!(
            image
                .data
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0..3] == [255, 0, 0] && (127..=128).contains(&p[3]))
        );
    }
}
