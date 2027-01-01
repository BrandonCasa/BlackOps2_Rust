//! Station 09 supply drops use the regular kill roll, shuffle bag, round cap,
//! collection radius, drone support, expiry flash and attached pickup effects.
use super::stage::{
    self, Surface,
    rig::{GLOW, Model},
};
use crate::{
    GameState,
    access::ZoneVolumeDefinition,
    assets::GameDefinition,
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    environment::VolumeDefinition,
    gameplay::{GameStep, Session, Zombie},
    hud::native::{NativeText, SafeAnchor, rect},
    life::{LifeState, Vitality},
    origins::content::{ContentId, DamageCategory, PowerupDefinition, WeaponDefinition},
    player::Player,
    powerups::{PowerupCollected, PowerupEffects},
    session::SessionSetup,
    weapons::{HitRegion, WeaponInventory},
};
use avian3d::prelude::SpatialQuery;
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::prelude::*;
use bevy_pbr::MeshMaterial3d;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Salvage {
    StaticField,
    HotFeed,
    Headline,
}

pub(crate) const ALL: [Salvage; 3] = [Salvage::StaticField, Salvage::HotFeed, Salvage::Headline];

impl Salvage {
    fn id(self) -> &'static str {
        match self {
            Self::StaticField => "powerup.static_field",
            Self::HotFeed => "powerup.hot_feed",
            Self::Headline => "powerup.headline",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        ALL.into_iter().find(|item| item.id() == id)
    }

    pub(crate) fn duration(self) -> f32 {
        match self {
            Self::StaticField => 14.,
            Self::HotFeed => 12.,
            Self::Headline => 25.,
        }
    }

    pub(crate) fn sound(self) -> &'static str {
        match self {
            Self::StaticField => "zmb_squest_elec_switch",
            Self::HotFeed => "zmb_squest_oiptablet_get_reward",
            Self::Headline => "zmb_dig_up_radio",
        }
    }

    fn paint(self) -> u32 {
        match self {
            Self::StaticField => 0x83cfff,
            Self::HotFeed => 0xffc251,
            Self::Headline => 0xb2fd7b,
        }
    }
}

pub(super) fn configure(game: &mut GameDefinition) {
    game.content
        .powerups
        .extend(ALL.map(|kind| PowerupDefinition {
            id: ContentId(kind.id().into()),
            duration: kind.duration(),
            presentation: None,
        }));
    // A procedural deck has no donor zone brushes. The drop ray needs a
    // non-solid zone sensor at its landing point, including both wing levels.
    let edge = super::wings::EDGE;
    let mut vertices = Vec::with_capacity(8);
    for x in [-edge, edge] {
        for y in [-4., 10.] {
            for z in [-20., 20.] {
                vertices.push(Vec3::new(x, y, z));
            }
        }
    }
    game.access.volumes.push(ZoneVolumeDefinition {
        zone: game.content.zones[0].id.clone(),
        volume: VolumeDefinition {
            id: "station09.deck".into(),
            position: Vec3::ZERO,
            vertices,
            contents: 0,
            surface_flags: Vec::new(),
        },
    });
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Effects>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Effects>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            (
                activate
                    .after(crate::powerups::collect)
                    .in_set(GameStep::Interactions),
                (supply, discharge).in_set(GameStep::EnemyIntent),
                reward.after(GameStep::Rewards).before(GameStep::Zombies),
            )
                .run_if(in_state(GameState::Playing)),
        );
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        install_visuals(app);
    }
}

pub(crate) fn install_visuals(app: &mut App) {
    app.init_resource::<Effects>().add_systems(
        Update,
        (present, readout).run_if(in_state(GameState::Playing)),
    );
}

#[derive(Resource, Default, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Effects {
    pub(crate) remaining: [f32; 3],
    pub(crate) collected: [u32; 3],
    pub(crate) cooldown: f32,
    pub(crate) zaps: u32,
    pub(crate) rounds_supplied: u32,
    pub(crate) bounty_points: u32,
}

impl Effects {
    pub(crate) fn active(&self, kind: Salvage) -> bool {
        self.remaining[kind as usize] > 0.
    }

    pub(crate) fn tick(&mut self, dt: f32) {
        for remaining in &mut self.remaining {
            *remaining = (*remaining - dt).max(0.);
        }
        self.cooldown = (self.cooldown - dt).max(0.);
    }

    pub(crate) fn take(&mut self, kind: Salvage) {
        self.remaining[kind as usize] = kind.duration();
        self.collected[kind as usize] += 1;
    }

    pub(crate) fn headshot(&mut self, region: HitRegion, multiplier: u32) -> u32 {
        if self.active(Salvage::Headline) && matches!(region, HitRegion::Head | HitRegion::Helmet) {
            let award = 150 * multiplier;
            self.bounty_points += award;
            award
        } else {
            0
        }
    }
}

fn activate(
    time: Res<Time<Fixed>>,
    mut collected: MessageReader<PowerupCollected>,
    mut effects: ResMut<Effects>,
) {
    effects.tick(time.delta_secs());
    for PowerupCollected(id) in collected.read() {
        if let Some(kind) = Salvage::from_id(&id.0) {
            effects.take(kind);
        }
    }
}

fn supply(
    mut effects: ResMut<Effects>,
    game: Res<GameDefinition>,
    mut players: Query<(&Vitality, &mut WeaponInventory), With<Player>>,
) {
    if effects.active(Salvage::HotFeed) {
        for (life, mut guns) in &mut players {
            if life.state() == LifeState::Standing
                && let Some(gun) = guns.definition(&game.content.weapons)
            {
                effects.rounds_supplied += top_off(&mut guns, gun);
            }
        }
    }
}

pub(crate) fn top_off(guns: &mut WeaponInventory, gun: &WeaponDefinition) -> u32 {
    let Some(held) = guns.active() else { return 0 };
    let missing = gun.magazine.saturating_sub(held.magazine)
        + held
            .left_magazine
            .map_or(0, |left| gun.magazine.saturating_sub(left));
    if missing > 0 {
        guns.set_ammo(gun, gun.magazine, Some(gun.magazine), guns.reserve(gun));
    }
    missing
}

fn discharge(
    mut commands: Commands,
    mut effects: ResMut<Effects>,
    mut damage: ResMut<DamageQueue>,
    session: Res<Session>,
    players: Query<(Entity, &Transform, &Vitality), With<Player>>,
    zombies: Query<(Entity, &Transform, &Vitality, &Zombie)>,
    spatial: SpatialQuery,
) {
    if !effects.active(Salvage::StaticField) || effects.cooldown > 0. {
        return;
    }
    // Team-wide field, one bolt per pulse. Resolve cover before choosing the
    // nearest target so a zombie behind a wall cannot suppress the field.
    let mut closest = 6.0_f32.powi(2);
    let mut bolt = None;
    for (owner, pose, life) in &players {
        if life.state() != LifeState::Standing {
            continue;
        }
        let from = pose.translation - Vec3::Y * 0.36;
        for (target, position, health, zombie) in &zombies {
            let to = position.translation + Vec3::Y * 0.94;
            let delta = to - from;
            if delta.length_squared() > closest
                || health.state() != LifeState::ActorAlive
                || !zombie.completed_emerging()
                || crate::equipment::blast_blocked(&spatial, from, delta, owner, target, |e| {
                    zombies.contains(e)
                })
            {
                continue;
            }
            closest = delta.length_squared();
            bolt = Some((owner, from, target, to));
        }
    }
    let Some((attacker, from, target, to)) = bolt else {
        effects.cooldown = 0.1;
        return;
    };
    effects.cooldown = 1.3;
    effects.zaps += 1;
    crate::combat_effects::lightning_arc(&mut commands, target, from, to);
    damage.0.push(Impact {
        attacker,
        target,
        point: Some(to),
        source: ImpactSource::Environment(Salvage::StaticField.id().into()),
        category: DamageCategory::Lightning,
        region: HitRegion::None,
        amount: 250 + 18 * session.round,
    });
}

fn reward(
    mut deaths: MessageReader<EnemyDeath>,
    players: Query<(), With<Player>>,
    powerups: Res<PowerupEffects>,
    mut effects: ResMut<Effects>,
    mut session: ResMut<Session>,
) {
    for EnemyDeath(receipt) in deaths.read() {
        if receipt.can_supply_soul() && players.contains(receipt.impact.attacker) {
            let bonus = effects.headshot(receipt.impact.region, powerups.multiplier());
            if bonus != 0 {
                session.award(bonus);
            }
        }
    }
}

// Each rotating pickup is a single mesh. Reuse the brass, enamel and lamp
// shading of the relay assemblies, with a unique silhouette at a distance.
fn model(kind: Salvage) -> Mesh {
    const BRASS: u32 = Model::MACHINED | 0xe6ad54;
    const STEEL: u32 = Model::METAL | 0x364b52;
    const IVORY: u32 = Model::CERAMIC | 0xffe8ba;
    let lamp = kind.paint() | GLOW;
    let mut m = Model::default();
    match kind {
        Salvage::StaticField => {
            // A live, zigzag conductor suspended between two insulators.
            let path = [
                Vec3::new(0.119, 0.253, 0.),
                Vec3::new(-0.124, -0.027, 0.),
                Vec3::new(0.124, 0.027, 0.),
                Vec3::new(-0.119, -0.253, 0.),
            ];
            for ab in path.windows(2) {
                m.beam(ab[0], ab[1], 0.074, BRASS);
                for z in [-0.035, 0.035] {
                    m.beam(ab[0].with_z(z), ab[1].with_z(z), 0.036, lamp);
                }
            }
            for (end, up) in [(path[0], Vec3::Y), (path[3], Vec3::NEG_Y)] {
                m.tube(end, end + up * 0.112, 0.052, BRASS);
                for i in 0..3 {
                    m.hoop(
                        end + up * (0.026 + 0.027 * i as f32),
                        Vec3::Y,
                        0.058,
                        0.012,
                        IVORY,
                    );
                }
                m.hoop(end + up * 0.104, Vec3::Y, 0.053, 0.007, lamp);
            }
        }
        Salvage::HotFeed => {
            // A three-round speed clip with tapered copper jackets.
            for (x, height) in [(-0.156, 0.12), (0., 0.194), (0.156, 0.12)] {
                let p = |y| Vec3::new(x, y, 0.);
                m.tube(p(-0.24), p(height), 0.065, BRASS);
                m.tube(p(-0.271), p(-0.252), 0.072, BRASS);
                m.tube(p(-0.254), p(-0.236), 0.059, STEEL);
                m.tube(p(height), p(height + 0.038), 0.046, BRASS);
                m.hoop(p(height - 0.015), Vec3::Y, 0.064, 0.009, lamp);
                m.add(
                    Cone::new(0.045, 0.119).mesh().resolution(12).build(),
                    p(height + 0.097),
                    Quat::IDENTITY,
                    Model::METAL | 0xe17842,
                );
            }
            m.panel(
                Vec3::new(0., -0.118, 0.),
                Vec3::new(0.473, 0.112, 0.144),
                STEEL,
            );
            for y in [-0.16, -0.076] {
                m.panel(Vec3::new(0., y, 0.), Vec3::new(0.478, 0.012, 0.151), BRASS);
            }
            for x in [-0.156, 0., 0.156] {
                m.panel(
                    Vec3::new(x, -0.118, 0.),
                    Vec3::new(0.076, 0.034, 0.151),
                    lamp,
                );
            }
        }
        Salvage::Headline => {
            // Brass rangefinder with cross wires, sight posts and lit rim.
            m.hoop(Vec3::ZERO, Vec3::Z, 0.234, 0.036, STEEL);
            for z in [-0.032, 0.032] {
                m.hoop(Vec3::Z * z, Vec3::Z, 0.233, 0.015, BRASS);
                m.hoop(Vec3::Z * z, Vec3::Z, 0.205, 0.007, lamp);
            }
            for dir in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
                m.tube(dir * 0.048, dir * 0.135, 0.008, lamp);
                m.beam(dir * 0.129, dir * 0.292, 0.042, BRASS);
                m.tube(dir * 0.288, dir * 0.326, 0.045, STEEL);
                m.tube(dir * 0.302, dir * 0.312, 0.048, lamp);
            }
            m.tube(Vec3::NEG_Z * 0.016, Vec3::Z * 0.016, 0.028, lamp);
        }
    }
    m.build()
}

#[derive(Default)]
struct Art {
    models: [Option<Handle<Mesh>>; 3],
    surface: Option<Handle<Surface>>,
}

fn present(
    mut commands: Commands,
    drops: Query<(Entity, &Salvage), Added<Salvage>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
    mut art: Local<Art>,
) {
    for (entity, &kind) in &drops {
        let mesh = art.models[kind as usize]
            .get_or_insert_with(|| meshes.add(model(kind)))
            .clone();
        let material = art
            .surface
            .get_or_insert_with(|| materials.add(stage::surface(Color::WHITE)))
            .clone();
        commands
            .entity(entity)
            .insert((Mesh3d(mesh), MeshMaterial3d(material)));
    }
}

#[derive(Component)]
struct Card(Salvage);

#[derive(Component)]
struct Clock(Salvage);

#[derive(Component)]
struct Gauge(Salvage);

pub(crate) fn hud(parent: &mut ChildSpawnerCommands) {
    for kind in ALL {
        let (title, detail, icon): (_, _, [u8; 7]) = match kind {
            Salvage::StaticField => (
                "STATIC FIELD",
                "Shock nearby zombies",
                [6, 12, 24, 62, 12, 24, 48],
            ),
            Salvage::HotFeed => (
                "HOT FEED",
                "Unlimited magazine",
                [8, 73, 73, 73, 73, 127, 73],
            ),
            Salvage::Headline => (
                "HEADLINE",
                "+150 per headshot kill",
                [8, 62, 34, 107, 34, 62, 8],
            ),
        };
        let paint = kind.paint();
        let ink = Color::srgb_u8((paint >> 16) as u8, (paint >> 8) as u8, paint as u8);
        parent
            .spawn((
                Card(kind),
                SafeAnchor::left(24.),
                rect(24., 153., 270., 48.),
                BackgroundColor(Color::srgba(0.01, 0.04, 0.06, 0.8)),
                Pickable::IGNORE,
                Visibility::Hidden,
            ))
            .with_children(|panel| {
                panel.spawn((
                    NativeText::new(title, 19.).color(ink),
                    rect(47., 2., 169., 22.),
                    Pickable::IGNORE,
                ));
                panel.spawn((
                    NativeText::new(detail, 16.),
                    rect(47., 23., 220., 20.),
                    Pickable::IGNORE,
                ));
                panel.spawn((
                    Clock(kind),
                    NativeText::new("", 19.).color(ink),
                    rect(223., 2., 45., 22.),
                    Pickable::IGNORE,
                ));
                panel.spawn((
                    Gauge(kind),
                    BackgroundColor(ink),
                    rect(0., 45., 270., 3.),
                    Pickable::IGNORE,
                ));
                for (y, mask) in icon.into_iter().enumerate() {
                    let mut x = 0;
                    while x < 7 {
                        let start = x;
                        while x < 7 && mask & (64 >> x) != 0 {
                            x += 1;
                        }
                        if x > start {
                            panel.spawn((
                                rect(
                                    9. + start as f32 * 4.,
                                    9. + y as f32 * 4.,
                                    (x - start) as f32 * 4.,
                                    4.,
                                ),
                                BackgroundColor(ink),
                                Pickable::IGNORE,
                            ));
                        }
                        x += 1;
                    }
                }
            });
    }
}

fn readout(
    effects: Res<Effects>,
    mut cards: Query<(&Card, &mut Visibility, &mut Node)>,
    mut labels: Query<(&Clock, &mut NativeText)>,
    mut gauges: Query<(&Gauge, &mut Node), Without<Card>>,
    mut previous: Local<[u32; 3]>,
) {
    for (&Card(kind), mut visible, mut node) in &mut cards {
        if effects.active(kind) {
            let row = effects.remaining[..kind as usize]
                .iter()
                .filter(|&&t| t > 0.)
                .count();
            node.top = px(153. + row as f32 * 53.);
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
    for (&Clock(kind), mut text) in &mut labels {
        let i = kind as usize;
        let secs = effects.remaining[i].ceil() as u32;
        if previous[i] != secs || text.is_added() {
            previous[i] = secs;
            text.value = format!("{secs}s");
        }
    }
    for (&Gauge(kind), mut node) in &mut gauges {
        if effects.active(kind) {
            node.width = px(270. * effects.remaining[kind as usize] / kind.duration());
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    use std::collections::BTreeMap;
    let pickups: Vec<_> = world
        .query::<(&Salvage, &crate::powerups::Pickup, &Transform, Has<Mesh3d>)>()
        .iter(world)
        .map(|(kind, pickup, pose, rendered)| json!({
            "id": kind.id(), "position": pose.translation.to_array(), "remaining": pickup.remaining, "rendered": rendered,
        }))
        .collect();
    let Some(effects) = world.get_resource::<Effects>() else {
        return json!(null);
    };
    let drops = world.get_resource::<crate::powerups::Drops>();
    let ids = ALL.map(Salvage::id);
    json!({
        "pickups": pickups,
        "active": ids.into_iter().zip(effects.remaining).collect::<BTreeMap<_, _>>(),
        "collected": ids.into_iter().zip(effects.collected).collect::<BTreeMap<_, _>>(),
        "rounds_supplied": effects.rounds_supplied, "bounty_points": effects.bounty_points,
        "zaps": effects.zaps, "spawned": drops.map(|d| d.spawned), "round_count": drops.map(|d| d.count),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{damage::DamageReceipt, life::PlayerLethalPolicy, powerups, test_support};
    use bevy::ecs::system::RunSystemOnce;

    fn deck() -> GameDefinition {
        let mut game = test_support::armed_game();
        game.content.enemies = test_support::ACTORS.enemies.clone();
        super::super::configure(&mut game);
        game
    }

    #[test]
    fn every_lane_can_drop_into_the_open_zone() {
        let game = deck();
        let zone = &game.access.volumes[0];
        assert!(game.content.zones[0].initially_open);
        assert_eq!(zone.zone, game.content.zones[0].id);
        assert!(zone.volume.collider().is_some());
        // The drop rule must cover every lane as the map gains new risers.
        assert!(!game.access.spawns.is_empty());
        let bounds = &zone.volume.vertices;
        for spawn in &game.access.spawns {
            let p = Vec3::from_array(spawn.position) + Vec3::Y * 1.016;
            assert!(bounds.iter().any(|v| v.cmplt(p).all()));
            assert!(bounds.iter().any(|v| v.cmpgt(p).all()));
        }
        for kind in ALL {
            assert!(model(kind).count_vertices() > 100);
            assert!(test_support::AUDIO.audio.aliases.contains_key(kind.sound()));
            assert!(game.content.powerups.iter().any(|p| p.id.0 == kind.id()));
        }
    }

    #[test]
    fn supply_refills_both_hands_but_never_reserves() {
        for dual in [true, false] {
            let weapon = test_support::weapons()
                .iter()
                .find(|d| d.magazine > 3 && d.reserve > 8 && d.dual_weapon.is_some() == dual)
                .unwrap();
            let mut guns = WeaponInventory::temporary(weapon, 1);
            guns.set_ammo(weapon, weapon.magazine - 2, Some(weapon.magazine - 3), 7);
            assert_eq!(top_off(&mut guns, weapon), if dual { 5 } else { 2 });
            assert_eq!(guns.reserve(weapon), 7);
            assert_eq!(top_off(&mut guns, weapon), 0);
        }
    }

    #[test]
    fn deck_pickups_activate_and_expire_via_standard_collection() {
        let mut app = test_support::fixed_physics_app();
        let game = deck();
        let grenade = game
            .content
            .weapons
            .iter()
            .find_map(|w| {
                Some(crate::equipment::GrenadeInventory::new(
                    w.id.clone(),
                    w.throwable.as_ref()?,
                ))
            })
            .unwrap();
        app.insert_resource(game)
            .init_resource::<Effects>()
            .init_resource::<powerups::Drops>()
            .init_resource::<PowerupEffects>()
            .init_resource::<Session>()
            .init_resource::<DamageQueue>()
            .add_message::<powerups::DronePickup>()
            .add_message::<PowerupCollected>()
            .add_message::<EnemyDeath>();
        let world = app.world_mut();
        let owner = world
            .spawn((
                test_support::standing_player(1.8, 1.6),
                Transform::from_xyz(0., 0.9, 0.),
                Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloSelfRevive).unwrap(),
                WeaponInventory::default(),
                grenade,
                crate::equipment::TacticalInventory::default(),
                crate::mines::MineInventory::default(),
                crate::perks::PerkInventory::default(),
            ))
            .id();
        let target = world
            .spawn((
                Zombie::new(
                    Vec3::X * 3.,
                    ContentId("test".into()),
                    crate::rounds::Gait::Walk,
                ),
                Transform::from_xyz(3., 0., 0.),
                Vitality::ordinary_actor(100, 100).unwrap(),
            ))
            .id();
        world
            .run_system_once(
                |mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>| {
                    for kind in ALL {
                        powerups::spawn_named(&mut commands, &game, &server, kind.id(), Vec3::Y)
                            .unwrap();
                    }
                },
            )
            .unwrap();
        world.run_system_once(powerups::collect).unwrap();
        assert_eq!(world.resource::<powerups::Drops>().collected, 3);
        world.run_system_once(activate).unwrap();
        assert_eq!(
            world.resource::<Effects>().remaining,
            ALL.map(Salvage::duration)
        );
        world.run_system_once(discharge).unwrap();
        world.run_system_once(discharge).unwrap();
        assert_eq!(world.resource::<DamageQueue>().0.len(), 1);
        assert_eq!(world.resource::<DamageQueue>().0[0].target, target);
        world.resource_mut::<PowerupEffects>().double_points = 6.;
        for region in [HitRegion::Head, HitRegion::LowerTorso] {
            world.write_message(EnemyDeath(DamageReceipt {
                impact: Impact {
                    point: None,
                    attacker: owner,
                    target,
                    source: ImpactSource::Weapon(crate::origins::WeaponId("test".into())),
                    category: DamageCategory::Bullet,
                    region,
                    amount: 100,
                },
                lethal: true,
                base_amount: 100,
                points: 0,
                aimed_bullet: true,
                insta_kill: false,
            }));
        }
        world.run_system_once(reward).unwrap();
        assert_eq!(world.resource::<Effects>().bounty_points, 300);
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs(26));
        // Preserve the reader cursor between timer ticks.
        world.resource_mut::<Messages<PowerupCollected>>().clear();
        world.run_system_once(activate).unwrap();
        assert_eq!(world.resource::<Effects>().remaining, [0.; 3]);
    }
}
