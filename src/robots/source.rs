pub const INTERIORS: [[f32; 3]; 3] = [
    [-169.474388, 4.572000, 163.688268],
    [-155.859988, 4.572000, 163.891468],
    [-142.651988, 4.445000, 163.866068],
];
pub const TUBES: [&[[f32; 3]]; 3] = [
    &[
        [-173.863000, 3.860800, 162.001200],
        [-172.389800, 3.860800, 161.493200],
        [-170.865800, 3.860800, 161.493200],
        [-169.456100, 3.860800, 162.001200],
    ],
    &[
        [-160.274000, 3.860800, 162.001200],
        [-158.788100, 3.860800, 161.493200],
        [-157.264100, 3.860800, 161.480500],
        [-155.841700, 3.860800, 161.988500],
    ],
    &[
        [-147.053300, 3.733800, 161.988500],
        [-145.580100, 3.733800, 161.480500],
        [-144.056100, 3.733800, 161.493200],
        [-142.633700, 3.733800, 162.001200],
    ],
];

pub const LANDINGS: &[[f32; 3]] = &[
    [-41.452800, 2.721610, -16.967200],
    [-64.719200, 5.123688, 10.160000],
    [-22.352000, 2.720340, 9.448800],
    [13.106400, 2.323084, -20.421600],
    [32.105600, 2.519680, 5.994400],
    [47.777400, 3.149600, -20.320000],
    [69.799200, 4.100576, 5.892800],
    [21.539200, 6.964680, 79.451200],
    [9.956800, 6.297930, 50.190400],
    [13.208000, -3.987800, -79.248000],
    [62.179200, -3.644900, -79.654400],
];

pub const TANK_LANDINGS: &[[f32; 3]] = &[
    [1.016000, -5.255006, -101.803200],
    [1.016000, -5.282438, -103.632000],
    [1.016000, -5.281168, -105.257600],
    [0.609600, -5.153406, -107.086400],
    [-3.048000, -5.209286, -107.289600],
    [-6.908800, -5.288788, -106.680000],
    [-8.331200, -5.284978, -104.851200],
    [-9.144000, -5.324094, -102.209600],
];

pub const ALIGNMENT: &[[f32; 3]] = &[
    [0.000000, 17.272000, -0.000000],
    [0.000000, 17.272000, -95.504000],
    [0.000000, 17.272000, 44.297600],
];

use crate::origins::zones::EntityRecord;
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use std::sync::Arc;

pub(crate) struct Footprint {
    pub point: Vec3,
    pub lights: Vec<Transform>,
}

pub(crate) type WarningPaths = [[Arc<[Footprint]>; 2]; 3];

pub(crate) fn warning_paths(entities: &[EntityRecord]) -> Result<WarningPaths, String> {
    // The warning FX use the robot's angle convention, not the BSP world frame.
    fn position(entity: &EntityRecord) -> Result<Vec3, String> {
        let v = entity.vector("origin")?;
        Ok(Vec3::new(v.x, v.z, -v.y) * crate::assets::SOURCE_UNIT_METERS)
    }

    let mut named = HashMap::<_, Vec<_>>::default();
    for entity in entities {
        if let Some(name) = entity.text("targetname") {
            named.entry(name).or_default().push(entity);
        }
    }
    let mut paths: WarningPaths = default();
    for (sides, prefix) in paths.iter_mut().zip(["nml", "trench", "church"]) {
        let light_name = format!("{prefix}_foot_warn_light");
        let mut lights = Vec::new();
        for &light in named
            .get(light_name.as_str())
            .ok_or_else(|| format!("Missing robot warning lights {light_name}"))?
        {
            let mut pose = Transform::from_translation(position(light)?);
            if light.text("angles").is_some_and(|a| !a.is_empty()) {
                let angles = light.vector("angles")?;
                pose.rotation = Quat::from_rotation_y(-angles.y.to_radians())
                    * Quat::from_rotation_z(-angles.x.to_radians())
                    * Quat::from_rotation_x(angles.z.to_radians());
            }
            lights.push(pose);
        }
        for (side, foot) in sides.iter_mut().zip(["left", "right"]) {
            let first = format!("{prefix}_warn_light_fp_ref_{foot}");
            let mut name = first.as_str();
            let mut visited = HashSet::<&str>::default();
            let mut path = Vec::new();
            while !name.is_empty() {
                if !visited.insert(name) {
                    return Err(format!("Robot footprint target cycle at {name}"));
                }
                let marker = named
                    .get(name)
                    .and_then(|rows| rows.first())
                    .ok_or_else(|| format!("Missing robot footprint marker {name}"))?;
                let point = position(marker)?;
                path.push(Footprint {
                    point,
                    lights: lights
                        .iter()
                        .copied()
                        .filter(|light| {
                            light.translation.distance_squared(point)
                                < (800. * crate::assets::SOURCE_UNIT_METERS).powi(2)
                        })
                        .collect(),
                });
                name = marker.text("target").unwrap_or_default();
            }
            *side = path.into();
        }
    }
    Ok(paths)
}

#[test]
fn warning_markers_follow_the_first_target_and_reject_broken_routes() {
    use serde_json::json;
    let mut rows = Vec::new();
    for prefix in ["nml", "trench", "church"] {
        for x in [0, 799, 800] {
            rows.push(json!({"id":rows.len(),"targetname":format!("{prefix}_foot_warn_light"),"origin":format!("{x} 1 2"), "angles":"20 30 45"}));
        }
        for side in ["left", "right"] {
            rows.push(json!({"id":rows.len(),"targetname":format!("{prefix}_warn_light_fp_ref_{side}"),"origin":"0 1 2","target":"end"}));
        }
    }
    let first_end = rows.len();
    for x in [799, 7] {
        rows.push(json!({"id":rows.len(),"targetname":"end","origin":format!("{x} 1 2")}));
    }
    let read = |rows: &[serde_json::Value]| {
        warning_paths(&serde_json::from_value::<Vec<EntityRecord>>(json!(rows)).unwrap())
    };
    for path in read(&rows).unwrap().into_iter().flatten() {
        assert_eq!(path.len(), 2);
        assert_eq!(path[0].lights.len(), 2);
        assert_eq!(path[1].lights.len(), 3);
        assert_eq!(path[1].point, Vec3::new(799., 2., -1.) * 0.0254);
    }
    for target in ["end", "missing"] {
        rows[first_end]["target"] = json!(target);
        assert!(read(&rows).is_err());
    }
    rows[first_end]["target"] = json!("");
    rows[0]["angles"] = json!("0 inf 0");
    assert!(read(&rows).is_err());
}
