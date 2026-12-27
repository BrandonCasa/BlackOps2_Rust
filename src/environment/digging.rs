use super::{
    parts::Parts,
    weather::{Weather, WeatherKind},
};
use crate::{
    GameState,
    assets::GameDefinition,
    audio, enemies, equipment,
    gameplay::{GameStep, Session, SessionEntity},
    interactions as ui,
    life::{LifeState, Vitality},
    origins::{ContentId, WeaponId},
    player::Player,
    powerups,
    weapons::{WeaponAction, WeaponInventory},
};
use avian3d::prelude::{ColliderDisabled, SpatialQuery};
use bevy::{prelude::*, world_serialization::WorldAssetRoot};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Deserialize, Clone)]
pub struct DigLocation {
    pub id: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub zone: String,
    pub group: String,
    pub initial: bool,
}

#[derive(Deserialize, Clone)]
pub struct DigDefinition {
    pub shovels: Vec<DigLocation>,
    pub mounds: Vec<DigLocation>,
    pub hidden: Vec<DigLocation>,
    pub shovel: ContentId,
    pub mound: ContentId,
    pub blood_mound: ContentId,
    pub perk_bottle: ContentId,
}

#[derive(Serialize, Deserialize, Clone, Default, Component)]
#[serde(default)]
pub struct Digger {
    pub shovel: bool,
    pub golden: bool,
    pub helmet: bool,
    pub qualifying_digs: u32,
    pub losing_streak: u32,
    pub hidden_found: u32,
    pub hidden_wait_round: bool,
    pub hidden_used: BTreeSet<usize>,
}

#[derive(Serialize, Default, Resource)]
pub struct Digging {
    pub active: BTreeSet<usize>,
    pub misses: BTreeMap<String, u32>,
    pub powerups_this_round: u32,
    pub bloods_this_round: u32,
    pub rare_spawned: BTreeSet<String>,
    pub last_prize_rare: bool,
    pub box_moved: bool,
    pub events: Vec<Value>,
    pub expired_weapons: u32,
    pub replenish_round: Option<u32>,
    replenish_delay: f32,
    #[serde(skip)]
    spawn_queue: VecDeque<usize>,
    spawn_delay: f32,
}

#[derive(Debug, Clone, Serialize, Component)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum DigTarget {
    Shovel(usize),
    Mound(usize),
    Hidden(usize),
    Weapon(WeaponId),
    Part(ContentId),
}
use DigTarget::*;
#[derive(Component)]
pub struct RisingPickup {
    pub remaining: f32,
    pub position: Vec3,
    pub depth: f32,
    pub duration: f32,
}

impl RisingPickup {
    fn new(position: Vec3, depth: f32, duration: f32) -> Self {
        Self {
            remaining: duration,
            position,
            depth,
            duration,
        }
    }
}

#[derive(Component)]
pub struct WeaponTimeout(pub f32);
#[derive(Component)]
struct Origin(Vec3, Entity);
#[derive(Clone, Copy, Message)]
pub struct DigWeaponShared {
    pub digger: Entity,
    pub collector: Entity,
}

#[derive(Component)]
pub struct PerkSlotBottle {
    pub owner: Entity,
}

#[derive(Component)]
struct Followup(Entity, Vec3, f32);
#[derive(Component)]
struct Quiet(f32);
pub struct DiggingPlugin;
impl Plugin for DiggingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Digging>()
            .register_required_components::<Player, Digger>()
            .add_message::<DigWeaponShared>();
        app.add_systems(
            OnEnter(GameState::StartingSession),
            begin.in_set(crate::session::SessionSetup::World),
        );
        app.add_systems(FixedUpdate, search.in_set(ui::SelectInteraction));
        app.add_systems(
            FixedUpdate,
            (
                (refill, update, sink).chain().after(super::weather::tick),
                collect.after(ui::interact).in_set(GameStep::Interactions),
            )
                .run_if(in_state(GameState::Playing)),
        );
    }
}

fn visual(
    cmd: &mut Commands,
    assets: &AssetServer,
    g: &GameDefinition,
    key: &ContentId,
    pos: Vec3,
    q: Quat,
) -> Entity {
    let mut e = cmd.spawn((
        Transform::from_translation(pos).with_rotation(q),
        Visibility::Inherited,
        SessionEntity,
    ));
    if let Some(path) = g
        .content
        .presentations
        .iter()
        .find(|p| p.id == *key)
        .and_then(|p| p.scene.as_ref())
    {
        e.insert(WorldAssetRoot(assets.load(path.clone())));
    }
    e.id()
}

pub(crate) fn mound(
    cmd: &mut Commands,
    assets: &AssetServer,
    g: &GameDefinition,
    i: usize,
    hidden: bool,
) -> Entity {
    let d = g.environment.digging.as_ref().unwrap();
    let (site, key, target) = if hidden {
        (&d.hidden[i], &d.blood_mound, Hidden(i))
    } else {
        (&d.mounds[i], &d.mound, Mound(i))
    };
    let pos = Vec3::from(site.position);
    let e = visual(
        cmd,
        assets,
        g,
        key,
        pos - Vec3::Y * 1.016,
        Quat::from_array(site.rotation),
    );
    cmd.entity(e)
        .insert((target, RisingPickup::new(pos, 1.016, 3.)));
    e
}

pub fn spawn_part(
    cmd: &mut Commands,
    assets: &AssetServer,
    g: &GameDefinition,
    parts: &mut Parts,
    id: &ContentId,
    pos: Vec3,
) -> Option<Entity> {
    if parts.pieces.contains_key(&id.0) {
        return None;
    }
    let p = g.environment.parts.iter().find(|x| x.id == *id)?;
    let q = crate::crafting::pickup_rotation(&id.0, pos).expect("dug staff part rotation");
    let e = visual(cmd, assets, g, &p.presentation, pos, q);
    if !parts.reveal(&id.0, e) {
        cmd.entity(e).despawn();
        return None;
    }
    crate::staff_upgrades::part_glow(cmd, e, &id.0);
    cmd.entity(e).insert((
        Part(id.clone()),
        RisingPickup::new(pos + Vec3::Y * 0.8128, 0.8128, 0.55),
    ));
    Some(e)
}

pub(crate) fn spawn_powerup(
    cmd: &mut Commands,
    assets: &AssetServer,
    g: &GameDefinition,
    id: &str,
    pos: Vec3,
) -> Option<Entity> {
    let key = format!("powerup.{id}");
    let definition = g.content.powerups.iter().position(|p| p.id.0 == key)?;
    let visual_id = g.content.powerups[definition].presentation.as_ref()?;
    let e = visual(cmd, assets, g, visual_id, pos, Quat::IDENTITY);
    cmd.entity(e).insert((
        powerups::Pickup {
            definition,
            remaining: 27.1,
        },
        RisingPickup::new(pos + Vec3::Y * 1.016, 1.016, 0.6),
    ));
    Some(e)
}

fn pick<T: Copy>(rng: &mut Session, v: &[T]) -> T {
    v[rng.random() as usize % v.len()]
}

fn shuffled(rng: &mut Session, n: usize) -> Vec<usize> {
    let mut v: Vec<_> = (0..n).collect();
    for limit in (2..=n).rev() {
        v.swap(limit - 1, rng.random() as usize % limit)
    }
    v
}

fn secret(
    cmd: &mut Commands,
    assets: &AssetServer,
    g: &GameDefinition,
    rng: &mut Session,
    p: &mut Digger,
) {
    if p.hidden_found >= 4 {
        return;
    }
    let Some(d) = &g.environment.digging else {
        return;
    };
    for i in shuffled(rng, d.hidden.len()) {
        if p.hidden_used.insert(i) {
            mound(cmd, assets, g, i, true);
            break;
        }
    }
}

fn begin(
    mut cmd: Commands,
    g: Res<GameDefinition>,
    assets: Res<AssetServer>,
    mut s: ResMut<Digging>,
    mut rng: ResMut<Session>,
    players: Query<(), With<Player>>,
) {
    let Some(d) = &g.environment.digging else {
        return;
    };
    if !players.is_empty() {
        return;
    }
    let mut groups = BTreeMap::new();
    for (i, x) in d.shovels.iter().enumerate() {
        groups.entry(&x.group).or_insert_with(Vec::new).push(i)
    }
    for group in groups.values() {
        let i = pick(&mut rng, group);
        let x = &d.shovels[i];
        let e = visual(
            &mut cmd,
            &assets,
            &g,
            &d.shovel,
            x.position.into(),
            Quat::from_array(x.rotation),
        );
        cmd.entity(e).insert((
            Shovel(i),
            crate::presentation::cues::CueParameters::default(),
        ));
    }
    for (i, _) in d.mounds.iter().enumerate().filter(|(_, x)| x.initial) {
        s.active.insert(i);
        mound(&mut cmd, &assets, &g, i, false);
    }
    s.misses.extend(
        g.environment
            .parts
            .iter()
            .filter(|p| p.dig_zone.is_some())
            .map(|p| (p.id.0.clone(), p.initial_misses)),
    );
}

impl Digging {
    fn log(&mut self, event: Value) {
        if self.events.len() >= 256 {
            self.events.remove(0);
        }
        self.events.push(event);
    }
    fn plan(
        &mut self,
        g: &GameDefinition,
        d: &DigDefinition,
        rng: &mut Session,
        parts: &Parts,
        kind: WeatherKind,
        round: u32,
    ) {
        let order = shuffled(rng, d.mounds.len());
        let capacity = 16usize.saturating_sub(self.active.len());
        let mut selected = Vec::new();
        if kind == WeatherKind::Snow {
            for p in &g.environment.parts {
                let Some(zone) = &p.dig_zone else { continue };
                if parts.pieces.contains_key(&p.id.0) || selected.len() >= capacity {
                    continue;
                }
                let mut pool = vec![];
                let mut count = 0;
                for (i, x) in d.mounds.iter().enumerate() {
                    if !x.zone.contains(zone) {
                        continue;
                    }
                    if self.active.contains(&i) || selected.contains(&i) {
                        count += 1
                    } else {
                        pool.push(i)
                    }
                }
                if count < 2 && !pool.is_empty() {
                    selected.push(pick(rng, &pool))
                }
            }
        } else {
            rng.random();
            let limit = capacity.min(if kind == WeatherKind::Rain { 5 } else { 3 });
            selected.extend(
                order
                    .into_iter()
                    .filter(|i| !self.active.contains(i))
                    .take(limit),
            );
        }
        self.log(json!({"round":round,"event":"replenishment","selected":selected,"weather":kind}));
        self.spawn_queue.extend(selected);
    }
    fn prize(&mut self, rng: &mut Session, golden: bool, count: u32) -> &'static str {
        let mut pool = vec!["nuke", "double_points"];
        if self.box_moved {
            pool.push("fire_sale")
        }
        if golden {
            pool.extend(["insta_kill", "full_ammo"])
        }
        pool.retain(|k| !self.rare_spawned.contains(*k));
        self.last_prize_rare = self.powerups_this_round + count <= 4
            && !self.last_prize_rare
            && !pool.is_empty()
            && rng.random() % 100 >= 80;
        let id = if self.last_prize_rare {
            let k = pick(rng, &pool);
            self.rare_spawned.insert(k.to_string());
            k
        } else if self.bloods_this_round == 0 && rng.random() % 100 > 70 {
            self.bloods_this_round += 1;
            "zombie_blood"
        } else {
            return "bonus_points_player";
        };
        self.powerups_this_round += 1;
        id
    }
}

fn refill(
    mut cmd: Commands,
    time: Res<Time<Fixed>>,
    id: Res<crate::session::SessionId>,
    mut events: MessageReader<crate::rounds::RoundEnding>,
    g: Res<GameDefinition>,
    weather: Res<Weather>,
    assets: Res<AssetServer>,
    mut s: ResMut<Digging>,
    parts: Res<Parts>,
    mut rng: ResMut<Session>,
    mut players: Query<&mut Digger>,
) {
    let Some(d) = &g.environment.digging else {
        return;
    };
    for event in events.read().filter(|e| e.session == *id) {
        s.rare_spawned.clear();
        s.bloods_this_round = 0;
        s.powerups_this_round = 0;
        s.replenish_delay = 2.;
        s.replenish_round = Some(event.round);
        for mut p in &mut players {
            if p.hidden_found < 4 && p.hidden_wait_round {
                p.hidden_wait_round = false;
                secret(&mut cmd, &assets, &g, &mut rng, &mut p)
            }
        }
    }
    let dt = time.delta_secs();
    if let Some(round) = s.replenish_round {
        s.replenish_delay -= dt;
        if s.replenish_delay <= 0. {
            s.replenish_round = None;
            s.plan(&g, d, &mut rng, &parts, weather.kind, round)
        }
    }
    s.spawn_delay -= dt;
    if s.spawn_delay <= 0.
        && let Some(i) = s.spawn_queue.pop_front()
    {
        s.spawn_delay = 0.05;
        s.active.insert(i);
        mound(&mut cmd, &assets, &g, i, false);
    }
}

fn sound(cmd: &mut Commands, g: &GameDefinition, e: Entity, name: &str) {
    if g.audio.aliases.contains_key(name) {
        audio::emit(cmd, name, audio::SoundSource::attached(e));
    }
}

fn update(
    mut cmd: Commands,
    time: Res<Time<Fixed>>,
    g: Res<GameDefinition>,
    assets: Res<AssetServer>,
    effects: Res<powerups::PowerupEffects>,
    mut s: ResMut<Digging>,
    mut rng: ResMut<Session>,
    mut rising: Query<(Entity, &mut RisingPickup, &mut Transform)>,
    mut guns: Query<(Entity, &mut WeaponTimeout)>,
    items: Query<(Entity, &DigTarget)>,
    mut bottles: Query<(Entity, &PerkSlotBottle, &mut Transform), Without<RisingPickup>>,
    mut players: Query<
        (
            &Player,
            &Transform,
            &Vitality,
            &mut crate::solo_revive::PerkInventory,
        ),
        (Without<RisingPickup>, Without<PerkSlotBottle>),
    >,
    mut extra: Query<(Entity, &mut Followup)>,
    mut voices: Query<(Entity, &mut Quiet)>,
) {
    let dt = time.delta_secs();
    for (e, mut r, mut t) in &mut rising {
        r.remaining = (r.remaining - dt).max(0.);
        let progress = (1. - r.remaining / r.duration).clamp(0., 1.);
        t.translation = r.position - Vec3::Y * r.depth * (1. - progress);
        if r.remaining > 0. {
            continue;
        }
        cmd.entity(e).remove::<RisingPickup>();
        if matches!(items.get(e), Ok((_, Part(_)))) {
            sound(&mut cmd, &g, e, "evt_staff_digup");
            let name = "evt_staff_digup_lp";
            if g.audio.aliases.contains_key(name) {
                audio::emit_loop(&mut cmd, name, audio::SoundSource::attached(e));
            }
        }
    }
    for (e, mut clock) in &mut guns {
        clock.0 -= dt;
        if clock.0 <= 0. {
            s.expired_weapons += 1;
            cmd.entity(e).despawn();
        }
    }
    let visibility = if effects.zombie_blood > 0. {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for (e, item) in &items {
        if matches!(item, Hidden(_)) {
            cmd.entity(e).insert(visibility);
        }
    }
    for (e, b, mut t) in &mut bottles {
        t.rotate_y(dt * std::f32::consts::TAU / 5.);
        let Ok((p, x, h, mut perks)) = players.get_mut(b.owner) else {
            continue;
        };
        let feet = x.translation - Vec3::Y * p.height * 0.5;
        if h.state() == LifeState::Standing && feet.distance(t.translation) < 1.6256 {
            perks.earned_slots = 4.min(perks.earned_slots + 1);
            s.log(json!({"event":"perk_slot_collected","limit":perks.purchase_limit()}));
            cmd.entity(e).despawn();
        }
    }
    for (e, mut f) in &mut extra {
        f.2 -= dt;
        if f.2 > 0. {
            continue;
        }
        if rng.random() % 2 == 0 {
            equipment::dig_grenade(
                &mut cmd,
                &assets,
                &g,
                f.0,
                f.1,
                Vec3::new(1.27, 7.62, -1.27),
            );
        }
        cmd.entity(e).despawn();
    }
    for (e, mut q) in &mut voices {
        q.0 -= dt;
        if q.0 <= 0. {
            cmd.entity(e).remove::<Quiet>();
        }
    }
}

fn sink(mut guns: Query<(&WeaponTimeout, &Origin, &mut Transform)>) {
    for (time, o, mut t) in &mut guns {
        let fraction = (1. - time.0 / 12.).clamp(0., 1.);
        t.translation = o.0 - Vec3::Y * 1.016 * fraction;
    }
}

fn search(
    ui: Res<ui::InteractionSearch>,
    g: Res<GameDefinition>,
    space: SpatialQuery,
    s: Res<Digging>,
    effects: Res<powerups::PowerupEffects>,
    players: Query<&Digger>,
    items: Query<(Entity, &DigTarget, &Transform, Option<&WeaponTimeout>), Without<RisingPickup>>,
) {
    if g.environment.digging.is_none() {
        return;
    }
    let Ok(p) = players.get(ui.owner) else { return };
    for (e, item, t, timeout) in &items {
        if timeout.is_some_and(|t| t.0 <= 0.) {
            continue;
        }
        let (height, reach, dot) = match item {
            Shovel(_) if !p.shovel => (0.8128, 1.6256, 0.85),
            Mound(i) if s.active.contains(i) => (0.508, 2.54, 0.85),
            Hidden(_)
                if p.golden
                    && effects.zombie_blood > 0.
                    && !p.hidden_wait_round
                    && p.hidden_found < 4 =>
            {
                (0.508, 2.54, -1.)
            }
            Part(_) | Weapon(_) => (0., 2.54, 0.85),
            _ => continue,
        };
        if let Some(score) = ui.visible(&space, t.translation + Vec3::Y * height, reach, dot, 0.12)
        {
            ui.offer(e, score, !p.shovel && matches!(item, Mound(_)));
        }
    }
}

fn undead(cmd: &mut Commands, g: &GameDefinition, rng: &mut Session, base: Vec3) {
    let Some(d) = g.content.enemies.iter().find(|x| x.family == "german") else {
        return;
    };
    let pos = base + enemies::body_center(d, false);
    let gait = g.rounds.gait(rng.round, rng.random());
    let mut actor = enemies::Zombie::new(pos, d.id.clone(), gait);
    let rise = d.traversals.get("rise").and_then(|v| v.first());
    if let Some(profile) = rise {
        actor = actor.dug_rising(profile, Quat::IDENTITY)
    }
    let hp = g.rounds.health(rng.round);
    let mut e = cmd.spawn((
        actor,
        SessionEntity,
        Transform::from_translation(pos),
        Visibility::Inherited,
        enemies::body_shape(d, false),
        crate::rounds::PopulationKind::Special,
        Vitality::ordinary_actor(hp, hp).unwrap(),
    ));
    if rise.is_some() {
        e.insert(ColliderDisabled);
    }
    let id = e.id();
    sound(cmd, g, id, "evt_zombie_dig_dirt")
}
const GOLD: &str = "zmb_squest_golden_anything";
fn excavate(
    cmd: &mut Commands,
    assets: &AssetServer,
    g: &GameDefinition,
    owner: Entity,
    p: &mut Digger,
    s: &mut Digging,
    rng: &mut Session,
    parts: &mut Parts,
    zone: &str,
    snow: bool,
    base: Vec3,
    yaw: f32,
    count: u32,
) -> (String, &'static str) {
    let point = base + Vec3::Y * 0.508;
    for piece in &g.environment.parts {
        let id = &piece.id;
        if parts.pieces.contains_key(&id.0)
            || !piece.dig_zone.as_ref().is_some_and(|z| zone.contains(z))
        {
            continue;
        }
        let n = s.misses.get(&id.0).copied().unwrap_or(piece.initial_misses);
        let cutoff = if snow { 100 / (n + 1) } else { 101 };
        if rng.random() % 100 > cutoff || (n > 3 && cutoff < 100) {
            spawn_part(cmd, assets, g, parts, id, point);
            return (id.0.clone(), "dig_staff_part");
        }
        s.misses.insert(id.0.clone(), n + 1);
        break;
    }
    let guaranteed = p.qualifying_digs == 0 || p.losing_streak == 3;
    if guaranteed {
        p.losing_streak = 0
    }
    if p.golden && !p.helmet && rng.random() % 100 >= 95 {
        p.helmet = true;
        sound(cmd, g, owner, GOLD);
        return ("golden_helmet".into(), "");
    }
    let odds = match (p.golden, guaranteed) {
        (true, _) => 70,
        (_, true) => 100,
        _ => 50,
    };
    let bad = rng.random() % 100 > odds;
    let first = rng.random() % 2 == 0;
    if bad {
        p.losing_streak += 1;
        if !first {
            undead(cmd, g, rng, base);
            return ("zombie".into(), "dig_zombie");
        }
        equipment::dig_grenade(cmd, assets, g, owner, point, Vec3::Y * 7.62);
        if rng.random() % 4 != 0 {
            cmd.spawn((SessionEntity, Followup(owner, point, 0.3)));
        }
        sound(cmd, g, owner, "evt_grenade_digup");
        return ("grenade".into(), "dig_grenade");
    }
    if first {
        let key = s.prize(rng, p.golden, count);
        spawn_powerup(cmd, assets, g, key, point);
        return (
            key.into(),
            if key == "bonus_points_player" {
                "dig_cash"
            } else {
                "dig_powerup"
            },
        );
    }
    let rare = [
        "dsr50_zm",
        "srm1216_zm",
        "claymore_zm",
        "ak74u_zm",
        "ksg_zm",
        "mp40_zm",
        "mp44_zm",
    ];
    let name = if rng.random() % 100 < 90 {
        pick(rng, &["ballista_zm", "c96_zm", "870mcs_zm"])
    } else {
        pick(rng, &rare[..if p.golden { 7 } else { 2 }])
    };
    let id = WeaponId(format!("weapon.{name}"));
    let w = g.content.weapons.iter().find(|x| x.id == id).unwrap();
    let pos = point + Vec3::Y * 1.016;
    let e = visual(
        cmd,
        assets,
        g,
        w.pickup.as_ref().unwrap(),
        pos,
        Quat::from_rotation_y(yaw + std::f32::consts::FRAC_PI_2),
    );
    cmd.entity(e)
        .insert((WeaponTimeout(12.), Origin(pos, owner), Weapon(id.clone())));
    sound(cmd, g, e, "evt_weapon_digup");
    (id.0, "dig_gun")
}

fn collect(
    mut cmd: Commands,
    g: Res<GameDefinition>,
    input: Res<crate::input::GameInput>,
    controls: Res<crate::input::ControlSettings>,
    assets: Res<AssetServer>,
    (mut s, mut shared): (ResMut<Digging>, MessageWriter<DigWeaponShared>),
    weather: Res<Weather>,
    drops: Res<powerups::Drops>,
    mut parts: ResMut<Parts>,
    mut rng: ResMut<Session>,
    items: Query<(&DigTarget, &Transform, Option<&Origin>), Without<Player>>,
    mut players: Query<(
        Entity,
        &Player,
        &Vitality,
        &mut Digger,
        &mut WeaponInventory,
        &mut crate::mines::MineInventory,
        &equipment::GrenadeInventory,
        &equipment::TacticalInventory,
        Has<crate::perks::PerkDrinking>,
        Has<Quiet>,
    )>,
    mut ui: ResMut<ui::InteractionFocus>,
    mut held: Local<Option<Entity>>,
) {
    let Some(d) = &g.environment.digging else {
        return;
    };
    let Ok((owner, player, h, mut p, mut guns, mut mines, grenades, tactical, drink, quiet)) =
        players.single_mut()
    else {
        return;
    };
    if !input.use_held || *held != Some(owner) {
        *held = None
    }
    if h.state() != LifeState::Standing {
        return;
    }
    let Some(e) = ui.target else { return };
    let Ok((item, t, origin)) = items.get(e) else {
        return;
    };
    let pos = t.translation;
    let key = controls.label(crate::input::Action::Interact);
    ui.prompt = match item {
        Shovel(_) => format!("Press {key} to take shovel"),
        Mound(_) if !p.shovel => "You need a shovel".into(),
        Mound(_) | Hidden(_) => format!("Press {key} to dig"),
        Part(id) => format!("Press {key} to take {}", crate::crafting::part_name(&id.0)),
        Weapon(id) => {
            let name = g
                .content
                .weapons
                .iter()
                .find(|x| x.id == *id)
                .map_or(&id.0, |x| &x.name);
            format!("Press {key} to take {name}")
        }
    };
    if !input.use_held || held.is_some() {
        return;
    }
    *held = Some(owner);
    if drink
        || guns.action != WeaponAction::Ready
        || mines.busy()
        || grenades.busy()
        || tactical.busy()
    {
        ui.rejection = Some(ui::InteractionRejection::Busy);
        return;
    }
    let mut line = "";
    let event = match item {
        Shovel(i) => {
            p.shovel = true;
            cmd.entity(e).despawn();
            sound(&mut cmd, &g, owner, "zmb_craftable_pickup");
            line = "pickup_shovel";
            json!({"site":i,"event":"shovel"})
        }
        Part(id) => {
            if !parts.take(&id.0, e, owner) {
                return;
            }
            cmd.entity(e).despawn();
            sound(&mut cmd, &g, owner, "zmb_craftable_pickup");
            json!({"id":id.0,"event":"part_collected"})
        }
        Weapon(id) => {
            let Some(w) = g.content.weapons.iter().find(|x| x.id == *id) else {
                return;
            };
            if let Some(m) = &w.mine {
                if mines.definition.as_ref() == Some(id) {
                    mines.count = m.stock
                } else if mines.receive(w).is_err() {
                    return;
                }
            } else if guns.owned().any(|(_, v)| v.definition == *id) {
                guns.refill_weapon(w);
            } else if guns.receive(w).is_err() {
                return;
            }
            if let Some(o) = origin
                && o.1 != owner
            {
                shared.write(DigWeaponShared {
                    collector: owner,
                    digger: o.1,
                });
            }
            cmd.entity(e).despawn();
            audio::binding(
                &mut cmd,
                &g,
                &format!("{}.purchase", id.0),
                audio::SoundSource::attached(owner),
            );
            json!({"id":id.0,"event":"weapon_collected"})
        }
        Hidden(i) | Mound(i) => {
            if !p.shovel {
                return;
            }
            cmd.entity(e).despawn();
            sound(&mut cmd, &g, owner, "evt_dig");
            if matches!(item, Hidden(_)) {
                let b = visual(
                    &mut cmd,
                    &assets,
                    &g,
                    &d.perk_bottle,
                    pos + Vec3::Y * 1.016,
                    Quat::IDENTITY,
                );
                cmd.entity(b).insert(PerkSlotBottle { owner });
                p.hidden_found += 1;
                p.hidden_wait_round = true;
                json!({"site":i,"event":"hidden_dig","found":p.hidden_found})
            } else {
                s.active.remove(i);
                let (outcome, voice) = excavate(
                    &mut cmd,
                    &assets,
                    &g,
                    owner,
                    &mut p,
                    &mut s,
                    &mut rng,
                    &mut parts,
                    &d.mounds[*i].zone,
                    weather.kind == WeatherKind::Snow,
                    pos,
                    player.yaw,
                    drops.count,
                );
                line = voice;
                if !quiet && !line.is_empty() {
                    audio::voice(&mut cmd, line, owner);
                    cmd.entity(owner).insert(Quiet(60.));
                    line = "";
                }
                if !p.golden {
                    p.qualifying_digs += 1;
                    if p.qualifying_digs >= 30 {
                        p.golden = true;
                        secret(&mut cmd, &assets, &g, &mut rng, &mut p);
                        sound(&mut cmd, &g, owner, GOLD)
                    }
                }
                let mut record =
                    json!({"site":i,"event":"dig","outcome":outcome,"count":p.qualifying_digs});
                if outcome != "golden_helmet" {
                    record["losing_streak"] = p.losing_streak.into();
                    record["golden"] = p.golden.into();
                }
                record
            }
        }
    };
    s.log(event);
    if !quiet && !line.is_empty() {
        audio::voice(&mut cmd, line, owner);
    }
    ui.accepted += 1;
}
