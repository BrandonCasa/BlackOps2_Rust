//! Check sparse edits against the unchanged graph and one collision snapshot.
//! Repair mode exposes topology only. It never authorizes a commit.
use super::{Graph, Ground, Link, LinkKind, Point, Validation, ZombiePaths};
use bevy::math::Vec3Swizzles;

/// Only the editor's single-operation transaction can narrow validation.
/// Scene loads, changed collision, undo and Play always check everything.
#[derive(Clone, Copy)]
pub(super) enum Check<'a> {
    All,
    Repair(&'a str),
    Node(&'a str),
    Link(&'a str, &'a str),
    Cut,
}

impl Check<'_> {
    fn segment(self, a: &str, b: &str) -> bool {
        match self {
            Self::All | Self::Repair(_) => true,
            Self::Node(id) => a == id || b == id,
            Self::Link(from, to) => a == from && b == to,
            Self::Cut => false,
        }
    }
}

impl LinkKind {
    fn is_walk(self) -> bool {
        matches!(self, Self::Walk | Self::Authored)
    }
}

impl Graph {
    pub(super) fn resolve(
        &self,
        paths: &ZombiePaths,
        ground: &Ground,
        check: Check<'_>,
    ) -> Result<Self, String> {
        let (mut graph, touched) = self.with_points(paths)?;
        graph.check_points(ground, &touched, check)?;
        graph.apply_links(self, paths, check)?;
        // Moving points or adding connections cannot destroy reachability.
        // Extend always attaches a new waypoint in both directions.
        if matches!(check, Check::All | Check::Repair(_) | Check::Cut) {
            graph.check_detours(paths, self.points.len())?;
        }
        graph.validation = if let Check::Repair(id) = check {
            let index = graph.index(id)?;
            graph.editable(index)?;
            if !touched[index] && !paths.linked.iter().any(|(a, b)| a == id || b == id) {
                return Err("Find a moved node, a waypoint or the end of an added walk.".into());
            }
            Validation::Repair(index)
        } else {
            graph.check_walks(ground, &touched, check)?;
            Validation::Checked(ground.version.clone())
        };
        graph.edits = paths.clone();
        Ok(graph)
    }

    fn with_points(&self, paths: &ZombiePaths) -> Result<(Self, Vec<bool>), String> {
        let mut graph = self.clone();
        let mut touched = vec![false; self.points.len()];
        for (id, &position) in &paths.moved {
            let node = self.index(id)?;
            self.editable(node)?;
            graph.points[node].position = position;
            touched[node] = true;
        }
        for (id, added) in &paths.added {
            if !id.strip_prefix("node.editor.").is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
            }) {
                return Err(format!("Invalid custom path node ID {id}"));
            }
            let anchor = self.index(&added.anchor)?;
            let parent = self.editable(anchor)?;
            graph.push(Point {
                id: id.clone(),
                zone: parent.zone.clone(),
                position: added.position,
                fixed: None,
                custom: true,
                anchor,
            })?;
            touched.push(true);
        }
        Ok((graph, touched))
    }

    fn check_points(
        &self,
        ground: &Ground,
        touched: &[bool],
        check: Check<'_>,
    ) -> Result<(), String> {
        for (index, node) in self.points.iter().enumerate() {
            let inspect = match check {
                Check::Repair(_) => {
                    if touched[index] && !ground.near_map(node.position) {
                        return Err(format!("{} lies outside the loaded map.", node.id));
                    }
                    false
                }
                Check::All => touched[index],
                Check::Node(id) => node.id == id,
                _ => false,
            };
            if !inspect {
                continue;
            }
            if touched[index] {
                ground
                    .check_node(node)
                    .map_err(|why| format!("{}: {why}", node.id))?;
            }
            // Resetting a native node can overlap a custom waypoint placed
            // where it used to be. Compare that pair on reset too.
            if let Some(other) = self.points.iter().enumerate().find_map(|(i, point)| {
                (i != index
                    && (touched[index] || touched[i])
                    && (node.position.y - point.position.y).abs() < ground.height()
                    && node.position.xz().distance_squared(point.position.xz()) < 0.25 * 0.25)
                    .then_some(point)
            }) {
                return Err(format!(
                    "{} is too close to {}. Place walking nodes at least 25 cm apart.",
                    node.id, other.id
                ));
            }
        }
        Ok(())
    }

    fn apply_links(
        &mut self,
        base: &Self,
        paths: &ZombiePaths,
        check: Check<'_>,
    ) -> Result<(), String> {
        for (a, b) in &paths.unlinked {
            let from = base.index(a)?;
            let to = base.index(b)?;
            base.editable(from)?;
            base.editable(to)?;
            let edges = &mut self.outgoing[from];
            let Some(slot) = edges
                .iter()
                .position(|e| e.to == to && e.kind == LinkKind::Walk)
            else {
                return Err(format!(
                    "Cannot cut {a} to {b}. Only walking links inside a single zone can be removed."
                ));
            };
            edges.remove(slot);
            if edges.iter().any(|edge| edge.to == to) {
                return Err(format!("Ambiguous source link {a} to {b}"));
            }
        }
        for pair in &paths.linked {
            let (a, b) = pair;
            let from = self.index(a)?;
            let to = self.index(b)?;
            let start = self.editable(from)?;
            let end = self.editable(to)?;
            if from == to
                || self.outgoing[from].iter().any(|edge| edge.to == to)
                || paths.unlinked.contains(pair)
            {
                return Err(format!("Invalid or duplicate link {a} to {b}"));
            }
            let new_route = matches!(check, Check::All | Check::Repair(_) | Check::Link(..))
                && check.segment(a, b);
            if start.zone != end.zone || (new_route && !base.walk_reaches(start.anchor, end.anchor))
            {
                return Err(format!(
                    "{a} to {b} would cross a zone, door or one-way obstacle. Choose nodes in the same walking area."
                ));
            }
            self.outgoing[from].push(Link {
                to,
                kind: LinkKind::Authored,
            });
        }
        Ok(())
    }

    // Check each directed walk separately. The motor's climb and descent
    // limits differ, and only an original boundary link can cross zones.
    fn check_walks(
        &self,
        ground: &Ground,
        touched: &[bool],
        check: Check<'_>,
    ) -> Result<(), String> {
        if matches!(check, Check::Cut) {
            return Ok(());
        }
        for (from, links) in self.outgoing.iter().enumerate() {
            let a = &self.points[from];
            for &Link { to, kind } in links {
                if !touched[from] && !touched[to] && kind != LinkKind::Authored {
                    continue;
                }
                let b = &self.points[to];
                if check.segment(&a.id, &b.id) {
                    ground
                        .check_walk(a.position, b.position, kind.is_walk().then_some(&a.zone))
                        .map_err(|why| format!("{} to {}: {why}", a.id, b.id))?;
                }
            }
        }
        Ok(())
    }

    fn walks(&self, from: usize) -> impl Iterator<Item = usize> {
        self.outgoing[from]
            .iter()
            .filter(|link| link.kind.is_walk())
            .map(|link| link.to)
    }

    /// Reachability here deliberately excludes every jump, gate and zone
    /// boundary. A walking shortcut must already be possible with doors shut.
    pub(super) fn walk_reaches(&self, start: usize, goal: usize) -> bool {
        if start == goal {
            return true;
        }
        let mut seen = vec![false; self.points.len()];
        seen[start] = true;
        let mut open = vec![start];
        while let Some(node) = open.pop() {
            for to in self.walks(node) {
                if seen[to] {
                    continue;
                }
                if to == goal {
                    return true;
                }
                seen[to] = true;
                open.push(to);
            }
        }
        false
    }

    fn check_detours(&self, paths: &ZombiePaths, source_count: usize) -> Result<(), String> {
        if paths.added.is_empty() && paths.unlinked.is_empty() {
            return Ok(());
        }
        // One component pass for every custom node, instead of two graph
        // searches per waypoint. A group shares paths in both directions.
        let groups = self.walk_components();
        for (index, node) in self.points.iter().enumerate().skip(source_count) {
            if groups[index] != groups[node.anchor] {
                return Err(format!(
                    "{} needs a way in and a way back to the original graph.",
                    node.id
                ));
            }
        }
        for (a, b) in &paths.unlinked {
            let (from, to) = (self.index(a)?, self.index(b)?);
            // Crossing components is fine for a genuinely one-way detour.
            if groups[from] != groups[to] && !self.walk_reaches(from, to) {
                return Err(format!(
                    "No detour from {a} to {b}. Make a replacement path first."
                ));
            }
        }
        Ok(())
    }

    // Iterative Kosaraju. Long custom chains must not consume the thread
    // stack. Neither pass can use zone boundaries, closed doors or jumps.
    pub(super) fn walk_components(&self) -> Vec<usize> {
        let count = self.points.len();
        let mut seen = vec![false; count];
        let mut reverse = vec![Vec::new(); count];
        let mut order = Vec::with_capacity(count);
        let mut stack = Vec::new();
        for root in 0..count {
            if seen[root] {
                continue;
            }
            stack.push((root, false));
            while let Some((node, finishing)) = stack.pop() {
                if finishing {
                    order.push(node);
                } else if !std::mem::replace(&mut seen[node], true) {
                    stack.push((node, true));
                    for to in self.walks(node) {
                        reverse[to].push(node);
                        if !seen[to] {
                            stack.push((to, false));
                        }
                    }
                }
            }
        }
        let mut group = vec![usize::MAX; count];
        let mut open = Vec::new();
        for root in order.into_iter().rev() {
            if group[root] != usize::MAX {
                continue;
            }
            group[root] = root;
            open.push(root);
            while let Some(node) = open.pop() {
                for &previous in &reverse[node] {
                    if group[previous] == usize::MAX {
                        group[previous] = root;
                        open.push(previous);
                    }
                }
            }
        }
        group
    }
}
