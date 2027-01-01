use super::models::ReflectionProbe;
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Resource, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReflectionWorld {
    /// Standalone scenes may supply a local sky in native source axes.
    #[serde(skip)]
    pub actor_sky: Option<(Handle<Image>, [Vec4; 3])>,
    #[serde(rename = "reflectionProbes")]
    pub probes: Vec<ReflectionProbe>,
    reflection_cells: Vec<Vec<u8>>,
    reflection_planes: Vec<[f32; 4]>,
    reflection_nodes: Vec<u16>,
}

impl ReflectionWorld {
    pub(crate) fn validate(&self) -> Result<(), String> {
        require_export!(
            (1..=256).contains(&self.probes.len()),
            "Invalid reflection probe count"
        );
        require_export!(
            self.reflection_planes
                .iter()
                .flatten()
                .all(|x| x.is_finite())
                && self
                    .reflection_cells
                    .iter()
                    .flatten()
                    .all(|&i| usize::from(i) < self.probes.len()),
            "Invalid reflection plane or cell"
        );
        for (index, probe) in self.probes.iter().enumerate() {
            require_export!(
                probe
                    .origin
                    .iter()
                    .chain(&probe.lighting_sh)
                    .chain(probe.probe_volumes.iter().flatten().flatten())
                    .all(|x| x.is_finite()),
                "Invalid reflection probe {index}"
            );
        }
        let mut pending = vec![0];
        let mut visited = vec![false; self.reflection_nodes.len()];
        while let Some(at) = pending.pop() {
            let node = visited.get_mut(at).ok_or("Reflection BSP child range")?;
            if std::mem::replace(node, true) {
                continue;
            }
            let code = usize::from(self.reflection_nodes[at]);
            if code > self.reflection_cells.len() {
                require_export!(
                    code - self.reflection_cells.len() <= self.reflection_planes.len(),
                    "Invalid reflection plane index"
                );
                let &skip = self
                    .reflection_nodes
                    .get(at + 1)
                    .ok_or("Truncated reflection BSP node")?;
                require_export!(skip >= 2, "Original reflection BSP must advance");
                pending.push(at + 2);
                pending.push(at + usize::from(skip));
            }
        }
        Ok(())
    }

    pub(crate) fn cell_count(&self) -> usize {
        self.reflection_cells.len()
    }

    pub(crate) fn cell(&self, origin: [f32; 3]) -> Option<usize> {
        let mut at = 0;
        loop {
            let code = usize::from(self.reflection_nodes[at]);
            if code <= self.reflection_cells.len() {
                return code.checked_sub(1);
            }
            let plane = self.reflection_planes[code - self.reflection_cells.len() - 1];
            let distance =
                plane[1] * origin[1] + plane[0] * origin[0] + plane[2] * origin[2] - plane[3];
            at += if distance <= 0. {
                usize::from(self.reflection_nodes[at + 1])
            } else {
                2
            };
        }
    }

    pub(crate) fn select(&self, origin: Vec3) -> usize {
        assert!(origin.is_finite());
        if self.actor_sky.is_some() {
            return 0;
        }
        let origin = origin.to_array();
        for (index, probe) in self.probes.iter().enumerate().skip(1) {
            if probe.probe_volumes.iter().any(|volume| {
                volume
                    .iter()
                    .all(|p| p[0] * origin[0] + p[1] * origin[1] + p[2] * origin[2] + p[3] >= 1.)
            }) {
                return index;
            }
        }
        let mut selected = 0;
        let mut best = f32::MAX;
        let mut consider = |index: usize| {
            let probe = &self.probes[index];
            let x = origin[0] - probe.origin[0];
            let y = origin[1] - probe.origin[1];
            let z = origin[2] - probe.origin[2];
            let distance = y * y + x * x + z * z;
            if distance < best {
                best = distance;
                selected = index;
            }
        };
        if let Some(cell) = self.cell(origin) {
            for &probe in &self.reflection_cells[cell] {
                consider(usize::from(probe));
            }
        } else {
            for (index, probe) in self.probes.iter().enumerate().skip(1) {
                if probe.probe_volumes.is_empty() {
                    consider(index);
                }
            }
        }
        selected
    }
}
