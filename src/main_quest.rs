use crate::{
    GameState,
    assets::{GameDefinition, native_scene},
    audio::{self, PlaybackEvent, PlaybackStatus, SoundSource},
    buildables::{BuildableState, Drone},
    environment::{
        brushes::MapBrush,
        triggers::{self, MapTrigger, TriggerState},
    },
    gameplay::{GameStep, Session, SessionEntity},
    input::{Action, ControlSettings, GameInput},
    interactions::{InteractionFocus, InteractionSearch, SelectInteraction},
    life::{LifeState, Vitality},
    panzer::{self, Panzer, PanzerWaves},
    player::Player,
    quests::{MainQuest, QuestStage},
    staff_upgrades::{ELEMENTS, RECIPES, WEAPONS},
    weapons::{WeaponAction, WeaponInventory},
};
use QuestStage::*;
use avian3d::prelude::*;
use bevy::prelude::*;
const RETURN: [f32; 4] = [3.9, 3.3, 3., 3.6];

fn seal(game: &GameDefinition, b: &MapBrush) -> bool {
    game.environment
        .brush_entities
        .iter()
        .filter(|v| v.id == b.id)
        .any(|v| {
            v.source
                .get("targetname")
                .is_some_and(|s| s == "easter_mechzombie_spawn")
        })
}

#[cfg(feature = "dev-tools")]
pub(crate) fn stage_checkpoint(
    world: &mut World,
    player: Entity,
    stage: QuestStage,
    rituals_done: bool,
    souls: Option<u32>,
) {
    use crate::{
        crafting::BuildableInventory,
        rituals::{IronFists, Rituals, SoulChest},
        tablets::{Tablet, TabletProgress},
    };
    let restored = matches!(stage, UpgradeFists | Finale);
    let mut recovery = world.resource_mut::<crate::quest_recovery::Recovery>();
    recovery.pilot_down = restored;
    recovery.plane_down = restored;
    let mut q = world.resource_mut::<MainQuest>();
    q.update_prerequisites(true, true);
    q.stage = stage;
    q.upgraded.extend(ELEMENTS);
    if stage == BreakSeal {
        q.placed.extend(ELEMENTS);
        world.resource_mut::<QuestProgress>().returns = Some(RETURN);
    }
    if stage == PlaceStaffs && !rituals_done {
        return;
    }
    let mut rituals = world.resource_mut::<Rituals>();
    rituals.chests = 4;
    rituals.claimed[3] = true;
    rituals.souls.fill(30);
    rituals.complete.fill(true);
    let mut boxes = world.query_filtered::<&mut Visibility, With<SoulChest>>();
    for mut v in boxes.iter_mut(world) {
        *v = Visibility::Hidden
    }
    let mut fists = world.get_mut::<IronFists>(player).unwrap();
    fists.unlocked = true;
    if stage == Finale {
        fists.upgraded = true;
        fists.souls = 20
    }
    let weapons = &world.resource::<GameDefinition>().content.weapons;
    let strike = weapons
        .iter()
        .find(|v| v.id.0 == "weapon.beacon_zm")
        .expect("Origins G-Strike");
    let mut slot = crate::equipment::TacticalInventory::default();
    slot.receive(strike).expect("Origins G-Strike tactical");
    world.entity_mut(player).insert(slot);
    world.get_mut::<Tablet>(player).unwrap().stage = 7;
    world.resource_mut::<TabletProgress>().beacon_unlocked = true;
    if !restored && stage != RecoverDrone {
        return;
    }
    let mut state = world.resource_mut::<QuestProgress>();
    state.encounter_killed = 8;
    state.encounter_spawned = 8;
    state.drone_consumed = true;
    state.seal_open = true;
    let mut brushes = world.query::<(Entity, &MapBrush)>();
    let ids: Vec<_> = brushes
        .iter(world)
        .filter_map(|(e, b)| seal(world.resource(), b).then_some(e))
        .collect();
    for e in ids {
        world
            .entity_mut(e)
            .insert((ColliderDisabled, Visibility::Hidden));
    }
    let mut build = world.resource_mut::<BuildableState>();
    build.drone_upgraded = restored;
    build.drone_disabled = !restored;
    build.drone_cooldown = if restored { 0. } else { f32::MAX };
    let mut kit = world.get_mut::<BuildableInventory>(player).unwrap();
    let key = "equip_dieseldrone_zm";
    kit.equipped = if restored {
        kit.owned.insert(key.into());
        Some(key.into())
    } else {
        kit.owned.remove(key);
        kit.owned.first().cloned()
    };
    if let Some(n) = souls {
        let mut end = world.resource_mut::<crate::finale::Finale>();
        end.portal_active = n != 100;
        end.portal_open = n == 100;
        end.souls = n;
        if n == 100 {
            world
                .resource_mut::<MainQuest>()
                .transition(Finale, Complete);
        }
    }
}

#[derive(Resource, Default)]
pub struct QuestProgress {
    pub seal_open: bool,
    pub drone_consumed: bool,
    pub encounter_spawned: u32,
    pub encounter_killed: u32,
    path: Option<usize>,
    pause: f32,
    delay: Option<f32>,
    returns: Option<[f32; 4]>,
    collapse: f32,
    next: f32,
    held: bool,
}

#[derive(Component)]
pub(crate) enum Target {
    Staff { index: usize, robot: Option<usize> },
    Button(usize),
}

#[derive(Component, Default)]
pub(crate) enum ButtonPhase {
    #[default]
    Dormant,
    Start(f32),
    Gap(f32),
    Voice {
        first: bool,
        id: Entity,
        age: f32,
        accepted: bool,
    },
    Ready,
    Authorized(Entity),
    Cooldown(f32),
}

pub struct MainQuestPlugin;

impl Plugin for MainQuestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QuestProgress>();
        app.add_systems(
            OnEnter(GameState::StartingSession),
            install.in_set(crate::session::SessionSetup::World),
        );
        app.add_systems(
            FixedUpdate,
            (
                offer.in_set(SelectInteraction),
                (controls, interact)
                    .chain()
                    .after(crate::tablets::interact)
                    .in_set(GameStep::Interactions)
                    .run_if(in_state(GameState::Playing)),
                advance
                    .after(crate::damage::reward_deaths)
                    .in_set(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            ),
        );
    }
}

fn install(
    mut c: Commands,
    mut state: ResMut<QuestProgress>,
    g: Res<GameDefinition>,
    assets: Res<AssetServer>,
    brushes: Query<(Entity, &MapBrush)>,
) {
    *state = default();
    for (id, b) in &brushes {
        if seal(&g, b) {
            c.entity(id)
                .remove::<ColliderDisabled>()
                .insert(Visibility::Inherited);
        }
    }
    let stand = native_scene(&g, "p6_zm_tm_staff_holder").expect("Origins quest staff holder");
    let key = native_scene(&g, "p_rus_alarm_button").expect("Origins G-Strike button");
    let yaw = Quat::from_rotation_y(std::f32::consts::PI);
    let positions = [
        (-0.015748, -19.0373, -4.283202, None),
        (-144.878552, 4.0894, 170.043602, Some(2)),
        (-171.700952, 4.0767, 170.056302, Some(0)),
        (-158.086552, 4.0894, 170.056302, Some(1)),
    ];
    for (index, (x, y, z, robot)) in positions.into_iter().enumerate() {
        let mut t = Transform::from_xyz(x, y, z);
        if robot.is_some() {
            t.rotation = yaw
        }
        c.spawn((
            SessionEntity,
            t,
            Visibility::Hidden,
            Target::Staff { index, robot },
            WorldAssetRoot(assets.load(stand.clone())),
        ));
    }
    for (i, (x, z)) in [
        (-171.704, 170.7261),
        (-158.0896, 170.688),
        (-144.8816, 170.7007),
    ]
    .into_iter()
    .enumerate()
    {
        let t = Transform::from_xyz(x, 4.8768, z).with_rotation(yaw);
        c.spawn((
            SessionEntity,
            t,
            Visibility::Hidden,
            Target::Button(i),
            ButtonPhase::Dormant,
            WorldAssetRoot(assets.load(key.clone())),
        ));
    }
}

impl QuestProgress {
    fn countdown(&mut self, dt: f32) -> bool {
        let Some(t) = &mut self.delay else {
            return false;
        };
        *t -= dt;
        if *t > 0. {
            return false;
        }
        self.delay = None;
        true
    }

    fn guide(&mut self, d: &mut Drone, pos: Vec3, dt: f32) -> bool {
        let route = [
            Vec3::new(-70.7136, 8.9408, -15.6464),
            Vec3::new(-79.4512, 6.9088, -28.2448),
            Vec3::new(-79.4512, 0.2032, -28.2448),
        ];
        if self.path.is_none() {
            if pos.xz().distance_squared(route[0].xz()) >= 12.7f32.powi(2) {
                return false;
            }
            self.path = Some(0);
        }
        if self.pause > 0. {
            self.pause = (self.pause - dt).max(0.);
            if self.pause > 0. {
                return false;
            }
            self.path = Some(2);
        }
        let i = self.path.unwrap();
        d.quest_goal = Some(route[i]);
        d.returning = false;
        if pos.distance(route[i]) >= 0.5 {
            return false;
        }
        match i {
            0 => self.path = Some(1),
            1 => self.pause = 2.,
            _ => {
                self.path = None;
                self.drone_consumed = true;
                return true;
            }
        }
        false
    }
}

fn advance(
    mut c: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<QuestProgress>,
    mut q: ResMut<MainQuest>,
    mut strikes: MessageReader<crate::tablets::BeaconStrike>,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    mut drones: Query<(Entity, &mut Drone, &Transform, &Vitality)>,
    enemies: Query<(&Panzer, &Vitality, &Transform)>,
    mut build: ResMut<BuildableState>,
    g: Res<GameDefinition>,
    assets: Res<AssetServer>,
    brushes: Query<(Entity, &MapBrush)>,
    mut targets: Query<(&Target, &Transform, &mut Visibility)>,
    space: SpatialQuery,
    triggers: Query<(&MapTrigger, &TriggerState)>,
    (waves, mut s, grid, craft): (
        Res<PanzerWaves>,
        ResMut<Session>,
        Res<crate::generators::Generators>,
        Res<crate::crafting::Crafting>,
    ),
) {
    let dt = time.delta_secs();
    let mut stands = [None; 4];
    for (target, t, mut v) in &mut targets {
        let show = match target {
            Target::Button(_) => q.stage == BreakSeal,
            Target::Staff { index, .. } => {
                stands[*index].get_or_insert(t.translation);
                q.stage == PlaceStaffs
                    || state.returns.is_some() && q.placed.contains(&ELEMENTS[*index])
            }
        };
        *v = if show && q.enabled {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if !q.enabled {
        strikes.clear();
        deaths.clear();
        return;
    }
    if q.stage == UpgradeStaffs {
        let all = RECIPES.into_iter().all(|r| craft.crafted.contains(r));
        q.update_prerequisites(all, grid.active_count() == 6);
    }
    if let Some(delays) = &mut state.returns {
        for (i, t) in delays.iter_mut().enumerate() {
            let old = *t;
            *t = (old - dt).max(0.);
            if old >= 3.
                && *t < 3.
                && let Some(pos) = stands[i]
            {
                audio::emit(
                    &mut c,
                    "zmb_footprintbox_disappear",
                    SoundSource::World(pos),
                );
            }
            if *t == 0. {
                q.placed.remove(&ELEMENTS[i]);
            }
        }
        if *delays == [0.; 4] {
            state.returns = None
        }
    }
    if q.stage == PlaceStaffs && q.placed.len() == 4 {
        if state.delay.is_none() {
            state.delay = Some(3.1);
            audio::emit(
                &mut c,
                "zmb_squest_robot_alarm_high",
                SoundSource::World(Vec3::new(-0.3556, 22.1234, 0.0254)),
            );
        } else if state.countdown(dt) {
            q.transition(PlaceStaffs, BreakSeal);
            state.returns = Some(RETURN);
        }
    }
    for ev in strikes.read() {
        if state.seal_open || state.collapse > 0. || !q.strike_authorized() {
            continue;
        }
        let mask = SpatialQueryFilter::from_mask(triggers::TRIGGER_LAYER);
        let hits = space.shape_intersections(
            &Collider::sphere(0.254),
            ev.point + Vec3::Y * 0.3048,
            Quat::IDENTITY,
            &mask,
        );
        let valid = hits.iter().any(|&id| {
            let Ok((tag, v)) = triggers.get(id) else {
                return false;
            };
            v.enabled
                && g.environment
                    .triggers
                    .iter()
                    .find(|d| d.id == tag.0)
                    .and_then(|d| d.source.get("targetname"))
                    .is_some_and(|key| key == "fire_link_damage")
        });
        if valid {
            state.collapse = 3.;
            audio::emit(
                &mut c,
                "zmb_squest_robot_floor_collapse",
                SoundSource::World(Vec3::new(-79.248, 4.5974, -28.3464)),
            );
        }
    }
    if state.collapse > 0. {
        state.collapse = (state.collapse - dt).max(0.);
        if state.collapse == 0. {
            state.seal_open = true;
            q.transition(BreakSeal, PanzerEncounter);
            for (e, b) in &brushes {
                if seal(&g, b) {
                    c.entity(e).insert((ColliderDisabled, Visibility::Hidden));
                }
            }
        }
    }
    if q.stage != PanzerEncounter {
        deaths.clear();
        return;
    }
    if !state.drone_consumed {
        for (id, mut d, t, hp) in &mut drones {
            if hp.state() != LifeState::ActorAlive {
                state.path = None;
                state.pause = 0.;
                continue;
            }
            if state.guide(&mut d, t.translation, dt) {
                c.entity(id).despawn();
                build.drone = None;
                build.drone_disabled = true;
                build.drone_cooldown = f32::MAX;
            }
        }
    }
    for ev in deaths.read() {
        let Ok((enemy, _, t)) = enemies.get(ev.0.impact.target) else {
            continue;
        };
        if !enemy.quest {
            continue;
        }
        state.encounter_killed += 1;
        let reward = match state.encounter_killed {
            4 => "full_ammo",
            8 => "nuke",
            _ => continue,
        };
        crate::powerups::spawn_named(&mut c, &g, &assets, reward, t.translation);
    }
    if state.drone_consumed && state.encounter_spawned < 8 {
        state.next -= dt;
        if state.next <= 0. {
            if enemies
                .iter()
                .filter(|(a, h, _)| a.quest && h.state() == LifeState::ActorAlive)
                .take(4)
                .count()
                < 4
            {
                panzer::spawn_quest(
                    &mut c,
                    panzer::health_for_wave(&waves),
                    state.encounter_spawned as usize % 4,
                );
                state.encounter_spawned += 1;
            }
            state.next = 0.5 + s.random() as f32 / u32::MAX as f32 * 0.5;
        }
    }
    if state.encounter_killed >= 8 {
        if state.delay.is_none() {
            state.delay = Some(0.1)
        } else if state.countdown(dt) {
            q.transition(PanzerEncounter, RecoverDrone);
        }
    }
}

impl ButtonPhase {
    fn next(first: bool) -> Self {
        if first { Self::Gap(0.5) } else { Self::Ready }
    }

    fn wait(c: &mut Commands, e: Entity, first: bool) -> Self {
        let cue = if first {
            "vox_maxi_robot_sync_0"
        } else {
            "vox_maxi_robot_await_0"
        };
        let id = audio::emit(c, cue, SoundSource::attached(e));
        Self::Voice {
            first,
            id,
            age: 0.,
            accepted: false,
        }
    }
}

fn cues(c: &mut Commands, e: Entity, names: [&str; 2]) {
    for alias in names {
        audio::emit(c, alias, SoundSource::attached(e));
    }
}

fn controls(
    mut c: Commands,
    time: Res<Time<Fixed>>,
    q: Res<MainQuest>,
    mut events: MessageReader<PlaybackEvent>,
    mut buttons: Query<(Entity, &Target, &mut ButtonPhase)>,
) {
    use ButtonPhase::*;
    for ev in events.read() {
        for (_, _, mut phase) in &mut buttons {
            let Voice {
                first,
                id,
                accepted,
                ..
            } = &mut *phase
            else {
                continue;
            };
            if *id != ev.entity {
                continue;
            }
            if ev.status == PlaybackStatus::Completed {
                let next = ButtonPhase::next(*first);
                *phase = next;
            } else {
                *accepted = ev.status == PlaybackStatus::Accepted
            }
        }
    }
    let dt = time.delta_secs();
    for (e, target, mut phase) in &mut buttons {
        if !q.enabled || q.stage != BreakSeal {
            if let Authorized(id) = *phase {
                c.entity(id).try_despawn();
            }
            *phase = Dormant;
            continue;
        }
        match &mut *phase {
            Dormant => {
                let Target::Button(i) = target else {
                    unreachable!()
                };
                *phase = Start((2 - *i) as f32 * 0.1);
            }
            Start(t) => {
                *t -= dt;
                if *t <= 0. {
                    *phase = ButtonPhase::wait(&mut c, e, true)
                }
            }
            Gap(t) => {
                *t -= dt;
                if *t <= 0. {
                    *phase = ButtonPhase::wait(&mut c, e, false)
                }
            }
            Cooldown(t) => {
                *t -= dt;
                if *t <= 0. {
                    *phase = Ready
                }
            }
            Authorized(id) if !q.strike_authorized() => {
                c.entity(*id).try_despawn();
                cues(
                    &mut c,
                    e,
                    [
                        "zmb_squest_robot_button_deactivate",
                        "vox_maxi_robot_deactivated_0",
                    ],
                );
                *phase = Ready;
            }
            _ => (),
        }
        if let Voice {
            first,
            age,
            accepted,
            ..
        } = &mut *phase
        {
            *age += dt;
            if *age >= 5. && !*accepted {
                let next = ButtonPhase::next(*first);
                *phase = next;
            }
        }
    }
}

fn holding(inv: &WeaponInventory, i: usize) -> bool {
    let Some(w) = inv.active() else { return false };
    w.definition.0.strip_suffix("_upgraded_zm") == WEAPONS[i].strip_suffix("_zm")
}

fn offer(
    search: Res<InteractionSearch>,
    space: SpatialQuery,
    q: Res<MainQuest>,
    robots: Res<crate::robots::Robots>,
    targets: Query<(Entity, &Target, &Transform, Option<&ButtonPhase>)>,
    inv: Query<&WeaponInventory>,
) {
    if !q.enabled {
        return;
    }
    let Ok(gear) = inv.get(search.owner) else {
        return;
    };
    let seated = |i| {
        robots
            .occupancy
            .is_some_and(|o| o.player == search.owner && o.robot == i)
    };
    for (e, target, t, phase) in &targets {
        let offset = match *target {
            Target::Button(i)
                if q.stage == BreakSeal
                    && matches!(phase, Some(ButtonPhase::Ready))
                    && seated(i) =>
            {
                0.
            }
            Target::Staff { index, robot }
                if q.stage == PlaceStaffs
                    && !q.placed.contains(&ELEMENTS[index])
                    && robot.is_none_or(seated)
                    && holding(gear, index) =>
            {
                0.6
            }
            _ => continue,
        };
        if let Some(score) =
            search.visible(&space, t.translation + Vec3::Y * offset, 2.54, 0.7, 0.1)
        {
            search.offer(e, score, false)
        }
    }
}

pub(crate) fn interact(
    mut c: Commands,
    input: Res<GameInput>,
    settings: Res<ControlSettings>,
    mut state: ResMut<QuestProgress>,
    mut q: ResMut<MainQuest>,
    robots: Res<crate::robots::Robots>,
    mut focus: ResMut<InteractionFocus>,
    game: Res<GameDefinition>,
    targets: Query<&Target, (Without<Player>, With<Transform>)>,
    mut buttons: Query<&mut ButtonPhase>,
    mut people: Query<
        (
            &Vitality,
            &mut WeaponInventory,
            Has<crate::perks::PerkDrinking>,
            Has<crate::actions::HandReservation>,
        ),
        (With<Player>, With<Transform>),
    >,
) {
    if !input.use_held {
        state.held = false
    }
    if !q.enabled {
        return;
    }
    let Ok((hp, mut inv, drink, busy)) = people.single_mut() else {
        return;
    };
    if hp.state() != LifeState::Standing {
        return;
    }
    let Some(e) = focus.target else { return };
    let Ok(target) = targets.get(e) else { return };
    let verb = match target {
        Target::Staff { .. } => "place upgraded staff",
        Target::Button(_) => "authorize G-Strike",
    };
    focus.prompt = format!("Press {} to {verb}", settings.label(Action::Interact));
    if !input.use_held || state.held || drink || busy || inv.action != WeaponAction::Ready {
        return;
    }
    let cue = match *target {
        Target::Staff { index, .. } => {
            if !holding(&inv, index) {
                return;
            }
            let Ok(item) = inv.deposit_active() else {
                return;
            };
            inv.store_staff(&item);
            q.placed.insert(ELEMENTS[index]);
            if inv.active().is_none()
                && let Some(w) = game
                    .content
                    .weapons
                    .iter()
                    .find(|w| w.id.0 == "weapon.zombie_fists_zm")
            {
                let _ = inv.grant(w);
            }
            "zmb_squest_robot_place_staff"
        }
        Target::Button(_) => {
            let Ok(mut phase) = buttons.get_mut(e) else {
                return;
            };
            if !matches!(*phase, ButtonPhase::Ready) {
                return;
            }
            *phase = if robots.triple_active && q.authorize_strike() {
                cues(
                    &mut c,
                    e,
                    [
                        "zmb_squest_robot_button_activate",
                        "vox_maxi_robot_activated_0",
                    ],
                );
                ButtonPhase::Authorized(audio::emit_loop(
                    &mut c,
                    "zmb_squest_robot_button_timer",
                    SoundSource::attached(e),
                ))
            } else {
                cues(
                    &mut c,
                    e,
                    [
                        "vox_maxi_robot_abort_0",
                        "zmb_squest_robot_button_deactivate",
                    ],
                );
                ButtonPhase::Cooldown(3.)
            };
            "zmb_squest_robot_button"
        }
    };
    focus.accepted += 1;
    state.held = true;
    audio::emit(&mut c, cue, SoundSource::attached(e));
}
