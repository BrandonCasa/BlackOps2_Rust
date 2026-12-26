//! The editor reuses one native camera across viewport slots and scene tabs.
//! A new focus can have exactly the same resolution as the previous one.

use super::{
    GameCamera,
    dlss::RayReconstruction,
    frame::{NativeRenderView, NativeSceneImage, maintain_float_z},
    hybrid::{self, HybridOutput},
    model_lighting::ModelLightingSource,
    native_effect::{NativeEffectView, NativeOutdoorMap},
    native_sky::NativeSky,
    native_water::NativeWaterView,
    world::EditedPlacement,
};
use crate::upscale::{Dlss, neural_rendering::DlssNeuralRendering};
use bevy::{
    camera::{CameraUpdateSystems, RenderTarget, visibility::VisibleEntities},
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
        render.add_systems(
            ExtractSchedule,
            (
                reset_lighting,
                release_unloaded::<ModelLightingSource>,
                release_unloaded::<NativeOutdoorMap>,
                release_unloaded::<NativeSky>,
            ),
        );
    }
}

// Bevy's ExtractResourcePlugin mirrors additions and changes, but retains
// the last value when a tab unloads. Drop its handles and shared streams.
fn release_unloaded<R: Resource>(
    mut commands: Commands,
    source: Extract<Option<Res<R>>>,
    cached: Option<Res<R>>,
) {
    if source.is_none() && cached.is_some() {
        commands.remove_resource::<R>();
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
            &mut VisibleEntities,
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
    let Ok((entity, camera, target, pose, projection, mut visible, native, sr, rr, nr)) =
        cameras.single_mut()
    else {
        return;
    };
    let (true, Some(target), Projection::Perspective(lens)) =
        (camera.is_active, target.as_image(), projection)
    else {
        if native {
            // Bevy skips inactive cameras before clearing their visibility
            // lists. Do not visit the previous tab's draws every frame.
            visible.clear_all();
            // NativeRenderView's SyncComponent drops the colour, depth and
            // frame groups. The water view also holds the resolved image.
            commands.entity(entity).remove::<(
                NativeRenderView,
                NativeSceneImage,
                NativeEffectView,
                NativeWaterView,
                super::native::NativeWorldScene,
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
    let editing = temporal && (!removed.is_empty() || !edits.is_empty());
    removed.clear();
    history.advance(
        Shot {
            target: target.id(),
            size: camera.physical_target_size(),
            pose: *pose,
            fov: lens.fov,
        },
        editing,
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

fn reset_lighting(history: Extract<Res<History>>, mut views: Query<&mut HybridOutput>) {
    if history.reset {
        // Invalidate lighting even without DLSS. Reuse same-sized buffers.
        for mut output in &mut views {
            output.rendered = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unloading_a_level_drops_the_extracted_outdoor_map() {
        use bevy::render::{MainWorld, extract_resource::extract_resource};

        let mut render = World::new();
        let mut main = MainWorld::default();
        let mut extract = Schedule::new(ExtractSchedule);
        extract.add_systems((
            extract_resource::<NativeOutdoorMap, RenderApp, ()>,
            release_unloaded::<NativeOutdoorMap>,
        ));
        let mut images = Assets::<Image>::default();
        let image = images.add(Image::default());
        main.insert_resource(NativeOutdoorMap {
            image: image.clone(),
            lookup_rows: [Vec4::ZERO; 4],
            sampler: default(),
        });
        render.insert_resource(main);
        extract.run(&mut render);
        extract.run(&mut render);
        assert_eq!(render.resource::<NativeOutdoorMap>().image, image);
        render
            .resource_mut::<MainWorld>()
            .remove_resource::<NativeOutdoorMap>();
        extract.run(&mut render);
        assert!(!render.contains_resource::<NativeOutdoorMap>());
    }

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
        let class = std::any::TypeId::of::<crate::rendering::native::NativeWorldSurface>();
        app.world_mut()
            .get_mut::<VisibleEntities>(camera)
            .unwrap()
            .push(camera, class);
        app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = false;
        app.update();
        assert!(
            app.world()
                .get::<VisibleEntities>(camera)
                .unwrap()
                .is_empty(class)
        );
        assert!(app.world().get::<NativeRenderView>(camera).is_none());
        assert!(app.world().get::<NativeSceneImage>(camera).is_none());
        assert!(app.world().resource::<History>().previous.is_none());
        app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = true;
        app.update();
        assert!(app.world().get::<NativeRenderView>(camera).is_some());
        assert!(app.world().resource::<History>().reset);
    }
}
