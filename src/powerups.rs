use crate::{
    GameState,
    assets::GameDefinition,
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    gameplay::{GameStep, Session, SessionEntity, Zombie},
    life::{LifeState, Vitality},
    maps::dead_air::salvage::Salvage,
    origins::content::{DamageCategory, PowerupDefinition},
    player::Player,
    weapons::{HitRegion, WeaponInventory},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{ecs::query::QueryData, prelude::*, world_serialization::WorldAssetRoot};
use std::collections::{HashSet, VecDeque};

mod carpenter;

#[derive(Resource, Default)]
pub struct PowerupEffects {
    pub double_points: f32,
    pub insta_kill: f32,
    pub zombie_blood: f32,
    pub fire_sale: f32,
}
impl PowerupEffects {
    pub fn multiplier(&self) -> u32 {
        if self.double_points > 0. { 2 } else { 1 }
    }
}
#[derive(Message)]
pub(crate) struct DronePickup {
    pub owner: Entity,
    pub pickup: Entity,
}
#[derive(Message)]
pub(crate) struct PowerupCollected(pub crate::origins::ContentId);
#[derive(Component)]
pub struct Pickup {
    pub definition: usize,
    pub remaining: f32,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct DronePickups<'w, 's> {
    game: Res<'w, GameDefinition>,
    pickups: Query<
        'w,
        's,
        (Entity, &'static Pickup, &'static Transform),
        (
            Without<crate::buildables::Drone>,
            Without<crate::environment::digging::RisingPickup>,
        ),
    >,
}
impl DronePickups<'_, '_> {
    pub(crate) fn in_range(
        &self,
        owner: Vec3,
        life: LifeState,
    ) -> impl Iterator<Item = (Entity, Vec3)> + '_ {
        self.pickups
            .iter()
            .filter_map(move |(entity, pickup, pose)| {
                if pickup.remaining <= 0.
                    || pose.translation.distance_squared(owner) >= 12.7_f32.powi(2)
                {
                    return None;
                }
                let powerup = self.game.content.powerups.get(pickup.definition)?;
                PickupKind::from_id(&powerup.id.0)?
                    .accepts(life)
                    .then_some((entity, pose.translation))
            })
    }
}

#[test]
fn drone_targets_only_drops_its_owner_can_collect() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let game = crate::test_support::GAME.clone();
    let pickup = |id: &str| {
        let definition = game
            .content
            .powerups
            .iter()
            .position(|p| p.id.0 == id)
            .unwrap();
        (
            Pickup {
                definition,
                remaining: 10.,
            },
            Transform::IDENTITY,
        )
    };
    let hidden = world
        .spawn((
            pickup("powerup.nuke"),
            crate::environment::digging::RisingPickup {
                remaining: 0.6,
                position: Vec3::Y,
                depth: 1.,
                duration: 0.6,
            },
        ))
        .id();
    let visible = world.spawn(pickup("powerup.zombie_blood")).id();
    world.insert_resource(game);
    let query = |life| move |drops: DronePickups| drops.in_range(Vec3::ZERO, life).next();
    let standing = world.run_system_once(query(LifeState::Standing)).unwrap();
    assert_eq!(standing, Some((visible, Vec3::ZERO)));
    assert_eq!(
        world.run_system_once(query(LifeState::Downed)).unwrap(),
        None
    );
    world
        .entity_mut(hidden)
        .remove::<crate::environment::digging::RisingPickup>();
    let eligible = world.run_system_once(query(LifeState::Downed)).unwrap();
    assert_eq!(eligible, Some((hidden, Vec3::ZERO)));
}

#[derive(Resource)]
pub struct Drops {
    #[cfg(feature = "dev-tools")]
    pub(crate) selection: Option<usize>,
    pub spawned: u32,
    pub collected: u32,
    round: u32,
    pub count: u32,
    threshold: f64,
    increment: f64,
    earned: bool,
    cycle: Vec<usize>,
}
impl Default for Drops {
    fn default() -> Self {
        Self {
            #[cfg(feature = "dev-tools")]
            selection: None,
            spawned: 0,
            collected: 0,
            round: 0,
            count: 0,
            threshold: 2500.,
            increment: 2000.,
            earned: false,
            cycle: Vec::new(),
        }
    }
}
impl Drops {
    fn next_powerup(
        &mut self,
        game: &GameDefinition,
        session: &mut Session,
        fire_sale_allowed: bool,
        carpenter_allowed: bool,
    ) -> Option<usize> {
        for _ in 0..=game.content.powerups.len() {
            if self.cycle.is_empty() {
                self.cycle = game
                    .content
                    .powerups
                    .iter()
                    .enumerate()
                    .filter(|(_, powerup)| supported(powerup))
                    .map(|(index, _)| index)
                    .collect();
                crate::economy::source_shuffle(&mut self.cycle, session);
            }
            #[cfg(feature = "dev-tools")]
            if let Some(index) = self.selection.take()
                && let Some(position) = self.cycle.iter().position(|&i| i == index)
            {
                let last = self.cycle.len() - 1;
                self.cycle.swap(position, last);
            }
            let index = self.cycle.pop()?;
            match PickupKind::from_id(&game.content.powerups[index].id.0) {
                Some(PickupKind::FireSale) if !fire_sale_allowed => continue,
                Some(PickupKind::Carpenter) if !carpenter_allowed => continue,
                _ => return Some(index),
            }
        }
        None
    }
}
#[cfg(feature = "dev-tools")]
impl Drops {
    pub(crate) fn select(&mut self, id: &str, game: &GameDefinition) -> Result<(), String> {
        let index = game
            .content
            .powerups
            .iter()
            .position(|p| {
                p.id.0 == id
                    && supported(p)
                    && (Salvage::from_id(id).is_some()
                        || p.presentation.as_ref().is_some_and(|id| {
                            game.content
                                .presentations
                                .iter()
                                .any(|p| p.id == *id && p.scene.is_some())
                        }))
            })
            .ok_or("Powerup has no supported native pickup")?;
        if self.selection.is_some()
            || self.count >= 4
            || !self.cycle.is_empty() && !self.cycle.contains(&index)
        {
            return Err(
                "Powerup budget or cycle rejects this choice, or a selection is already pending"
                    .into(),
            );
        }
        self.selection = Some(index);
        // A requested salvage test still needs a qualifying death, floor
        // and zone. Skip only the random eligibility roll.
        if Salvage::from_id(id).is_some() {
            self.earned = true;
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "dev-tools"))]
#[test]
fn salvage_choices_need_dead_air_and_obey_the_shuffle_bag_and_round_cap() {
    let mut game = crate::test_support::armed_game();
    let mut drops = Drops::default();
    let mut session = Session::default();
    let id = "powerup.static_field";
    assert!(drops.select(id, &game).is_err());
    game.content.enemies = crate::test_support::ACTORS.enemies.clone();
    crate::maps::dead_air::configure(&mut game);
    for name in [id, "powerup.hot_feed", "powerup.headline"] {
        drops.select(name, &game).unwrap();
        assert!(drops.earned);
        assert!(drops.select(name, &game).is_err());
        let index = drops
            .next_powerup(&game, &mut session, false, false)
            .unwrap();
        assert_eq!(game.content.powerups[index].id.0, name);
        drops.earned = false;
        assert!(drops.select(name, &game).is_err());
    }
    drops.cycle.clear();
    drops.count = 4;
    assert!(drops.select(id, &game).is_err());
    assert!(!drops.earned);
}

#[derive(Component)]
struct Nuke {
    owner: Entity,
    origin: Vec3,
    remaining: f32,
    targets: Option<VecDeque<Entity>>,
}
#[derive(Component)]
pub(crate) struct NukeTarget;
pub struct PowerupPlugin;
impl Plugin for PowerupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(crate::GameState::StartingSession),
            (
                crate::session::reset::<PowerupEffects>,
                crate::session::reset::<Drops>,
            )
                .in_set(crate::session::SessionSetup::Prepare),
        );
        app.add_message::<DronePickup>()
            .add_message::<PowerupCollected>()
            .init_resource::<PowerupEffects>()
            .init_resource::<Drops>()
            .add_systems(
                FixedUpdate,
                (
                    pickup_fx,
                    tick_effects,
                    tick_pickups,
                    collect,
                    carpenter::repair,
                    effect_audio,
                )
                    .chain()
                    .in_set(GameStep::Interactions)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                detonate
                    .in_set(GameStep::Combat)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                drop_powerups
                    .in_set(GameStep::Zombies)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn tick_effects(
    time: Res<Time<Fixed>>,
    mut effects: ResMut<PowerupEffects>,
    player: Query<&Vitality, With<Player>>,
) {
    let dt = time.delta_secs();
    effects.double_points = (effects.double_points - dt).max(0.);
    effects.insta_kill = (effects.insta_kill - dt).max(0.);
    effects.fire_sale = (effects.fire_sale - dt).max(0.);
    effects.zombie_blood = if player.iter().any(|v| v.state() == LifeState::Standing) {
        (effects.zombie_blood - dt).max(0.)
    } else {
        0.
    };
}
fn tick_pickups(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut pickups: Query<(Entity, &mut Pickup, &mut Transform, &mut Visibility)>,
) {
    let dt = time.delta_secs();
    for (entity, mut pickup, mut transform, mut visibility) in &mut pickups {
        pickup.remaining -= dt;
        transform.rotate_y(dt);
        if pickup.remaining <= 0. {
            crate::native_fx::emit(&mut commands, "misc/fx_zombie_powerup_off", *transform);
            commands.entity(entity).despawn();
        } else {
            let elapsed = 26.5 - pickup.remaining;
            let phase = if elapsed < 15. {
                0
            } else if elapsed < 22.5 {
                ((elapsed - 15.) / 0.5) as u32
            } else if elapsed < 25. {
                15 + ((elapsed - 22.5) / 0.25) as u32
            } else {
                25 + ((elapsed - 25.) / 0.1) as u32
            };
            *visibility = if phase % 2 == 0 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }
}
fn pickup_fx(
    mut commands: Commands,
    game: Res<GameDefinition>,
    pickups: Query<(Entity, &Pickup), Added<Pickup>>,
) {
    for (entity, pickup) in &pickups {
        let name = &game.content.powerups[pickup.definition].id.0;
        let effect = if PickupKind::from_id(name).is_some_and(PickupKind::solo) {
            "misc/fx_zombie_powerup_solo_on"
        } else {
            "misc/fx_zombie_powerup_on"
        };
        crate::native_fx::attach(&mut commands, effect, entity, Transform::default());
    }
}
// Only the content boundary uses map IDs. Ordinary drops and scripted rewards
// share the same collection rules, even when a reward never enters the drop cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickupKind {
    Carpenter,
    Nuke,
    FullAmmo,
    InstaKill,
    DoublePoints,
    FireSale,
    ZombieBlood,
    RandomPerk,
    BonusPlayer,
    BonusTeam,
    Salvage(Salvage),
}

impl PickupKind {
    fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "powerup.carpenter" => Self::Carpenter,
            "powerup.nuke" => Self::Nuke,
            "powerup.full_ammo" => Self::FullAmmo,
            "powerup.insta_kill" => Self::InstaKill,
            "powerup.double_points" => Self::DoublePoints,
            "powerup.fire_sale" => Self::FireSale,
            "powerup.zombie_blood" => Self::ZombieBlood,
            "powerup.random_perk" => Self::RandomPerk,
            "powerup.bonus_points_player" => Self::BonusPlayer,
            "powerup.bonus_points_team" => Self::BonusTeam,
            _ => Self::Salvage(Salvage::from_id(id)?),
        })
    }
    fn solo(self) -> bool {
        matches!(self, Self::ZombieBlood | Self::BonusPlayer)
    }
    fn accepts(self, state: LifeState) -> bool {
        state == LifeState::Standing
            || (state == LifeState::Downed
                && !matches!(
                    self,
                    Self::ZombieBlood | Self::RandomPerk | Self::Salvage(_)
                ))
    }
    fn callouts(self) -> (Option<&'static str>, &'static str) {
        match self {
            Self::Carpenter => (Some("powerup_carpenter"), "vox_zmba_powerup_carpenter_0"),
            Self::InstaKill => (Some("powerup_insta"), "vox_zmba_powerup_instakill_0"),
            Self::FullAmmo => (Some("powerup_ammo"), "vox_zmba_powerup_maxammo_0"),
            Self::DoublePoints => (None, "vox_zmba_powerup_doublepoints_0"),
            Self::ZombieBlood => (
                Some("powerup_zombie_blood"),
                "vox_zmba_powerup_zombie_blood_0",
            ),
            Self::FireSale => (Some("powerup_firesale"), "vox_zmba_powerup_firesale_0"),
            Self::RandomPerk => (None, "vox_zmba_powerup_perk_0"),
            Self::BonusPlayer | Self::BonusTeam => (None, "vox_zmba_powerup_blood_money_0"),
            Self::Nuke => (Some("powerup_nuke"), "vox_zmba_powerup_nuke_0"),
            Self::Salvage(kind) => (None, kind.sound()),
        }
    }
}
fn supported(definition: &PowerupDefinition) -> bool {
    Salvage::from_id(&definition.id.0).is_some()
        || definition.presentation.is_some()
            && matches!(
                PickupKind::from_id(&definition.id.0),
                Some(
                    PickupKind::Nuke
                        | PickupKind::FullAmmo
                        | PickupKind::Carpenter
                        | PickupKind::InstaKill
                        | PickupKind::DoublePoints
                        | PickupKind::FireSale
                        | PickupKind::ZombieBlood
                )
            )
}
fn sound(commands: &mut Commands, game: &GameDefinition, alias: &str, position: Vec3) {
    if game.audio.aliases.contains_key(alias) {
        crate::audio::emit(commands, alias, crate::audio::SoundSource::World(position));
    }
}
pub(crate) fn spawn_named(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    name: &str,
    position: Vec3,
) -> Option<Entity> {
    let id = if name.starts_with("powerup.") {
        name.to_string()
    } else {
        format!("powerup.{name}")
    };
    let index = game
        .content
        .powerups
        .iter()
        .position(|powerup| powerup.id.0 == id)?;
    spawn_pickup(commands, game, server, index, position)
}
fn spawn_pickup(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    index: usize,
    position: Vec3,
) -> Option<Entity> {
    let powerup = &game.content.powerups[index];
    let salvage = Salvage::from_id(&powerup.id.0);
    let scene = if salvage.is_none() {
        let presentation = powerup.presentation.as_ref()?;
        let scene = game
            .content
            .presentations
            .iter()
            .find(|p| &p.id == presentation)?
            .scene
            .as_ref()?;
        Some(WorldAssetRoot(server.load(scene.clone())))
    } else {
        None
    };
    let mut root = commands.spawn((
        SessionEntity,
        Pickup {
            definition: index,
            remaining: 26.5,
        },
        Transform::from_translation(position),
        Visibility::Inherited,
    ));
    if let Some(kind) = salvage {
        root.insert(kind);
    } else if let Some(scene) = scene {
        root.insert(scene);
    }
    let entity = root.id();
    sound(commands, game, "zmb_spawn_powerup", position);
    if game.audio.aliases.contains_key("zmb_spawn_powerup_loop") {
        crate::audio::emit_loop(
            commands,
            "zmb_spawn_powerup_loop",
            crate::audio::SoundSource::attached(entity),
        );
    }
    Some(entity)
}
fn effect_audio(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    effects: Res<PowerupEffects>,
    players: Query<(Entity, &Transform), With<Player>>,
    entities: Query<()>,
    mut loops: Local<[Option<Entity>; 3]>,
) {
    let Ok((player, pose)) = players.single() else {
        return;
    };
    for (index, (remaining, alias, end)) in [
        (
            effects.double_points,
            "zmb_double_point_loop",
            "zmb_points_loop_off",
        ),
        (effects.insta_kill, "zmb_insta_kill_loop", "zmb_insta_kill"),
        (effects.zombie_blood, "zmb_zombieblood_3rd_loop", ""),
    ]
    .into_iter()
    .enumerate()
    {
        if loops[index].is_some_and(|entity| !entities.contains(entity)) {
            loops[index] = None;
        }
        if remaining > 0. && loops[index].is_none() && definition.audio.aliases.contains_key(alias)
        {
            loops[index] = Some(crate::audio::emit_loop(
                &mut commands,
                alias,
                crate::audio::SoundSource::attached(player),
            ));
        } else if remaining <= 0.
            && let Some(entity) = loops[index].take()
        {
            commands.entity(entity).try_despawn();
            if entities.contains(entity) {
                sound(&mut commands, &definition, end, pose.translation);
            }
        }
    }
}
fn drop_powerups(
    mut commands: Commands,
    mut deaths: MessageReader<EnemyDeath>,
    definition: Res<GameDefinition>,
    mut drops: ResMut<Drops>,
    mut session: ResMut<Session>,
    enemies: Query<(&Transform, Option<&crate::rounds::PopulationKind>), With<Zombie>>,
    panzers: Query<(), With<crate::panzer::Panzer>>,
    pilots: Query<(), With<crate::quest_recovery::Pilot>>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    server: Res<AssetServer>,
    zones: Query<&crate::access::ZoneSensor>,
    stations: Res<crate::stations::Stations>,
    effects: Res<PowerupEffects>,
    barriers: Res<crate::barriers::Barriers>,
) {
    if drops.round != session.round {
        drops.round = session.round;
        drops.count = 0;
    }
    if f64::from(session.score) > drops.threshold {
        drops.increment *= 1.14;
        drops.threshold = f64::from(session.score) + drops.increment;
        drops.earned = true;
    }
    for EnemyDeath(receipt) in deaths.read() {
        if enemies.get(receipt.impact.target).is_ok_and(|(_, kind)| {
            kind.is_some_and(|kind| {
                *kind == crate::rounds::PopulationKind::GeneratorDefender
                    || (*kind == crate::rounds::PopulationKind::Special
                        && definition.map == crate::maps::MapId::DieRise)
            })
        }) {
            continue;
        }
        if panzers.contains(receipt.impact.target)
            || pilots.contains(receipt.impact.target)
            || drops.count >= 4
            || !receipt.impact.source.player_attributed()
            || !players.contains(receipt.impact.attacker)
            || definition.content.weapons.iter().any(|w| {
                w.id.0 == receipt.impact.source.id()
                    && w.throwable
                        .as_ref()
                        .is_some_and(|t| t.slot == crate::equipment::ThrowableSlot::Tactical)
            })
        {
            continue;
        }
        if session.random() % 100 > 2 && !drops.earned {
            continue;
        }
        let Ok((transform, _)) = enemies.get(receipt.impact.target) else {
            continue;
        };
        let origin = transform.translation + Vec3::Y * 0.127;
        let Some(hit) = spatial.cast_ray(
            origin,
            Dir3::NEG_Y,
            7.62,
            true,
            &crate::environment::solids([receipt.impact.target, receipt.impact.attacker]),
        ) else {
            continue;
        };
        let position = origin - Vec3::Y * hit.distance + Vec3::Y * 1.016;
        if !spatial
            .point_intersections(
                position,
                &SpatialQueryFilter::from_mask(crate::access::ZONE_SENSOR_LAYER),
            )
            .iter()
            .any(|e| zones.contains(*e))
        {
            continue;
        }
        let Some(index) = drops.next_powerup(
            &definition,
            &mut session,
            stations.moves > 0 && effects.fire_sale <= 0.,
            carpenter::available(&barriers),
        ) else {
            continue;
        };
        if spawn_pickup(&mut commands, &definition, &server, index, position).is_none() {
            continue;
        }
        drops.count += 1;
        drops.spawned += 1;
        drops.earned = false;
    }
}
#[derive(QueryData)]
#[query_data(mutable)]
pub(crate) struct Collector {
    owner: Entity,
    player: &'static Player,
    pose: &'static Transform,
    health: &'static Vitality,
    weapons: &'static mut WeaponInventory,
    grenades: &'static mut crate::equipment::GrenadeInventory,
    tactical: &'static mut crate::equipment::TacticalInventory,
    mines: &'static mut crate::mines::MineInventory,
    perks: &'static mut crate::perks::PerkInventory,
    drinking: Option<&'static crate::perks::PerkDrinking>,
}

impl CollectorItem<'_, '_> {
    fn refill(&mut self, game: &GameDefinition) {
        self.weapons.refill(&game.content.weapons);
        self.grenades.count = self.grenades.capacity;
        if let Some(tactical) = self.tactical.0.as_mut() {
            tactical.count = tactical.capacity;
        }
        if let Some(profile) = self
            .mines
            .definition
            .as_ref()
            .and_then(|id| game.content.weapon(id))
            .and_then(|w| w.mine.as_ref())
        {
            self.mines.count = profile.stock;
        }
    }
}

pub(crate) fn collect(
    mut commands: Commands,
    mut remote: MessageReader<DronePickup>,
    definition: Res<GameDefinition>,
    mut effects: ResMut<PowerupEffects>,
    mut drops: ResMut<Drops>,
    mut session: ResMut<Session>,
    pickups: Query<
        (Entity, &Pickup, &Transform),
        Without<crate::environment::digging::RisingPickup>,
    >,
    mut players: Query<Collector>,
) {
    let authorized: HashSet<_> = remote
        .read()
        .map(|event| (event.owner, event.pickup))
        .collect();
    for (entity, pickup, transform) in &pickups {
        if pickup.remaining <= 0. {
            continue;
        }
        let Some(d) = definition.content.powerups.get(pickup.definition) else {
            continue;
        };
        let Some(kind) = PickupKind::from_id(&d.id.0) else {
            continue;
        };
        for mut collector in &mut players {
            let owner = collector.owner;
            let pose = collector.pose;
            let standing = collector.health.state() == LifeState::Standing;
            if !kind.accepts(collector.health.state())
                || (!authorized.contains(&(owner, entity))
                    && (pose.translation - Vec3::Y * (collector.player.height * 0.5))
                        .distance_squared(transform.translation)
                        > 1.6256_f32.powi(2))
            {
                continue;
            }
            match kind {
                // Map-specific effects consume PowerupCollected below.
                PickupKind::Salvage(_) => {}
                PickupKind::Carpenter => {
                    carpenter::start(&mut commands, &definition, pose.translation);
                }
                PickupKind::RandomPerk => {
                    crate::perks::grant_random_perk(
                        &definition,
                        &mut collector.perks,
                        collector.drinking.map(|drink| &drink.perk),
                        &mut session,
                    );
                }
                PickupKind::BonusPlayer | PickupKind::BonusTeam => {
                    let _default_points = (1 + session.random() % 24) * 100;
                    let points = (1 + session.random() % 5) * 50;
                    if standing {
                        session.award(points * effects.multiplier());
                    }
                }
                PickupKind::FireSale => effects.fire_sale += d.duration,
                PickupKind::DoublePoints => effects.double_points = d.duration,
                PickupKind::InstaKill => effects.insta_kill = d.duration,
                PickupKind::ZombieBlood => effects.zombie_blood = d.duration,
                PickupKind::FullAmmo => {
                    if standing {
                        collector.refill(&definition);
                    }
                    sound(
                        &mut commands,
                        &definition,
                        "zmb_full_ammo",
                        pose.translation,
                    );
                }
                PickupKind::Nuke => {
                    commands.spawn((
                        SessionEntity,
                        Nuke {
                            owner,
                            origin: transform.translation,
                            remaining: 0.5,
                            targets: None,
                        },
                    ));
                    sound(
                        &mut commands,
                        &definition,
                        "evt_nuke_flash",
                        pose.translation,
                    );
                }
            }
            for effect in if kind.solo() {
                [
                    "misc/fx_zombie_powerup_solo_grab",
                    "misc/fx_zombie_powerup_solo_wave",
                ]
            } else {
                ["misc/fx_zombie_powerup_grab", "misc/fx_zombie_powerup_wave"]
            } {
                crate::native_fx::emit(&mut commands, effect, *transform);
            }
            commands.entity(entity).despawn();
            sound(
                &mut commands,
                &definition,
                "zmb_powerup_grabbed",
                transform.translation,
            );
            let (voice, announcer) = kind.callouts();
            if let Some(voice) = voice {
                crate::audio::voice(&mut commands, voice, owner);
            }
            sound(&mut commands, &definition, announcer, pose.translation);
            drops.collected += 1;
            commands.write_message(PowerupCollected(d.id.clone()));
            break;
        }
    }
}
fn detonate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut waves: Query<(Entity, &mut Nuke)>,
    enemies: Query<
        (Entity, &Transform, &Vitality),
        (
            With<Zombie>,
            Without<crate::quest_recovery::BloodRestricted>,
        ),
    >,
    panzers: Query<(), With<crate::panzer::Panzer>>,
    mut queue: ResMut<DamageQueue>,
    mut session: ResMut<Session>,
    effects: Res<PowerupEffects>,
    definition: Res<GameDefinition>,
) {
    let mut claimed: HashSet<_> = waves
        .iter()
        .filter_map(|(_, wave)| wave.targets.as_ref())
        .flat_map(|targets| targets.iter().copied())
        .collect();
    for (entity, mut wave) in &mut waves {
        wave.remaining -= time.delta_secs();
        if wave.remaining > 0. {
            continue;
        }
        if wave.targets.is_none() {
            for (target, _, health) in &enemies {
                if panzers.contains(target) && health.state() == LifeState::ActorAlive {
                    let delay = 0.1 + session.fraction() * 0.6;
                    crate::panzer::queue_nuke(&mut commands, target, wave.owner, delay);
                }
            }
            let mut targets: Vec<_> = enemies
                .iter()
                .filter(|(entity, _, v)| {
                    v.state() == LifeState::ActorAlive
                        && !panzers.contains(*entity)
                        && !claimed.contains(entity)
                })
                .collect();
            targets.sort_by(|(_, a, _), (_, b, _)| {
                a.translation
                    .distance_squared(wave.origin)
                    .total_cmp(&b.translation.distance_squared(wave.origin))
            });
            wave.targets = Some(
                targets
                    .into_iter()
                    .map(|(e, _, _)| {
                        claimed.insert(e);
                        commands.entity(e).insert(NukeTarget);
                        e
                    })
                    .collect(),
            );
            if wave
                .targets
                .as_ref()
                .is_some_and(|targets| !targets.is_empty())
            {
                wave.remaining = 0.1 + session.fraction() * 0.6;
                continue;
            }
        }
        if let Some(target) = wave.targets.as_mut().and_then(VecDeque::pop_front) {
            if let Ok((_, pose, health)) = enemies.get(target)
                && health.state() == LifeState::ActorAlive
            {
                queue.0.push(Impact {
                    point: None,
                    attacker: wave.owner,
                    target,
                    source: ImpactSource::Powerup,
                    category: DamageCategory::Explosive,
                    region: HitRegion::Torso,
                    amount: health.current().unwrap_or(0).saturating_add(666),
                });
                sound(&mut commands, &definition, "evt_nuked", pose.translation);
            }
            if wave
                .targets
                .as_ref()
                .is_some_and(|targets| !targets.is_empty())
            {
                wave.remaining = 0.1 + session.fraction() * 0.6;
                continue;
            }
        }
        session.award(400 * effects.multiplier());
        commands.entity(entity).despawn();
    }
}

#[test]
fn nuke_does_not_claim_the_zombie_blood_pilot() {
    let mut app = App::new();
    let game = crate::test_support::GAME.clone();
    app.insert_resource(game)
        .init_resource::<Time<Fixed>>()
        .init_resource::<Session>()
        .init_resource::<PowerupEffects>()
        .init_resource::<DamageQueue>()
        .add_systems(Update, detonate);
    let spawn = |world: &mut World| {
        world
            .spawn((
                Zombie::new(
                    Vec3::ZERO,
                    crate::origins::ContentId("test".into()),
                    crate::rounds::Gait::Walk,
                ),
                Transform::IDENTITY,
                Vitality::ordinary_actor(100, 100).unwrap(),
            ))
            .id()
    };
    let pilot = spawn(app.world_mut());
    app.world_mut()
        .entity_mut(pilot)
        .insert(crate::quest_recovery::BloodRestricted);
    let ordinary = spawn(app.world_mut());
    app.world_mut().spawn(Nuke {
        owner: Entity::PLACEHOLDER,
        origin: Vec3::ZERO,
        remaining: 0.,
        targets: None,
    });
    app.update();
    assert!(app.world().get::<NukeTarget>(pilot).is_none());
    assert!(app.world().get::<NukeTarget>(ordinary).is_some());
}

#[test]
fn scripted_pickups_keep_their_collection_rules_outside_the_drop_cycle() {
    for (id, solo, downed) in [
        ("powerup.random_perk", false, false),
        ("powerup.bonus_points_player", true, true),
        ("powerup.bonus_points_team", false, true),
    ] {
        let definition = PowerupDefinition {
            id: crate::origins::ContentId(id.into()),
            duration: 0.,
            presentation: None,
        };
        assert!(!supported(&definition));
        let kind = PickupKind::from_id(id).unwrap();
        assert_eq!(kind.solo(), solo);
        assert_eq!(kind.accepts(LifeState::Downed), downed);
        assert!(kind.accepts(LifeState::Standing));
        assert!(!kind.accepts(LifeState::HumanTerminal));
        assert_eq!(kind.callouts().0, None);
    }
    assert!(PickupKind::from_id("powerup.unknown").is_none());
    assert!(!PickupKind::ZombieBlood.accepts(LifeState::Downed));
    assert!(PickupKind::FullAmmo.accepts(LifeState::Downed));
}

#[test]
fn powerup_clocks_run_without_pickups_and_clear_blood_without_a_standing_player() {
    let mut app = App::new();
    let mut time = Time::<Fixed>::default();
    time.advance_by(std::time::Duration::from_millis(250));
    app.insert_resource(time)
        .insert_resource(PowerupEffects {
            double_points: 0.5,
            insta_kill: 0.1,
            zombie_blood: 30.,
            fire_sale: 2.,
        })
        .add_systems(Update, tick_effects);
    app.update();
    let effects = app.world().resource::<PowerupEffects>();
    assert_eq!(
        (
            effects.double_points,
            effects.insta_kill,
            effects.zombie_blood,
            effects.fire_sale
        ),
        (0.25, 0., 0., 1.75)
    );
}
