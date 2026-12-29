//! Script entities from the exported map. Build lookup tables once the
//! collision data is attached, then share the immutable rows across sessions.
use super::{GameDefinition, INCH, prop};
use crate::origins::ZoneId;
use avian3d::{collision::collider::contact_query, prelude::Collider};
use bevy::{platform::collections::HashMap, prelude::*};

#[derive(Clone)]
pub(crate) struct Site {
    pub id: u32,
    pub pose: Transform,
    pub fields: std::collections::BTreeMap<String, String>,
    pub collider: Option<Collider>,
}

pub(crate) fn source_vector(text: &str) -> Option<Vec3> {
    let mut fields = text.split_whitespace();
    let mut next = || fields.next()?.parse::<f32>().ok();
    let value = Vec3::new(next()?, next()?, next()?);
    (fields.next().is_none() && value.is_finite()).then_some(value)
}

impl Site {
    pub(super) fn script_offset(&self) -> Vec3 {
        let raw = self.get("script_vector");
        let v = source_vector(raw)
            .unwrap_or_else(|| panic!("Invalid script_vector on site {} ({raw})", self.id));
        Vec3::new(v.x, v.z, -v.y) * INCH
    }

    pub(super) fn get(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", String::as_str)
    }
    pub(super) fn named(&self, name: &str) -> bool {
        self.get("targetname") == name
    }
    pub(super) fn model(&self) -> &str {
        self.get("model")
    }
    pub(super) fn class(&self) -> &str {
        self.get("classname")
    }
    pub(super) fn spawn(
        &self,
        commands: &mut Commands,
        game: &GameDefinition,
        server: &AssetServer,
    ) -> Entity {
        prop(commands, game, server, self.model(), self.pose)
    }
}

impl GameDefinition {
    /// Follow a single target at a time, in source order. Resolve the next
    /// node lazily as some paths end at an explicit stop before the last link.
    pub(super) fn site_chain<'a>(&'a self, first: &'a Site) -> impl Iterator<Item = &'a Site> {
        let mut target = None;
        let mut remaining = self.sites.len();
        std::iter::from_fn(move || {
            let site = match target {
                None => first,
                Some("") => return None,
                Some(name) => self.site(name),
            };
            assert!(
                remaining > 0,
                "Circular script path from site {} to {}",
                first.id,
                site.id
            );
            remaining -= 1;
            target = Some(site.get("target"));
            Some(site)
        })
    }

    pub(super) fn site(&self, name: &str) -> &Site {
        self.sites
            .named(name)
            .next()
            .unwrap_or_else(|| panic!("{} missing script target {name}", self.map.title()))
    }
}

// Authored order is significant to puzzle sequences, seeded random choices
// and stored surface indices. Index the rows without reordering them.
#[derive(Default)]
pub(crate) struct Sites {
    rows: Vec<Site>,
    by_name: HashMap<String, Vec<usize>>,
    by_id: HashMap<u32, usize>,
}

impl Sites {
    pub(crate) fn new(rows: Vec<Site>) -> Self {
        let mut by_name = HashMap::<String, Vec<usize>>::default();
        let mut by_id = HashMap::with_capacity(rows.len());
        for (index, site) in rows.iter().enumerate() {
            by_name
                .entry_ref(site.get("targetname"))
                .or_default()
                .push(index);
            by_id.entry(site.id).or_insert(index);
        }
        Self {
            rows,
            by_name,
            by_id,
        }
    }

    pub(super) fn spawners<'a>(
        &'a self,
        kind: &'a str,
    ) -> impl Iterator<Item = (&'a Site, ZoneId)> {
        self.iter()
            .filter(move |s| s.get("script_noteworthy") == kind)
            .filter_map(|site| {
                let zone = site.get("targetname").strip_suffix("_spawners")?;
                Some((site, ZoneId(zone.replacen("zone_", "zone.", 1))))
            })
    }

    pub(super) fn named<'a>(
        &'a self,
        target: &str,
    ) -> impl ExactSizeIterator<Item = &'a Site> + DoubleEndedIterator + Clone + use<'a> {
        self.by_name
            .get(target)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|&index| &self.rows[index])
    }

    pub(super) fn by_id(&self, id: u32) -> Option<&Site> {
        self.by_id.get(&id).map(|&index| &self.rows[index])
    }
}

impl std::ops::Deref for Sites {
    type Target = [Site];

    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

#[derive(Clone)]
pub(super) struct Volume {
    pub(super) shape: Collider,
    pub(super) pose: Transform,
}

impl Volume {
    pub(super) fn new(site: &Site) -> Self {
        Self {
            shape: site.collider.clone().unwrap_or_else(|| {
                panic!(
                    "Missing brush for site {} ({} {})",
                    site.id,
                    site.get("targetname"),
                    site.model()
                )
            }),
            pose: site.pose,
        }
    }

    pub(super) fn touches(&self, pose: &Transform, shape: &Collider) -> bool {
        contact_query::intersection_test(
            &self.shape,
            self.pose.translation,
            self.pose.rotation,
            shape,
            pose.translation,
            pose.rotation,
        )
        .unwrap_or(false)
    }

    pub(super) fn contains(&self, point: Vec3) -> bool {
        self.shape
            .contains_point(self.pose.translation, self.pose.rotation, point)
    }
}

#[cfg(test)]
pub(super) fn path_fixture(nodes: &[(&str, &str, &str)]) -> GameDefinition {
    let mut game = crate::test_support::GAME.clone();
    game.sites = Sites::new(
        nodes
            .iter()
            .enumerate()
            .map(|(id, &(name, target, note))| Site {
                id: id as u32,
                pose: Transform::from_xyz(id as f32, 0., 0.),
                fields: [
                    ("classname".into(), "info_vehicle_node".into()),
                    ("targetname".into(), name.into()),
                    ("target".into(), target.into()),
                    ("script_noteworthy".into(), note.into()),
                ]
                .into(),
                collider: None,
            })
            .collect(),
    )
    .into();
    game
}

#[test]
fn source_coordinates_have_three_finite_components() {
    assert_eq!(
        source_vector("  3.5 -2\t0  "),
        Some(Vec3::new(3.5, -2., 0.))
    );
    for bad in ["", "1 2", "1 2 3 4", "1 -inf 3", "x 2 3", "0 0 NaN"] {
        assert!(source_vector(bad).is_none(), "{bad}");
    }
}

#[test]
fn rotated_trigger_distinguishes_body_contact_from_center_containment() {
    let volume = Volume {
        shape: Collider::cuboid(6., 2., 1.),
        pose: Transform::from_xyz(3., 2., 1.)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
    };
    let player = Collider::capsule(0.3, 1.);
    for (offset, inside, touches) in [
        (Vec3::Z * 2.5, true, true),
        (Vec3::X * 2.5, false, false),
        (Vec3::X * 0.6, false, true),
    ] {
        let pose = Transform::from_translation(volume.pose.translation + offset);
        assert_eq!(volume.contains(pose.translation), inside);
        assert_eq!(volume.touches(&pose, &player), touches);
    }
}

#[test]
fn lookup_preserves_source_order_and_the_first_matching_id() {
    let site = |id, target: Option<&str>, x| Site {
        id,
        pose: Transform::from_xyz(x, 0., 0.),
        fields: target
            .into_iter()
            .map(|name| ("targetname".to_owned(), name.to_owned()))
            .collect(),
        collider: None,
    };
    let sites = Sites::new(vec![
        site(7, Some("lift"), 1.),
        site(2, None, 2.),
        site(3, Some("lift"), 3.),
        site(7, Some("Lift"), 4.),
        site(0, Some(""), 5.),
    ]);
    for target in ["lift", "Lift", "", "missing"] {
        let expected: Vec<_> = sites
            .iter()
            .filter(|s| s.named(target))
            .map(|s| s.pose.translation.x)
            .collect();
        let matches = sites.named(target);
        assert_eq!(matches.len(), expected.len());
        assert_eq!(
            matches.map(|s| s.pose.translation.x).collect::<Vec<_>>(),
            expected
        );
    }
    assert_eq!(sites.by_id(7).unwrap().pose.translation.x, 1.);
    assert!(sites.by_id(1).is_none());
}
