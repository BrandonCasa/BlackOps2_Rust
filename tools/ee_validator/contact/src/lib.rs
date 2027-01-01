//! Strict triangle crossings between animated hand skins and rigid attachments.
//! Both meshes live in the attachment's own local millimetre coordinates.
use glam::Vec3;

pub type Triangle = [Vec3; 3];

#[derive(Clone, Copy)]
struct Bounds {
    lo: Vec3,
    hi: Vec3,
}
impl Bounds {
    fn from([a, b, c]: Triangle) -> Self {
        Self {
            lo: a.min(b).min(c),
            hi: a.max(b).max(c),
        }
    }
    fn covers(&self, other: Self) -> bool {
        self.lo.cmple(other.hi).all() && self.hi.cmpge(other.lo).all()
    }
}

enum Children {
    Leaf(Vec<Triangle>),
    Fork(Box<[Tree; 2]>),
}
pub struct Tree {
    b: Bounds,
    children: Children,
}

impl Tree {
    pub fn build(tris: &mut [Triangle]) -> Self {
        assert!(!tris.is_empty());
        let mut b = Bounds::from(tris[0]);
        for &t in &tris[1..] {
            let m = Bounds::from(t);
            b.lo = b.lo.min(m.lo);
            b.hi = b.hi.max(m.hi);
        }
        let children = if tris.len() <= 8 {
            Children::Leaf(tris.to_vec())
        } else {
            let axis = (b.hi - b.lo).max_position();
            let mid = tris.len() / 2;
            let centroid = |t: &Triangle| t[0][axis] + t[1][axis] + t[2][axis];
            tris.select_nth_unstable_by(mid, |a, b| centroid(a).total_cmp(&centroid(b)));
            let (l, r) = tris.split_at_mut(mid);
            Children::Fork(Box::new([Self::build(l), Self::build(r)]))
        };
        Self { b, children }
    }
    pub fn crossings(&self, tri: Triangle, cb: &mut impl FnMut(Vec3)) {
        self.visit(tri, Bounds::from(tri), cb)
    }
    fn visit(&self, t: Triangle, bounds: Bounds, cb: &mut impl FnMut(Vec3)) {
        if !self.b.covers(bounds) {
            return;
        }
        match &self.children {
            Children::Leaf(tris) => {
                for &other in tris {
                    if bounds.covers(Bounds::from(other)) {
                        if let Some(p) = split(t, other).or_else(|| split(other, t)) {
                            cb(p)
                        }
                    }
                }
            }
            Children::Fork(nodes) => {
                nodes[0].visit(t, bounds, cb);
                nodes[1].visit(t, bounds, cb);
            }
        }
    }
}

// Test both sets of edges. A hand may cross a thin lever between skin
// vertices, so testing just bones or signed distances at skin vertices misses it.
fn split(t: Triangle, [a, b, c]: Triangle) -> Option<Vec3> {
    let u = b - a;
    let v = c - a;
    let n = u.cross(v);
    let d = t.map(|p| n.dot(p - a));
    let tol = n.length() * 0.0001; // 0.1 micron in the source coordinates
    if !d.iter().any(|x| *x > tol) || !d.iter().any(|x| *x < -tol) {
        return None;
    }
    for i in 0..3 {
        let j = (i + 1) % 3;
        if d[i] * d[j] > 0. || d[i] == d[j] {
            continue;
        }
        let p = t[i].lerp(t[j], d[i] / (d[i] - d[j]));
        if n.dot(u.cross(p - a)) >= 0.
            && n.dot((c - b).cross(p - b)) >= 0.
            && n.dot((a - c).cross(p - c)) >= 0.
        {
            return Some(p);
        }
    }
    None
}

#[test]
fn pierced_between_vertices_but_no_hit_for_resting_contact() {
    let blade = [Vec3::ZERO, Vec3::X, Vec3::Y];
    let skin = [
        Vec3::new(0.2, 0.2, -1.),
        Vec3::new(0.2, 0.2, 1.),
        Vec3::new(2., 2., 0.),
    ];
    for (a, b) in [(blade, skin), (skin, blade)] {
        let tree = Tree::build(&mut [a; 15]);
        let mut cut = false;
        tree.crossings(b, &mut |_| cut = true);
        assert!(cut);
        tree.crossings(a, &mut |_| panic!("coplanar contact"));
        tree.crossings(b.map(|p| p + Vec3::Y * 5.), &mut |_| panic!("disjoint"));
    }
}
