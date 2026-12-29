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
