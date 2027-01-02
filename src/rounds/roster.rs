//! Map-specific spawn choices. Keep the source order inside a character
//! and the sorted archetype and character order used by seeded sessions.
use crate::{
    access::ActorSpawnerDefinition, assets::GameDefinition, gameplay::Session, maps::MapId,
    origins::EnemyDefinition, session::SessionId,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct Archetype {
    characters: BTreeMap<u8, Character>,
    spawners: Vec<usize>,
}

struct Character {
    counter: usize,
    variants: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Roster {
    pub(super) session: Option<SessionId>,
    pub(super) first_round_started: bool,
    source: Option<usize>,
    archetypes: Vec<Archetype>,
    counts: Vec<u64>,
}

pub(super) struct Selection<'a> {
    pub enemy: &'a EnemyDefinition,
    pub spawner: &'a ActorSpawnerDefinition,
    counter: usize,
}

impl Roster {
    pub(super) fn new(session: SessionId, game: &GameDefinition) -> Self {
        let mut source = None;
        let mut archetypes = BTreeMap::<&str, Archetype>::new();
        let mut counters = BTreeMap::new();
        for (i, enemy) in game.content.enemies.iter().enumerate() {
            if game.map.assets() == MapId::Origins && enemy.family != "german" {
                continue;
            }
            let Some(index) = enemy.character_index else {
                continue;
            };
            source.get_or_insert(i);
            // Several heads/bodies can share a character index. Different
            // archetypes in the same character group also share its count.
            let next = counters.len();
            let counter = *counters
                .entry((&enemy.character_group, index))
                .or_insert(next);
            let group = archetypes.entry(&enemy.archetype).or_default();
            group
                .characters
                .entry(index)
                .or_insert_with(|| Character {
                    counter,
                    variants: Vec::new(),
                })
                .variants
                .push(i);
        }
        for (i, spawner) in game.access.spawners.iter().enumerate() {
            if let Some(group) = archetypes.get_mut(spawner.archetype.as_str()) {
                group.spawners.push(i);
            }
        }
        Self {
            session: Some(session),
            first_round_started: false,
            source,
            archetypes: archetypes.into_values().collect(),
            counts: vec![0; counters.len()],
        }
    }

    pub(super) fn source<'a>(&self, game: &'a GameDefinition) -> Option<&'a EnemyDefinition> {
        game.content.enemies.get(self.source?)
    }

    pub(super) fn choose<'a>(
        &self,
        game: &'a GameDefinition,
        session: &mut Session,
    ) -> Result<Selection<'a>, &'static str> {
        let group = session.draw(&self.archetypes).ok_or("archetype")?;
        let minimum = group
            .characters
            .values()
            .map(|c| self.counts[c.counter])
            .min()
            .ok_or("archetype")?;
        let mut eligible = group
            .characters
            .values()
            .filter(|c| self.counts[c.counter] == minimum);
        let n = eligible.clone().count();
        let character = eligible
            .nth(session.random() as usize % n)
            .ok_or("archetype")?;
        let variant = *session
            .draw(&character.variants)
            .ok_or("character variant")?;
        let spawner = *session.draw(&group.spawners).ok_or("native spawner")?;
        Ok(Selection {
            enemy: &game.content.enemies[variant],
            spawner: &game.access.spawners[spawner],
            counter: character.counter,
        })
    }

    // Failed entrance and budget checks must not consume a character.
    pub(super) fn admit(&mut self, selection: &Selection) {
        self.counts[selection.counter] += 1;
    }
}

#[cfg(test)]
fn game() -> GameDefinition {
    let mut game = crate::test_support::GAME.clone();
    game.content.enemies = crate::test_support::ACTORS.enemies.clone();
    game.access =
        serde_json::from_str(include_str!("../../gameplay/origins/access_spawns.json")).unwrap();
    game
}

#[test]
fn source_variants_stay_balanced_across_rejections_and_sparse_indices() {
    let mut game = game();
    let mut session = Session::default();
    let mut roster = Roster::new(SessionId(1), &game);
    for i in 0..1000 {
        let selected = roster.choose(&game, &mut session).unwrap();
        assert_eq!(selected.enemy.archetype, selected.spawner.archetype);
        if i % 5 != 2 {
            roster.admit(&selected);
        }
    }
    assert_eq!(roster.counts.iter().sum::<u64>(), 800);
    for group in &roster.archetypes {
        let counts = group.characters.values().map(|c| roster.counts[c.counter]);
        assert!(counts.clone().max().unwrap() - counts.min().unwrap() <= 1);
    }
    let mut enemy = roster.source(&game).unwrap().clone();
    enemy.character_index = Some(u8::MAX);
    game.content.enemies = vec![enemy];
    let mut sparse = Roster::new(SessionId(2), &game);
    let selected = sparse.choose(&game, &mut session).unwrap();
    sparse.admit(&selected);
    assert_eq!(sparse.counts, [1]);
    game.access.spawners.clear();
    let unavailable = Roster::new(SessionId(3), &game);
    assert!(matches!(
        unavailable.choose(&game, &mut session),
        Err("native spawner")
    ));
    assert_eq!(unavailable.counts, [0]);
}
