//! The key, booze, candy and all six chalk outlines share the utility slot.
use super::*;
use crate::{
    interactions::{InteractionFocus, Usable},
    origins::{InteractionAction, InteractionId, InteractionPlacement, PlacementId, WeaponId},
    rounds::RoundStarted,
};

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Supplies>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(SessionSetup::Player),
            )
            .add_systems(
                FixedUpdate,
                (
                    (decorate, restock, offers)
                        .chain()
                        .after(GameStep::Movement)
                        .before(crate::interactions::SelectInteraction)
                        .run_if(in_state(GameState::Playing)),
                    (purchase, draw).in_set(UseMap),
                ),
            );
    }
}

const PUFF: &str = "maps/zombie_buried/fx_buried_booze_candy_spawn";
const DUST: &str = "maps/zombie/fx_zmb_wall_dyn_chalk_drawing";

struct Drawing {
    weapon: WeaponId,
    label: String,
    price: u32,
    outline: String,
    wall: String,
    home: Transform,
}

#[derive(Resource, Default)]
pub(super) struct Supplies {
    templates: BTreeMap<Recipe, Part>,
    homes: BTreeMap<Recipe, Vec<(u32, Transform)>>,
    jail: BTreeMap<Recipe, (u32, Transform)>,
    drawings: BTreeMap<u32, Drawing>,
    due: BTreeMap<Recipe, Option<f32>>,
    drawn: Vec<(String, u32)>,
    purchased: [u32; 2],
}

impl Supplies {
    pub(super) fn spent(&mut self, recipe: Recipe, jail_down: bool) {
        let pending = match recipe {
            Recipe::Booze if !jail_down => Some(4.),
            Recipe::Booze | Recipe::Candy => None,
            Recipe::Keys => Some(0.),
            _ => return,
        };
        self.due.insert(recipe, pending);
    }
    fn choose(&self, recipe: Recipe, jail_down: bool, session: &mut Session) -> (Part, Transform) {
        let (id, pose) = if !jail_down && let Some(&home) = self.jail.get(&recipe) {
            home
        } else {
            let candidates = &self.homes[&recipe];
            candidates[session.random() as usize % candidates.len()]
        };
        let mut item = self.templates[&recipe].clone();
        item.source = id;
        (item, pose)
    }
}

#[derive(Component)]
struct Counter(Recipe);

#[derive(Component)]
pub(super) struct Wall {
    location: String,
    question: Entity,
    dust: f32,
}

fn setup(
    mut commands: Commands,
    mut stock: ResMut<Supplies>,
    game: Res<GameDefinition>,
    pieces: Query<&Part>,
) {
    *stock = Supplies::default();
    for item in &pieces {
        if matches!(item.recipe, Recipe::Keys | Recipe::Booze | Recipe::Candy) {
            stock.templates.insert(item.recipe, item.clone());
        }
    }
    for (recipe, key) in [
        (Recipe::Keys, "keys_zm_p6_zm_bu_sloth_key"),
        (Recipe::Booze, "booze_p6_zm_bu_booze"),
        (Recipe::Candy, "candy_p6_zm_bu_sloth_candy_bowl"),
    ] {
        for s in sites(&game, key) {
            if s.get("script_forcespawn") == "1" {
                stock.jail.insert(recipe, (s.id, s.pose));
            } else {
                stock.homes.entry(recipe).or_default().push((s.id, s.pose));
            }
        }
    }
    for site in sites(&game, "piece_purchase") {
        let kind = match site.get("script_noteworthy") {
            "candy" => Recipe::Candy,
            "booze" => Recipe::Booze,
            _ => continue,
        };
        commands.spawn((
            SessionEntity,
            site.pose,
            Counter(kind),
            UseSite::new("").disabled(),
        ));
    }
    let rules: serde_json::Value =
        serde_json::from_str(include_str!("../../../gameplay/buried/rules.json")).unwrap();
    for source in sites(&game, "chalk_p6_zm_bu_chalk") {
        let key = source.get("script_noteworthy");
        let weapon = WeaponId(format!("weapon.{key}"));
        let def = game
            .content
            .weapons
            .iter()
            .find(|w| w.id == weapon)
            .expect("wallbuy weapon");
        let (outline, wall, price) = if key == "tazer_knuckles_zm" {
            // _zm_weap_tazer_knuckles registers its own melee price.
            (
                "maps/zombie/fx_zmb_buried_dyn_taseknuck".into(),
                "maps/zombie/fx_zmb_buried_buy_taseknuck".into(),
                6000,
            )
        } else {
            let suffix = if key == "svu_zm" {
                "svuas"
            } else {
                key.trim_end_matches("_zm")
            };
            (
                format!("maps/zombie/fx_zmb_wall_dyn_{suffix}"),
                format!("maps/zombie/fx_zmb_wall_buy_{suffix}"),
                rules["weapons"][key]["price"].as_u64().unwrap() as u32,
            )
        };
        stock.drawings.insert(
            source.id,
            Drawing {
                weapon,
                label: def.name.clone(),
                price,
                outline,
                wall,
                home: source.pose,
            },
        );
    }
    for s in sites(&game, "chalk_buildable_trigger") {
        let pose = game.site(s.get("target")).pose;
        let question = native_fx::emit(&mut commands, "maps/zombie/fx_zmb_wall_buy_question", pose);
        commands.spawn((
            SessionEntity,
            pose,
            Wall {
                location: s.get("script_location").into(),
                question,
                dust: 0.,
            },
            UseSite::new("").disabled(),
        ));
    }
}

fn decorate(
    mut commands: Commands,
    mut stock: ResMut<Supplies>,
    access: Res<ZoneAccess>,
    mut added: Query<(Entity, &Part, &mut Transform, &mut UseSite), Added<Part>>,
) {
    for (e, part, mut pose, mut site) in &mut added {
        match part.recipe {
            Recipe::Chalk => {
                // Swapping a chalk piece always returns its outline to the gunshop.
                let Some(source) = stock.drawings.get(&part.source) else {
                    continue;
                };
                *pose = source.home;
                site.prompt(format!("take {} chalk", source.label), 0.);
                site.offset = Vec3::ZERO;
                native_fx::attach(
                    &mut commands,
                    source.outline.clone(),
                    e,
                    Transform::IDENTITY,
                );
                commands.entity(e).remove::<WorldAssetRoot>();
            }
            Recipe::Booze | Recipe::Keys | Recipe::Candy => {
                if !access.flags.contains("jail_door1")
                    && let Some((_, home)) = stock.jail.get(&part.recipe)
                    && home.translation.distance_squared(pose.translation) > 0.01
                {
                    commands.entity(e).despawn();
                    stock.due.insert(part.recipe, Some(4.));
                    continue;
                }
                if part.recipe == Recipe::Keys {
                    site.offset = -Vec3::Y * 12. * INCH;
                    native_fx::attach(
                        &mut commands,
                        "maps/zombie_buried/fx_buried_key_glint",
                        e,
                        Transform::IDENTITY,
                    );
                } else {
                    native_fx::emit(&mut commands, PUFF, *pose);
                }
            }
            _ => {}
        }
    }
}

fn restock(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut rounds: MessageReader<RoundStarted>,
    mut stock: ResMut<Supplies>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    access: Res<ZoneAccess>,
    assembly: Res<Assembly>,
    pieces: Query<&Part>,
) {
    let new_round = rounds.read().count() > 0;
    if stock.due.is_empty() {
        return;
    }
    let jail_down = access.flags.contains("jail_door1");
    for recipe in [Recipe::Booze, Recipe::Candy, Recipe::Keys] {
        let Some(pending) = stock.due.get(&recipe).copied() else {
            continue;
        };
        if let Some(delay) = pending {
            if delay > time.delta_secs() {
                stock.due.insert(recipe, Some(delay - time.delta_secs()));
                continue;
            }
            if recipe == Recipe::Booze && jail_down && !new_round {
                stock.due.insert(recipe, None);
                continue;
            }
        } else if !new_round {
            continue;
        }
        stock.due.remove(&recipe);
        if assembly.carrying(recipe) || pieces.iter().any(|p| p.recipe == recipe) {
            continue;
        }
        let (item, pose) = stock.choose(recipe, jail_down, &mut session);
        assembly::spawn_part(&mut commands, &server, &game, item, pose);
    }
}

fn offers(
    assembly: Res<Assembly>,
    stock: Res<Supplies>,
    session: Res<Session>,
    mut money: Local<Option<bool>>,
    mut sites: Query<
        (&mut UseSite, Option<&Wall>, Option<&Counter>),
        Or<(With<Wall>, With<Counter>)>,
    >,
) {
    let can_afford = session.points >= 1000;
    if !stock.is_changed() && !assembly.is_changed() && *money == Some(can_afford) {
        return;
    }
    *money = Some(can_afford);
    let held = assembly.held[1]
        .as_ref()
        .filter(|p| p.recipe == Recipe::Chalk)
        .and_then(|p| stock.drawings.get(&p.source));
    for (mut prompt, wall, counter) in &mut sites {
        if let Some(counter) = counter {
            let visible = stock.due.get(&counter.0) == Some(&None) && can_afford;
            if visible {
                prompt.prompt(format!("buy {} [1000]", counter.0.title()), 0.);
            } else {
                prompt.enabled = false;
            }
        } else if wall.is_some() {
            if let Some(drawing) = held {
                prompt.prompt(format!("draw {}", drawing.label), 3.);
            } else {
                prompt.enabled = false;
            }
        }
    }
}

fn purchase(
    mut commands: Commands,
    mut events: MessageReader<Activated>,
    counters: Query<&Counter>,
    players: Query<(&Player, &Transform)>,
    mut stock: ResMut<Supplies>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut assembly: ResMut<Assembly>,
    mut session: ResMut<Session>,
) {
    let Ok((player, pose)) = players.single() else {
        return;
    };
    for &Activated(e) in events.read() {
        let Ok(&Counter(recipe)) = counters.get(e) else {
            continue;
        };
        if session.points < 1000 || stock.due.get(&recipe) != Some(&None) {
            continue;
        }
        session.points -= 1000;
        stock.due.remove(&recipe);
        let (item, _) = stock.choose(recipe, true, &mut session);
        if let Some(previous) = assembly.held[1].replace(item) {
            let drop = Transform::from_translation(feet(player, pose) + Vec3::Y * (2.4 * INCH))
                .with_rotation(Quat::from_rotation_y(player.yaw));
            assembly::spawn_part(&mut commands, &server, &game, previous, drop);
        }
        stock.purchased[usize::from(recipe == Recipe::Candy)] += 1;
        sound(
            &mut commands,
            if recipe == Recipe::Booze {
                "zmb_booze_pickup"
            } else {
                "zmb_candy_pickup"
            },
            pose.translation,
        );
    }
}

fn draw(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut activations: MessageReader<Activated>,
    focus: Res<InteractionFocus>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut walls: Query<(&mut Wall, &Transform)>,
    mut stock: ResMut<Supplies>,
    mut assembly: ResMut<Assembly>,
    mut session: ResMut<Session>,
) {
    if focus.progress > 0.
        && let Some(e) = focus.target
        && let Ok((mut wall, pose)) = walls.get_mut(e)
    {
        wall.dust -= time.delta_secs();
        if wall.dust <= 0. {
            wall.dust += 0.1;
            native_fx::emit(&mut commands, DUST, *pose);
        }
    }
    for &Activated(e) in activations.read() {
        let Ok((wall, pose)) = walls.get_mut(e) else {
            continue;
        };
        let Some(piece) = assembly.take(Recipe::Chalk) else {
            continue;
        };
        install(
            &mut commands,
            &game,
            &server,
            &mut stock,
            e,
            &wall,
            pose,
            piece,
        );
        session.award(if stock.drawn.len() == 6 { 2000 } else { 1000 });
    }
}

pub(super) fn install(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    stock: &mut Supplies,
    e: Entity,
    wall: &Wall,
    pose: &Transform,
    piece: Part,
) {
    sound(commands, "zmb_chalk_complete", pose.translation);
    let source = &stock.drawings[&piece.source];
    native_fx::stop(commands, wall.question);
    native_fx::emit(commands, PUFF, *pose);
    native_fx::attach(commands, source.wall.clone(), e, Transform::IDENTITY);
    let placement = PlacementId(format!("placement.wall.chalk.{}", wall.location));
    let usable = Usable {
        source: InteractionPlacement {
            id: InteractionId(format!("interaction.wall.chalk.{}", wall.location)),
            placement: placement.clone(),
            reach: 2.,
            hold_seconds: 0.,
            hidden_prompt: false,
            source_trigger: None,
            generator: None,
            action: InteractionAction::Weapon {
                weapon: source.weapon.clone(),
                price: source.price,
                ammo_price: Some(source.price / 2),
            },
        },
        door_triggers: Vec::new(),
    };
    let mut entity = commands.entity(e);
    entity
        .remove::<(Wall, UseSite)>()
        .insert((placement, usable, Visibility::Inherited));
    if let Some(scene) = game
        .content
        .weapons
        .iter()
        .find(|w| w.id == source.weapon)
        .and_then(|w| w.pickup.as_ref())
        .and_then(|id| game.content.presentations.iter().find(|p| &p.id == id))
        .and_then(|p| p.scene.as_ref())
    {
        let offset = if source.weapon.0 == "weapon.870mcs_zm" {
            Vec3::new(3., 1.75, 0.) * INCH
        } else {
            Vec3::ZERO
        };
        entity.with_child((
            WorldAssetRoot(server.load(scene.clone())),
            Transform::from_translation(offset),
        ));
    }
    stock.drawn.push((wall.location.clone(), piece.source));
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Some(s) = world.get_resource::<Supplies>() {
        result["chalk"] =
            serde_json::json!(s.drawn.iter().map(|(wall,source)|serde_json::json!({
            "wall":wall,"weapon":s.drawings[source].weapon,"price":s.drawings[source].price
        })).collect::<Vec<_>>());
        result["supplies"] = serde_json::json!({"booze_bought":s.purchased[0],"candy_bought":s.purchased[1],"restock":s.due});
    }
}
