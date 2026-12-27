#[derive(Component)]
struct Reject(f32);
#[derive(Component)]
struct Shell {
    age: f32,
    start: Vec3,
    end: Vec3,
}

#[derive(Component, Default)]
struct Salvo {
    special: bool,
    reservations: usize,
    service: f32,
    wait: f32,
    age: f32,
    start: f32,
    beep: f32,
    sent: usize,
    landed: usize,
    glow: Option<Entity>,
    points: Vec<Vec3>,
}

fn corner(n: usize, r: f32) -> Vec3 {
    if n == 0 {
        return Vec3::ZERO;
    }
    let (x, z) = [(-r, -r), (r, -r), (r, r), (-r, r)][(n - 1) % 4];
    Vec3::new(x, 0., z)
}

fn interval(n: usize) -> f32 {
    if n == 0 {
        0.
    } else {
        1. + 0.25 * (n - 1) as f32
    }
}

impl Salvo {
    fn reserve(&mut self, p: &mut TabletProgress, robots: &Robots, id: Entity) -> bool {
        let free = |i: usize| {
            p.stations[i].is_none() && robots.passes[i].as_ref().is_some_and(|r| r.delay <= 0.)
        };
        let index = if self.special {
            [1, 0, 2]
                .get(self.reservations)
                .copied()
                .filter(|&i| free(i))
        } else {
            (0..3).find(|&i| free(i))
        };
        let Some(i) = index else { return false };
        p.stations[i] = Some(id);
        p.current = Some(id);
        self.service += 2.1;
        self.reservations += 1;
        true
    }
    fn plan(&mut self, count: usize, p: Vec3, owner: Entity, space: &SpatialQuery) {
        let filter = environment::solids([owner]);
        for i in 0..count {
            let target = p + corner(i, 1.8288);
            let start = p + corner(i, 165.1) + Vec3::Y * 88.9;
            let delta = target - start;
            let end = Dir3::new(delta)
                .ok()
                .and_then(|dir| space.cast_ray(start, dir, delta.length(), true, &filter))
                .map_or(target, |hit| {
                    start + delta.normalize_or_zero() * hit.distance
                });
            self.points.push(end);
        }
    }
    fn launch(&mut self, c: &mut Commands, p: Vec3, defs: &GameDefinition, assets: &AssetServer) {
        let start = p + corner(self.sent, 165.1) + Vec3::Y * 215.9;
        let t = Transform::from_translation(start)
            .with_rotation(Quat::from_rotation_z(90_f32.to_radians()));
        let mut shell = c.spawn((
            SessionEntity,
            t,
            Shell {
                age: 0.,
                start,
                end: self.points[self.sent],
            },
        ));
        if let Some(path) = native_scene(defs, "jun_missile") {
            shell.insert(WorldAssetRoot(assets.load(path.clone())));
        }
        let e = shell.id();
        native_fx::attach(
            c,
            "maps/zombie_tomb/fx_tomb_beacon_trail",
            e,
            Transform::IDENTITY,
        );
        audio::emit(c, "zmb_homingbeacon_missile_boom", SoundSource::attached(e));
        self.sent += 1;
    }
}

fn strike(
    mut c: Commands,
    clock: Res<Time<Fixed>>,
    robots: Res<Robots>,
    quest: Res<MainQuest>,
    defs: Res<GameDefinition>,
    assets: Res<AssetServer>,
    access: Res<ZoneAccess>,
    space: SpatialQuery,
    areas: Areas,
    zones: Query<&ZoneSensor>,
    mut p: ResMut<TabletProgress>,
    mut devices: Query<(Entity, &mut Grenade, &Transform, Option<&mut Salvo>), Without<Reject>>,
    enemies: Query<(Entity, &Transform, &Vitality), With<Zombie>>,
    mut damage: ResMut<DamageQueue>,
    mut events: MessageWriter<BeaconStrike>,
) {
    let p = &mut *p;
    for slot in std::iter::once(&mut p.current).chain(p.stations.iter_mut()) {
        if slot.is_some_and(|e| !devices.contains(e)) {
            *slot = None;
        }
    }
    let dt = clock.delta_secs();
    for (e, mut g, t, salvo) in &mut devices {
        if g.definition.0 != BEACON || !g.settled() {
            continue;
        }
        let pos = t.translation;
        g.remaining = 100.;
        let Some(mut b) = salvo else {
            let filter = SpatialQueryFilter::from_mask(TRIGGER_LAYER | access::ZONE_SENSOR_LAYER);
            let ids =
                space.shape_intersections(&Collider::sphere(0.1), pos, Quat::IDENTITY, &filter);
            let seal = quest.enabled && quest.stage == QuestStage::BreakSeal;
            let ok = ids.into_iter().any(|id| {
                zones
                    .get(id)
                    .is_ok_and(|z| access.reachable.contains(&z.zone))
                    || seal && named(&defs, &areas, id, "fire_link_damage")
            });
            if ok {
                let glow = native_fx::attach(
                    &mut c,
                    "maps/zombie_tomb/fx_tomb_beacon_glow",
                    e,
                    Transform::IDENTITY,
                );
                c.entity(e).insert((
                    BeaconAccepted,
                    Salvo {
                        glow: Some(glow),
                        special: quest.strike_authorized(),
                        ..default()
                    },
                ));
            } else {
                g.lure_active = false;
                c.entity(e).insert(Reject(1.));
                native_fx::attach(
                    &mut c,
                    "maps/zombie/fx_zmb_blackhole_trap_end",
                    e,
                    Transform::IDENTITY,
                );
                audio::emit(&mut c, "zmb_laugh_richtofen", SoundSource::World(pos));
            }
            continue;
        };
        b.beep -= dt;
        if b.beep <= 0. {
            b.beep += 1.;
            audio::emit(&mut c, "evt_beacon_beep", SoundSource::attached(e));
        }
        let alarm = |cmd: &mut Commands| {
            audio::emit(
                cmd,
                "zmb_homingbeacon_missiile_alarm",
                SoundSource::World(pos),
            )
        };
        if b.reservations == 0 {
            b.wait += dt;
            if b.wait >= 10. {
                g.lure_active = false;
                c.entity(e).despawn();
                continue;
            }
            if p.current.is_some_and(|id| id != e) {
                continue;
            }
            b.special &= robots.triple_active;
            if !b.reserve(p, &robots, e) {
                continue;
            }
            b.start = if b.special { f32::INFINITY } else { 3.5 };
            alarm(&mut c);
        }
        b.age += dt;
        if b.start.is_infinite() && b.age >= b.service {
            if b.reserve(p, &robots, e) {
                alarm(&mut c);
            } else {
                b.start = b.age;
            }
        }
        if b.age < b.start {
            continue;
        }
        let n = if b.special { 15 } else { 5 };
        if b.points.is_empty() {
            b.plan(n, pos, g.owner, &space);
        }
        let base = b.start + n as f32 * 0.05;
        let first = base + 3.;
        if b.sent < n && b.age >= first - 3. + interval(b.sent) {
            b.launch(&mut c, pos, &defs, &assets);
        }
        if b.landed < n && b.age >= first + interval(b.landed) {
            if b.landed == 0 {
                events.write(BeaconStrike {
                    owner: g.owner,
                    point: pos,
                });
                g.lure_active = false;
                if let Some(fx) = b.glow.take() {
                    c.entity(fx).try_despawn();
                }
            }
            let point = b.points[b.landed];
            b.landed += 1;
            for (target, pose, h) in &enemies {
                let d = pose.translation.distance_squared(point);
                if h.state() != LifeState::ActorAlive || d > 5.08_f32.powi(2) {
                    continue;
                }
                damage.0.push(Impact {
                    target,
                    attacker: g.owner,
                    source: ImpactSource::Weapon(g.definition.clone()),
                    region: HitRegion::None,
                    point: None,
                    category: DamageCategory::Explosive,
                    amount: (8000. - d.sqrt() / 5.08 * 1000.) as u32,
                });
            }
        }
        let end = base + interval(n);
        if p.current == Some(e) && b.age >= end + 3. {
            p.current = None;
            for slot in &mut p.stations {
                if *slot == Some(e) {
                    *slot = None;
                }
            }
        }
        if b.age >= end + 6. {
            c.entity(e).despawn();
        }
    }
}

fn animate(
    mut c: Commands,
    clock: Res<Time<Fixed>>,
    mut bad: Query<(Entity, &mut Transform, &mut Reject), Without<Shell>>,
    mut shells: Query<(Entity, &mut Transform, &mut Shell), Without<Reject>>,
) {
    let dt = clock.delta_secs();
    for (id, mut t, mut timer) in &mut bad {
        t.translation.y += dt * 1.524;
        timer.0 -= dt;
        if timer.0 <= 0. {
            c.entity(id).despawn();
        }
    }
    for (id, mut t, mut m) in &mut shells {
        let old = m.age;
        m.age += dt;
        t.translation = m.start.lerp(m.end, (m.age / 3.).min(1.));
        if old < 2. && m.age >= 2. {
            audio::emit(
                &mut c,
                "zmb_homingbeacon_missile_incoming",
                SoundSource::World(m.end),
            );
        }
        if m.age < 3. {
            continue;
        }
        native_fx::emit(
            &mut c,
            "maps/zombie_tomb/fx_tomb_beacon_exp",
            Transform::from_translation(m.end),
        );
        audio::emit(
            &mut c,
            "zmb_homingbeacon_missile_impact",
            SoundSource::World(m.end),
        );
        c.entity(id).despawn();
    }
}

use crate::{
    GameState,
    access::{self, ZoneAccess, ZoneSensor},
    assets::{GameDefinition, native_scene},
    audio::{self, SoundSource},
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    enemies::Zombie,
    environment::{
        self,
        triggers::{MapTrigger, TRIGGER_LAYER, TriggerDefinition, TriggerQueue, TriggerState},
    },
    equipment::{Grenade, TacticalInventory, ThrowableDefinition, ThrowableSlot},
    gameplay::{GameStep, SessionEntity},
    interactions::{InteractionFocus, InteractionSearch},
    life::{LifeState, Vitality},
    native_fx,
    origins::DamageCategory,
    player::Player,
    quests::{MainQuest, QuestStage},
    robots::Robots,
    weapons::{HitRegion, WeaponAction, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::prelude::*;
const BEACON: &str = "weapon.beacon_zm";
const BASIN: Vec3 = Vec3::new(23.3045, 8.8773, 67.3481);
#[derive(Component, Default)]
pub struct Tablet {
    pub stage: u8,
    pub reclean: bool,
    pub souls: u32,
    delay: f32,
    pickup: Option<Entity>,
}

#[derive(Component)]
struct Stone {
    slot: usize,
    clean: bool,
}

#[derive(Component)]
pub(crate) struct BeaconAccepted;
#[derive(Message, Copy, Clone)]
pub struct BeaconStrike {
    pub owner: Entity,
    pub point: Vec3,
}

#[derive(Default, Resource)]
pub struct TabletProgress {
    pub beacon_unlocked: bool,
    current: Option<Entity>,
    stations: [Option<Entity>; 3],
}

#[derive(Default, Resource)]
pub(crate) struct TabletInput(bool);
pub struct TabletPlugin;
impl Plugin for TabletPlugin {
    fn build(&self, a: &mut App) {
        use crate::session::{SessionSetup, SessionTeardown, clear};
        a.init_resource::<TabletProgress>()
            .init_resource::<TabletInput>()
            .register_required_components::<Player, Tablet>()
            .add_message::<BeaconStrike>()
            .add_systems(SessionTeardown, clear::<BeaconStrike>)
            .add_systems(
                OnEnter(GameState::StartingSession),
                prepare.in_set(SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                offer.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                FixedUpdate,
                (
                    animate.in_set(GameStep::Movement),
                    charge
                        .after(crate::damage::reward_deaths)
                        .in_set(GameStep::Rewards),
                    interact
                        .after(crate::staff_upgrades::interact)
                        .in_set(GameStep::Interactions),
                    strike
                        .after(crate::equipment::flight)
                        .before(crate::equipment::resolve_blasts)
                        .in_set(GameStep::Combat),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn prepare(
    mut c: Commands,
    mut g: ResMut<GameDefinition>,
    server: Res<AssetServer>,
    mut held: ResMut<TabletInput>,
    mut state: ResMut<TabletProgress>,
) {
    held.0 = false;
    *state = default();
    if let Some(w) = g.content.weapons.iter_mut().find(|w| w.id.0 == BEACON) {
        w.throwable = Some(ThrowableDefinition {
            slot: ThrowableSlot::Tactical,
            capacity: 2,
            initial: 2,
            round_award: 0,
            speed: 20.32,
            relative_up_speed: 0.,
            up_speed: 2.54,
            rotating: false,
            prime_seconds: 1.55,
            fuse_seconds: 10.,
            throw_seconds: 0.7,
            release_delay: 0.,
            inner_damage: 5000,
            outer_damage: 2000,
            radius: 2.54,
            inner_radius: 0.,
            normal_bounce: [0.25; 32],
            tangent_bounce: [0.5; 32],
            collision_radius: 0.08,
            sticky: false,
            cook_in_hand: false,
            native_launch: None,
            collision_half_extents: None,
        });
    }
    let asset = g
        .content
        .presentations
        .iter()
        .flat_map(|p| &p.scene)
        .find(|s| s.contains("p6_zm_tm_tablet_muddy_lod0"));
    let tilt = Quat::from_rotation_z((-270_f32).to_radians())
        * Quat::from_rotation_x(11.5202_f32.to_radians());
    for (slot, (x, z, yaw)) in [
        (-3.6957, -113.4364, 258.48_f32),
        (-3.4417, -113.3856, 98.48),
        (-4.0005, -113.3856, 298.48),
        (-3.1369, -113.3856, 183.48),
        (BASIN.x, BASIN.z, 25.),
    ]
    .into_iter()
    .enumerate()
    {
        let mut pose = Transform::from_rotation(Quat::from_rotation_y(yaw.to_radians()));
        let visible = if slot == 4 {
            pose.translation = BASIN;
            Visibility::Hidden
        } else {
            pose.translation = Vec3::new(x, -8.1915, z);
            pose.rotation *= tilt;
            Visibility::Inherited
        };
        let mut e = c.spawn((SessionEntity, Stone { slot, clean: false }, pose, visible));
        if let Some(path) = asset {
            e.insert(WorldAssetRoot(server.load(path.clone())));
        }
    }
}
type Areas<'w, 's> = Query<'w, 's, (&'static MapTrigger, &'static TriggerState)>;
fn named(g: &GameDefinition, q: &Areas, e: Entity, key: &str) -> bool {
    let Ok((id, state)) = q.get(e) else {
        return false;
    };
    state.enabled
        && g.environment
            .triggers
            .iter()
            .find(|t| t.id == id.0)
            .and_then(|t| t.source.get("targetname"))
            .is_some_and(|s| s == key)
}

fn charge(
    mut c: Commands,
    clock: Res<Time<Fixed>>,
    g: Res<GameDefinition>,
    assets: Res<AssetServer>,
    mut deaths: MessageReader<EnemyDeath>,
    space: SpatialQuery,
    areas: Areas,
    enemies: Query<(&Transform, &Collider), With<Zombie>>,
    mut people: Query<(Entity, &mut Tablet, &Vitality, &environment::TerrainMotion), With<Player>>,
    mut stones: Query<(Entity, &mut Stone, &mut Visibility)>,
) {
    let Ok((owner, mut t, h, terrain)) = people.single_mut() else {
        return;
    };
    if t.stage < 6 && h.state() == LifeState::HumanTerminal {
        *t = default();
    }
    if terrain.muddy && t.stage == 4 {
        t.stage = 1;
        t.reclean = true;
        audio::emit(
            &mut c,
            "zmb_squest_oiptablet_dirtied",
            SoundSource::World(Vec3::ZERO),
        );
    }
    if t.delay > 0. {
        t.delay = (t.delay - clock.delta_secs()).max(0.);
        if t.delay == 0. {
            let path = native_scene(&g, "t6_wpn_zmb_homing_beacon_world")
                .expect("Origins G-Strike pickup");
            t.pickup = Some(
                c.spawn((
                    SessionEntity,
                    Transform::from_xyz(-3.5814, -8.1788, -113.3856),
                    WorldAssetRoot(assets.load(path.clone())),
                ))
                .id(),
            );
        }
    }
    for death in deaths.read() {
        let hit = &death.0.impact;
        if hit.attacker != owner
            || !death.0.can_supply_soul()
            || (!matches!(hit.category, DamageCategory::Melee)
                && hit.source.id() != "weapon.tomb_shield_zm")
        {
            continue;
        }
        let (key, end) = match t.stage {
            2 => ("oneinchpunch_church_volume", BASIN),
            5 => (
                "oneinchpunch_bunker_volume",
                Vec3::new(-3.1369, -8.1915, -113.3856),
            ),
            _ => continue,
        };
        let Ok((pose, col)) = enemies.get(hit.target) else {
            continue;
        };
        let point = pose.translation;
        let mask = SpatialQueryFilter::from_mask(TRIGGER_LAYER);
        if !space
            .shape_intersections(col, point, pose.rotation, &mask)
            .into_iter()
            .any(|e| named(&g, &areas, e, key))
        {
            continue;
        }
        crate::quests::soul_effect(&mut c, point, end, 0., 1.);
        t.souls += 1;
        if t.souls < 20 {
            continue;
        }
        t.stage += 1;
        t.souls = 0;
        if t.stage == 6 {
            t.delay = 4.;
        }
        audio::emit(
            &mut c,
            "zmb_squest_oiptablet_charged",
            SoundSource::World(point),
        );
    }
    for (id, mut stone, mut vis) in &mut stones {
        let (show, clean) = match stone.slot {
            4 => (matches!(t.stage, 2 | 3), t.stage == 3),
            3 => (matches!(t.stage, 0 | 5 | 6), t.stage >= 5),
            _ => (true, false),
        };
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if clean == stone.clean {
            continue;
        }
        stone.clean = clean;
        let key = if clean {
            "p6_zm_tm_tablet"
        } else {
            "p6_zm_tm_tablet_muddy"
        };
        let path = native_scene(&g, key).expect("Origins G-Strike tablet model");
        c.entity(id)
            .insert(WorldAssetRoot(assets.load(path.clone())));
    }
}
type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MapTrigger,
        &'static Collider,
        &'static Transform,
        &'static TriggerState,
    ),
>;
impl Tablet {
    fn matches(&self, d: &TriggerDefinition) -> bool {
        let key = match self.stage {
            0 | 4..=6 => "trigger_oneinchpunch_bunker_table",
            1..=3 => "trigger_oneinchpunch_church_birdbath",
            _ => return false,
        };
        d.source.get("targetname").is_some_and(|v| v == key)
    }
}

fn offer(
    search: Res<InteractionSearch>,
    space: SpatialQuery,
    g: Res<GameDefinition>,
    people: Query<&Tablet>,
    buttons: Buttons,
    modes: Query<&access::TriggerClientMode>,
) {
    let owner = search.owner;
    let (Ok(t), Ok(mode)) = (people.get(owner), modes.get(owner)) else {
        return;
    };
    let busy = matches!(t.stage, 2 | 5) || t.stage == 6 && t.pickup.is_none();
    for d in g.environment.triggers.iter().filter(|d| t.matches(d)) {
        let Some((e, _, col, pose, state)) = buttons.iter().find(|b| b.1.0 == d.id) else {
            continue;
        };
        let score = environment::support::use_candidate(
            e,
            col,
            pose,
            state,
            &space,
            [owner],
            mode.0,
            search.eye,
            search.forward,
            false,
            g.tuning.use_radius,
        );
        if let Some(score) = score {
            search.offer(e, score, busy);
        }
    }
}
pub(crate) fn interact(
    mut c: Commands,
    keys: Res<crate::input::GameInput>,
    settings: Res<crate::input::ControlSettings>,
    mut held: ResMut<TabletInput>,
    mut focus: ResMut<InteractionFocus>,
    g: Res<GameDefinition>,
    mut progress: ResMut<TabletProgress>,
    buttons: Buttons,
    mut triggers: ResMut<TriggerQueue>,
    mut people: Query<
        (
            Entity,
            &Vitality,
            &WeaponInventory,
            &mut Tablet,
            &mut TacticalInventory,
            Has<crate::perks::PerkDrinking>,
            Has<crate::actions::HandReservation>,
        ),
        (With<Player>, With<Transform>),
    >,
) {
    held.0 &= keys.use_held;
    let Ok((owner, h, w, mut t, mut tac, drink, reserved)) = people.single_mut() else {
        return;
    };
    let Some((id, tag, ..)) = focus.target.and_then(|e| buttons.get(e).ok()) else {
        return;
    };
    if h.state() != LifeState::Standing
        || !g
            .environment
            .triggers
            .iter()
            .find(|d| d.id == tag.0)
            .is_some_and(|d| t.matches(d))
    {
        return;
    }
    let (label, sound) = match t.stage {
        0 => ("take muddy tablet", "zmb_squest_oiptablet_pickup"),
        1 => ("place tablet in basin", "zmb_squest_oiptablet_bathe"),
        3 => ("take cleansed tablet", "zmb_squest_oiptablet_pickup_clean"),
        4 => ("return cleansed tablet", "zmb_squest_oiptablet_place_table"),
        6 if t.pickup.is_some() => ("claim G-Strike", "zmb_squest_oiptablet_get_reward"),
        _ => {
            focus.prompt = "Tablet ritual in progress".into();
            return;
        }
    };
    focus.prompt = format!(
        "Press {} to {label}",
        settings.label(crate::input::Action::Interact)
    );
    if !keys.use_held || held.0 || drink || reserved || w.action != WeaponAction::Ready {
        return;
    }
    if t.stage == 6 {
        let Some(item) = g.content.weapons.iter().find(|w| w.id.0 == BEACON) else {
            return;
        };
        if tac.receive(item).is_err() {
            return;
        }
        c.entity(t.pickup.take().unwrap()).despawn();
        progress.beacon_unlocked = true;
    }
    let repeat = t.stage == 1 && std::mem::take(&mut t.reclean);
    t.stage += if repeat { 3 } else { 1 };
    triggers.push(id, owner);
    held.0 = true;
    focus.accepted += 1;
    audio::emit(&mut c, sound, SoundSource::attached(owner));
    if repeat {
        audio::emit(
            &mut c,
            "zmb_squest_oiptablet_pickup_clean",
            SoundSource::attached(owner),
        );
    }
}
