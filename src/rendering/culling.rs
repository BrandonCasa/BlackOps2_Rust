use std::{any::TypeId, collections::VecDeque, path::Path};

use crate::maps::MapId;
use bevy::{
    camera::{
        primitives::Aabb,
        visibility::{NoFrustumCulling, VisibleEntities},
    },
    ecs::schedule::FixedBitSet,
    prelude::*,
};
use serde::Deserialize;

type Bounds = [[f32; 3]; 2];

pub(crate) fn cull_distance(map: MapId) -> f32 {
    match map {
        // Die Rise builds its skyline from static models out to 65,000 units.
        // Use the map's outer extent so the towers and their signs stay together.
        MapId::DieRise => 72_064.,
        _ => 5500.,
    }
}

#[derive(Resource, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VisibilityWorld {
    surface_count: usize,
    model_count: usize,
    sorted_surfaces: Vec<u16>,
    surface_bounds: Vec<Bounds>,
    model_bounds: Vec<Bounds>,
    cells: Vec<Cell>,
    occluders: Vec<Occluder>,
}

#[derive(Deserialize)]
struct Cell {
    bounds: Bounds,
    trees: Vec<Tree>,
    portals: Vec<Portal>,
}

#[derive(Deserialize)]
struct Tree {
    bounds: Bounds,
    children: [usize; 2],
    surfaces: [usize; 2],
    models: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Portal {
    cell: usize,
    plane: Vec4,
    vertices: Vec<Vec3>,
    hull_axes: [Vec3; 2],
    bounds: Bounds,
}

#[derive(Deserialize)]
struct Occluder {
    flags: u32,
    points: [Vec3; 4],
}

/// Only fixed surfaces have a stable slot in the map's visibility tables.
/// Moving brushes and animated models still use their current bounds.
#[derive(Component)]
pub(crate) enum BspSurface {
    World(u32),
    Model(u32),
}

pub(super) fn valid_bounds(bounds: &Bounds) -> bool {
    bounds.iter().flatten().all(|v| v.is_finite())
        && (0..3).all(|axis| bounds[0][axis] <= bounds[1][axis])
}

impl VisibilityWorld {
    pub(crate) fn load(
        root: &Path,
        surfaces: usize,
        models: usize,
        cells: usize,
    ) -> Result<Self, String> {
        let path = root.join("world_visibility.json");
        let world: Self = crate::origins::try_read(&path)
            .map_err(|e| format!("{e}. Run tools/native_visibility.py or the asset export."))?;
        require_export!(
            world.surface_count == surfaces
                && world.model_count == models
                && world.cells.len() == cells,
            "DPVS counts in {} disagree with the world export",
            path.display()
        );
        world.validate()?;
        Ok(world)
    }

    fn validate(&self) -> Result<(), String> {
        require_export!(!self.cells.is_empty(), "Missing source visibility cells");
        require_export!(
            self.surface_bounds.len() == self.surface_count
                && self.model_bounds.len() == self.model_count
                && self
                    .surface_bounds
                    .iter()
                    .chain(&self.model_bounds)
                    .all(valid_bounds),
            "Invalid DPVS surface or model bounds"
        );
        let mut surfaces = vec![false; self.surface_count];
        let mut models = vec![false; self.model_count];
        let mut seen = Vec::new();
        for (id, cell) in self.cells.iter().enumerate() {
            require_export!(
                valid_bounds(&cell.bounds) && !cell.trees.is_empty(),
                "Invalid DPVS cell {id}"
            );
            // Children always follow their parent in the export. Mark each
            // range once, in source order, without a separate traversal stack.
            seen.clear();
            seen.resize(cell.trees.len(), false);
            seen[0] = true;
            for (index, node) in cell.trees.iter().enumerate() {
                require_export!(
                    seen[index] && valid_bounds(&node.bounds),
                    "Invalid or unreachable DPVS node {index} in cell {id}"
                );
                let [first, count] = node.children;
                if count != 0 {
                    let children = seen
                        .get_mut(first..first.saturating_add(count))
                        .ok_or("DPVS child range")?;
                    require_export!(
                        first > index && !children.contains(&true),
                        "Cyclic or shared DPVS subtree in cell {id}"
                    );
                    children.fill(true);
                }
                let [first, count] = node.surfaces;
                let sorted = self
                    .sorted_surfaces
                    .get(first..first.saturating_add(count))
                    .ok_or("DPVS surface range")?;
                for &i in sorted {
                    *surfaces
                        .get_mut(usize::from(i))
                        .ok_or("Invalid DPVS surface")? = true;
                }
                for &i in &node.models {
                    *models.get_mut(usize::from(i)).ok_or("Invalid DPVS model")? = true;
                }
            }
            for portal in &cell.portals {
                require_export!(
                    portal.cell < self.cells.len()
                        && (3..=255).contains(&portal.vertices.len())
                        && portal.plane.is_finite()
                        && portal.vertices.iter().all(|v| v.is_finite())
                        && portal.hull_axes.iter().all(|v| v.is_finite())
                        && valid_bounds(&portal.bounds),
                    "Invalid DPVS portal in cell {id}"
                );
            }
        }
        require_export!(
            self.sorted_surfaces
                .iter()
                .all(|&i| surfaces.get(usize::from(i)) == Some(&true)),
            "Unlinked or invalid DPVS surface"
        );
        // A BSP can retain props outside all its leaf lists (four in zm_highrise).
        // Like unsorted world surfaces, these never acquire a DPVS visibility bit.
        let unlinked = models.iter().filter(|&&linked| !linked).count();
        require_export!(
            models.is_empty() || unlinked < models.len(),
            "No original static models in DPVS trees"
        );
        if unlinked != 0 {
            debug!("{unlinked} static models outside the source DPVS trees");
        }
        require_export!(
            self.occluders
                .iter()
                .flat_map(|o| &o.points)
                .all(|p| p.is_finite()),
            "Invalid DPVS occluder"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct Volume {
    planes: [Vec4; 16],
    count: usize,
}

impl Volume {
    fn push(&mut self, plane: Vec4) {
        assert!(self.count < self.planes.len(), "Original DPVS plane budget");
        self.planes[self.count] = plane;
        self.count += 1;
    }

    fn planes(&self) -> &[Vec4] {
        &self.planes[..self.count]
    }

    fn intersects(&self, bounds: &Bounds) -> bool {
        self.planes().iter().all(|p| support(*p, bounds) > 0.)
    }
}

fn support(plane: Vec4, bounds: &Bounds) -> f32 {
    let point = Vec3::new(
        bounds[usize::from(plane.x >= 0.)][0],
        bounds[usize::from(plane.y >= 0.)][1],
        bounds[usize::from(plane.z >= 0.)][2],
    );
    plane.truncate().dot(point) + plane.w
}

fn normalized(plane: Vec4) -> Vec4 {
    plane / plane.truncate().length()
}

fn clip_polygon(points: &[Vec3], plane: Vec4, output: &mut Vec<Vec3>) -> bool {
    output.clear();
    if !points
        .iter()
        .any(|p| plane.truncate().dot(*p) + plane.w > 0.002)
    {
        return false;
    }
    let classify = |p: Vec3| {
        let distance = plane.truncate().dot(p) + plane.w - 0.001;
        (
            distance,
            if distance < -0.001 {
                -1
            } else if distance > 0.001 {
                1
            } else {
                0
            },
        )
    };
    let mut a = points[0];
    let (mut da, mut ca) = classify(a);
    for i in 0..points.len() {
        let b = points[(i + 1) % points.len()];
        let (db, cb) = classify(b);
        if ca >= 0 {
            output.push(a);
        }
        if ca != 0 && cb != 0 && ca != cb {
            output.push(a + (b - a) * (da / (da - db)));
        }
        a = b;
        da = db;
        ca = cb;
    }
    !output.is_empty()
}

fn cross(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (b - a).perp_dot(c - a)
}

fn hull(points: &mut Vec<Vec2>, output: &mut Vec<Vec2>) {
    points.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    output.clear();
    for &p in points.iter() {
        while output.len() >= 2
            && cross(output[output.len() - 2], output[output.len() - 1], p) <= 0.
        {
            output.pop();
        }
        output.push(p);
    }
    let lower = output.len();
    for &p in points.iter().rev().skip(1) {
        while output.len() > lower
            && cross(output[output.len() - 2], output[output.len() - 1], p) <= 0.
        {
            output.pop();
        }
        output.push(p);
    }
    if output.len() > 1 {
        output.pop();
    }
}

#[derive(Default)]
struct PortalHull {
    points: Vec<Vec2>,
    ancestors: FixedBitSet,
    depth: usize,
    queued: bool,
}

#[derive(Resource, Default)]
pub(crate) struct SourceVisibility {
    pub(crate) surfaces: Vec<bool>,
    pub(crate) models: Vec<bool>,
    cells: Vec<bool>,
    eye: Option<Vec3>,
    clip: Mat4,
    near: Vec4,
    far: Vec4,
    base: Volume,
    occluders: Vec<[Vec4; 5]>,
    portals: Vec<PortalHull>,
    portal_offsets: Vec<usize>,
    queue: VecDeque<(usize, usize)>,
    ancestors: FixedBitSet,
    flood_visited: FixedBitSet,
    flood_stack: Vec<usize>,
    polygon: Vec<Vec3>,
    clipped: Vec<Vec3>,
    merged: Vec<Vec2>,
    convex: Vec<Vec2>,
    #[cfg(test)]
    tree_visits: usize,
}

impl SourceVisibility {
    fn occluded(&self, bounds: &Bounds) -> bool {
        self.occluders
            .iter()
            .any(|planes| planes.iter().all(|p| support(*p, bounds) < 0.))
    }

    fn update(
        &mut self,
        world: &VisibilityWorld,
        cell: Option<usize>,
        eye: Vec3,
        clip: Mat4,
        forward: Vec3,
        map: MapId,
    ) {
        self.eye = Some(eye);
        self.clip = clip;
        self.surfaces.resize(world.surface_count, false);
        self.models.resize(world.model_count, false);
        self.cells.resize(world.cells.len(), false);
        self.surfaces.fill(false);
        self.models.fill(false);
        self.cells.fill(false);
        #[cfg(test)]
        {
            self.tree_visits = 0;
        }
        self.queue.clear();
        self.portal_offsets.clear();
        let mut count = 0;
        for cell in &world.cells {
            self.portal_offsets.push(count);
            count += cell.portals.len();
        }
        self.portals.resize_with(count, PortalHull::default);
        for portal in &mut self.portals {
            portal.points.clear();
            portal.queued = false;
        }
        self.base = Volume::default();
        for plane in [
            clip.row(3) + clip.row(0),
            clip.row(3) - clip.row(0),
            clip.row(3) + clip.row(1),
            clip.row(3) - clip.row(1),
        ] {
            self.base.push(normalized(plane));
        }
        self.near = forward.extend(0.1 - forward.dot(eye));
        self.far = (-forward).extend(cull_distance(map) + forward.dot(eye));
        self.base.push(self.near);
        self.base.push(self.far);
        self.occluders.clear();
        for occluder in &world.occluders {
            if occluder.flags & 1 == 0 {
                continue;
            }
            let p = occluder.points;
            let center = p.iter().sum::<Vec3>() * 0.25;
            let mut face = (p[3] - p[0]).cross(p[1] - p[0]).normalize_or_zero();
            if face.dot(eye - p[0]) < 0. {
                face = -face;
            }
            let mut planes = [face.extend(-face.dot(p[0])); 5];
            for i in 0..4 {
                let mut normal = (p[(i + 1) % 4] - p[i])
                    .cross(eye - p[i])
                    .normalize_or_zero();
                if normal.dot(center - p[i]) > 0. {
                    normal = -normal;
                }
                planes[i + 1] = normal.extend(-normal.dot(p[i]));
            }
            self.occluders.push(planes);
        }
        let base = self.base;
        if let Some(cell) = cell {
            self.ancestors.grow(world.cells.len());
            self.ancestors.clear();
            self.walk(world, cell, &base, 0, false);
            while let Some((owner, index)) = self.queue.pop_front() {
                let slot = self.portal_offsets[owner] + index;
                self.portals[slot].queued = false;
                let portal = &world.cells[owner].portals[index];
                self.polygon.clear();
                self.polygon
                    .extend(self.portals[slot].points.iter().map(|p| {
                        portal.hull_axes[0] * p.x + portal.hull_axes[1] * p.y
                            - portal.plane.truncate() * portal.plane.w
                    }));
                let (volume, large) = self.portal_volume();
                let state = &self.portals[slot];
                let depth = state.depth;
                self.ancestors.clone_from(&state.ancestors);
                self.walk(world, portal.cell, &volume, depth + 1, !large && depth >= 2);
            }
        } else {
            for cell in 0..world.cells.len() {
                self.cells[cell] = true;
                self.tree(world, cell, 0, &base);
            }
        }
    }

    fn tree(&mut self, world: &VisibilityWorld, cell: usize, index: usize, volume: &Volume) {
        #[cfg(test)]
        {
            self.tree_visits += 1;
        }
        let tree = &world.cells[cell].trees[index];
        if !volume.intersects(&tree.bounds) || self.occluded(&tree.bounds) {
            return;
        }
        let [first, count] = tree.children;
        if count > 0 {
            for child in first..first + count {
                self.tree(world, cell, child, volume);
            }
            return;
        }
        let [first, count] = tree.surfaces;
        for &index in &world.sorted_surfaces[first..first + count] {
            let i = usize::from(index);
            if !self.surfaces[i]
                && volume.intersects(&world.surface_bounds[i])
                && !self.occluded(&world.surface_bounds[i])
            {
                self.surfaces[i] = true;
            }
        }
        for &index in &tree.models {
            let i = usize::from(index);
            if !self.models[i]
                && volume.intersects(&world.model_bounds[i])
                && !self.occluded(&world.model_bounds[i])
            {
                self.models[i] = true;
            }
        }
    }

    fn walk(
        &mut self,
        world: &VisibilityWorld,
        cell: usize,
        volume: &Volume,
        depth: usize,
        flood: bool,
    ) {
        if self.ancestors.put(cell) {
            return;
        }
        self.cells[cell] = true;
        self.tree(world, cell, 0, volume);
        for (index, portal) in world.cells[cell].portals.iter().enumerate() {
            if self.ancestors.contains(portal.cell) || self.occluded(&portal.bounds) {
                continue;
            }
            let distance = portal.plane.truncate().dot(self.eye.unwrap()) + portal.plane.w;
            if distance > 0.125 || !volume.intersects(&portal.bounds) {
                continue;
            }
            if !flood && distance > -0.125 {
                let point = self.eye.unwrap() - portal.plane.truncate() * distance;
                let center = portal.vertices.iter().sum::<Vec3>() / portal.vertices.len() as f32;
                let inside = (0..portal.vertices.len()).all(|i| {
                    let a = portal.vertices[i];
                    let edge = portal.vertices[(i + 1) % portal.vertices.len()] - a;
                    let normal = edge.cross(portal.plane.truncate());
                    normal.dot(point - a) * normal.dot(center - a) >= 0.
                });
                if inside {
                    self.walk(world, portal.cell, volume, depth + 1, false);
                }
                continue;
            }
            self.polygon.clone_from(&portal.vertices);
            for &plane in volume.planes() {
                if !clip_polygon(&self.polygon, plane, &mut self.clipped) {
                    self.polygon.clear();
                    break;
                }
                std::mem::swap(&mut self.polygon, &mut self.clipped);
            }
            if self.polygon.is_empty() {
                continue;
            }
            if flood {
                self.flood(world, portal.cell, volume);
            } else {
                let slot = self.portal_offsets[cell] + index;
                let state = &mut self.portals[slot];
                let first = state.points.is_empty();
                let new_path = !first && !state.ancestors.is_subset(&self.ancestors);
                let contained = !first
                    && self.polygon.iter().all(|p| {
                        let p = Vec2::new(portal.hull_axes[0].dot(*p), portal.hull_axes[1].dot(*p));
                        (0..state.points.len()).all(|i| {
                            cross(
                                state.points[i],
                                state.points[(i + 1) % state.points.len()],
                                p,
                            ) >= -0.0001
                        })
                    });
                if contained && !new_path {
                    continue;
                }
                self.merged.clone_from(&state.points);
                self.merged.extend(
                    self.polygon.iter().map(|p| {
                        Vec2::new(portal.hull_axes[0].dot(*p), portal.hull_axes[1].dot(*p))
                    }),
                );
                hull(&mut self.merged, &mut self.convex);
                state.points.clone_from(&self.convex);
                if first {
                    state.ancestors.clone_from(&self.ancestors);
                } else {
                    state.ancestors.intersect_with(&self.ancestors);
                }
                state.depth = if first { depth } else { state.depth.min(depth) };
                if !state.queued {
                    state.queued = true;
                    self.queue.push_back((cell, index));
                }
            }
        }
        self.ancestors.remove(cell);
    }

    fn flood(&mut self, world: &VisibilityWorld, cell: usize, volume: &Volume) {
        self.flood_visited.clone_from(&self.ancestors);
        self.flood_visited.insert(cell);
        self.flood_stack.push(cell);
        while let Some(cell) = self.flood_stack.pop() {
            self.cells[cell] = true;
            self.tree(world, cell, 0, volume);
            for portal in &world.cells[cell].portals {
                if self.flood_visited.contains(portal.cell)
                    || portal.plane.truncate().dot(self.eye.unwrap()) + portal.plane.w > 0.125
                {
                    continue;
                }
                self.polygon.clone_from(&portal.vertices);
                for &plane in volume.planes() {
                    if !clip_polygon(&self.polygon, plane, &mut self.clipped) {
                        self.polygon.clear();
                        break;
                    }
                    std::mem::swap(&mut self.polygon, &mut self.clipped);
                }
                if !self.polygon.is_empty() {
                    self.flood_visited.insert(portal.cell);
                    self.flood_stack.push(portal.cell);
                }
            }
        }
    }

    fn portal_volume(&self) -> (Volume, bool) {
        let mut min = Vec2::ONE;
        let mut max = -Vec2::ONE;
        let mut large = false;
        // Clipping and merging several paths can add vertices to a source portal.
        let mut first = Vec2::ZERO;
        let mut previous = Vec2::ZERO;
        let mut area = 0.;
        for (index, point) in self.polygon.iter().enumerate() {
            let clip = self.clip * point.extend(1.);
            // Source clip W and its 1/8-inch guard are in inches.
            if clip.w < 0.125 {
                min = -Vec2::ONE;
                max = Vec2::ONE;
                large = true;
                break;
            }
            let projected = clip.truncate().truncate() / clip.w;
            if index == 0 {
                first = projected;
            } else {
                area += previous.perp_dot(projected);
            }
            previous = projected;
            min = min.min(projected);
            max = max.max(projected);
        }
        if !large && (max - min).element_product() * 0.25 >= 0.02 {
            area += previous.perp_dot(first);
            large = area.abs() * 0.125 >= 0.02;
        }
        let mut volume = Volume::default();
        for plane in [
            self.clip.row(0) - self.clip.row(3) * min.x,
            self.clip.row(3) * max.x - self.clip.row(0),
            self.clip.row(1) - self.clip.row(3) * min.y,
            self.clip.row(3) * max.y - self.clip.row(1),
        ] {
            volume.push(normalized(plane));
        }
        if self.polygon.len() <= 10 {
            let eye = self.eye.unwrap();
            let center = self.polygon.iter().sum::<Vec3>() / self.polygon.len() as f32;
            for i in 0..self.polygon.len() {
                let a = self.polygon[i];
                let b = self.polygon[(i + 1) % self.polygon.len()];
                let mut normal = (b - eye).cross(a - eye).normalize_or_zero();
                if normal.dot(center - a) < 0. {
                    normal = -normal;
                }
                if normal != Vec3::ZERO {
                    volume.push(normal.extend(0.001 - normal.dot(a)));
                }
            }
        }
        volume.push(self.near);
        volume.push(self.far);
        (volume, large)
    }

    pub(crate) fn dynamic_visible(&self, world: &VisibilityWorld, bounds: &Bounds) -> bool {
        if !self.base.intersects(bounds) || self.occluded(bounds) {
            return false;
        }
        let mut in_world = false;
        for (cell, &visible) in world.cells.iter().zip(&self.cells) {
            if (0..3)
                .all(|a| bounds[1][a] >= cell.bounds[0][a] && bounds[0][a] <= cell.bounds[1][a])
            {
                in_world = true;
                if visible {
                    return true;
                }
            }
        }
        !in_world
    }
}

pub(crate) fn update_visibility(
    map: Option<Res<MapId>>,
    world: Option<Res<VisibilityWorld>>,
    bsp: Option<Res<super::reflection::ReflectionWorld>>,
    cameras: Query<(&Camera, &GlobalTransform), With<super::GameCamera>>,
    mut visible: ResMut<SourceVisibility>,
) {
    let (Some(world), Some(bsp)) = (world, bsp) else {
        // Table indices and portal hulls belong to one level only. An
        // inactive camera may have already cleared its eye on the last frame.
        if visible.eye.is_some() || !visible.surfaces.is_empty() || !visible.models.is_empty() {
            *visible = SourceVisibility::default();
        }
        return;
    };
    let Ok((camera, transform)) = cameras.single() else {
        return;
    };
    if !camera.is_active {
        if visible.eye.is_some() {
            visible.eye = None;
        }
        return;
    }
    let frame = super::world::source_frame();
    let eye = frame.inverse().transform_point3(transform.translation());
    let clip = camera.clip_from_view()
        * transform.to_matrix().inverse()
        * frame
        * crate::assets::SOURCE_UNIT_METERS.recip();
    if visible.eye == Some(eye) && visible.clip == clip && !world.is_changed() {
        return;
    }
    let forward = frame
        .inverse()
        .transform_vector3(*transform.forward())
        .normalize();
    visible.update(
        &world,
        bsp.cell(eye.to_array()),
        eye,
        clip,
        forward,
        map.as_deref().copied().unwrap_or_default(),
    );
}

pub(crate) fn filter_visibility(
    world: Option<Res<VisibilityWorld>>,
    source: Res<SourceVisibility>,
    mut cameras: Query<&mut VisibleEntities, With<super::GameCamera>>,
    authored: Query<
        (
            &BspSurface,
            Option<&super::native_model::NativeModelSurface>,
        ),
        (
            With<GlobalTransform>,
            Without<NoFrustumCulling>,
            Without<super::world::EditedPlacement>,
        ),
    >,
    dynamic: Query<(&Aabb, &GlobalTransform), Without<NoFrustumCulling>>,
    parents: Query<&ChildOf>,
    edits: Query<(), With<super::world::EditedPlacement>>,
) {
    let Some(world) = world else {
        return;
    };
    if source.eye.is_none() {
        return;
    }
    let frame_inverse = super::world::source_frame().inverse();
    let has_edits = !edits.is_empty();
    for mut camera in &mut cameras {
        for class in [
            TypeId::of::<super::native::NativeWorldSurface>(),
            TypeId::of::<super::native_model::NativeModelSurface>(),
            TypeId::of::<super::native_water::NativeWaterSurface>(),
        ] {
            camera.get_mut(class).retain(|&entity| {
                // Authored draws only need the visibility table. Fetch a parent
                // for edited models and world-space bounds for dynamic draws.
                if let Ok((bsp, model)) = authored.get(entity)
                    && !(has_edits
                        && matches!(bsp, BspSurface::Model(_))
                        && parents
                            .get(entity)
                            .is_ok_and(|p| edits.contains(p.parent())))
                {
                    return match *bsp {
                        BspSurface::World(index) => source.surfaces[index as usize],
                        BspSurface::Model(index) => {
                            source.models[index as usize]
                                && model.is_none_or(|draw| draw.index_count != 0)
                        }
                    };
                }
                let Ok((bounds, transform)) = dynamic.get(entity) else {
                    return true;
                };
                let matrix = frame_inverse * transform.to_matrix();
                let center = matrix.transform_point3(bounds.center.into());
                let extents = Mat3::from_mat4(matrix).abs() * Vec3::from(bounds.half_extents);
                let bounds = [(center - extents).to_array(), (center + extents).to_array()];
                source.dynamic_visible(&world, &bounds)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::{
        GameCamera, native::NativeWorldSurface, native_model::NativeModelSurface,
        world::EditedPlacement,
    };

    fn test_world(model_count: usize) -> VisibilityWorld {
        VisibilityWorld {
            surface_count: 1,
            model_count,
            sorted_surfaces: vec![],
            surface_bounds: vec![],
            model_bounds: vec![],
            cells: vec![],
            occluders: vec![],
        }
    }

    #[test]
    fn visibility_trees_reject_unreachable_shared_and_overflowing_ranges() {
        let mut world = test_world(1);
        let bounds = [[0.; 3]; 2];
        world.surface_bounds.push(bounds);
        world.model_bounds.push(bounds);
        world.sorted_surfaces.push(0);
        let node = |children| Tree {
            bounds,
            children,
            surfaces: [0, 1],
            models: vec![0],
        };
        world.cells.push(Cell {
            bounds,
            trees: vec![node([1, 2]), node([3, 1]), node([0, 0]), node([0, 0])],
            portals: vec![],
        });
        world.validate().unwrap();
        for children in [[3, 1], [2, 1], [usize::MAX, 2], [1, usize::MAX]] {
            world.cells[0].trees[2].children = children;
            assert!(world.validate().is_err());
        }
        world.cells[0].trees[2].children = [0, 0];
        world.cells[0].trees[1].children = [0, 0];
        assert!(world.validate().is_err());
        world.cells[0].trees[1].children = [3, 1];
        world.cells[0].trees[0].surfaces = [1, usize::MAX];
        assert!(world.validate().is_err());
    }

    #[test]
    fn die_rise_keeps_the_rooftop_signs_and_their_tower_in_the_same_view() {
        let world = test_world(0);
        let eye = Vec3::new(2482.68, 339.37, 3080.59);
        let forward = Vec3::new(-0.975123, 0.011463, 0.221368);
        let sign = [[-10001., -2709., -13534.], [-4832., -1456., 5670.]];
        let tower = [[-6463., -3827., -1958.], [-4517., -1187., 5745.]];
        let mut visible = SourceVisibility::default();
        for map in MapId::ALL {
            visible.update(&world, None, eye, Mat4::IDENTITY, forward, map);
            assert!(support(visible.far, &sign) > 0.);
            assert_eq!(support(visible.far, &tower) > 0., map == MapId::DieRise);
        }
    }

    #[test]
    fn large_portal_graph_keeps_distinct_ancestors_and_floods_the_whole_cell_set() {
        let mut world = test_world(0);
        world.surface_count = 0;
        let bounds = [[-1., -1., 0.], [1., 1., 6.]];
        world.cells = (0..140)
            .map(|_| Cell {
                bounds,
                trees: vec![Tree {
                    bounds,
                    children: [0; 2],
                    surfaces: [0; 2],
                    models: vec![],
                }],
                portals: vec![],
            })
            .collect();
        let mut link = |owner: usize, cell, z: f32| {
            world.cells[owner].portals.push(Portal {
                cell,
                plane: Vec4::new(0., 0., 1., -z),
                bounds: [[-0.05, -0.05, z], [0.05, 0.05, z]],
                vertices: vec![
                    Vec3::new(-0.05, -0.05, z),
                    Vec3::new(0.05, -0.05, z),
                    Vec3::new(0.05, 0.05, z),
                    Vec3::new(-0.05, 0.05, z),
                ],
                hull_axes: [Vec3::X, Vec3::Y],
            });
        };
        link(0, 64, 1.);
        link(64, 128, 2.);
        link(128, 0, 3.);
        link(128, 1, 3.);
        link(1, 2, 4.);
        for cell in 3..140 {
            if !matches!(cell, 64 | 128) {
                link(2, cell, 5.);
            }
        }
        world.validate().unwrap();
        let mut visible = SourceVisibility::default();
        for _ in 0..2 {
            visible.update(
                &world,
                Some(0),
                Vec3::ZERO,
                Mat4::IDENTITY,
                Vec3::Z,
                MapId::Origins,
            );
            assert!(visible.cells.iter().all(|shown| *shown));
            assert_eq!(visible.tree_visits, 140);
        }
    }

    #[test]
    fn unloading_a_hidden_level_releases_its_visibility_tables() {
        let mut app = App::new();
        app.insert_resource(SourceVisibility {
            eye: None,
            surfaces: vec![true],
            models: vec![false],
            portal_offsets: vec![0, 1],
            ..default()
        })
        .add_systems(Update, update_visibility);
        app.update();
        let source = app.world().resource::<SourceVisibility>();
        assert!(source.surfaces.is_empty());
        assert!(source.models.is_empty());
        assert!(source.portal_offsets.is_empty());
    }

    #[test]
    fn moved_bsp_draws_are_culled_at_their_new_bounds() {
        let mut app = App::new();
        let mut source = SourceVisibility {
            eye: Some(Vec3::ZERO),
            surfaces: vec![false],
            ..default()
        };
        source.base.push(Vec4::X);
        app.insert_resource(source)
            .insert_resource(test_world(1))
            .add_systems(Update, filter_visibility);
        let surface = |x: f32| {
            (
                BspSurface::World(0),
                Aabb::default(),
                GlobalTransform::from_translation(Vec3::X * x),
            )
        };
        let original = app.world_mut().spawn(surface(1.)).id();
        let entered = app.world_mut().spawn((surface(1.), EditedPlacement)).id();
        let left = app.world_mut().spawn((surface(-1.), EditedPlacement)).id();
        let class = TypeId::of::<NativeWorldSurface>();
        let mut visible = VisibleEntities::default();
        visible.get_mut(class).extend([original, entered, left]);

        // An edited static prop carries its edit marker on the owner, not
        // each draw. Its original model cell is invisible from this view.
        app.world_mut().resource_mut::<SourceVisibility>().models = vec![false];
        let owner = app.world_mut().spawn(EditedPlacement).id();
        let model = app
            .world_mut()
            .spawn((
                ChildOf(owner),
                BspSurface::Model(0),
                Aabb::default(),
                GlobalTransform::from_translation(Vec3::X),
            ))
            .id();
        let model_class = TypeId::of::<NativeModelSurface>();
        visible.push(model, model_class);
        let camera = app.world_mut().spawn((GameCamera, visible)).id();
        app.update();
        assert_eq!(
            app.world()
                .get::<VisibleEntities>(camera)
                .unwrap()
                .get(class),
            &[entered]
        );
        let draws = app.world().get::<VisibleEntities>(camera).unwrap();
        assert_eq!(draws.get(model_class), &[model]);
        app.world_mut()
            .entity_mut(owner)
            .remove::<EditedPlacement>();
        app.update();
        let draws = app.world().get::<VisibleEntities>(camera).unwrap();
        assert!(draws.is_empty(model_class));
    }

    #[test]
    fn static_draws_use_their_own_visibility_table() {
        let mut app = App::new();
        app.insert_resource(test_world(2))
            .insert_resource(SourceVisibility {
                eye: Some(Vec3::ZERO),
                surfaces: vec![false],
                models: vec![true, false],
                ..default()
            })
            .add_systems(Update, filter_visibility);
        let world = app.world_mut();
        let class = TypeId::of::<NativeModelSurface>();
        let mut visible = VisibleEntities::default();
        let [first, _, last] = [0, 1, 0].map(|index| {
            let draw = world
                .spawn((GlobalTransform::IDENTITY, BspSurface::Model(index)))
                .id();
            visible.push(draw, class);
            draw
        });
        let wall = world
            .spawn((GlobalTransform::IDENTITY, BspSurface::World(0)))
            .id();
        let wall_class = TypeId::of::<NativeWorldSurface>();
        visible.push(wall, wall_class);
        let camera = world.spawn((GameCamera, visible)).id();
        app.update();
        let visible = app.world().get::<VisibleEntities>(camera).unwrap();
        assert_eq!(visible.get(class), &[first, last]);
        assert!(visible.is_empty(wall_class));
    }
}
