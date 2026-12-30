//! Publish the screenshot before acknowledging the capture command.
use super::{CommandKey, Controller, Phase};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use std::path::Path;

pub(super) fn request(world: &mut World, key: CommandKey, name: &str) -> Result<(), String> {
    let path = world
        .resource::<Controller>()
        .report
        .join(format!("{name}.png"));
    if path.exists() {
        return Err("Capture path already exists".into());
    }
    if std::env::var_os("ORIGINS_VALIDATOR_CAPTURE_DEPTH").is_some()
        && world.resource::<Controller>().inspecting_frame()
    {
        capture_depth(world, &path)?;
    }
    world.spawn(Screenshot::primary_window()).observe(
        move |event: On<ScreenshotCaptured>, mut controller: ResMut<Controller>| {
            let tick = controller.tick;
            let Some(receipt) = controller.receipts.get_mut(&key) else {
                return;
            };
            if receipt.phase != Phase::Accepted {
                return; // Aborted, or another session started during readback.
            }
            match write_png(&path, &event.image) {
                Ok(()) => {
                    let size = event.image.size();
                    receipt.after =
                        serde_json::json!({"capture":path,"width":size.x,"height":size.y});
                    receipt.execute(tick);
                }
                Err(err) => {
                    receipt.phase = Phase::Failed;
                    receipt.error = Some(format!("Capture {}: {err}", path.display()));
                }
            }
        },
    );
    Ok(())
}

/// Optional diagnostic for a frozen pose. Hardware rows can be padded to 256
/// bytes. Publish only the active R32Float texels, retaining reversed Z.
fn capture_depth(world: &mut World, path: &Path) -> Result<(), String> {
    use bevy::render::gpu_readback::{Readback, ReadbackComplete};
    use std::io::Write;
    let view = world
        .query::<&crate::rendering::native_effect::NativeEffectView>()
        .single(world)
        .map_err(|_| "Missing resolved gameplay depth")?;
    let size = view.render_target_size.truncate().truncate().as_uvec2();
    let path = path.with_extension("depth.f32");
    let image = view.float_z.clone();
    world.spawn(Readback::texture(image)).observe(
        move |event: On<ReadbackComplete>, mut commands: Commands| {
            commands.entity(event.entity).despawn();
            let save = || -> std::io::Result<()> {
                let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
                let stride = event.data.len() / size.y as usize;
                if stride < size.x as usize * 4 || stride * size.y as usize != event.data.len() {
                    return Err(std::io::Error::other(
                        "Unexpected depth readback dimensions",
                    ));
                }
                for line in event.data.chunks_exact(stride) {
                    file.write_all(&line[..size.x as usize * 4])?;
                }
                file.persist_noclobber(&path)?;
                Ok(())
            };
            if let Err(err) = save() {
                warn!("Depth capture {}: {err}", path.display());
            }
        },
    );
    Ok(())
}

fn write_png(path: &Path, image: &Image) -> Result<(), Box<dyn std::error::Error>> {
    // The report directory is fixed for this run. Publish the complete PNG
    // without replacing a file created while the GPU was reading the frame.
    let staged = tempfile::Builder::new()
        .suffix(".png")
        .tempfile_in(path.parent().unwrap())?
        .into_temp_path();
    // The window alpha channel can hold brightness data.
    image
        .clone()
        .try_into_dynamic()?
        .into_rgb8()
        .save(&staged)?;
    staged.persist_noclobber(path)?;
    Ok(())
}
