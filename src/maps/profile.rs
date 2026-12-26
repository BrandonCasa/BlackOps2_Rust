//! Local Victis progress. BRP sessions are isolated from the player's save.
use super::*;
use crate::weapons::AmmoSnapshot;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Side {
    Maxis,
    Richtofen,
}

#[derive(Resource, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Profile {
    pub card: Option<MapId>,
    tables: [bool; 3],
    swipes: [bool; 3],
    towers: [Option<Side>; 3],
    pub(super) balance: u32,
    pub(super) locker: Option<AmmoSnapshot>,
}

#[derive(Resource, Default)]
struct Store(Option<PathBuf>);

impl MapId {
    fn index(self) -> usize {
        match self {
            Self::TranZit => 0,
            Self::DieRise => 1,
            Self::Buried => 2,
            Self::Origins => unreachable!("Origins has no Navcard reader"),
        }
    }
    fn needed(self) -> Self {
        match self {
            Self::TranZit => Self::Buried,
            Self::DieRise => Self::TranZit,
            Self::Buried => Self::DieRise,
            Self::Origins => unreachable!(),
        }
    }
}

impl Profile {
    pub fn applied(&self, map: MapId) -> bool {
        self.swipes[map.index()]
    }
    pub fn tower(&self, map: MapId) -> Option<Side> {
        self.towers[map.index()]
    }
    pub fn complete(&mut self, map: MapId, side: Side) {
        self.towers[map.index()] = Some(side);
    }
    pub fn linked(&self, side: Side) -> bool {
        self.swipes.iter().all(|applied| *applied)
            && self.towers.iter().all(|owner| *owner == Some(side))
    }
    pub fn reset_towers(&mut self) {
        self.towers = [None; 3];
        self.swipes = [false; 3];
    }

    fn load() -> (Self, Store) {
        let path = if let Some(report) = std::env::var_os("ORIGINS_VALIDATOR_REPORT") {
            std::env::var_os("ORIGINS_VALIDATOR_PROFILE")
                .map(PathBuf::from)
                .or_else(|| Some(PathBuf::from(report).join("victis.json")))
        } else {
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Origins/victis.json"))
        };
        let Some(path) = path else {
            return default();
        };
        match fs::read(&path).and_then(|data| serde_json::from_slice(&data).map_err(Into::into)) {
            Ok(profile) => (profile, Store(Some(path))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (default(), Store(Some(path)))
            }
            Err(error) => {
                warn!(
                    "Unable to read {}. Progress saving disabled: {error}",
                    path.display()
                );
                default()
            }
        }
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let staging = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| {
            let mut f = fs::File::create(&staging)?;
            f.write_all(&serde_json::to_vec_pretty(self)?)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&staging, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&staging);
        }
        result
    }
}

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        let (profile, store) = Profile::load();
        app.insert_resource(profile)
            .insert_resource(store)
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(SessionSetup::Player),
            )
            .add_systems(FixedUpdate, (swipe, refresh).chain().in_set(UseMap))
            .add_systems(Last, save);
    }
}

fn save(profile: Res<Profile>, store: Res<Store>) {
    if profile.is_changed()
        && !profile.is_added()
        && let Some(path) = store.0.as_deref()
        && let Err(error) = profile.write(path)
    {
        warn!("Could not save {}: {error}", path.display());
    }
}

#[derive(Component)]
struct Card {
    origin: MapId,
    delay: f32,
}
#[derive(Component, Default)]
struct Reader {
    delay: f32,
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    assets: Res<AssetServer>,
    profile: Res<Profile>,
    session: Res<crate::gameplay::Session>,
    mut assembly: ResMut<Assembly>,
    parts: Query<(Entity, &Part)>,
    benches: Query<&assembly::Bench>,
) {
    if !session.difficulty.quests_enabled() {
        return;
    }
    let map = game.map;
    if profile.card != Some(map) {
        let (origin, roll) = match map {
            MapId::TranZit => (Vec3::new(-6245., -55.35, -5479.5), 0f32),
            MapId::DieRise => (Vec3::new(1743., 3244.5, -1070.), 0.),
            MapId::Buried => (Vec3::new(2990., 123.75, -287.75), 71.99),
            _ => return,
        };
        let t = Transform::from_translation(origin * INCH)
            .with_rotation(Quat::from_rotation_x(roll.to_radians()));
        let e = prop(&mut commands, &game, &assets, "p6_zm_keycard", t);
        let mut site = UseSite::new("pick up Navcard").disabled();
        site.reach = 84. * INCH;
        commands.entity(e).insert((
            Card {
                origin: map,
                delay: 1.,
            },
            site,
        ));
    }
    if profile.tables[map.index()] {
        for (id, part) in &parts {
            if part.recipe == Recipe::Table {
                assembly.attached.push(part.clone());
                commands.entity(id).despawn();
            }
        }
        assembly.completed.insert(Recipe::Table);
        for bench in &benches {
            if bench.recipe == Recipe::Table
                && let Some(result) = bench.result
            {
                commands.entity(result).insert(Visibility::Inherited);
            }
        }
    }
    commands.spawn((
        SessionEntity,
        game.site("sq_common_key").pose,
        Reader::default(),
        UseSite::new("insert Navcard").disabled(),
    ));
}

fn refresh(
    time: Res<Time<Fixed>>,
    map: Res<MapId>,
    assembly: Res<Assembly>,
    mut profile: ResMut<Profile>,
    mut cards: Query<(&mut Card, &mut UseSite)>,
    mut readers: Query<(&mut Reader, &mut UseSite), Without<Card>>,
) {
    for (mut card, mut site) in &mut cards {
        if card.delay > 0. {
            card.delay -= time.delta_secs();
        }
        if card.delay <= 0. && (!site.enabled || profile.is_changed()) {
            let action = if profile.card.is_none() {
                "pick up"
            } else {
                "swap for"
            };
            site.prompt(format!("{action} {} Navcard", card.origin.title()), 0.);
        }
    }
    if !assembly.built(Recipe::Table) {
        return;
    }
    let i = map.index();
    if !profile.tables[i] {
        profile.tables[i] = true;
    }
    for (mut reader, mut site) in &mut readers {
        if reader.delay > 0. {
            reader.delay -= time.delta_secs();
            if reader.delay > 0. {
                continue;
            }
        }
        if profile.swipes[i] {
            site.enabled = false;
        } else if !site.enabled || site.hint {
            site.prompt("insert Navcard", 0.);
        }
    }
}

fn swipe(
    mut commands: Commands,
    mut activations: MessageReader<Activated>,
    map: Res<MapId>,
    mut profile: ResMut<Profile>,
    mut cards: Query<(&mut Card, &Transform, &mut UseSite)>,
    mut readers: Query<(&mut Reader, &Transform, &mut UseSite), Without<Card>>,
) {
    for &Activated(e) in activations.read() {
        if let Ok((mut card, t, mut site)) = cards.get_mut(e) {
            if let Some(origin) = profile.card.replace(card.origin) {
                card.origin = origin;
                card.delay = 1.;
                site.enabled = false;
            } else {
                commands.entity(e).despawn();
            }
            sound(&mut commands, "zmb_buildable_piece_add", t.translation);
        } else if let Ok((mut reader, t, mut site)) = readers.get_mut(e) {
            if profile.card == Some(map.needed()) {
                profile.swipes[map.index()] = true;
                profile.card = None;
                sound(&mut commands, "zmb_sq_navcard_success", t.translation);
                site.hint("Navcard accepted");
            } else {
                sound(&mut commands, "zmb_sq_navcard_fail", t.translation);
                site.hint("Incorrect Navcard");
            }
            reader.delay = 2.;
        }
    }
}

#[test]
fn card_ring_rejects_wrong_maps_and_refreshes_the_pickup_after_a_swipe() {
    for (map, expected, wrong) in [
        (MapId::DieRise, MapId::TranZit, MapId::Buried),
        (MapId::Buried, MapId::DieRise, MapId::TranZit),
        (MapId::TranZit, MapId::Buried, MapId::DieRise),
    ] {
        let mut app = App::new();
        app.add_message::<Activated>()
            .insert_resource(map)
            .insert_resource(Profile {
                card: Some(wrong),
                ..default()
            })
            .init_resource::<Time<Fixed>>()
            .init_resource::<Assembly>()
            .add_systems(Update, (swipe, refresh).chain());
        app.world_mut()
            .resource_mut::<Assembly>()
            .completed
            .insert(Recipe::Table);
        let reader = app
            .world_mut()
            .spawn((
                Reader::default(),
                Transform::default(),
                UseSite::new("").disabled(),
            ))
            .id();
        let pickup = app
            .world_mut()
            .spawn((
                Card {
                    origin: map,
                    delay: 0.,
                },
                Transform::default(),
                UseSite::new("").disabled(),
            ))
            .id();
        app.update();
        app.world_mut().write_message(Activated(reader));
        app.update();
        let profile = app.world().resource::<Profile>();
        assert!(!profile.applied(map));
        assert_eq!(profile.card, Some(wrong));
        assert_eq!(
            app.world().get::<UseSite>(reader).unwrap().prompt,
            "Incorrect Navcard"
        );
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs(2));
        app.update();
        app.world_mut().resource_mut::<Profile>().card = Some(expected);
        app.world_mut().write_message(Activated(reader));
        app.update();
        assert!(app.world().resource::<Profile>().applied(map));
        assert_eq!(app.world().resource::<Profile>().card, None);
        assert_eq!(
            app.world().get::<UseSite>(pickup).unwrap().prompt,
            format!("pick up {} Navcard", map.title())
        );
        app.world_mut().write_message(Activated(pickup));
        app.update();
        assert_eq!(app.world().resource::<Profile>().card, Some(map));
        assert!(app.world().get_entity(pickup).is_err());
    }
}

#[test]
fn ending_requires_one_side_and_all_swipes_and_preserves_tables_and_savings() {
    let mut profile = Profile {
        tables: [true; 3],
        balance: 7654,
        ..default()
    };
    for side in [Side::Maxis, Side::Richtofen] {
        let other = if side == Side::Maxis {
            Side::Richtofen
        } else {
            Side::Maxis
        };
        for map in [MapId::TranZit, MapId::DieRise, MapId::Buried] {
            profile.complete(map, side);
            assert!(!profile.linked(side));
            profile.swipes[map.index()] = true;
            profile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
        }
        assert!(profile.linked(side));
        assert!(!profile.linked(other));
        profile.complete(MapId::Buried, other);
        assert!(!profile.linked(side) && !profile.linked(other));
        profile.complete(MapId::Buried, side);
        profile.reset_towers();
        assert_eq!(profile.swipes, [false; 3]);
        assert_eq!(profile.towers, [None; 3]);
        assert_eq!(profile.tables, [true; 3]);
        assert_eq!(profile.balance, 7654);
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World, result: &mut serde_json::Value) {
    if let Some(profile) = world.get_resource::<Profile>() {
        let map = *world.resource::<MapId>();
        result["profile"] = serde_json::json!({"card":profile.card, "swipes":profile.swipes,
            "tables":profile.tables,"towers":profile.towers, "applied":profile.applied(map),
            "tower":profile.tower(map),"linked_maxis":profile.linked(Side::Maxis),
            "linked_richtofen":profile.linked(Side::Richtofen)});
    }
}
