//! Script entities from the exported map. Build lookup tables once the
//! collision data is attached, then share the immutable rows across sessions.
use super::{GameDefinition, prop};
use bevy::{platform::collections::HashMap, prelude::*};

#[derive(Clone)]
pub(crate) struct Site {
    pub id: u32,
    pub pose: Transform,
    pub fields: std::collections::BTreeMap<String, String>,
    pub collider: Option<avian3d::prelude::Collider>,
}

impl Site {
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
