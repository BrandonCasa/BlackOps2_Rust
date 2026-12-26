//! The editor reuses one native camera across viewport slots and scene tabs.
//! A new focus can have exactly the same resolution as the previous one.

use super::{
    GameCamera,
    display::PreparedDisplay,
    dlss::{DlssInputs, RayReconstruction},
    frame::{NativeRenderView, NativeSceneImage, maintain_float_z},
    hybrid::{self, HybridOutput},
    native_effect::NativeEffectView,
    native_water::NativeWaterView,
    world::EditedPlacement,
};
use crate::upscale::{
    Dlss, DlssBiasCurrentColor, ViewDlssRayReconstructionTextures,
    neural_rendering::DlssNeuralRendering,
};
use bevy::{
    camera::{CameraUpdateSystems, RenderTarget},
    prelude::*,
    render::{Extract, ExtractSchedule, RenderApp},
    transform::TransformSystems,
};

pub(super) fn install(app: &mut App) {
    app.init_resource::<History>().add_systems(
        PostUpdate,
        watch
            .after(CameraUpdateSystems)
            .after(TransformSystems::Propagate)
            .before(maintain_float_z),
    );
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(ExtractSchedule, extract);
    }
}

#[derive(Clone, Copy)]
struct Shot {
    target: AssetId<Image>,
    size: Option<UVec2>,
    pose: Transform,
    fov: f32,
}

impl Shot {
    fn cut_from(self, previous: Self) -> bool {
        self.target != previous.target
            || self.size != previous.size
            // Treat a jump of five metres, a 45 degree turn or a ten degree
            // lens change in one frame as a cut. Ordinary navigation reprojects.
            || self.pose.translation.distance_squared(previous.pose.translation) >= 25.0
            || self.pose.rotation.dot(previous.pose.rotation).abs() < std::f32::consts::FRAC_PI_8.cos()
            || (self.fov - previous.fov).abs() >= 10.0_f32.to_radians()
    }
}

#[derive(Resource, Default)]
struct History {
    previous: Option<Shot>,
    editing: bool,
    reset: bool,
}

impl History {
    fn advance(&mut self, shot: Shot, editing: bool) {
        // Rebuild accumulated lighting once when a drag or simulation settles.
        self.reset = self.previous.is_none_or(|previous| shot.cut_from(previous))
            || (self.editing && !editing);
        self.previous = Some(shot);
        self.editing = editing;
    }
}

fn watch(
    mut commands: Commands,
    mut history: ResMut<History>,
    mut cameras: Query<
        (
            Entity,
            &Camera,
            &RenderTarget,
            &Transform,
            &Projection,
            Has<NativeRenderView>,
            Option<&mut Dlss>,
            Option<&mut RayReconstruction>,
            Option<&mut DlssNeuralRendering>,
        ),
        With<GameCamera>,
    >,
    edits: Query<(), Changed<EditedPlacement>>,
    mut removed: RemovedComponents<EditedPlacement>,
) {
    let Ok((entity, camera, target, pose, projection, native, sr, rr, nr)) = cameras.single_mut()
    else {
        return;
    };
    let (true, Some(target), Projection::Perspective(lens)) =
        (camera.is_active, target.as_image(), projection)
    else {
        if native {
            // NativeRenderView's SyncComponent drops the colour, depth and
            // frame groups. The water view also holds the resolved image.
            commands.entity(entity).remove::<(
                NativeRenderView,
                NativeSceneImage,
                NativeEffectView,
                NativeWaterView,
            )>();
        }
        if history.previous.is_some() {
            *history = History::default();
        }
        return;
    };
    if !native {
        commands.entity(entity).insert(NativeRenderView);
    }
    let temporal = sr.is_some() || rr.is_some() || nr.is_some() || hybrid::enabled();
    let removed = temporal && removed.read().count() != 0;
    history.advance(
        Shot {
            target: target.id(),
            size: camera.physical_target_size(),
            pose: *pose,
            fov: lens.fov,
        },
        temporal && (removed || !edits.is_empty()),
    );
    if history.reset {
        if let Some(mut dlss) = sr {
            dlss.reset = true;
        }
        if let Some(mut reconstruction) = rr {
            reconstruction.reset = true;
        }
        if let Some(mut neural) = nr {
            neural.reset = true;
        }
    }
}

fn extract(
    history: Extract<Res<History>>,
    mut commands: Commands,
    mut views: Query<
        (Entity, Option<&mut HybridOutput>),
        Or<(With<HybridOutput>, With<DlssInputs>, With<PreparedDisplay>)>,
    >,
) {
    if history.previous.is_some() && !history.reset {
        return;
    }
    for (entity, hybrid) in &mut views {
        if history.previous.is_none() {
            // The cameras stay alive between tabs. Release the output and
            // every guide/bind group that could hold a reference to it.
            commands.entity(entity).try_remove::<(
                HybridOutput,
                DlssInputs,
                DlssBiasCurrentColor,
                ViewDlssRayReconstructionTextures,
                PreparedDisplay,
            )>();
        } else if let Some(mut output) = hybrid {
            // Invalidate both temporal lighting and the world radiance cache
            // even with DLSS disabled. Keep the same-sized buffers allocated.
            output.rendered = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_same_size_viewport_switch_or_camera_jump_discards_history_once() {
        let images = Assets::<Image>::default();
        let mut history = History::default();
        let mut shot = Shot {
            target: images.reserve_handle().id(),
            size: Some(UVec2::new(800, 600)),
            pose: Transform::IDENTITY,
            fov: 1.0,
        };
        history.advance(shot, false);
        assert!(history.reset);
        shot.pose.translation.x += 0.1;
        history.advance(shot, false);
        assert!(!history.reset);
        shot.target = images.reserve_handle().id();
        history.advance(shot, false);
        assert!(history.reset);
        history.advance(shot, false);
        assert!(!history.reset);
        shot.pose.translation.z += 10.;
        history.advance(shot, false);
        assert!(history.reset);
        shot.pose.rotation = Quat::from_rotation_y(1.5);
        history.advance(shot, false);
        assert!(history.reset);
        shot.fov += 0.5;
        history.advance(shot, false);
        assert!(history.reset);
        for _ in 0..10 {
            history.advance(shot, true);
            assert!(!history.reset);
        }
        history.advance(shot, false);
        assert!(history.reset);
        history.advance(shot, false);
        assert!(!history.reset);
    }

    #[test]
    fn inactive_view_releases_sources_and_restarts_a_fresh_shot() {
        let mut app = App::new();
        install(&mut app);
        let camera = app
            .world_mut()
            .spawn((
                GameCamera,
                Camera::default(),
                Projection::Perspective(default()),
                Transform::IDENTITY,
                RenderTarget::Image(Handle::<Image>::default().into()),
                NativeRenderView,
                NativeSceneImage(default()),
            ))
            .id();
        app.update();
        app.update();
        assert!(!app.world().resource::<History>().reset);
        app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = false;
        app.update();
        assert!(app.world().get::<NativeRenderView>(camera).is_none());
        assert!(app.world().get::<NativeSceneImage>(camera).is_none());
        assert!(app.world().resource::<History>().previous.is_none());
        app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = true;
        app.update();
        assert!(app.world().get::<NativeRenderView>(camera).is_some());
        assert!(app.world().resource::<History>().reset);
    }
}
