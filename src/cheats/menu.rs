use super::{Cheats, Gun, physics, tools};
use crate::{GameState, player::Player};
use avian3d::prelude::*;
use bevy::{
    input_focus::{
        FocusCause, InputFocus,
        tab_navigation::{TabIndex, TabNavigationPlugin},
    },
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, TextEdit},
    ui::{Pressed, ScrollPosition},
    ui_widgets::Activate,
};

mod panel;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Category {
    #[default]
    Cheats,
    Weapons,
    Spawns,
}
#[derive(Clone)]
enum Action {
    God,
    Noclip,
    Ammo,
    Sprint,
    OneHit,
    FreezeEnemies,
    FreezeRounds,
    Points,
    Heal,
    Refill,
    Perks,
    Power,
    Zones,
    Kill,
    NextRound,
    SpawnPoint,
    ToolGun,
    PhysicsGun,
    NormalGun,
    Undo,
    Weapon(String),
    Spawn(tools::Spawn),
}
#[derive(Component, Clone)]
struct Choice(Click);
#[derive(Clone)]
enum Click {
    Action(Action),
    Category(Category),
    Clear,
    Close,
}
#[derive(Resource, Default)]
struct Menu {
    category: Category,
    pending: Option<Click>,
    submit_search: Option<Entity>,
}
#[derive(Component)]
struct MenuRoot;
#[derive(Component)]
struct Row {
    index: usize,
    search: String,
}
#[derive(Component)]
struct Search;
#[derive(Component)]
struct Clear;
#[derive(Component)]
struct List;
#[derive(Component)]
struct Summary;
#[derive(Component)]
struct Badge(Action);
#[derive(Component)]
struct Notice;
#[derive(Component)]
struct ResultCount;
#[derive(Component)]
struct NoResults;

impl Action {
    fn enabled(&self, cheats: &Cheats) -> Option<bool> {
        Some(match self {
            Self::God => cheats.god,
            Self::Noclip => cheats.noclip,
            Self::Ammo => cheats.ammo,
            Self::Sprint => cheats.sprint,
            Self::OneHit => cheats.one_hit,
            Self::FreezeEnemies => cheats.freeze_enemies,
            Self::FreezeRounds => cheats.freeze_rounds,
            _ => return None,
        })
    }
}
impl Category {
    const ALL: [Self; 3] = [Self::Cheats, Self::Weapons, Self::Spawns];

    fn title(self) -> &'static str {
        match self {
            Self::Cheats => "Player & world",
            Self::Weapons => "Weapons",
            Self::Spawns => "Tool Gun spawns",
        }
    }
}

pub(super) fn install(app: &mut App) {
    if !app.is_plugin_added::<TabNavigationPlugin>() {
        app.add_plugins(TabNavigationPlugin);
    }
    app.init_resource::<Menu>()
        .init_resource::<InputFocus>()
        .add_observer(click)
        .add_systems(
            Update,
            (
                filter,
                keyboard,
                apply,
                rebuild,
                refresh,
                styles,
                #[cfg(not(feature = "renzora"))]
                reveal_focus,
            )
                .chain()
                .before(crate::input::menu::navigate)
                .before(crate::input::pause_and_restart),
        )
        .add_systems(OnExit(GameState::Paused), close);
}

fn choices(game: &crate::assets::GameDefinition, category: Category) -> Vec<(String, Action)> {
    match category {
        Category::Cheats => [
            ("God mode".into(), Action::God),
            ("Noclip / fly".into(), Action::Noclip),
            ("Unlimited ammo".into(), Action::Ammo),
            ("Unlimited sprint".into(), Action::Sprint),
            ("One hit kills".into(), Action::OneHit),
            ("Freeze enemy AI".into(), Action::FreezeEnemies),
            ("Freeze round spawning".into(), Action::FreezeRounds),
            ("Give 10,000 points".into(), Action::Points),
            ("Heal player".into(), Action::Heal),
            ("Refill ammunition".into(), Action::Refill),
            ("Give all perks".into(), Action::Perks),
            ("Power all generators".into(), Action::Power),
            ("Unlock all zones / doors".into(), Action::Zones),
            ("Kill all enemies".into(), Action::Kill),
            ("Finish current round".into(), Action::NextRound),
            ("Teleport to player spawn".into(), Action::SpawnPoint),
            ("Give / equip Tool Gun (F2)".into(), Action::ToolGun),
            ("Give / equip Physics Gun (F3)".into(), Action::PhysicsGun),
            ("Equip normal weapon (F4)".into(), Action::NormalGun),
            ("Undo last Tool Gun spawn".into(), Action::Undo),
        ]
        .into_iter()
        .filter(|(_, action)| {
            !matches!(action, Action::Power) || game.map == crate::maps::MapId::Origins
        })
        .collect(),
        Category::Weapons => {
            let mut weapons: Vec<_> = game
                .content
                .weapons
                .iter()
                .filter(|weapon| {
                    weapon.presentation.is_some()
                        && weapon.throwable.is_none()
                        && weapon.mine.is_none()
                        && weapon.magazine > 0
                })
                .collect();
            weapons.sort_by_cached_key(|weapon| (weapon.name.to_lowercase(), weapon.id.0.as_str()));
            weapons
                .into_iter()
                .map(|weapon| (weapon.name.clone(), Action::Weapon(weapon.id.0.clone())))
                .collect()
        }
        Category::Spawns => tools::choices(game)
            .into_iter()
            .map(|spawn| (spawn.label().to_owned(), Action::Spawn(spawn)))
            .collect(),
    }
}

fn keyboard(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    mut cheats: ResMut<Cheats>,
    mut menu: ResMut<Menu>,
    mut input: ResMut<crate::input::GameInput>,
    mut focus: ResMut<InputFocus>,
    rows: Query<(Entity, &Row, &Node, &ComputedNode)>,
    list: Query<&ComputedNode, With<List>>,
    mut search: Query<(Entity, &mut EditableText), With<Search>>,
    #[cfg(feature = "dev-tools")] validator: Option<Res<crate::validation::Controller>>,
) {
    #[cfg(feature = "dev-tools")]
    if validator.is_some_and(|controller| controller.owns_input()) {
        return;
    }
    if !matches!(**state, GameState::Playing | GameState::Paused) {
        return;
    }
    if keys.just_pressed(KeyCode::F1) {
        if cheats.menu_open {
            menu.pending = Some(Click::Close);
        } else {
            cheats.return_to_pause = **state == GameState::Paused;
            cheats.menu_open = true;
            *menu = default();
            input.clear();
            focus.clear();
            if **state == GameState::Playing {
                next.set(GameState::Paused);
            }
        }
    }
    if !cheats.menu_open {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        menu.pending = Some(Click::Close);
        return;
    }
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if control {
        for (key, category) in [
            (KeyCode::Digit1, Category::Cheats),
            (KeyCode::Digit2, Category::Weapons),
            (KeyCode::Digit3, Category::Spawns),
        ] {
            if keys.just_pressed(key) {
                menu.pending = Some(Click::Category(category));
            }
        }
        if keys.just_pressed(KeyCode::KeyF)
            && let Ok((entity, mut input)) = search.single_mut()
        {
            focus.set(entity, FocusCause::Navigated);
            input.queue_edit(TextEdit::SelectAll);
        }
    }
    let queued = menu.submit_search.take();
    if menu.pending.is_some() {
        return;
    }
    let field = search
        .single()
        .ok()
        .filter(|(entity, _)| focus.get() == Some(*entity));
    let submit = field
        .is_some_and(|(entity, _)| keys.just_pressed(KeyCode::Enter) || queued == Some(entity));
    // Bevy applies text edits after Update. If typing and Enter arrive in the
    // same frame, wait for the edited list before running its first action.
    if submit
        && let Some((entity, input)) = field
        && !input.pending_edits.is_empty()
    {
        menu.submit_search = Some(entity);
        return;
    }
    if !submit
        && !keys.any_just_pressed([
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
        ])
    {
        return;
    }
    let mut visible: Vec<_> = rows
        .iter()
        .filter(|(_, _, node, _)| node.display != Display::None)
        .map(|(entity, row, _, computed)| (row.index, entity, computed.size().y))
        .collect();
    if visible.is_empty() {
        return;
    }
    visible.sort_unstable_by_key(|row| row.0);
    let current = visible
        .iter()
        .position(|(_, entity, _)| Some(*entity) == focus.get());
    if submit {
        focus.set(visible[0].1, FocusCause::Navigated);
        commands.trigger(Activate {
            entity: visible[0].1,
        });
        return;
    }
    if field.is_some()
        && !keys.any_just_pressed([
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::PageUp,
            KeyCode::PageDown,
        ])
    {
        return;
    }
    let page = list.single().map_or(1, |area| {
        let row_height = visible[current.unwrap_or(0)].2.max(1.);
        (area.size().y / row_height).floor().max(1.) as usize
    });
    let index = if keys.just_pressed(KeyCode::Home) {
        0
    } else if keys.just_pressed(KeyCode::End) {
        visible.len() - 1
    } else if keys.just_pressed(KeyCode::ArrowUp) {
        current.map_or(visible.len() - 1, |i| i.saturating_sub(1))
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        current.map_or(0, |i| (i + 1).min(visible.len() - 1))
    } else if keys.just_pressed(KeyCode::PageUp) {
        current.unwrap_or(0).saturating_sub(page)
    } else if keys.just_pressed(KeyCode::PageDown) {
        current
            .unwrap_or(0)
            .saturating_add(page)
            .min(visible.len() - 1)
    } else {
        return;
    };
    focus.set(visible[index].1, FocusCause::Navigated);
}

fn click(
    event: On<Activate>,
    choices: Query<(&Choice, &Node)>,
    cheats: Res<Cheats>,
    mut menu: ResMut<Menu>,
) {
    if cheats.menu_open
        && let Ok((choice, node)) = choices.get(event.entity)
        && node.display != Display::None
    {
        menu.pending = Some(choice.0.clone());
    }
}

fn apply(world: &mut World) {
    let pending = world.resource_mut::<Menu>().pending.take();
    let Some(pending) = pending else { return };
    if !world.resource::<Cheats>().menu_open {
        return;
    }
    match pending {
        Click::Close => {
            let return_to_pause = world.resource::<Cheats>().return_to_pause;
            world.resource_mut::<Cheats>().menu_open = false;
            world.resource_mut::<InputFocus>().clear();
            crate::input::reset(world);
            if !return_to_pause {
                world
                    .resource_mut::<NextState<GameState>>()
                    .set(GameState::Playing);
            }
        }
        Click::Clear => {
            let mut search = world.query_filtered::<(Entity, &mut EditableText), With<Search>>();
            if let Ok((entity, mut input)) = search.single_mut(world) {
                input.clear();
                world
                    .resource_mut::<InputFocus>()
                    .set(entity, FocusCause::Navigated);
            }
        }
        Click::Category(category) => world.resource_mut::<Menu>().category = category,
        Click::Action(action) => execute(world, action),
    }
}

fn reposition(world: &mut World, destination: Option<Vec3>) {
    use crate::movement::Mobility;
    use bevy::ecs::system::SystemState;

    let mut placement = SystemState::<(
        Commands,
        Single<(
            Entity,
            &mut Player,
            &mut Transform,
            &mut Mobility,
            &mut crate::environment::TerrainMotion,
            Option<&mut super::Flight>,
        )>,
    )>::new(world);
    let (mut commands, body) = placement.get_mut(world).expect("menu player");
    let (id, mut player, mut pose, mut mobility, mut terrain, flight) = body.into_inner();
    let feet = destination.unwrap_or(pose.translation - Vec3::Y * player.height * 0.5);
    if destination.is_some() {
        if let Some(sound) = terrain.slide_sound {
            commands.entity(sound).try_despawn();
        }
        *terrain = default();
        commands.entity(id).remove::<crate::maps::Climb>();
    }
    // Keep the current stance and eye transition, including when downed.
    *mobility = Mobility {
        stance: mobility.stance,
        stance_eye: std::mem::take(&mut mobility.stance_eye),
        fall_origin: feet.y,
        ..default()
    };
    crate::portals::relocate(
        &mut commands,
        id,
        &mut player,
        &mut pose,
        &mut mobility,
        feet,
    );
    if let Some(mut flight) = flight {
        flight.origin = *pose;
    }
    placement.apply(world);
    if destination.is_some() {
        physics::release(world);
    }
}

fn execute(world: &mut World, action: Action) {
    let mut players = world.query_filtered::<Entity, With<Player>>();
    let Ok(player) = players.single(world) else {
        return;
    };
    match action {
        Action::God => {
            let mut c = world.resource_mut::<Cheats>();
            c.god = !c.god;
        }
        Action::Noclip => {
            let enabled = !world.resource::<Cheats>().noclip;
            world.resource_mut::<Cheats>().noclip = enabled;
            if enabled {
                let origin = *world.get::<Transform>(player).unwrap();
                let collider_disabled = world.get::<ColliderDisabled>(player).is_some();
                world.entity_mut(player).insert((
                    ColliderDisabled,
                    super::Flight {
                        origin,
                        collider_disabled,
                    },
                ));
            } else {
                if let Some(flight) = world.entity_mut(player).take::<super::Flight>() {
                    let mut spatial = bevy::ecs::system::SystemState::<SpatialQuery>::new(world);
                    let query = spatial.get(world).expect("game physics is installed");
                    let pose = world.get::<Transform>(player).unwrap();
                    let collider = world.get::<Collider>(player).unwrap();
                    let blocked = !query
                        .shape_intersections(
                            collider,
                            pose.translation,
                            pose.rotation,
                            &crate::environment::player_solids([player]),
                        )
                        .is_empty();
                    let fallback = blocked.then(|| {
                        let height = world.get::<Player>(player).unwrap().height;
                        flight.origin.translation - Vec3::Y * height * 0.5
                    });
                    if !flight.collider_disabled {
                        world.entity_mut(player).remove::<ColliderDisabled>();
                    }
                    reposition(world, fallback);
                }
            }
            if let Some(mut p) = world.get_mut::<Player>(player) {
                p.velocity = Vec3::ZERO;
            }
        }
        Action::Ammo => {
            let mut c = world.resource_mut::<Cheats>();
            c.ammo = !c.ammo;
        }
        Action::Sprint => {
            let mut c = world.resource_mut::<Cheats>();
            c.sprint = !c.sprint;
            if c.sprint
                && let Some(mut sprint) = world.get_mut::<crate::movement::SprintState>(player)
            {
                *sprint = crate::movement::SprintState::new(sprint.capacity);
            }
        }
        Action::OneHit => {
            let mut c = world.resource_mut::<Cheats>();
            c.one_hit = !c.one_hit;
        }
        Action::FreezeEnemies => {
            let mut c = world.resource_mut::<Cheats>();
            c.freeze_enemies = !c.freeze_enemies;
        }
        Action::FreezeRounds => {
            let mut c = world.resource_mut::<Cheats>();
            c.freeze_rounds = !c.freeze_rounds;
        }
        Action::Points => world
            .resource_mut::<crate::gameplay::Session>()
            .award(10_000),
        Action::Heal => {
            if let Some(mut life) = world.get_mut::<crate::life::Vitality>(player) {
                let maximum = life.maximum();
                let _ = life.regenerate(maximum);
            }
        }
        Action::Refill => {
            world.resource_scope(|world, game: Mut<crate::assets::GameDefinition>| {
                if let Some(mut inventory) =
                    world.get_mut::<crate::weapons::WeaponInventory>(player)
                {
                    inventory.refill(&game.content.weapons);
                    for weapon in &game.content.weapons {
                        if inventory
                            .owned()
                            .any(|(_, held)| held.definition == weapon.id)
                        {
                            inventory.fill_received(weapon);
                        }
                    }
                }
            });
        }
        Action::Perks => {
            let perks: Vec<_> = world
                .resource::<crate::assets::GameDefinition>()
                .content
                .perks
                .iter()
                .map(|perk| perk.id.clone())
                .collect();
            if let Some(mut inventory) = world.get_mut::<crate::solo_revive::PerkInventory>(player)
            {
                inventory.owned.extend(perks);
            }
        }
        Action::Power => crate::generators::power_all(world),
        Action::Zones => {
            world.resource_scope(|world, game: Mut<crate::assets::GameDefinition>| {
                let mut access = world.resource_mut::<crate::access::ZoneAccess>();
                access
                    .open
                    .extend(game.content.zone_connections.iter().map(|c| c.id.clone()));
                access
                    .open
                    .extend(game.access.doors.iter().map(|d| d.connection.clone()));
                access
                    .activated
                    .extend(game.content.zones.iter().map(|z| z.id.clone()));
                for link in &game.access.flag_links {
                    access.set_flag(&game.content, &game.access, &link.flag);
                }
                access.refresh(&game.content);
            });
        }
        Action::Kill | Action::NextRound => {
            if matches!(action, Action::NextRound) {
                world.resource_mut::<Cheats>().freeze_rounds = false;
                let mut session = world.resource_mut::<crate::gameplay::Session>();
                session.pending = 0;
                session.intermission = None;
                world.resource_mut::<crate::panzer::PanzerWaves>().pending = 0;
            }
            physics::restore_all(world);
            let mut actors = world
                .query_filtered::<(Entity, &crate::life::Vitality), With<crate::enemies::Zombie>>();
            let targets: Vec<_> = actors
                .iter(world)
                .filter(|(_, life)| life.state() == crate::life::LifeState::ActorAlive)
                .map(|(entity, _)| entity)
                .collect();
            for target in targets {
                world
                    .resource_mut::<crate::damage::DamageQueue>()
                    .0
                    .push(crate::damage::Impact {
                        point: None,
                        attacker: player,
                        target,
                        source: crate::damage::ImpactSource::Powerup,
                        category: crate::origins::content::DamageCategory::Explosive,
                        region: crate::weapons::HitRegion::Torso,
                        amount: i32::MAX as u32,
                    });
            }
        }
        Action::SpawnPoint => {
            let spawn = Vec3::from_array(world.resource::<crate::assets::GameDefinition>().spawn);
            reposition(world, Some(spawn));
        }
        Action::ToolGun => {
            let mut c = world.resource_mut::<Cheats>();
            c.tool_granted = true;
            c.equip(Gun::Tool);
        }
        Action::PhysicsGun => {
            let mut c = world.resource_mut::<Cheats>();
            c.physics_granted = true;
            c.equip(Gun::Physics);
        }
        Action::NormalGun => world.resource_mut::<Cheats>().equip(Gun::Weapon),
        Action::Undo => tools::undo(world),
        Action::Spawn(selection) => {
            let mut c = world.resource_mut::<Cheats>();
            c.tool_granted = true;
            c.equip(Gun::Tool);
            c.notice = format!("Tool Gun: {}", selection.label());
            c.spawn = selection;
        }
        Action::Weapon(id) => {
            world.resource_scope(|world, game: Mut<crate::assets::GameDefinition>| {
                if let Some(weapon) = game.content.weapons.iter().find(|weapon| weapon.id.0 == id)
                    && let Some(mut inventory) =
                        world.get_mut::<crate::weapons::WeaponInventory>(player)
                {
                    inventory.equip_from_menu(weapon);
                }
            });
            world.resource_mut::<Cheats>().equip(Gun::Weapon);
        }
    }
    if world.resource::<Cheats>().gun != Gun::Physics {
        physics::release(world);
    }
}

#[test]
fn menu_teleport_ends_falls_slides_and_grabs_without_reviving_the_player() {
    use crate::{
        environment::TerrainMotion,
        life::{PlayerLethalPolicy, ResolvedDamage, Vitality},
        movement::{Mobility, Stance, platforms::PlatformSupport},
        player::PreviousEye,
    };

    let mut world = World::new();
    let sound = world.spawn_empty().id();
    let deck = world.spawn_empty().id();
    world.init_resource::<physics::PhysicsGun>();
    world.resource_mut::<physics::PhysicsGun>().held = Some(deck);
    let mut life = Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloSelfRevive).unwrap();
    life.apply(ResolvedDamage::new(100).unwrap()).unwrap();
    let episode = life.downed_episode().unwrap();
    let origin = Transform::from_xyz(1., 50., 2.);
    let id = world
        .spawn((
            Player {
                yaw: 1.,
                pitch: 0.,
                velocity: -Vec3::Y * 20.,
                height: 1.,
                grounded: false,
                crouched: false,
                prone: true,
                eye_height: 0.4,
            },
            life,
            origin,
            Mobility {
                stance: Stance::Prone,
                airborne: true,
                fall_speed: 20.,
                fall_origin: 50.,
                fall_velocity: -20.,
                ..default()
            },
            TerrainMotion {
                slide_sound: Some(sound),
                cushioned: true,
                slick: true,
                ..default()
            },
            PlatformSupport::default(),
            super::Flight {
                origin,
                collider_disabled: false,
            },
        ))
        .id();
    world.get_mut::<PlatformSupport>(id).unwrap().entity = Some(deck);

    let feet = Vec3::new(4., 0., 6.);
    reposition(&mut world, Some(feet));
    let player = world.get::<Player>(id).unwrap();
    let pose = world.get::<Transform>(id).unwrap();
    let movement = world.get::<Mobility>(id).unwrap();
    assert_eq!(
        world.get::<Vitality>(id).unwrap().downed_episode(),
        Some(episode)
    );
    assert!(player.prone && movement.stance == Stance::Prone && !movement.airborne);
    assert_eq!((movement.fall_speed, movement.fall_velocity), (0., 0.));
    assert_eq!(player.velocity, Vec3::ZERO);
    assert_eq!(pose.translation, feet + Vec3::Y * 0.5);
    assert_eq!(world.get::<Position>(id).unwrap().0, pose.translation);
    assert_eq!(world.get::<PreviousEye>(id).unwrap().0, player.eye(pose));
    assert_eq!(world.get::<super::Flight>(id).unwrap().origin, *pose);
    assert!(world.get::<PlatformSupport>(id).unwrap().entity.is_none());
    assert!(world.resource::<physics::PhysicsGun>().held.is_none());
    assert!(!world.get::<TerrainMotion>(id).unwrap().cushioned);
    assert!(world.get_entity(sound).is_err());
}

#[test]
fn unlocking_every_zone_also_activates_the_village_plane_trigger() {
    let mut game: crate::assets::GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    game.access = crate::origins::read(std::path::Path::new("gameplay/origins/zones.json"));
    let mut world = World::new();
    world.init_resource::<crate::access::ZoneAccess>();
    world.init_resource::<Cheats>();
    world.init_resource::<physics::PhysicsGun>();
    world.insert_resource(game);
    world.spawn(Player {
        yaw: 0.,
        pitch: 0.,
        velocity: Vec3::ZERO,
        height: 1.8,
        grounded: true,
        crouched: false,
        prone: false,
        eye_height: 1.6,
    });
    execute(&mut world, Action::Zones);
    execute(&mut world, Action::Zones);
    let access = world.resource::<crate::access::ZoneAccess>();
    assert!(access.flags.contains("activate_zone_village_0"));
    assert_eq!(access.purchases, 0);
    for link in &world
        .resource::<crate::assets::GameDefinition>()
        .access
        .flag_links
    {
        assert!(link.connections.iter().all(|id| access.opened(id)));
    }
}

fn close(mut commands: Commands, roots: Query<Entity, With<MenuRoot>>, mut cheats: ResMut<Cheats>) {
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    cheats.menu_open = false;
}

fn rebuild(
    mut commands: Commands,
    cheats: Res<Cheats>,
    menu: Res<Menu>,
    state: Res<State<GameState>>,
    game: Option<Res<crate::assets::GameDefinition>>,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    roots: Query<Entity, With<MenuRoot>>,
    mut built: Local<Option<Category>>,
    font: Res<crate::input::menu::MenuFont>,
) {
    if !cheats.menu_open || **state != GameState::Paused {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    if *built == Some(menu.category) && !roots.is_empty() {
        return;
    }
    let (Some(game), Ok(camera)) = (game, cameras.single()) else {
        return;
    };
    let rows = choices(&game, menu.category);
    for root in &roots {
        commands.entity(root).despawn();
    }
    *built = Some(menu.category);
    panel::spawn(
        &mut commands,
        camera,
        game.map,
        menu.category,
        rows,
        &font.0,
    );
}

fn search_key(value: &str) -> String {
    value.to_lowercase().replace(['_', '-', '.', '/'], " ")
}

fn filter(
    search: Query<(Entity, Ref<EditableText>), With<Search>>,
    mut previous: Local<String>,
    mut rows: Query<(Entity, &Row, &mut Node, &mut TabIndex)>,
    mut counts: Query<&mut Text, With<ResultCount>>,
    mut empty: Query<&mut Node, (With<NoResults>, Without<Row>)>,
    mut clear: Query<(&mut Node, &mut TabIndex), (With<Clear>, Without<Row>, Without<NoResults>)>,
    mut list: Query<&mut ScrollPosition, With<List>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok((field, search)) = search.single() else {
        return;
    };
    if !search.is_changed() {
        return;
    }
    let value = search.value().to_string();
    // Cursor movement and selection also mark EditableText changed.
    if !search.is_added() && value == *previous {
        return;
    }
    let query = search_key(&value);
    let mut visible = 0;
    let mut total = 0;
    for (entity, row, mut node, mut tab) in &mut rows {
        total += 1;
        let matches = query
            .split_whitespace()
            .all(|term| row.search.contains(term));
        visible += usize::from(matches);
        let display = if matches {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
            tab.0 = if matches { 10 + row.index as i32 } else { -1 };
        }
        if !matches && focus.get() == Some(entity) {
            focus.set(field, FocusCause::Navigated);
        }
    }
    for mut scroll in &mut list {
        scroll.0 = Vec2::ZERO;
    }
    for mut text in &mut counts {
        text.0 = if value.is_empty() {
            format!("{total} results")
        } else {
            format!("{visible} of {total}")
        };
    }
    for (mut node, mut tab) in &mut clear {
        node.display = if value.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        tab.0 = if value.is_empty() { -1 } else { 5 };
    }
    for mut node in &mut empty {
        node.display = if visible == 0 {
            Display::Flex
        } else {
            Display::None
        };
    }
    *previous = value;
}

impl Action {
    fn badge(&self, cheats: &Cheats, equipped: Option<&str>) -> (&'static str, bool) {
        if let Some(enabled) = self.enabled(cheats) {
            return (if enabled { "ON" } else { "OFF" }, enabled);
        }
        let selected = match self {
            Self::Weapon(id) => cheats.gun == Gun::Weapon && equipped == Some(id.as_str()),
            Self::ToolGun => cheats.gun == Gun::Tool,
            Self::PhysicsGun => cheats.gun == Gun::Physics,
            Self::NormalGun => cheats.gun == Gun::Weapon,
            Self::Spawn(spawn) if *spawn == cheats.spawn => return ("SELECTED", true),
            Self::Spawn(_) => return ("SELECT", false),
            _ => return ("RUN", false),
        };
        (if selected { "EQUIPPED" } else { "EQUIP" }, selected)
    }
}

fn refresh(
    cheats: Res<Cheats>,
    players: Query<Ref<crate::weapons::WeaponInventory>, With<Player>>,
    mut badges: Query<(Ref<Badge>, &mut Text, &mut TextColor, &mut BackgroundColor)>,
    mut notices: Query<(Ref<Notice>, &mut Text, &mut Node), Without<Badge>>,
    mut summaries: Query<(Ref<Summary>, &mut Text), (Without<Badge>, Without<Notice>)>,
) {
    let inventory = players.single().ok();
    let equipped = inventory
        .as_ref()
        .and_then(|inventory| inventory.active())
        .map(|w| w.definition.0.as_str());
    let changed = cheats.is_changed()
        || inventory
            .as_ref()
            .is_some_and(|inventory| inventory.is_changed());
    for (badge, mut text, mut color, mut background) in &mut badges {
        if !changed && !badge.is_added() {
            continue;
        }
        let (label, active) = badge.0.badge(&cheats, equipped);
        if text.0 != label {
            text.0 = label.to_owned();
            color.0 = if active { panel::ACTIVE } else { panel::MUTED };
            background.0 = if active {
                Color::srgb(0.055, 0.23, 0.18)
            } else {
                Color::srgb(0.065, 0.075, 0.085)
            };
        }
    }
    for (summary, mut text) in &mut summaries {
        if cheats.is_changed() || summary.is_added() {
            let active = [
                cheats.god,
                cheats.noclip,
                cheats.ammo,
                cheats.sprint,
                cheats.one_hit,
                cheats.freeze_enemies,
                cheats.freeze_rounds,
            ]
            .into_iter()
            .filter(|on| *on)
            .count();
            text.0 = format!("{active} active");
        }
    }
    for (notice, mut text, mut node) in &mut notices {
        if !cheats.is_changed() && !notice.is_added() {
            continue;
        }
        node.display = if cheats.notice.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if text.0 != cheats.notice {
            text.0.clone_from(&cheats.notice);
        }
    }
}

fn styles(
    menu: Res<Menu>,
    focus: Res<InputFocus>,
    mut buttons: Query<
        (
            Entity,
            &Choice,
            &Hovered,
            Has<Pressed>,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        Without<Search>,
    >,
    mut searches: Query<(Entity, &mut BorderColor), With<Search>>,
) {
    for (entity, choice, hovered, pressed, mut background, mut border) in &mut buttons {
        let active = match &choice.0 {
            Click::Category(category) => category.eq(&menu.category),
            _ => false,
        };
        let focused = focus.get() == Some(entity);
        let color = if pressed {
            Color::srgb(0.39, 0.24, 0.095)
        } else if active || focused {
            Color::srgb(0.23, 0.16, 0.086)
        } else if hovered.0 {
            Color::srgb(0.18, 0.206, 0.23)
        } else {
            panel::ROW
        };
        let edge = if focused {
            Color::WHITE
        } else if active || hovered.0 {
            panel::AMBER
        } else {
            panel::EDGE
        };
        if background.0 != color {
            background.0 = color;
        }
        let edge = BorderColor::all(edge);
        if *border != edge {
            *border = edge;
        }
    }
    for (entity, mut border) in &mut searches {
        let color = if focus.get() == Some(entity) {
            panel::AMBER
        } else {
            panel::EDGE
        };
        let wanted = BorderColor::all(color);
        if *border != wanted {
            *border = wanted;
        }
    }
}
// Alpha8's UiPlugin already scrolls rows into view on FocusCause::Navigated.
#[cfg(not(feature = "renzora"))]
fn reveal_focus(mut commands: Commands, focus: Res<InputFocus>, rows: Query<(), With<Row>>) {
    if focus.is_changed()
        && let Some(entity) = focus.get()
        && rows.contains(entity)
    {
        commands.trigger(bevy::ui_widgets::ScrollIntoView { entity });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(rows: Vec<(String, Action)>) -> App {
        let mut app = App::new();
        app.insert_resource(State::new(GameState::Paused))
            .insert_resource(Cheats {
                menu_open: true,
                ..default()
            })
            .init_resource::<Menu>()
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<NextState<GameState>>()
            .init_resource::<crate::input::GameInput>()
            .init_resource::<physics::PhysicsGun>()
            .add_observer(click)
            .add_systems(Update, (filter, keyboard, apply, refresh, styles).chain());
        let camera = app.world_mut().spawn_empty().id();
        panel::spawn(
            &mut app.world_mut().commands(),
            camera,
            crate::maps::MapId::Origins,
            Category::Cheats,
            rows,
            &default(),
        );
        app.world_mut().flush();
        app.update();
        app
    }

    fn one<T: Component>(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<T>>()
            .single(world)
            .unwrap()
    }

    #[test]
    fn filtering_resets_scroll_and_enter_activates_only_the_first_match() {
        let mut app = menu(vec![
            ("God mode".into(), Action::God),
            ("Unlimited ammo".into(), Action::Ammo),
        ]);
        let world = app.world_mut();
        world.spawn(Player {
            yaw: 0.,
            pitch: 0.,
            velocity: Vec3::ZERO,
            height: 1.8,
            grounded: true,
            crouched: false,
            prone: false,
            eye_height: 1.6,
        });
        let search = one::<Search>(world);
        let list = one::<List>(world);
        assert_eq!(world.resource::<InputFocus>().get(), Some(search));
        world.get_mut::<ScrollPosition>(list).unwrap().0.y = 400.;
        world
            .get_mut::<EditableText>(search)
            .unwrap()
            .queue_edit(TextEdit::Insert("AMMO unlim".into()));
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        let world = app.world_mut();
        assert!(!world.resource::<Cheats>().god);
        assert!(!world.resource::<Cheats>().ammo);
        // Simulate the text system applying the queued edit after Update.
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        let mut field = world.get_mut::<EditableText>(search).unwrap();
        field.pending_edits.clear();
        field.editor_mut().set_text("AMMO unlim");
        app.update();
        let world = app.world_mut();
        assert!(!world.resource::<Cheats>().god);
        assert!(world.resource::<Cheats>().ammo);
        assert_eq!(world.get::<ScrollPosition>(list).unwrap().0.y, 0.);
        let selected = world.resource::<InputFocus>().get().unwrap();
        assert_eq!(world.get::<Row>(selected).unwrap().index, 1);
        let count = one::<ResultCount>(world);
        assert_eq!(world.get::<Text>(count).unwrap().0, "1 of 2");
        let summary = one::<Summary>(world);
        assert_eq!(world.get::<Text>(summary).unwrap().0, "1 active");
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        *world.get_mut::<EditableText>(search).unwrap() = EditableText::new("xyz");
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<InputFocus>().get(), Some(search));
        assert_eq!(world.get::<TabIndex>(selected).unwrap().0, -1);
        world.trigger(Activate { entity: selected });
        assert!(world.resource::<Menu>().pending.is_none());
        let clear = one::<Clear>(world);
        world.trigger(Activate { entity: clear });
        app.update();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.get::<Text>(count).unwrap().0, "2 results");
        assert_eq!(world.get::<TabIndex>(selected).unwrap().0, 11);
        assert_eq!(world.get::<Node>(clear).unwrap().display, Display::None);
        assert_eq!(world.resource::<InputFocus>().get(), Some(search));
    }

    #[test]
    fn weapon_ids_and_tool_selections_disambiguate_duplicate_names() {
        let mut app = menu(vec![
            (
                "AK74fu2".into(),
                Action::Weapon("weapon.ak74u_extclip_upgraded_zm".into()),
            ),
            (
                "AK74fu2".into(),
                Action::Weapon("weapon.ak74u_upgraded_zm".into()),
            ),
        ]);
        let world = app.world_mut();
        let search = one::<Search>(world);
        *world.get_mut::<EditableText>(search).unwrap() = EditableText::new("extclip AK74");
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowDown);
        app.update();
        let world = app.world_mut();
        let current = world.resource::<InputFocus>().get().unwrap();
        assert_eq!(world.get::<Row>(current).unwrap().index, 0);
        let count = one::<ResultCount>(world);
        assert_eq!(world.get::<Text>(count).unwrap().0, "1 of 2");
        let cheats = Cheats {
            gun: Gun::Physics,
            ..default()
        };
        assert_eq!(Action::PhysicsGun.badge(&cheats, None), ("EQUIPPED", true));
        assert_eq!(Action::ToolGun.badge(&cheats, None), ("EQUIP", false));
        assert_eq!(
            Action::Spawn(tools::Spawn::MysteryBox).badge(&cheats, None),
            ("SELECTED", true)
        );
    }
}
