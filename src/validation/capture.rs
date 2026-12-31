//! Publish the screenshot before acknowledging the capture command.
use super::{Command, CommandKey, Controller, Phase};
use bevy::{
    diagnostic::FrameCount,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use serde_json::json;
use std::path::{Path, PathBuf};

pub(super) const FRAMES: usize = 4;

/// The capture receipt stays pending until all four images are published.
/// Keep the original command and frame identities across asynchronous readback.
#[derive(Resource)]
pub(super) struct Burst {
    key: CommandKey,
    trigger: CommandKey,
    paths: [PathBuf; FRAMES],
    next: usize,
}

pub(super) fn armed_for(world: &World, key: CommandKey) -> bool {
    let controller = world.resource::<Controller>();
    world.get_resource::<Burst>().is_some_and(|burst| {
        burst.trigger == key
            && burst.next == 0
            && controller.inspecting_frame()
            && controller
                .receipts
                .get(&burst.key)
                .is_some_and(|receipt| receipt.phase == Phase::Accepted)
    })
}

pub(super) fn request(
    world: &mut World,
    key: CommandKey,
    name: &str,
    after_command: Option<u64>,
) -> Result<(), String> {
    let c = world.resource::<Controller>();
    if let Some(id) = after_command {
        let trigger = (key.0, id);
        if !c.inspecting_frame()
            || key.1.checked_add(1) != Some(id)
            || c.receipts
                .get(&trigger)
                .is_some_and(|r| r.phase != Phase::Accepted)
        {
            return Err("A paused inspection must arm the next command before it executes".into());
        }
        let paths = std::array::from_fn(|i| c.report.join(format!("{name}-{i:02}.png")));
        if paths.iter().any(|path| path.exists()) {
            return Err("Capture path already exists".into());
        }
        let empty = [None::<u32>; FRAMES];
        world
            .resource_mut::<Controller>()
            .receipts
            .get_mut(&key)
            .unwrap()
            .after = json!({"after_command":id, "frames":empty});
        world.insert_resource(Burst {
            key,
            trigger,
            paths,
            next: 0,
        });
        return Ok(());
    }
    let path = c.report.join(format!("{name}.png"));
    if path.exists() {
        return Err("Capture path already exists".into());
    }
    if std::env::var_os("ORIGINS_VALIDATOR_CAPTURE_DEPTH").is_some()
        && world.resource::<Controller>().inspecting_frame()
    {
        capture_depth(world, &path)?;
    }
    screenshot(world, key, path, None);
    Ok(())
}

/// Last runs after fixed-step completion and FrameCount's increment. The next
/// ExtractSchedule picks up both this screenshot and this exact FrameCount.
/// A later BRP poll or a late GPU completion cannot select a different frame.
pub(super) fn next_frame(world: &mut World) {
    let mut burst = world.remove_resource::<Burst>().unwrap();
    let c = world.resource::<Controller>();
    if !c
        .receipts
        .get(&burst.key)
        .is_some_and(|receipt| receipt.phase == Phase::Accepted)
    {
        return;
    }
    // BRP may accept a request after First's control system. Wait for its
    // execution in the next update before selecting the first image.
    let Some(trigger) = c
        .receipts
        .get(&burst.trigger)
        .filter(|r| r.phase != Phase::Accepted)
    else {
        world.insert_resource(burst);
        return;
    };
    let transition = match &trigger.request.action {
        Command::Step => true,
        Command::Range {
            targets,
            close: false,
        } => targets.is_empty(),
        _ => false,
    };
    if !transition
        || trigger.phase != Phase::Executed
        || !c.inspecting_frame()
        || trigger.executed_tick != Some(c.tick)
    {
        let mut c = world.resource_mut::<Controller>();
        let receipt = c.receipts.get_mut(&burst.key).unwrap();
        receipt.phase = Phase::Failed;
        receipt.error =
            Some("Expected one paused step or target retirement at a fixed tick".into());
        return;
    }
    let stamp = (burst.next, world.resource::<FrameCount>().0, c.tick);
    screenshot(
        world,
        burst.key,
        std::mem::take(&mut burst.paths[burst.next]),
        Some(stamp),
    );
    burst.next += 1;
    if burst.next < FRAMES {
        world.insert_resource(burst);
    }
}

fn screenshot(world: &mut World, key: CommandKey, path: PathBuf, stamp: Option<(usize, u32, u64)>) {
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
                    let mut image = json!({"capture":path,"width":size.x,"height":size.y});
                    if let Some((slot, frame, captured_tick)) = stamp {
                        image["frame"] = json!(frame);
                        image["tick"] = json!(captured_tick);
                        let frames = receipt.after["frames"].as_array_mut().unwrap();
                        frames[slot] = image;
                        if frames.iter().any(serde_json::Value::is_null) {
                            return;
                        }
                    } else {
                        receipt.after = image;
                    }
                    receipt.execute(tick);
                }
                Err(err) => {
                    receipt.phase = Phase::Failed;
                    receipt.error = Some(format!("Capture {}: {err}", path.display()));
                }
            }
        },
    );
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
