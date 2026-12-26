//! Alpha8's profiler and Live Link both capture the game as a single RGB8 PNG.
use anyhow::{Context, Result, ensure};
use std::{fs, io::Cursor, path::Path};

// Renzora can exit successfully with a stalled loading screen. Require a
// gameplay transition, a recorded frame and a visible final image.
pub fn verify_session(dir: &Path) -> Result<()> {
    ensure!(
        fs::read_to_string(dir.join("runtime.log"))?.contains("Origins entered gameplay"),
        "Origins did not reach gameplay. See {}",
        dir.join("runtime.log").display()
    );
    let run: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("run.json"))?)?;
    ensure!(
        run["editor"] == false && run["steps"][0]["frames"].as_u64().is_some_and(|n| n > 0),
        "profiler recorded no game frames in {}",
        dir.display()
    );
    let frame = inspect(&fs::read(dir.join("end.png"))?)?;
    ensure!(
        frame.visible(),
        "no visible gameplay in {}: {frame:?}",
        dir.display()
    );
    Ok(())
}

#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub p10: u8,
    pub p50: u8,
    pub p90: u8,
    pub lit_tiles: usize,
}

impl Frame {
    pub fn visible(&self) -> bool {
        // The bunker is dim. Require some midtones and contrast in the world
        // image, with light spread beyond the crosshair or a single popup.
        self.p50 >= 8 && self.p90 >= 32 && self.p90 - self.p10 >= 16 && self.lit_tiles >= 4
    }
}

pub fn inspect(png: &[u8]) -> Result<Frame> {
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info()?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    ensure!(
        info.color_type == png::ColorType::Rgb
            && info.bit_depth == png::BitDepth::Eight
            && info.animation_control.is_none(),
        "expected a static RGB8 game PNG"
    );
    ensure!(
        width >= 80 && height >= 80,
        "tiny game target {width}x{height}"
    );
    let size = reader
        .output_buffer_size()
        .filter(|&n| n <= 32 * 1024 * 1024) // 4K RGB8 takes about 24 MiB.
        .context("oversized game image")?;
    let mut rgb = vec![0; size];
    reader.next_frame(&mut rgb)?;
    reader.finish()?;

    // Sample the interior at fixed relative positions. The corners carry the
    // round and ammo counters even when the 3D pass failed entirely.
    let mut samples = [0u8; 60 * 40];
    let mut lit = [0; 16];
    for row in 0..40 {
        for col in 0..60 {
            let x = width as usize * (10 + col) / 80;
            let y = height as usize * (25 + 3 * row) / 200;
            let offset = 3 * (y * width as usize + x);
            let pixel = &rgb[offset..offset + 3];
            let luma =
                ((54 * u32::from(pixel[0]) + 183 * u32::from(pixel[1]) + 19 * u32::from(pixel[2]))
                    >> 8) as u8;
            samples[row * 60 + col] = luma;
            if luma >= 32 {
                lit[row / 10 * 4 + col / 15] += 1;
            }
        }
    }
    samples.sort_unstable();
    Ok(Frame {
        width,
        height,
        p10: samples[240],
        p50: samples[1200],
        p90: samples[2160],
        lit_tiles: lit.iter().filter(|&&n| n >= 15).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(luma: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        let mut rgb = Vec::new();
        for y in 0..100 {
            for x in 0..160 {
                rgb.extend([luma(x, y); 3]);
            }
        }
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, 160, 100);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgb)
            .unwrap();
        data
    }

    #[test]
    fn smoke_requires_gameplay_and_a_complete_visible_capture() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let report = dir.join("run.json");
        let capture = dir.join("end.png");
        let log = dir.join("runtime.log");
        fs::write(&report, r#"{"editor":false,"steps":[{"frames":237}]}"#)?;
        fs::write(&capture, image(|x, _| (x / 2) as u8))?;
        fs::write(&log, "Origins runtime loading")?;
        assert!(verify_session(dir).is_err());
        fs::write(&log, "Origins entered gameplay")?;
        verify_session(dir)?;
        fs::write(&report, r#"{"editor":false,"steps":[{"frames":0}]}"#)?;
        assert!(verify_session(dir).is_err());
        fs::write(&report, r#"{"editor":false,"steps":[{"frames":237}]}"#)?;
        fs::write(&capture, [1])?;
        assert!(verify_session(dir).is_err());
        fs::write(&capture, image(|_, _| 0))?;
        assert!(verify_session(dir).is_err());
        Ok(())
    }

    #[test]
    fn distinguishes_world_detail_from_a_flat_clear_or_a_hud_over_black() {
        let lit = image(|x, _| (x / 2) as u8);
        assert!(inspect(&lit).unwrap().visible());
        assert!(inspect(&lit[..lit.len() / 2]).is_err());
        for bad in [
            image(|_, _| 0),
            image(|x, _| (x / 8) as u8),
            image(|_, _| 120),
            image(|x, y| if y >= 80 || x < 10 { 255 } else { 0 }),
        ] {
            assert!(!inspect(&bad).unwrap().visible());
        }
    }
}
