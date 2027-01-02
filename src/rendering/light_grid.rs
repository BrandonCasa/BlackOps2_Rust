use bevy::prelude::*;
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GridDefinition {
    mins: [u16; 3],
    maxs: [u16; 3],
    row_axis: usize,
    col_axis: usize,
    pub offset: f32,
    sun_primary_light_index: u8,
    raw_row_data_size: usize,
    entry_count: usize,
    coeff_count: usize,
    coefficients_file: String,
    color_count: usize,
    sky_grid_volume_count: usize,
    row_data_start_file: String,
    raw_row_data_file: String,
    entries_file: String,
    sky_grid_volumes_file: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    coefficient: u16,
    light: u8,
    visibility: u8,
}

struct SkyVolume {
    min: Vec3,
    max: Vec3,
    entry: Entry,
}

pub(crate) enum LightGrid {
    Volume(Box<Volume>),
    OpenSky,
}

pub(crate) struct Volume {
    definition: GridDefinition,
    rows: Vec<u16>,
    raw: Vec<u8>,
    entries: Vec<Entry>,
    sky: Vec<SkyVolume>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GridSample {
    pub coefficients: [(u16, f32); 8],
    pub count: usize,
    pub visibility: f32,
    pub primary_light: u8,
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}
fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

impl GridDefinition {
    pub(crate) fn load(
        self,
        root: &Path,
        primary_count: usize,
        world_sun: u32,
    ) -> Result<super::model_lighting::ModelLightingSource, String> {
        require_export!(
            self.row_axis < 2
                && self.col_axis < 2
                && self.row_axis != self.col_axis
                && self.offset.is_finite()
                && self.mins.iter().zip(self.maxs).all(|(&a, b)| a <= b),
            "Invalid light-grid dimensions"
        );
        require_export!(
            self.coeff_count > 0 && self.color_count == 0,
            "Expected compressed light-grid coefficients"
        );
        // Particle lighting reads a ComWorld light unless the grid marks ambient
        // (0), sky (255) or the GfxWorld sun override. Check volumes and fallback too.
        let check_light = |index: u8| {
            require_export!(
                matches!(index, 0 | 255)
                    || u32::from(index) == world_sun
                    || usize::from(index) < primary_count,
                "Light-grid primary light {index} out of range ({primary_count} lights)"
            );
            Ok(())
        };
        check_light(self.sun_primary_light_index)?;
        let read = |path: &str, count: usize, stride: usize| {
            let bytes = crate::origins::read_bytes(&root.join(path))?;
            require_export!(
                count.checked_mul(stride) == Some(bytes.len()),
                "Invalid light-grid length for {path}"
            );
            Ok(bytes)
        };
        let coefficients = super::lighting::LightingCoefficients::from_bytes(
            read(&self.coefficients_file, self.coeff_count, 54)?
                .as_chunks::<54>()
                .0,
        );
        let rows = read(
            &self.row_data_start_file,
            usize::from(self.maxs[self.row_axis] - self.mins[self.row_axis]) + 1,
            2,
        )?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&bytes| u16::from_le_bytes(bytes))
        .collect();
        let raw = read(&self.raw_row_data_file, self.raw_row_data_size, 1)?;
        let entry = |b: &[u8]| {
            let e = Entry {
                coefficient: u16_at(b, 0),
                light: b[2],
                visibility: b[3],
            };
            require_export!(
                usize::from(e.coefficient) < self.coeff_count,
                "Light-grid coefficient index {} out of range",
                e.coefficient
            );
            check_light(e.light)?;
            Ok(e)
        };
        let entries = read(&self.entries_file, self.entry_count, 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| entry(bytes))
            .collect::<Result<_, _>>()?;
        let sky = read(&self.sky_grid_volumes_file, self.sky_grid_volume_count, 40)?
            .as_chunks::<40>()
            .0
            .iter()
            .map(|b| {
                let vector = |at| {
                    Vec3::from_array(std::array::from_fn(|i| {
                        f32::from_le_bytes(b[at + i * 4..at + i * 4 + 4].try_into().unwrap())
                    }))
                };
                let min = vector(0);
                let max = vector(12);
                require_export!(
                    min.is_finite() && max.is_finite() && min.cmple(max).all(),
                    "Invalid sky light volume bounds"
                );
                Ok(SkyVolume {
                    min,
                    max,
                    entry: entry(&b[36..40])?,
                })
            })
            .collect::<Result<_, _>>()?;
        let grid = Volume {
            definition: self,
            rows,
            raw,
            entries,
            sky,
        };
        grid.validate_rows()?;
        Ok(super::model_lighting::ModelLightingSource {
            coefficients: coefficients.into(),
            grid: LightGrid::Volume(Box::new(grid)).into(),
        })
    }
}

impl Volume {
    fn validate_rows(&self) -> Result<(), String> {
        for &row in &self.rows {
            if row == u16::MAX {
                continue;
            }
            let mut at = usize::from(row) * 4;
            require_export!(
                at + 12 <= self.raw.len(),
                "Truncated light-grid header at row {row}"
            );
            let width = u32::from(u16_at(&self.raw, at + 2));
            let height = u16_at(&self.raw, at + 6);
            let mut first = u32_at(&self.raw, at + 8) as usize;
            at += 12;
            let mut covered = 0;
            while covered < width {
                require_export!(at + 2 <= self.raw.len(), "Truncated light-grid run at {at}");
                let count = u32::from(self.raw[at]);
                let samples = usize::from(self.raw[at + 1]);
                let next = at + self.run_stride(at, height);
                require_export!(
                    count > 0 && covered + count <= width && next <= self.raw.len(),
                    "Invalid light-grid run at {at}"
                );
                if samples > 0 {
                    first = first
                        .checked_add(count as usize * samples)
                        .ok_or("Light-grid entry count overflow")?;
                    require_export!(
                        self.height_offset(at, height) + samples as u32 <= u32::from(height)
                            && first <= self.entries.len(),
                        "Invalid light-grid samples at {at}"
                    );
                }
                covered += count;
                at = next;
            }
        }
        Ok(())
    }

    fn height_offset(&self, at: usize, height: u16) -> u32 {
        if height > 255 {
            u32::from(u16_at(&self.raw, at + 2))
        } else {
            u32::from(self.raw[at + 2])
        }
    }
    fn run_stride(&self, at: usize, height: u16) -> usize {
        if self.raw[at + 1] == 0 {
            2
        } else if height > 255 {
            4
        } else {
            3
        }
    }
    fn pair(&self, at: usize, height: u16, first: usize, z: u32) -> [Option<Entry>; 2] {
        let count = u32::from(self.raw[at + 1]);
        if count == 0 {
            return [None; 2];
        }
        let delta = z.wrapping_sub(self.height_offset(at, height));
        std::array::from_fn(|i| {
            let index = delta.wrapping_add(i as u32);
            (index < count).then(|| self.entries[first + index as usize])
        })
    }

    fn row_corners(&self, cell: [u32; 3], fallback: &mut u16) -> [Option<Entry>; 4] {
        let d = &self.definition;
        let row = cell[d.row_axis].wrapping_sub(u32::from(d.mins[d.row_axis]));
        let Some(&offset) = self.rows.get(row as usize).filter(|&&v| v != u16::MAX) else {
            return [None; 4];
        };
        let header = usize::from(offset) * 4;
        let width = u32::from(u16_at(&self.raw, header + 2));
        let zmin = u32::from(u16_at(&self.raw, header + 4));
        let height = u16_at(&self.raw, header + 6);
        let mut col = cell[d.col_axis].wrapping_sub(u32::from(u16_at(&self.raw, header)));
        let z = cell[2].wrapping_sub(zmin);
        if width == 0 || width < col.wrapping_add(1) {
            return [None; 4];
        }
        if u32::from(height) < z.wrapping_add(1) {
            if cell[2] < zmin {
                *fallback = 0;
            }
            return [None; 4];
        }
        let mut first = u32_at(&self.raw, header + 8) as usize;
        let mut at = header + 12;
        if col == u32::MAX {
            let right = self.pair(at, height, first, z);
            if self.raw[at + 1] != 0 && z < self.height_offset(at, height) {
                *fallback = 0;
            }
            return [None, None, right[0], right[1]];
        }
        let remaining = width - col;
        while u32::from(self.raw[at]) <= col {
            let columns = u32::from(self.raw[at]);
            first += columns as usize * usize::from(self.raw[at + 1]);
            col -= columns;
            at += self.run_stride(at, height);
        }
        let columns = u32::from(self.raw[at]);
        let samples = usize::from(self.raw[at + 1]);
        let next = at + self.run_stride(at, height);
        if samples == 0 {
            if columns - col < remaining
                && self.raw[next + 1] != 0
                && z < u32::from(self.raw[next + 1]) + self.height_offset(next, height)
            {
                *fallback = 0;
            }
        } else if z < self.height_offset(at, height) {
            *fallback = 0;
        }
        let left = self.pair(at, height, first + col as usize * samples, z);
        let right = if col + 1 < columns {
            self.pair(at, height, first + (col as usize + 1) * samples, z)
        } else if remaining == 1 {
            [None; 2]
        } else {
            self.pair(next, height, first + columns as usize * samples, z)
        };
        [left[0], left[1], right[0], right[1]]
    }
}

impl LightGrid {
    pub(crate) fn sample(&self, origin: Vec3) -> GridSample {
        self.sample_inner(origin, false)
    }

    pub(crate) fn sample_particle(&self, origin: Vec3) -> GridSample {
        self.sample_inner(origin, true)
    }

    fn sample_inner(&self, origin: Vec3, particle: bool) -> GridSample {
        assert!(origin.is_finite());
        match self {
            Self::Volume(volume) => volume.sample_inner(origin, particle),
            Self::OpenSky => {
                // One irradiance record, exposed to the sky everywhere. 255
                // is the native sky index, never a local lamp.
                let mut coefficients = [(0, 0.); 8];
                coefficients[0].1 = 1.;
                GridSample {
                    coefficients,
                    count: 1,
                    visibility: 1.,
                    primary_light: 255,
                }
            }
        }
    }
}

impl Volume {
    fn sample_inner(&self, origin: Vec3, particle: bool) -> GridSample {
        let source = origin.to_array();
        let mut cell: [u32; 3] = std::array::from_fn(|i| {
            ((source[i].floor() as i32).wrapping_add(131072) >> if i == 2 { 6 } else { 5 }) as u32
        });
        let row = self.definition.row_axis;
        let col = self.definition.col_axis;
        let r = (source[row] - -131072.) * 0.03125 - cell[row] as f32;
        let c = (source[col] - -131072.) * 0.03125 - cell[col] as f32;
        let z = (source[2] - -131072.) * 0.015625 - cell[2] as f32;
        let a = (1. - c) * (1. - z);
        let b = (1. - c) * z;
        let e = (1. - z) * c;
        let weights = [
            (1. - r) * a,
            (1. - r) * b,
            (1. - r) * e,
            (1. - r) * z * c,
            a * r,
            b * r,
            e * r,
            z * c * r,
        ];
        let mut fallback = u16::from(self.definition.coeff_count > 1);
        let low = self.row_corners(cell, &mut fallback);
        cell[row] = cell[row].wrapping_add(1);
        let high = self.row_corners(cell, &mut fallback);
        let corners = [
            low[0], low[1], low[2], low[3], high[0], high[1], high[2], high[3],
        ];
        let mut primary = 0;
        let mut best = 0.;
        let mut found = false;
        for (corner, weight) in corners.iter().zip(weights) {
            let Some(entry) = corner.filter(|_| weight >= 0.001) else {
                continue;
            };
            if !found
                || primary == 0
                || (entry.light != 0 && (primary == 255 || (entry.light != 255 && best < weight)))
            {
                primary = entry.light;
                best = weight;
            }
            found = true;
        }
        let sun = self.definition.sun_primary_light_index;
        if primary == 255 {
            primary = sun;
        }
        let mut output = GridSample {
            coefficients: [(0, 0.); 8],
            count: 0,
            visibility: 0.,
            primary_light: primary,
        };
        if !found {
            let mut entry = Entry {
                coefficient: fallback,
                light: sun,
                visibility: 255,
            };
            if let Some(volume) = self
                .sky
                .iter()
                .find(|v| origin.cmpge(v.min).all() && origin.cmple(v.max).all())
            {
                entry = volume.entry;
            }
            output.coefficients[0] = (entry.coefficient, 1.);
            output.count = 1;
            output.primary_light = entry.light;
            output.visibility = f32::from(entry.visibility) * 0.003921569;
            return output;
        }
        let mut total = 0.;
        let mut visible_weight = 0.;
        let mut visible = 0.;
        for (corner, weight) in corners.iter().zip(weights) {
            let Some(entry) = corner.filter(|_| weight >= 0.001) else {
                continue;
            };
            total += weight;
            if entry.light == primary || (primary == sun && entry.light == 255) {
                visible_weight += weight;
                visible += f32::from(entry.visibility) * weight;
            }
            if let Some(existing) = output.coefficients[..output.count]
                .iter_mut()
                .find(|e| e.0 == entry.coefficient)
            {
                existing.1 += weight;
            } else {
                output.coefficients[output.count] = (entry.coefficient, weight);
                output.count += 1;
            }
        }
        if particle {
            output.visibility = visible * 0.003921569;
            return output;
        }
        output.visibility = visible / (visible_weight * 255.);
        if output.count == 1 {
            output.coefficients[0].1 = 1.;
            return output;
        }
        let scale = 1. / total;
        for coefficient in &mut output.coefficients[..output.count] {
            coefficient.1 *= scale;
        }
        output
    }
}

#[test]
fn open_sky_never_indexes_a_donor_volume_or_local_lamp() {
    let sky = LightGrid::OpenSky;
    let actor = sky.sample(Vec3::new(-250., 400., 60.));
    assert_eq!(actor, sky.sample_particle(Vec3::new(105., -800., 0.)));
    assert_eq!(&actor.coefficients[..actor.count], &[(0, 1.)]);
    assert_eq!((actor.primary_light, actor.visibility), (255, 1.));
}

#[test]
fn compressed_rows_validate_short_and_tall_runs_before_sampling() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |name: &str, bytes: &[u8]| std::fs::write(root.join(name), bytes).unwrap();
    write("coeff", &[0; 54]);
    write("rows", &[0, 0]);
    write("samples", &[0, 0, 7, 127]);
    write("sky", &[]);
    let load = |raw: &[u8]| {
        write("raw", raw);
        GridDefinition {
            mins: [4096, 4096, 2048],
            maxs: [4096, 4097, 2304],
            row_axis: 0,
            col_axis: 1,
            offset: 0.,
            sun_primary_light_index: 3,
            raw_row_data_size: raw.len(),
            entry_count: 1,
            coeff_count: 1,
            coefficients_file: "coeff".into(),
            color_count: 0,
            sky_grid_volume_count: 0,
            row_data_start_file: "rows".into(),
            raw_row_data_file: "raw".into(),
            entries_file: "samples".into(),
            sky_grid_volumes_file: "sky".into(),
        }
        .load(root, 8, 12)
    };
    for height in [1u16, 255, 256] {
        let mut raw = vec![0, 16, 2, 0, 0, 8];
        raw.extend(height.to_le_bytes());
        raw.extend([0, 0, 0, 0, 1, 1, 0]);
        if height > 255 {
            raw.push(0);
        }
        raw.extend([1, 0]);
        for end in 0..raw.len() {
            assert!(
                load(&raw[..end]).is_err(),
                "Accepted {end} bytes for height {height}"
            );
        }
        let grid = load(&raw).unwrap().grid;
        let sample = grid.sample(Vec3::ZERO);
        assert_eq!(sample.primary_light, 7);
        assert_eq!(sample.visibility, 127. / 255.);
        let outside = grid.sample(Vec3::splat(8192.));
        assert_eq!(outside.primary_light, 3);
        assert_eq!(outside.coefficients[0], (0, 1.));
        for light in [0, 255, 12] {
            write("samples", &[0, 0, light, 127]);
            load(&raw).unwrap();
        }
        write("samples", &[0, 0, 8, 127]);
        assert!(load(&raw).err().unwrap().contains("primary light 8"));
        write("samples", &[0, 0, 7, 127]);
        raw[13] = 2;
        assert!(load(&raw).is_err());
        raw[12] = 0;
        assert!(load(&raw).is_err());
    }
}
