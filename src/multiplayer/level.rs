use super::{
    MatchConfig,
    rules::{MatchRules, Mode, Site},
};
use crate::assets::SurfaceCollider;
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, fs};

#[derive(Deserialize, Clone, Debug)]
pub struct Spawn {
    pub kind: String,
    pub position: Vec3,
    pub yaw: f32,
}

#[derive(Resource, Deserialize)]
pub struct Level {
    pub map: String,
    pub spawns: Vec<Spawn>,
    pub objectives: Vec<Site>,
    #[serde(default)]
    pub minimap: Option<[[f32; 2]; 2]>,
    #[serde(default)]
    collision_modes: BTreeMap<usize, Vec<String>>,
    #[serde(default)]
    collision_surface_flags: BTreeMap<usize, u32>,
}

#[derive(Resource)]
pub struct LevelReady;

impl Level {
    pub(super) fn install(
        app: &mut App,
        config: &MatchConfig,
        headless: bool,
    ) -> Result<(), String> {
        let root = config.level_root();
        let file = |name: &str| {
            fs::read(root.join(name)).map_err(|error| {
                format!(
                    "Read {}: {error}. Export {} with tools/export_assets.ps1 first",
                    root.join(name).display(),
                    config.map
                )
            })
        };
        let level: Self = serde_json::from_slice(&file("match.json")?)
            .map_err(|err| format!("Invalid match data for {}: {err}", config.map))?;
        level.validate(config)?;
        let collision = level.collision(&file("collision.bin")?, config.mode)?;
        app.world_mut().spawn_batch(
            collision
                .into_iter()
                .map(|shape| (Transform::IDENTITY, shape)),
        );
        app.insert_resource(MatchRules::with_settings(
            config.mode,
            config.settings,
            &level.objectives,
        ))
        .insert_resource(level);
        if headless {
            app.insert_resource(LevelReady);
        } else {
            super::scene::install(app, config)?;
        }
        Ok(())
    }

    fn validate(&self, config: &MatchConfig) -> Result<(), String> {
        if self.map != config.map
            || self.spawns.is_empty()
            || self
                .spawns
                .iter()
                .any(|s| !s.position.is_finite() || !s.yaw.is_finite())
        {
            return Err(format!(
                "Missing or incorrect spawn data for {}",
                config.map
            ));
        }
        if let Some([min, max]) = self.minimap
            && !(0..2).all(|i| min[i] < max[i] && (max[i] - min[i]).is_finite())
        {
            return Err(format!("Invalid minimap bounds for {}", config.map));
        }
        MatchRules::validate_sites(config.mode, &self.objectives)
    }

    fn collision(&self, data: &[u8], mode: Mode) -> Result<Vec<SurfaceCollider>, String> {
        // After the MPC1 preamble every header, point and triangle is exactly
        // three little-endian words. Bound each section before allocating.
        fn words(record: &[u8; 12]) -> [u32; 3] {
            let (raw, _) = record.as_chunks::<4>();
            [raw[0], raw[1], raw[2]].map(u32::from_le_bytes)
        }
        let data = data
            .strip_prefix(b"MPC1")
            .ok_or("Unsupported map collision format")?;
        let (count, data) = data
            .split_first_chunk::<4>()
            .ok_or("Truncated map collision")?;
        let groups = u32::from_le_bytes(*count) as usize;
        let (mut rows, tail) = data.as_chunks::<12>();
        if !tail.is_empty()
            || self
                .collision_modes
                .keys()
                .chain(self.collision_surface_flags.keys())
                .any(|&i| i >= groups)
        {
            return Err("Mismatch between map collision and match data".into());
        }
        let mut shapes = Vec::new();
        for group in 0..groups {
            let (header, rest) = rows.split_first().ok_or("Truncated map collision")?;
            let [contents, vertices, triangles] = words(header);
            let (vertices, triangles) = (vertices as usize, triangles as usize);
            let invalid = || format!("Invalid collision group {group}");
            if vertices < 3 || triangles == 0 {
                return Err(invalid());
            }
            let (positions, rest) = rest.split_at_checked(vertices).ok_or_else(invalid)?;
            let (faces, rest) = rest.split_at_checked(triangles).ok_or_else(invalid)?;
            rows = rest;
            if self
                .collision_modes
                .get(&group)
                .is_some_and(|modes| !modes.iter().any(|id| id == mode.id()))
            {
                continue;
            }
            let mut points = Vec::with_capacity(vertices);
            for record in positions {
                let point = Vec3::from_array(words(record).map(f32::from_bits));
                if !point.is_finite() {
                    return Err(format!("Invalid collision vertex in group {group}"));
                }
                points.push(point);
            }
            let mut indices = Vec::with_capacity(triangles);
            for record in faces {
                let face = words(record);
                if face.iter().any(|&index| index as usize >= vertices) {
                    return Err(format!("Missing collision vertex in group {group}"));
                }
                indices.push(face);
            }
            let flags = self
                .collision_surface_flags
                .get(&group)
                .copied()
                .unwrap_or(0);
            shapes.push(SurfaceCollider::new(contents, flags, points, indices)?);
        }
        if !rows.is_empty() || shapes.is_empty() {
            return Err("Mismatch between map collision and match data".into());
        }
        Ok(shapes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level() -> Level {
        Level {
            map: "mp_raid".into(),
            spawns: Vec::new(),
            objectives: Vec::new(),
            minimap: None,
            collision_modes: BTreeMap::from([(1, vec!["sd".into()])]),
            collision_surface_flags: BTreeMap::from([(0, 7 << 20)]),
        }
    }

    fn mesh() -> Vec<u8> {
        let mut bytes = b"MPC1".to_vec();
        bytes.extend(2u32.to_le_bytes());
        for contents in [1u32, 0x10000] {
            for value in [contents, 3, 1] {
                bytes.extend(value.to_le_bytes());
            }
            for vertex in [Vec3::ZERO, Vec3::Z, Vec3::X] {
                for value in vertex.to_array() {
                    bytes.extend(value.to_le_bytes());
                }
            }
            for index in 0u32..3 {
                bytes.extend(index.to_le_bytes());
            }
        }
        bytes
    }

    #[test]
    fn objective_collision_only_exists_in_the_owning_mode() {
        let level = level();
        let mesh = mesh();
        let all = level.collision(&mesh, Mode::SearchAndDestroy).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].contents.0, 0x10000);
        let tdm = level.collision(&mesh, Mode::TeamDeathmatch).unwrap();
        assert_eq!(tdm.len(), 1);
        assert_eq!(tdm[0].contents.0, 1);
        assert_eq!(tdm[0].flags.0, 7 << 20);
    }

    #[test]
    fn corrupt_geometry_never_reaches_the_spatial_query() {
        let level = level();
        let mut mesh = mesh();
        for end in [0, 4, 8, 17, mesh.len() - 1] {
            assert!(
                level
                    .collision(&mesh[..end], Mode::SearchAndDestroy)
                    .is_err()
            );
        }
        let last = mesh.len() - 4;
        mesh[last..].copy_from_slice(&3u32.to_le_bytes());
        assert!(level.collision(&mesh, Mode::SearchAndDestroy).is_err());
        mesh[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(level.collision(&mesh, Mode::TeamDeathmatch).is_err());
    }

    #[test]
    fn collision_bindings_cannot_point_past_the_last_group() {
        let mut level = level();
        level.collision_surface_flags.insert(2, 0);
        assert!(level.collision(&mesh(), Mode::TeamDeathmatch).is_err());
        level.collision_surface_flags.clear();
        assert_eq!(
            level.collision(&mesh(), Mode::TeamDeathmatch).unwrap()[0]
                .flags
                .0,
            0
        );
    }

    #[test]
    fn no_truncated_collision_prefix_is_a_complete_level() {
        let level = level();
        let mut data = mesh();
        for end in 0..data.len() {
            assert!(
                level.collision(&data[..end], Mode::TeamDeathmatch).is_err(),
                "prefix of {end} bytes"
            );
        }
        data.extend([0; 12]);
        assert!(level.collision(&data, Mode::TeamDeathmatch).is_err());
    }

    #[test]
    fn bad_spawns_and_zero_size_minimaps_fail_before_install() {
        let mut level = level();
        let config = MatchConfig {
            map: level.map.clone(),
            ..default()
        };
        level.spawns.push(Spawn {
            kind: "mp_tdm_spawn".into(),
            position: Vec3::ZERO,
            yaw: 0.,
        });
        assert!(level.validate(&config).is_ok());
        level.minimap = Some([[0., 1.], [3., 1.]]);
        assert!(level.validate(&config).is_err());
        level.minimap = Some([[-2., -1.], [3., 2.]]);
        level.spawns[0].yaw = f32::INFINITY;
        assert!(level.validate(&config).is_err());
        level.spawns[0].yaw = 0.;
        assert!(level.validate(&config).is_ok());
        level.spawns[0].position = Vec3::NAN;
        assert!(level.validate(&config).is_err());
    }

    #[test]
    fn unusable_objectives_are_rejected_even_when_a_second_site_is_valid() {
        let hill = Site {
            kind: "hill".into(),
            ..default()
        };
        for invalid in [
            Site {
                yaw: f32::INFINITY,
                ..hill.clone()
            },
            Site {
                position: Vec3::NAN,
                ..hill.clone()
            },
            Site {
                half_extents: Some(Vec3::NEG_Y),
                ..hill.clone()
            },
            Site {
                radius: Some(f32::NAN),
                ..hill.clone()
            },
        ] {
            assert!(MatchRules::validate_sites(Mode::Hardpoint, &[invalid, hill.clone()]).is_err());
        }
    }
}
