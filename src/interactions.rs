use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Session, SessionEntity},
    input::GameInput,
    life::{LifeState, Vitality},
    origins::content::{InteractionAction, InteractionPlacement},
    player::Player,
    weapons::{InventoryError, WeaponAction, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Component)]
pub struct Usable {
    pub source: InteractionPlacement,
    pub(crate) door_triggers: Vec<String>,
}
#[derive(Resource, Default)]
pub struct InteractionFocus {
    pub target: Option<Entity>,
    pub progress: f32,
    pub hold_seconds: f32,
    pub prompt: String,
    pub rejection: Option<InteractionRejection>,
    pub(crate) latched: bool,
    native_trigger: Option<Entity>,
    pub accepted: u32,
}
impl InteractionFocus {
    fn cancel(&mut self) {
        self.target = None;
        self.native_trigger = None;
        self.progress = 0.;
        self.hold_seconds = 0.;
        self.prompt.clear();
        self.rejection = None;
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionRejection {
    Busy,
    Downed,
    InsufficientPoints,
    FullAmmo,
    PerkLimit,
    NoPower,
    Unavailable,
    Duplicate,
}
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SelectInteraction;

#[derive(Resource)]
pub(crate) struct InteractionSearch {
    pub owner: Entity,
    pub eye: Vec3,
    pub forward: Vec3,
    sight: SpatialQueryFilter,
    locked: Option<Entity>,
    // Selection systems share the view and keep one winner per worker.
    offers: bevy::utils::Parallel<Option<Offer>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Offer {
    rank: (bool, f32, Entity),
    native_trigger: Option<Entity>,
}

impl Default for InteractionSearch {
    fn default() -> Self {
        Self {
            owner: Entity::PLACEHOLDER,
            eye: Vec3::ZERO,
            forward: Vec3::ZERO,
            sight: crate::environment::solids([]),
            locked: None,
            offers: default(),
        }
    }
}

impl InteractionSearch {
    pub fn offer(&self, entity: Entity, score: f32, fallback: bool) {
        self.submit(entity, score, fallback, None);
    }

    fn submit(&self, entity: Entity, score: f32, fallback: bool, native_trigger: Option<Entity>) {
        if self.locked.is_some_and(|locked| locked != entity) {
            return;
        }
        let rank = (fallback, score, entity);
        self.offers.scope(|best| {
            if best.is_none_or(|best| rank < best.rank) {
                *best = Some(Offer {
                    rank,
                    native_trigger,
                });
            }
        });
    }

    fn take_best(&mut self) -> Option<Offer> {
        self.offers.iter_mut().filter_map(Option::take).reduce(
            |a, b| {
                if b.rank < a.rank { b } else { a }
            },
        )
    }

    pub fn score(&self, point: Vec3) -> f32 {
        let delta = point - self.eye;
        crate::environment::support::use_score(
            delta.length(),
            self.forward.dot(delta.normalize_or_zero()),
        )
    }

    pub fn visible(
        &self,
        spatial: &SpatialQuery,
        point: Vec3,
        reach: f32,
        min_dot: f32,
        margin: f32,
    ) -> Option<f32> {
        let delta = point - self.eye;
        let distance = delta.length();
        if distance > reach {
            return None;
        }
        let direction = Dir3::new(delta).ok()?;
        let alignment = self.forward.dot(*direction);
        if alignment < min_dot
            || spatial
                .cast_ray(
                    self.eye,
                    direction,
                    (distance - margin).max(0.),
                    true,
                    &self.sight,
                )
                .is_some()
        {
            return None;
        }
        Some(crate::environment::support::use_score(distance, alignment))
    }
}

fn begin_search(
    mut search: ResMut<InteractionSearch>,
    input: Res<GameInput>,
    sensors: crate::environment::SceneSensors,
    players: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &crate::movement::MotionFeedback,
    )>,
) {
    search.owner = Entity::PLACEHOLDER;
    if !input.use_held {
        search.locked = None;
    }
    let Ok((owner, player, body, health, feedback)) = players.single() else {
        return;
    };
    if health.state() != LifeState::Standing {
        return;
    }
    search.owner = owner;
    let excluded = &mut search.sight.excluded_entities;
    excluded.clear();
    excluded.extend(std::iter::once(owner).chain(&sensors));
    search.eye = player.eye(body);
    search.forward = feedback.aim_rotation(player) * Vec3::NEG_Z;
}

fn resolve_focus(
    mut search: ResMut<InteractionSearch>,
    mut focus: ResMut<InteractionFocus>,
    input: Res<GameInput>,
) {
    let winner = search.take_best();
    focus.native_trigger = winner.and_then(|offer| offer.native_trigger);
    let target = winner.map(|offer| offer.rank.2);
    let reset = target != focus.target || !input.use_held;
    if reset {
        focus.progress = 0.;
    }
    if reset || focus.rejection == Some(InteractionRejection::NoPower) {
        focus.rejection = None;
    }
    focus.target = target;
    focus.prompt.clear();
    focus.hold_seconds = 0.;
    if input.use_held && search.locked.is_none() {
        search.locked = target;
    }
}

pub struct InteractionPlugin;
impl Plugin for InteractionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            crate::session::reset::<InteractionFocus>,
        );
        app.init_resource::<InteractionFocus>()
            .init_resource::<InteractionSearch>()
            .configure_sets(
                FixedUpdate,
                SelectInteraction
                    .run_if(in_state(GameState::Playing))
                    .run_if(|search: Res<InteractionSearch>| search.owner != Entity::PLACEHOLDER),
            )
            .add_systems(
                FixedUpdate,
                (
                    begin_search
                        .after(GameStep::Movement)
                        .before(SelectInteraction),
                    resolve_focus
                        .after(SelectInteraction)
                        .before(GameStep::Interactions),
                )
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                OnEnter(GameState::StartingSession),
                assemble.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(OnExit(GameState::Playing), clear_focus)
            .add_systems(
                FixedUpdate,
                suppress_focus
                    .after(GameStep::PlayerLife)
                    .before(GameStep::Rewards)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(FixedUpdate, select_interaction.in_set(SelectInteraction))
            .add_systems(
                FixedUpdate,
                interact
                    .in_set(GameStep::Interactions)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn clear_focus(mut focus: ResMut<InteractionFocus>, mut search: ResMut<InteractionSearch>) {
    search.locked = None;
    focus.cancel();
    focus.latched = false;
}
fn suppress_focus(
    mut focus: ResMut<InteractionFocus>,
    input: Res<GameInput>,
    players: Query<&Vitality, With<Player>>,
    targets: Query<&Usable>,
) {
    if !players
        .single()
        .is_ok_and(|v| v.state() == LifeState::Standing)
    {
        focus.cancel();
        focus.latched = input.use_held;
        focus.rejection = Some(InteractionRejection::Downed);
    } else if focus
        .target
        .and_then(|e| targets.get(e).ok())
        .is_some_and(|u| u.source.hidden_prompt)
    {
        focus.prompt.clear();
        focus.rejection = None;
    }
}
#[test]
fn both_starting_exits_can_be_bought_with_the_solo_starting_points() {
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let mut exits = 0;
    for site in &game.content.interactions {
        let InteractionAction::Door { connection, price } = &site.action else {
            continue;
        };
        if !connection.0.contains(".zone_start_") {
            continue;
        }
        let mut session = Session {
            points: 499,
            ..default()
        };
        assert_eq!(
            session.purchase(*price, || Ok(())),
            Err(InteractionRejection::InsufficientPoints)
        );
        assert_eq!(session.points, 499);
        session.points = 500;
        session.purchase(*price, || Ok(())).unwrap();
        assert_eq!((session.points, session.spent), (0, 500));
        exits += 1;
    }
    assert_eq!(exits, 2);
}

fn assemble(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    existing: Query<(), With<Usable>>,
    mut focus: ResMut<InteractionFocus>,
    players: Query<(), With<Player>>,
    server: Res<AssetServer>,
) {
    if !players.is_empty() || !existing.is_empty() {
        return;
    }
    *focus = InteractionFocus::default();
    for source in &definition.content.interactions {
        let Some(placement) = definition
            .content
            .placements
            .iter()
            .find(|p| p.id == source.placement)
        else {
            continue;
        };
        let door_triggers = match &source.action {
            InteractionAction::Door { connection, .. } if source.source_trigger.is_none() => {
                definition
                    .environment
                    .triggers
                    .iter()
                    .filter(|trigger| {
                        native_door_connection(
                            &trigger.source,
                            &definition.access.flag_links,
                            connection,
                        )
                    })
                    .map(|trigger| trigger.id.clone())
                    .collect()
            }
            _ => Vec::new(),
        };
        let mut entity = commands.spawn((
            placement.id.clone(),
            Usable {
                source: source.clone(),
                door_triggers,
            },
            SessionEntity,
            Transform::from_translation(Vec3::from_array(placement.position))
                .with_rotation(Quat::from_rotation_y(placement.yaw)),
            Visibility::Inherited,
        ));
        if let InteractionAction::Perk { perk } = &source.action {
            if source.source_trigger.is_some() || definition.map != crate::maps::MapId::Origins {
                if let Some(profile) = definition.content.perks.iter().find(|p| p.id == *perk) {
                    entity.insert(crate::perks::PerkMachine::new(perk.clone()));
                    entity.with_children(|parent| {
                        for volume in &profile.collision {
                            if let Some(shape) = Collider::convex_hull(
                                &volume
                                    .vertices
                                    .iter()
                                    .copied()
                                    .map(Vec3::from_array)
                                    .collect::<Vec<_>>(),
                            ) {
                                parent.spawn((
                                    crate::perks::PerkMachineClip,
                                    RigidBody::Static,
                                    shape,
                                    crate::assets::world_collision_layers(volume.contents),
                                    Transform::from_translation(Vec3::from_array(volume.position)),
                                ));
                            }
                        }
                    });
                }
            } else {
                let scene = definition
                    .content
                    .perks
                    .iter()
                    .find(|p| p.id == *perk)
                    .and_then(|p| p.presentation.as_ref())
                    .and_then(|id| {
                        definition
                            .content
                            .presentations
                            .iter()
                            .find(|p| p.id == *id)
                    })
                    .and_then(|p| p.scene.as_ref());
                if let Some(scene) = scene {
                    entity.insert(WorldAssetRoot(server.load(scene.clone())));
                }
                entity.with_children(|parent| {
                    parent.spawn((
                        RigidBody::Static,
                        Collider::cuboid(1.66, 2.17, 0.9),
                        Transform::from_xyz(-0.203, 1.085, 0.152),
                    ));
                });
            }
        }
        if let InteractionAction::Weapon { weapon, .. } = &source.action {
            if definition.map != crate::maps::MapId::Origins {
                let trigger = entity.id();
                crate::maps::walls::place(
                    &mut commands,
                    &definition,
                    &server,
                    trigger,
                    &source.placement.0,
                );
                continue;
            }
            let scene = definition
                .content
                .weapons
                .iter()
                .find(|w| w.id == *weapon)
                .and_then(|w| w.pickup.as_ref())
                .and_then(|id| {
                    definition
                        .content
                        .presentations
                        .iter()
                        .find(|p| p.id == *id)
                })
                .and_then(|p| p.scene.as_ref());
            if let Some(scene) = scene {
                let model = WorldAssetRoot(server.load(scene.clone()));
                if weapon.0 == "weapon.870mcs_zm" {
                    let offset = Vec3::new(3.0, 1.75, 0.0) * crate::assets::SOURCE_UNIT_METERS;
                    entity.with_child((model, Transform::from_translation(offset)));
                } else {
                    entity.insert(model);
                }
            }
        }
    }
}

fn regular_wall_ammo_price(
    price: Option<u32>,
    owned: Option<&crate::origins::WeaponDefinition>,
) -> Option<u32> {
    // Only the wall B23R gets the solo discount. The box version shares
    // its ammo pool but keeps its own refill price.
    match owned.map(|weapon| weapon.id.0.as_str()) {
        Some("weapon.beretta93r_extclip_zm") => Some(500),
        _ => price,
    }
}

#[test]
fn solo_wall_discounts_keep_the_box_b23r_refill_price() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let extended = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.beretta93r_extclip_zm")
        .unwrap();
    let mut sites = [0, 0];
    for site in &game.content.interactions {
        let InteractionAction::Weapon {
            weapon,
            price,
            ammo_price,
        } = &site.action
        else {
            continue;
        };
        let index = match weapon.0.as_str() {
            "weapon.870mcs_zm" => 0,
            "weapon.beretta93r_zm" => 1,
            _ => continue,
        };
        let base = weapons.iter().find(|w| w.id == *weapon).unwrap();
        assert_eq!(*price, 750);
        assert_eq!(regular_wall_ammo_price(*ammo_price, Some(base)), Some(380));
        if index == 1 {
            assert!(base.ammo_group.is_some());
            assert_eq!(base.ammo_group, extended.ammo_group);
            assert_eq!(
                regular_wall_ammo_price(*ammo_price, Some(extended)),
                Some(500)
            );
        }
        sites[index] += 1;
    }
    assert_eq!(sites, [3, 2]);
}

pub(crate) fn perk_use_point(transform: &Transform) -> Vec3 {
    transform.translation + Vec3::Y + transform.rotation * Vec3::new(0., 0., 0.8)
}

fn select_interaction(
    search: Res<InteractionSearch>,
    definition: Res<GameDefinition>,
    query: SpatialQuery,
    targets: Query<
        (Entity, &Usable, &Transform),
        (Without<Player>, Without<crate::maps::Inaccessible>),
    >,
    players: Query<(
        &Transform,
        &Collider,
        &crate::solo_revive::PerkInventory,
        &crate::access::TriggerClientMode,
    )>,
    access: Res<crate::access::ZoneAccess>,
    barriers: Res<crate::barriers::Barriers>,
    repair_triggers: Query<&crate::barriers::BarrierRepairTrigger>,
    door_blockers: Query<(Entity, &crate::access::DoorBlocker)>,
    generators: Res<crate::generators::Generators>,
    native_triggers: Query<(
        Entity,
        &crate::environment::triggers::MapTrigger,
        &Collider,
        &Transform,
        &crate::environment::triggers::TriggerState,
    )>,
) {
    let player_entity = search.owner;
    let Ok((body, shape, perks, mode)) = players.get(player_entity) else {
        return;
    };
    let origin = search.eye;
    let forward = search.forward;
    let barrier_contacts = query.shape_intersections(
        shape,
        body.translation,
        body.rotation,
        &SpatialQueryFilter::from_mask(crate::barriers::REPAIR_TRIGGER_LAYER),
    );
    for (entity, usable, transform) in &targets {
        let source = &usable.source;
        match &source.action {
            InteractionAction::Quest { .. } | InteractionAction::Pickup { .. } => continue,
            InteractionAction::Barrier { barrier } => {
                if barriers.repairable(barrier)
                    && barrier_contacts
                        .iter()
                        .any(|e| repair_triggers.get(*e).is_ok_and(|t| t.0 == *barrier))
                {
                    let score = search.score(transform.translation);
                    search.offer(entity, score, source.hidden_prompt);
                }
                continue;
            }
            InteractionAction::Generator { generator } if !generators.available(generator) => {
                continue;
            }
            InteractionAction::Door { connection, .. } if access.opened(connection) => continue,
            InteractionAction::Perk { perk } => {
                let Some(profile) = definition.content.perks.iter().find(|p| p.id == *perk) else {
                    continue;
                };
                if *perk == definition.solo_revive.perk {
                    if perks.can_buy_solo(&definition.solo_revive).is_err() {
                        continue;
                    }
                } else if !profile.has_supported_effect() || perks.owned.contains(perk) {
                    continue;
                }
            }
            _ => {}
        }
        if source.source_trigger.is_some()
            || matches!(source.action, InteractionAction::Door { .. })
        {
            for (trigger, native, shape, pose, state) in &native_triggers {
                if !source.source_trigger.as_ref().map_or_else(
                    || usable.door_triggers.contains(&native.0),
                    |id| *id == native.0,
                ) {
                    continue;
                }
                let excluded = search.sight.excluded_entities.iter().copied().chain(
                    door_blockers.iter().filter_map(|(e, blocker)| {
                        matches!(&source.action, InteractionAction::Door { connection, .. } if blocker.0 == *connection)
                            .then_some(e)
                    }),
                );
                if let Some(score) = crate::environment::support::use_candidate(
                    trigger,
                    shape,
                    pose,
                    state,
                    &query,
                    excluded,
                    mode.0,
                    origin,
                    forward,
                    matches!(source.action, InteractionAction::Generator { .. }),
                    definition.tuning.use_radius,
                ) {
                    search.submit(entity, score, source.hidden_prompt, Some(trigger));
                }
                if source.source_trigger.is_some() {
                    break;
                }
            }
            continue;
        }
        let endpoint = match source.action {
            InteractionAction::Generator { .. } => {
                if origin.distance(transform.translation + Vec3::Y * source.reach * 0.5)
                    > source.reach
                {
                    continue;
                }
                crate::generators::use_point(transform.translation, origin, source.reach)
            }
            InteractionAction::Perk { .. } => perk_use_point(transform),
            _ => transform.translation,
        };
        if let Some(score) = search.visible(&query, endpoint, source.reach, 0.85, 0.12) {
            search.offer(entity, score, source.hidden_prompt);
        }
    }
}

pub(crate) fn interact(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    input: Res<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    definition: Res<GameDefinition>,
    search: Res<InteractionSearch>,
    targets: Query<(Entity, &Usable, &Transform), Without<Player>>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &mut WeaponInventory,
        &mut crate::equipment::GrenadeInventory,
        &mut crate::mines::MineInventory,
        &mut crate::equipment::TacticalInventory,
        &crate::solo_revive::PerkInventory,
        Has<crate::perks::PerkDrinking>,
        Has<crate::actions::HandReservation>,
    )>,
    mut focus: ResMut<InteractionFocus>,
    mut session: ResMut<Session>,
    mut access: ResMut<crate::access::ZoneAccess>,
    mut barriers: ResMut<crate::barriers::Barriers>,
    mut generators: ResMut<crate::generators::Generators>,
    (native_triggers, mut trigger_queue, mut native_flags, power): (
        Query<(
            Entity,
            &crate::environment::triggers::MapTrigger,
            &Collider,
            &Transform,
            &crate::environment::triggers::TriggerState,
        )>,
        ResMut<crate::environment::triggers::TriggerQueue>,
        MessageWriter<crate::access::ZoneFlagSet>,
        Option<Res<crate::maps::Power>>,
    ),
) {
    let use_key = settings.label(crate::input::Action::Interact);
    let selected = focus.target.and_then(|e| targets.get(e).ok());
    let repairing = input.use_held
        && selected.is_some_and(|(_, usable, _)| {
            matches!(usable.source.action, InteractionAction::Barrier { .. })
        });
    let barrier_use_held = barriers.update_use(repairing, time.delta_secs());
    let Ok((
        player_entity,
        _,
        _,
        vitality,
        mut inventory,
        mut grenades,
        mut mines,
        mut tactical,
        perks,
        drinking,
        reserved,
    )) = players.single_mut()
    else {
        focus.cancel();
        return;
    };
    if !input.use_held {
        focus.latched = false;
        focus.progress = 0.;
    }
    if vitality.state() != LifeState::Standing {
        focus.cancel();
        focus.latched = input.use_held;
        focus.rejection = Some(InteractionRejection::Downed);
        return;
    }
    let Some((entity, usable, pose)) = selected else {
        return;
    };
    let origin = search.eye;
    let native_trigger = focus.native_trigger;
    focus.hold_seconds = usable.source.hold_seconds;
    let busy = inventory.action != WeaponAction::Ready
        || grenades.busy()
        || mines.busy()
        || tactical.busy()
        || drinking
        || reserved;
    let perk = match &usable.source.action {
        InteractionAction::Perk { perk } => definition.content.perks.iter().find(|p| p.id == *perk),
        _ => None,
    };
    if let Some(power) = power.as_ref()
        && let Some(perk) = perk
        && !power.perk_online(&perk.id, pose.translation)
    {
        focus.prompt = "Turn on the power first".into();
        focus.rejection = Some(InteractionRejection::NoPower);
        focus.progress = 0.;
        return;
    }
    if usable
        .source
        .generator
        .iter()
        .chain(perk.and_then(|p| p.generator.as_ref()))
        .any(|id| !generators.powered(id))
    {
        focus.prompt = "Requires generator power".into();
        focus.progress = 0.;
        focus.rejection = Some(InteractionRejection::NoPower);
        return;
    }
    if let InteractionAction::Generator { generator } = &usable.source.action {
        let Some(d) = definition
            .content
            .generators
            .iter()
            .find(|d| d.id == *generator)
        else {
            return;
        };
        focus.prompt = if generators.busy() {
            "Generator capture in progress".into()
        } else {
            format!(
                "Press {use_key} to activate Generator {} [Cost: {}]",
                d.number, d.price
            )
        };
        if !input.use_held || focus.latched {
            return;
        }
        focus.latched = true;

        let result = session.purchase(d.price, || {
            if busy {
                return Err(InteractionRejection::Busy);
            }
            generators.activate(generator, player_entity)
        });
        focus.rejection = match result {
            Ok(()) => {
                focus.accepted += 1;
                None
            }
            Err(error) => Some(error),
        };
        return;
    }
    if let InteractionAction::Barrier { barrier } = &usable.source.action {
        focus.prompt = format!("Hold {use_key} to rebuild barrier");
        if !input.use_held {
            return;
        }
        focus.rejection = None;
        focus.progress = barriers.use_progress();
        if barrier_use_held {
            let Some(source_barrier) = definition
                .content
                .barriers
                .iter()
                .find(|definition| definition.id == *barrier)
            else {
                return;
            };
            if barriers
                .repair(
                    barrier,
                    player_entity,
                    &mut session,
                    source_barrier.repair_interval,
                )
                .is_some()
            {
                focus.accepted += 1;
                focus.rejection = None;
                if !barriers.repairable(barrier) {
                    focus.cancel();
                }
            }
        }
        return;
    }
    if let InteractionAction::Door { connection, price } = &usable.source.action {
        let Some(native_trigger) = native_trigger else {
            return;
        };
        let Ok((_, native, _, _, _)) = native_triggers.get(native_trigger) else {
            return;
        };
        let Some(source) = definition
            .environment
            .triggers
            .iter()
            .find(|source| source.id == native.0)
        else {
            return;
        };
        let debris = source
            .source
            .get("targetname")
            .is_some_and(|name| name == "zombie_debris");
        focus.hold_seconds = 0.;
        focus.prompt = if usable.source.hidden_prompt {
            String::new()
        } else {
            format!(
                "Press {use_key} to {} [Cost: {}]",
                if debris { "clear debris" } else { "open door" },
                price
            )
        };
        if !input.use_held || focus.latched {
            return;
        }
        focus.latched = true;
        focus.progress = 0.;

        match session.purchase(*price, || {
            access
                .unlock(&definition, connection)
                .map_err(|()| InteractionRejection::Unavailable)
        }) {
            Ok(()) => {
                for flag in source
                    .source
                    .get("script_flag")
                    .into_iter()
                    .flat_map(|flags| flags.split(','))
                    .map(str::trim)
                    .filter(|flag| !flag.is_empty())
                {
                    access.set_flag(&definition.content, &definition.access, flag);
                    native_flags.write(crate::access::ZoneFlagSet(flag.into()));
                }
                if debris {
                    trigger_queue.push_and_delete(native_trigger, player_entity);
                } else {
                    trigger_queue.push(native_trigger, player_entity);
                }
                if let Some(target) = source.source.get("target") {
                    for (trigger, native, _, _, state) in &native_triggers {
                        if definition.environment.triggers.iter().any(|source| {
                            source.id == native.0 && source.source.get("target") == Some(target)
                        }) {
                            if debris && trigger != native_trigger {
                                commands.entity(trigger).despawn();
                            } else {
                                let mut state = state.clone();
                                state.enabled = false;
                                commands.entity(trigger).insert(state);
                            }
                        }
                    }
                }
                let position = if debris || definition.map != crate::maps::MapId::Origins {
                    targets
                        .get(entity)
                        .map_or(origin, |(_, _, pose)| pose.translation)
                } else {
                    definition
                        .access
                        .doors
                        .iter()
                        .find(|d| d.connection == *connection)
                        .and_then(|d| d.props.first())
                        .map_or(origin, |p| Vec3::from_array(p.position))
                };
                crate::audio::emit(
                    &mut commands,
                    "zmb_cha_ching",
                    crate::audio::SoundSource::World(position),
                );
                focus.accepted += 1;
                focus.rejection = None;
                focus.prompt.clear();
            }
            Err(error) => focus.rejection = Some(error),
        }
        return;
    }
    if let Some(perk) = perk {
        focus.prompt = format!("Press {use_key} to buy {} [{}]", perk.name, perk.price);
        if !input.use_held || focus.latched {
            return;
        }
        if busy {
            focus.progress = 0.;
            focus.rejection = Some(InteractionRejection::Busy);
            return;
        }
        focus.rejection = None;
        focus.progress += time.delta_secs();
        if focus.progress < usable.source.hold_seconds {
            return;
        }
        focus.latched = true;
        focus.progress = 0.;

        let result = session.purchase(perk.price, || {
            if perk.id == definition.solo_revive.perk {
                perks.can_buy_solo(&definition.solo_revive)?;
            } else if perks.owned.contains(&perk.id) {
                return Err(InteractionRejection::Duplicate);
            }
            if perks.owned.len() >= perks.purchase_limit() {
                return Err(InteractionRejection::PerkLimit);
            }
            let drink = crate::perks::PerkDrinking::new(perk, &inventory, &definition)?;
            inventory.cancel_action();
            commands.entity(player_entity).insert(drink);
            Ok(())
        });
        focus.rejection = match result {
            Ok(()) => {
                focus.accepted += 1;
                crate::audio::emit(
                    &mut commands,
                    "evt_bottle_dispense",
                    crate::audio::SoundSource::attached(entity),
                );
                None
            }
            Err(error) => Some(error),
        };
        return;
    }
    let InteractionAction::Weapon {
        weapon,
        price,
        ammo_price,
    } = &usable.source.action
    else {
        focus.prompt.clear();
        focus.rejection = Some(InteractionRejection::Unavailable);
        return;
    };
    let Some(weapon) = definition.content.weapons.iter().find(|w| w.id == *weapon) else {
        return;
    };
    let owned_variant = inventory.owned().find_map(|(_, owned)| {
        let candidate = definition
            .content
            .weapons
            .iter()
            .find(|w| w.id == owned.definition)?;
        (candidate.id == weapon.id
            || weapon.upgraded.as_ref() == Some(&candidate.id)
            || weapon
                .ammo_group
                .as_ref()
                .is_some_and(|group| candidate.ammo_group.as_ref() == Some(group)))
        .then_some(candidate)
    });
    let ammo_price = &regular_wall_ammo_price(*ammo_price, owned_variant);
    let owned = owned_variant.is_some();
    let cost = wall_cost(
        *price,
        *ammo_price,
        weapon.throwable.is_some(),
        owned_variant,
    );
    focus.prompt = if usable.source.hidden_prompt {
        String::new()
    } else {
        format!(
            "{} {use_key} to buy {}{} [{}]",
            if usable.source.hold_seconds > 0. {
                "Hold"
            } else {
                "Press"
            },
            weapon.name,
            if owned { " ammo" } else { "" },
            cost
        )
    };
    if !input.use_held || focus.latched {
        return;
    }
    if busy {
        focus.progress = 0.;
        focus.rejection = Some(InteractionRejection::Busy);
        return;
    }
    focus.rejection = None;
    focus.progress += time.delta_secs();
    if focus.progress < usable.source.hold_seconds {
        return;
    }
    focus.latched = true;
    focus.progress = 0.;

    let result = session.purchase(cost, || {
        if weapon.melee_upgrade() {
            if inventory
                .melee_definition(&definition.content.weapons)
                .is_some_and(|w| w.damage >= weapon.damage)
            {
                return Err(InteractionRejection::Unavailable);
            }
            inventory.set_melee_override(Some(weapon.id.clone()));
        } else if weapon.mine.is_some() {
            mines.receive(weapon)?;
        } else if weapon.throwable.is_some() || weapon.tactical() {
            let result = if weapon.tactical() {
                tactical.receive(weapon)
            } else {
                grenades.receive(weapon)
            };
            result.map_err(|e| match e {
                crate::equipment::EquipmentError::Busy => InteractionRejection::Busy,
                crate::equipment::EquipmentError::Full => InteractionRejection::FullAmmo,
                crate::equipment::EquipmentError::Unsupported => InteractionRejection::Unavailable,
            })?;
        } else if let Some(owned_weapon) = owned_variant {
            if !inventory.refill_weapon(owned_weapon) {
                return Err(InteractionRejection::FullAmmo);
            }
        } else {
            inventory.receive(weapon).map_err(|error| match error {
                InventoryError::Busy => InteractionRejection::Busy,
                _ => InteractionRejection::Unavailable,
            })?;
        }
        Ok(())
    });
    focus.rejection = match result {
        Ok(()) => {
            focus.accepted += 1;
            crate::audio::binding(
                &mut commands,
                &definition,
                &format!(
                    "{}.{}",
                    weapon.id.0,
                    if owned { "ammo" } else { "purchase" }
                ),
                crate::audio::SoundSource::attached(player_entity),
            );
            crate::audio::emit(
                &mut commands,
                "zmb_cha_ching",
                crate::audio::SoundSource::attached(player_entity),
            );
            crate::audio::voice(&mut commands, "wall_buy", player_entity);
            if definition.map != crate::maps::MapId::Origins {
                crate::maps::walls::purchased(&mut commands, entity);
            }
            None
        }
        Err(error) => Some(error),
    };
}

fn wall_cost(
    price: u32,
    ammo_price: Option<u32>,
    throwable: bool,
    owned: Option<&crate::origins::WeaponDefinition>,
) -> u32 {
    match owned {
        None => price,
        Some(_) if throwable => price,
        // Box attachments use the same ammo but have their own Pack-a-Punch ID.
        Some(w) if w.id.0.ends_with("_upgraded_zm") => 4500,
        Some(_) => ammo_price.unwrap_or((price / 2).div_ceil(10) * 10),
    }
}

fn native_door_connection(
    source: &std::collections::BTreeMap<String, String>,
    links: &[crate::access::ZoneFlagLinkDefinition],
    connection: &crate::origins::ContentId,
) -> bool {
    source
        .get("targetname")
        .is_some_and(|name| matches!(name.as_str(), "zombie_door" | "zombie_debris"))
        && source.get("script_flag").is_some_and(|flags| {
            flags.split(',').map(str::trim).any(|flag| {
                links
                    .iter()
                    .any(|link| link.flag == flag && link.connections.contains(connection))
            })
        })
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn interaction_sight_ignores_scene_triggers_until_they_become_solid() {
        use crate::environment::SceneSensor;
        use crate::life::PlayerLethalPolicy;
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::new(PostUpdate),
        ))
        .init_resource::<InteractionSearch>()
        .init_resource::<GameInput>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(16),
        ))
        .add_systems(Update, begin_search);
        app.finish();
        app.world_mut().spawn((
            Player {
                yaw: 0.,
                pitch: 0.,
                velocity: Vec3::ZERO,
                height: 2.,
                grounded: true,
                crouched: false,
                prone: false,
                eye_height: 1.,
            },
            Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
            Collider::cuboid(0.5, 2., 0.5),
            Transform::IDENTITY,
        ));
        let trigger = app
            .world_mut()
            .spawn((
                SceneSensor,
                RigidBody::Static,
                Collider::cuboid(1., 2., 0.5),
                Transform::from_xyz(0., 0., -1.),
            ))
            .id();
        let visible = |app: &mut App| {
            app.update();
            app.world_mut()
                .run_system_once(|search: Res<InteractionSearch>, query: SpatialQuery| {
                    search.visible(&query, Vec3::NEG_Z * 2., 3., 0.8, 0.1)
                })
                .unwrap()
                .is_some()
        };
        app.update();
        assert!(visible(&mut app));
        app.world_mut()
            .entity_mut(trigger)
            .remove::<(SceneSensor, Sensor)>();
        assert!(!visible(&mut app));
    }

    #[test]
    fn concurrent_offers_preserve_priority_ties_and_trigger_identity() {
        let mut world = World::new();
        let a = world.spawn_empty().id();
        let b = world.spawn_empty().id();
        let trigger = world.spawn_empty().id();
        let mut search = InteractionSearch::default();
        std::thread::scope(|scope| {
            scope.spawn(|| search.offer(a.max(b), 10., false));
            search.offer(b, 0., true);
            search.submit(a.min(b), 10., false, Some(trigger));
        });
        let winner = search.take_best().unwrap();
        assert_eq!(winner.rank.2, a.min(b));
        assert_eq!(winner.native_trigger, Some(trigger));
        assert_eq!(search.take_best(), None);
    }

    #[test]
    fn held_target_cannot_be_stolen_and_missing_offers_cancel_progress() {
        let mut app = App::new();
        app.init_resource::<InteractionSearch>()
            .init_resource::<InteractionFocus>()
            .init_resource::<GameInput>()
            .add_systems(Update, resolve_focus);
        let first = app.world_mut().spawn_empty().id();
        let next = app.world_mut().spawn_empty().id();
        app.world_mut().resource_mut::<GameInput>().use_held = true;
        app.world()
            .resource::<InteractionSearch>()
            .offer(first, 5., false);
        app.update();
        app.world_mut().resource_mut::<InteractionFocus>().progress = 0.5;
        let search = app.world().resource::<InteractionSearch>();
        search.offer(next, 1., false);
        search.offer(first, 5., false);
        app.update();
        let focus = app.world().resource::<InteractionFocus>();
        assert_eq!(focus.target, Some(first));
        assert_eq!(focus.progress, 0.5);
        app.update();
        let focus = app.world().resource::<InteractionFocus>();
        assert_eq!(focus.target, None);
        assert_eq!(focus.progress, 0.);
    }
}

#[test]
fn shared_box_attachments_pay_the_upgraded_ammo_price_only_after_packing() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let lookup = |name: &str| weapons.iter().find(|w| w.id.0 == name).unwrap();
    for (name, normal) in [
        ("beretta93r_extclip", 500),
        ("mp40_stalker", 650),
        ("ak74u_extclip", 600),
    ] {
        let base = lookup(&format!("weapon.{name}_zm"));
        let upgraded = lookup(&base.upgraded.as_ref().unwrap().0);
        assert_eq!(wall_cost(0, Some(normal), false, Some(base)), normal);
        assert_eq!(wall_cost(0, Some(normal), false, Some(upgraded)), 4500);
    }
}
