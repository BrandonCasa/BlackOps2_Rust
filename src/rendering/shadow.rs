use bevy::prelude::Vec3;
use serde::Deserialize;

#[derive(Deserialize)]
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

impl ShadowWorld {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let min = self.bounds.mins.vector();
        let max = self.bounds.maxs.vector();
        require_export!(
            min.is_finite() && max.is_finite() && min.cmple(max).all(),
            "Original world shadow bounds"
        );
        require_export!(
            self.shadow_map_volume_planes
                .iter()
                .flatten()
                .all(|v| v.is_finite()),
            "Original shadow volume planes must be finite"
        );
        for volume in &self.shadow_map_volumes {
            require_export!(
                self.shadow_map_volume_planes
                    .get(volume.plane_range())
                    .is_some(),
                "Original shadow volume plane range"
            );
        }
        Ok(())
    }
}
