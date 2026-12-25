use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    prelude::*,
    render::extract_component::ExtractComponent,
};
use serde::Deserialize;
pub(crate) mod gpu;
pub(crate) mod sun;

pub(crate) struct ShadowPlugin;
impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "native_depth_entry.wesl");
        let shader = load_embedded_asset!(app, "native_depth_entry.wesl");
        gpu::install(app, shader);
    }
}

#[derive(Resource, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShadowWorld {
    bounds: Bounds,
    shadow_map_volumes: Vec<Volume>,
    shadow_map_volume_planes: Vec<[f32; 4]>,
}

#[derive(Deserialize)]
struct Point {
    x: f32,
    y: f32,
    z: f32,
}

impl Point {
    fn vector(&self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

#[derive(Deserialize)]
struct Bounds {
    mins: Point,
    maxs: Point,
}

#[derive(Deserialize)]
struct Volume {
    control: u32,
}

impl Volume {
    fn plane_range(&self) -> std::ops::Range<usize> {
        // Low 16 bits hold the first plane. The next eight store count minus one.
        let first = (self.control & 0xffff) as usize;
        first..first + ((self.control >> 16) & 255) as usize + 1
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, ExtractComponent)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct ShadowViewSettings {
    pub sun_enabled: bool,
    pub small_sun: bool,
    pub spot_enabled: bool,
}

impl ShadowWorld {
    pub(crate) fn validate(&self) {
        let min = self.bounds.mins.vector();
        let max = self.bounds.maxs.vector();
        assert!(
            min.is_finite() && max.is_finite() && min.cmple(max).all(),
            "Original world shadow bounds"
        );
        assert!(
            self.shadow_map_volume_planes
                .iter()
                .flatten()
                .all(|v| v.is_finite()),
            "Original shadow volume planes must be finite"
        );
        for volume in &self.shadow_map_volumes {
            assert!(
                self.shadow_map_volume_planes
                    .get(volume.plane_range())
                    .is_some(),
                "Original shadow volume plane range"
            );
        }
    }

    pub(crate) fn sun_views(
        &self,
        eye: Vec3,
        sun: Vec3,
        clip_from_eye: Mat4,
    ) -> sun::SunShadowViews {
        sun::SunShadowViews::new(
            eye,
            sun,
            clip_from_eye,
            [self.bounds.mins.vector(), self.bounds.maxs.vector()],
        )
    }

    pub(crate) fn settings(&self, eye: Vec3) -> ShadowViewSettings {
        let mut settings = ShadowViewSettings {
            sun_enabled: true,
            small_sun: false,
            spot_enabled: true,
        };
        for volume in &self.shadow_map_volumes {
            let flags = volume.control & 0x1f00_0000;
            // Bit 27 alone restricts inclusion without overriding view settings.
            if flags == 0x0800_0000 {
                continue;
            }
            let inside = self.shadow_map_volume_planes[volume.plane_range()]
                .iter()
                .all(|p| p[0] * eye.x + p[1] * eye.y + p[2] * eye.z + p[3] <= 0.0);
            if inside {
                settings.sun_enabled = flags & 0x0100_0000 == 0;
                settings.small_sun = flags & 0x0200_0000 != 0 && flags & 0x1000_0000 == 0;
                settings.spot_enabled = flags & 0x0400_0000 == 0;
                break;
            }
        }
        settings
    }
}
